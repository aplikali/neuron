//! Each HTTP press needs a matching release, even if the client disappears.
//! Count ownership on the device thread alongside physical presses. There is
//! no timer thread or polling when the list is empty.
use super::*;
use crate::DeviceKind;
use neuron_core::LayerMode;

const LIMIT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Edge {
    Press,
    Release,
    Retry,
}

fn unconfirmed(error: String) -> String {
    format!("{error} Restauration non confirmée. Vérifie la connexion et renvoie le même relâchement.")
}

/// One remote hold per device. A repeated press is idempotent and never extends
/// the deadline. A release must match both the unit and the exact command.
#[derive(Default)]
pub(super) struct RemoteHolds {
    // None marks a failed release. Only an explicit retry can clear it.
    active: HashMap<String, (DeviceCommand, Option<Instant>)>,
    stopped: bool,
}

impl RemoteHolds {
    fn update(
        &mut self,
        unit: &str,
        command: DeviceCommand,
        release: bool,
        now: Instant,
        mut send: impl FnMut(Edge) -> Result<(), String>,
    ) -> Result<(), String> {
        match self.active.get_mut(unit) {
            Some((held, _)) if *held != command => Err("Une autre commande est maintenue sur cet appareil.".into()),
            Some((_, deadline)) if release => {
                let edge = if deadline.take().is_some() { Edge::Release } else { Edge::Retry };
                send(edge).map_err(unconfirmed)?;
                self.active.remove(unit);
                Ok(())
            }
            None if release => Ok(()),
            Some((_, None)) => Err("Renvoie le relâchement précédent pour confirmer la restauration.".into()),
            Some(_) => Ok(()),
            None if self.stopped => Err("Neuron se ferme.".into()),
            None => {
                if let Err(error) = send(Edge::Press) {
                    // A lost acknowledgement can hide a successful write. Each driver
                    // only releases a press that reached the point of changing state.
                    if let Err(cleanup) = send(Edge::Release) {
                        self.active.insert(unit.into(), (command, None));
                        return Err(unconfirmed(format!("{error} {cleanup}")));
                    }
                    return Err(error);
                }
                self.active.insert(unit.into(), (command, Some(now + LIMIT)));
                Ok(())
            }
        }
    }

    fn expire(&mut self, now: Instant, all: bool, mut release: impl FnMut(&str, DeviceCommand) -> Result<(), String>) {
        self.active.retain(|unit, (command, deadline)| {
            if deadline.is_some_and(|end| all || end <= now) {
                *deadline = None;
                match release(unit, *command) {
                    Ok(()) => return false,
                    Err(e) => eprintln!("[remote] Could not release device hold: {e}"),
                }
            }
            true
        });
    }

    /// Check deadlines even when the device queue never empties. A transaction already
    /// talking to the hardware always finishes first.
    pub(super) fn next(&mut self, inbox: &mpsc::Receiver<Request>, io: &mut Devices) -> Option<Request> {
        loop {
            self.finish(io, false);
            let Some(deadline) = self.active.values().filter_map(|&(_, end)| end).min() else {
                return inbox.recv().ok();
            };
            match inbox.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(request) => return Some(request),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    self.finish(io, true);
                    return None;
                }
            }
        }
    }

    fn finish(&mut self, io: &mut Devices, all: bool) {
        self.expire(Instant::now(), all, |unit, command| io.send(unit, command, Edge::Release));
    }

    pub(super) fn cancel(&mut self, io: &mut Devices, stop: bool) {
        self.stopped |= stop;
        self.finish(io, true);
    }

    pub(super) fn command(
        &mut self,
        io: &mut Devices,
        id: &str,
        command: DeviceCommand,
        release: bool,
    ) -> Result<(), String> {
        if !matches!(command, DeviceCommand::DpiHold { .. })
            && !matches!(command, DeviceCommand::Layer { layer, mode: LayerMode::Hold }
                if defy_layer::is_defy(id) && (1..=neuron_devices::defy::LAYERS as u8).contains(&layer))
        {
            return Err("Maintien indisponible.".into());
        }
        self.update(id, command, release, Instant::now(), |edge| io.send(id, command, edge))
    }
}

pub(super) struct Devices<'a> {
    pub api: &'a mut Option<HidApi>,
    pub layers: &'a mut LayerHolds,
    pub holds: &'a mut Holds,
    pub identities: &'a Mutex<Identities>,
}

/// Use the same eligibility check for catalogue and press. A release must be
/// counted even if the device has since gone away.
pub fn supports_remote_hold(d: &DeviceStatus, command: DeviceCommand) -> bool {
    if d.asleep || d.error.is_some() || d.bluetooth {
        return false;
    }
    match command {
        DeviceCommand::DpiHold { dpi } => {
            d.kind == Some(DeviceKind::Mouse)
                && d.vendor_id == neuron_devices::razer::VENDOR_ID
                && d.location.is_some()
                && units::read_by_serial(d)
                && (100..=30_000).contains(&dpi)
                && dpi % 50 == 0
        }
        DeviceCommand::Layer { layer, mode: LayerMode::Hold } => {
            defy_layer::is_defy(&d.id) && d.onboard.as_ref().is_some_and(|o| o.profiles.contains(&layer))
        }
        _ => false,
    }
}

impl Devices<'_> {
    fn target(&self, unit: &str, command: DeviceCommand) -> Option<String> {
        let inventory = self.identities.lock().unwrap_or_else(PoisonError::into_inner);
        let at = inventory.present.get(unit)?;
        let d = inventory.read.get(at)?;
        (d.id == unit && supports_remote_hold(d, command)).then(|| at.clone())
    }

    fn send(&mut self, unit: &str, command: DeviceCommand, edge: Edge) -> Result<(), String> {
        let at = self.target(unit, command);
        if edge == Edge::Press && at.is_none() {
            return Err("Commande indisponible. Vérifie l’appareil et son adresse dans le catalogue.".into());
        }
        match command {
            DeviceCommand::Layer { layer, mode: LayerMode::Hold } if defy_layer::is_defy(unit) => {
                defy_layer::remote_hold(unit, self.layers, layer, edge, at.is_some())
            }
            DeviceCommand::DpiHold { dpi } => {
                let api = at
                    .as_ref()
                    .ok_or_else(|| "Souris indisponible au relâchement.".to_string())
                    .and_then(|_| ensure_api(self.api));
                dpi::remote_hold(api, self.holds, unit, at.as_deref().unwrap_or_default(), dpi, edge)
            }
            _ => Err("Maintien indisponible.".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DPI: DeviceCommand = DeviceCommand::DpiHold { dpi: 400 };
    const LAYER: DeviceCommand = DeviceCommand::Layer { layer: 3, mode: LayerMode::Hold };

    #[test]
    fn only_a_matching_release_ends_an_accepted_press() {
        let now = Instant::now();
        let mut holds = RemoteHolds::default();
        let mut events = Vec::new();
        let mut send = |up| {
            events.push(up);
            Ok(())
        };
        for up in [true, false, false] {
            holds.update("a", DPI, up, now, &mut send).unwrap();
        }
        let other = DeviceCommand::DpiHold { dpi: 800 };
        for up in [false, true] {
            assert!(holds.update("a", other, up, now, |_| panic!()).is_err());
        }
        holds.update("b", DPI, true, now, |_| panic!()).unwrap();
        for _ in 0..2 {
            holds.update("a", DPI, true, now, &mut send).unwrap();
        }
        assert_eq!(events, [Edge::Press, Edge::Release]);
        assert!(holds.active.is_empty());
    }

    #[test]
    fn lost_client_expires_once_despite_repeated_presses_and_other_devices() {
        let now = Instant::now();
        let later = now + Duration::from_secs(5);
        let mut holds = RemoteHolds::default();
        holds.update("a", DPI, false, now, |_| Ok(())).unwrap();
        holds.update("a", DPI, false, later, |_| panic!()).unwrap();
        holds.update("b", LAYER, false, later, |_| Ok(())).unwrap();
        holds.expire(later, false, |_, _| panic!());
        let mut released = Vec::new();
        holds.expire(now + LIMIT, false, |id, cmd| {
            released.push((id.to_string(), cmd));
            Ok(())
        });
        assert_eq!(released, [("a".into(), DPI)]);
        holds.update("a", DPI, true, now + LIMIT, |_| panic!()).unwrap();
        holds.expire(now + LIMIT, true, |id, cmd| {
            released.push((id.to_string(), cmd));
            Ok(())
        });
        assert_eq!(released, [("a".into(), DPI), ("b".into(), LAYER)]);
        holds.expire(later + LIMIT, false, |_, _| panic!());
    }

    #[test]
    fn failures_leave_no_timer_and_shutdown_rejects_late_presses() {
        let now = Instant::now();
        let mut holds = RemoteHolds::default();
        assert!(
            holds
                .update("a", DPI, false, now, |edge| match edge {
                    Edge::Press => Err("offline".into()),
                    Edge::Release => Ok(()),
                    Edge::Retry => panic!(),
                })
                .is_err()
        );
        assert!(holds.active.is_empty());
        holds.update("a", DPI, false, now, |_| Ok(())).unwrap();
        assert!(holds.update("a", DPI, true, now, |_| Err("offline".into())).is_err());
        holds.expire(now + LIMIT, true, |_, _| panic!());
        assert!(holds.update("a", DPI, false, now, |_| panic!()).is_err());
        holds
            .update("a", DPI, true, now, |edge| {
                assert_eq!(edge, Edge::Retry);
                Ok(())
            })
            .unwrap();
        assert!(holds.active.is_empty());
        holds.stopped = true;
        assert!(holds.update("a", DPI, false, now, |_| panic!()).is_err());
    }

    #[test]
    fn failed_cleanup_can_be_retried_without_releasing_another_input() {
        let now = Instant::now();
        for failed_press in [true, false] {
            let mut holds = RemoteHolds::default();
            let result =
                holds.update("a", LAYER, false, now, |_| if failed_press { Err("lost ack".into()) } else { Ok(()) });
            assert_eq!(result.is_err(), failed_press);
            holds.expire(now + LIMIT, false, |_, _| {
                assert!(!failed_press);
                Err("offline".into())
            });
            holds.expire(now + LIMIT, true, |_, _| panic!());
            assert!(
                holds
                    .update("a", LAYER, true, now, |edge| {
                        assert_eq!(edge, Edge::Retry);
                        Err("offline".into())
                    })
                    .is_err()
            );
            holds
                .update("a", LAYER, true, now, |edge| {
                    assert_eq!(edge, Edge::Retry);
                    Ok(())
                })
                .unwrap();
            assert!(holds.active.is_empty());
        }
    }

    #[test]
    fn device_thread_rejects_unknown_units_without_opening_a_transport() {
        let devices = DeviceService::start();
        assert!(devices.remote_hold("razer:TEST", DPI, false).is_err());
        assert!(devices.remote_hold("35ef:ffff", LAYER, false).is_err());
        assert!(devices.remote_hold("35ef:ffff", LAYER, true).is_err());
        assert!(devices.remote_hold("35ef:0012", LAYER, false).is_err());
        assert!(devices.remote_hold("35ef:0012", LAYER, true).is_ok());
        assert!(devices.remote_hold("35ef:0012", DeviceCommand::Macro { number: 1 }, false).is_err());
        devices.end_remote_holds(true);
        assert!(devices.remote_hold("35ef:0012", LAYER, false).unwrap_err().contains("ferme"));
    }
}
