//! Live mouse sensitivity, preset steps and held DPI. Everything
//! goes to profile 0, the volatile copy of the profile in use: a change takes effect at once and
//! never writes to the device's memory. It stays while the mouse sleeps, and the profile's own
//! stages come back when the device switches profile.

mod stage;
pub(crate) use stage::select_stage;

use std::collections::HashMap;

use hidapi::HidApi;
use neuron_core::DpiStep;
use neuron_devices::razer::{
    self,
    report::{Command, Reply, commands, commands::LIVE, decode},
};

use crate::onboard::{self, ids, read_dpi_stages, write_dpi_stages};
use crate::razer::RazerControl;
use crate::service::RemoteEdge;

/// A one-time sensitivity change, with the values seen when the editor opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DpiChange {
    pub profile: u8,
    pub stage: u8,
    pub before: (u16, u16),
    pub after: (u16, u16),
}

impl DpiChange {
    pub fn valid(&self) -> bool {
        self.before != self.after
            && [self.after.0, self.after.1].into_iter().all(|n| (100..=30_000).contains(&n) && n % 50 == 0)
    }

    fn check(&self, profile: u8, stage: u8, axes: (u16, u16)) -> Result<(), String> {
        if !self.valid() || (profile, stage, axes) != (self.profile, self.stage, self.before) {
            return Err("Le profil ou la sensibilité a changé. Vérifie les réglages de la souris.".into());
        }
        Ok(())
    }
}

/// A remote release cannot remove a later physical press at the same DPI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Press {
    Input(u16),
    Remote(u16),
}

impl Press {
    fn value(self) -> u16 {
        match self {
            Self::Input(dpi) | Self::Remote(dpi) => dpi,
        }
    }

    fn open(self, api: &HidApi, unit: &str, device: &str) -> Result<RazerControl, String> {
        let control = open(api, device)?;
        if matches!(self, Self::Remote(_)) {
            let serial = decode::serial(&control.call(&commands::serial(), 1).map_err(|e| e.to_string())?);
            if crate::units::razer_unit(&serial).as_deref() != Some(unit) {
                return Err("La souris a changé de connexion.".into());
            }
        }
        Ok(control)
    }
}

/// What a `dpi` or `dpi_hold` command asks of a mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DpiRequest {
    /// Move to another stage. Nothing while a `Hold` lasts: the held DPI wins.
    Step(DpiStep),
    /// Hold the mouse at this DPI until the `Release` at the same DPI.
    Hold(Press),
    /// End a `Hold` at this DPI. The latest hold still on is back in effect, and once none is left,
    /// the stages the mouse had before the first one.
    Release(Press),
}

/// A mouse held at a DPI.
#[derive(Default)]
struct Held {
    /// The DPI of each hold still on, oldest first: the last one is in effect.
    dpis: Vec<Press>,
    /// The onboard profile in use and its stages before the first hold, to put back. Kept until
    /// they are, so that a mouse that did not answer then gets them back later.
    before: Option<(u8, Vec<u8>)>,
}

impl Held {
    /// Ends the hold at `dpi`. Returns the DPI now in effect, if a hold is still on.
    fn release(&mut self, dpi: Press) -> Option<u16> {
        if let Some(i) = self.dpis.iter().rposition(|&held| held == dpi) {
            self.dpis.remove(i);
        }
        self.dpis.last().copied().map(Press::value)
    }
}

/// The mice held at a DPI, by unit: a mouse moved to another connection keeps its holds.
#[derive(Default)]
pub(crate) struct Holds(HashMap<String, Held>);

impl Holds {
    pub(crate) fn pending(&self, unit: &str) -> bool {
        self.0.get(unit).is_some_and(|held| held.before.is_some() || !held.dpis.is_empty())
    }
}

/// Carries out `request` on the mouse `unit`, on the connection `device` (`1532:00e8`). Holds and
/// releases from physical inputs are counted before talking to the mouse, even when offline.
/// Switching onboard profiles restores the new profile's stages. Discard holds from the old
/// profile and ignore their releases. Only call this from the device thread.
pub(crate) fn apply(
    api: Result<&HidApi, String>,
    holds: &mut Holds,
    unit: &str,
    device: &str,
    request: DpiRequest,
) -> Result<(), String> {
    match request {
        DpiRequest::Step(step) => {
            if holds.0.get(unit).is_some_and(|held| !held.dpis.is_empty()) {
                return Ok(());
            }
            let control = open(api?, device)?;
            put_back(&control, holds, unit)?;
            move_stage(&control, step)
        }
        DpiRequest::Hold(press) => {
            let held = holds.0.entry(unit.to_string()).or_default();
            // Physical presses have a matching release even on failure. HTTP
            // presses only need cleanup once a write might have reached the mouse.
            if matches!(press, Press::Input(_)) {
                held.dpis.push(press);
            }
            let control = press.open(api?, unit, device)?;
            let active = active_profile(&control)?;
            if held.before.as_ref().is_none_or(|(profile, _)| *profile != active) {
                let stages = read_dpi_stages(&control, LIVE)?;
                if held.before.is_some() {
                    held.dpis.clear();
                    if matches!(press, Press::Input(_)) {
                        held.dpis.push(press);
                    }
                }
                held.before = Some((active, stages));
            }
            if matches!(press, Press::Remote(_)) {
                held.dpis.push(press);
            }
            let dpi = press.value();
            set_dpi(&control, (dpi, dpi))
        }
        DpiRequest::Release(press) => {
            let Some(held) = holds.0.get_mut(unit) else { return Ok(()) };
            if !held.dpis.contains(&press) {
                return Ok(());
            }
            held.release(press);
            restore(api, holds, unit, device, press)
        }
    }
}

/// Retry restoration without popping another press. A profile change supersedes
/// both the saved stages and the previous profile's outstanding holds.
fn restore(
    api: Result<&HidApi, String>,
    holds: &mut Holds,
    unit: &str,
    device: &str,
    press: Press,
) -> Result<(), String> {
    let Some(held) = holds.0.get(unit) else { return Ok(()) };
    let control = press.open(api?, unit, device)?;
    let Some(last) = held.dpis.last() else { return put_back(&control, holds, unit) };
    if let Some((profile, _)) = &held.before
        && *profile != active_profile(&control)?
    {
        holds.0.remove(unit);
        return Ok(());
    }
    let dpi = last.value();
    set_dpi(&control, (dpi, dpi))
}

pub(crate) fn remote_hold(
    api: Result<&HidApi, String>,
    holds: &mut Holds,
    unit: &str,
    device: &str,
    dpi: u16,
    edge: RemoteEdge,
) -> Result<(), String> {
    let press = Press::Remote(dpi);
    let request = match edge {
        RemoteEdge::Press => DpiRequest::Hold(press),
        RemoteEdge::Release => DpiRequest::Release(press),
        RemoteEdge::Retry => return restore(api, holds, unit, device, press),
    };
    apply(api, holds, unit, device, request)
}

/// Puts back the stages the mouse `unit` had before its holds, once none is left. Not when the
/// mouse changed onboard profile since: that put back the new profile's own stages.
fn put_back(control: &RazerControl, holds: &mut Holds, unit: &str) -> Result<(), String> {
    let Some(held) = holds.0.get(unit).filter(|held| held.dpis.is_empty()) else { return Ok(()) };
    if let Some((profile, stages)) = &held.before
        && active_profile(control)? == *profile
    {
        write_dpi_stages(control, LIVE, stages.clone())?;
    }
    holds.0.remove(unit);
    Ok(())
}

fn active_profile(control: &RazerControl) -> Result<u8, String> {
    let reply = control.call(&commands::active_profile(), 1).map_err(|e| format!("profile in use: {e}"))?;
    Ok(decode::active_profile(&reply))
}

/// Opens the control channel for the specified Razer mouse or keypad.
pub(crate) fn open(api: &HidApi, device: &str) -> Result<RazerControl, String> {
    let (vendor, product) = ids(device)?;
    // Other devices do not speak the Razer protocol: nothing to send them.
    if vendor != razer::VENDOR_ID {
        return Err("Neuron sends this command to Razer devices only".into());
    }
    // A mouse the press just woke up may still answer "asleep" for a moment: the calls that follow
    // ask again.
    let (control, _) =
        RazerControl::open(api, vendor, product, onboard::location(device)).map_err(|e| e.to_string())?;
    Ok(control)
}

/// Moves the mouse one stage. Only the stage in use changes.
fn move_stage(control: &RazerControl, step: DpiStep) -> Result<(), String> {
    let mut table = read_dpi_stages(control, LIVE)?;
    let (stage, count) = (table[1], table[2]);
    let next = next_stage(stage, count, step);
    if next == stage {
        return Ok(());
    }
    table[1] = next;
    write_dpi_stages(control, LIVE, table)
}

/// Run on the device thread so a Neuron hold cannot start between checking and applying.
pub(crate) fn set_current(
    api: &HidApi,
    holds: &mut Holds,
    unit: &str,
    device: &str,
    change: DpiChange,
) -> Result<(), String> {
    if holds.0.get(unit).is_some_and(|held| !held.dpis.is_empty()) {
        return Err("Relâche la commande de maintien des DPI avant de régler la sensibilité.".into());
    }
    let control = open(api, device)?;
    put_back(&control, holds, unit)?;
    let stage = read_dpi_stages(&control, LIVE)?[1];
    change.check(active_profile(&control)?, stage, current(&control)?)?;
    set_dpi(&control, change.after)
}

fn current(control: &RazerControl) -> Result<(u16, u16), String> {
    let reply = control.call(&commands::dpi(), 1).map_err(|e| format!("DPI: {e}"))?;
    Ok(decode::dpi(&reply))
}

/// Sets the current sensitivity and checks both axes.
fn set_dpi(control: &RazerControl, axes: (u16, u16)) -> Result<(), String> {
    write_live_dpi(axes, |cmd| control.call(cmd, 1).map_err(|e| format!("DPI: {e}")))
}

fn write_live_dpi((x, y): (u16, u16), mut call: impl FnMut(&Command) -> Result<Reply, String>) -> Result<(), String> {
    call(&commands::set_dpi(LIVE, x, y))?;
    let (actual_x, actual_y) = decode::dpi(&call(&commands::dpi())?);
    if (actual_x, actual_y) != (x, y) {
        return Err(format!("La souris indique {actual_x} × {actual_y} DPI au lieu des {x} × {y} DPI demandés."));
    }
    Ok(())
}

/// The stage `step` leads to from `stage`, both 1-based, among `count` stages.
fn next_stage(stage: u8, count: u8, step: DpiStep) -> u8 {
    match step {
        DpiStep::Up => (stage + 1).min(count),
        DpiStep::Down => stage.saturating_sub(1).max(1),
        DpiStep::Cycle => stage % count + 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_dpi_requires_the_same_active_profile_stage_and_both_axes() {
        let change = DpiChange { profile: 3, stage: 2, before: (1600, 800), after: (2400, 800) };
        assert!(change.check(3, 2, (1600, 800)).is_ok());
        assert!(change.check(1, 2, (1600, 800)).is_err());
        assert!(change.check(3, 1, (1600, 800)).is_err());
        assert!(change.check(3, 2, (1600, 900)).is_err());
        assert!(DpiChange { after: (100, 30_000), ..change }.valid());
        for after in [(1600, 800), (50, 800), (2401, 800), (2400, 30_050)] {
            assert!(!DpiChange { after, ..change }.valid());
        }
    }

    #[test]
    fn live_dpi_writes_once_and_requires_exact_readback_on_both_axes() {
        use neuron_devices::razer::report::{ARGS_LEN, Status};
        for (x, y) in [(2400u16, 800u16), (1600, 800), (2400, 850)] {
            let mut calls = vec![];
            let result = write_live_dpi((2400, 800), |cmd| {
                calls.push((cmd.id, cmd.args.clone()));
                let mut args = [0; ARGS_LEN];
                args[1..3].copy_from_slice(&x.to_be_bytes());
                args[3..5].copy_from_slice(&y.to_be_bytes());
                Ok(Reply { status: Status::Ok, transaction_id: 0, class: cmd.class, id: cmd.id, size: cmd.size, args })
            });
            assert_eq!(calls, [(0x05, vec![0, 0x09, 0x60, 0x03, 0x20, 0, 0]), (0x85, vec![0])]);
            assert_eq!(result.is_ok(), (x, y) == (2400, 800));
        }
    }

    #[test]
    fn the_latest_hold_still_on_wins() {
        use Press::Input;
        let mut held = Held { dpis: vec![Input(400), Input(800), Input(400)], before: None };
        assert_eq!(held.release(Input(800)), Some(400));
        assert_eq!(held.release(Input(400)), Some(400));
        // A release whose hold never counted changes nothing.
        assert_eq!(held.release(Input(1600)), Some(400));
        assert_eq!(held.release(Input(400)), None);
    }

    #[test]
    fn remote_and_physical_holds_at_the_same_dpi_are_distinct() {
        use Press::{Input, Remote};
        for (first, last) in [(Input(400), Remote(400)), (Remote(400), Input(400))] {
            let mut held = Held { dpis: vec![first, Input(800), last], before: None };
            assert_eq!(held.release(first), Some(400));
            assert_eq!(held.dpis, [Input(800), last]);
            assert_eq!(held.release(last), Some(800));
            assert_eq!(held.release(Input(800)), None);
        }
    }

    #[test]
    fn an_unreachable_mouse_does_not_keep_a_remote_press() {
        let mut holds = Holds::default();
        let unit = "razer:TESTPAD";
        holds.0.entry(unit.into()).or_default().dpis.push(Press::Input(400));
        assert!(remote_hold(Err("offline".into()), &mut holds, unit, "", 400, RemoteEdge::Press).is_err());
        assert_eq!(holds.0[unit].dpis, [Press::Input(400)]);
        remote_hold(Err("offline".into()), &mut holds, unit, "", 400, RemoteEdge::Release).unwrap();
        holds.0.get_mut(unit).unwrap().dpis.push(Press::Remote(400));
        assert!(remote_hold(Err("offline".into()), &mut holds, unit, "", 400, RemoteEdge::Release).is_err());
        assert!(remote_hold(Err("offline".into()), &mut holds, unit, "", 400, RemoteEdge::Retry).is_err());
        assert_eq!(holds.0[unit].dpis, [Press::Input(400)]);
    }

    #[test]
    fn steps_stop_at_the_ends_and_cycling_wraps() {
        assert_eq!(next_stage(3, 5, DpiStep::Up), 4);
        assert_eq!(next_stage(5, 5, DpiStep::Up), 5);
        assert_eq!(next_stage(3, 5, DpiStep::Down), 2);
        assert_eq!(next_stage(1, 5, DpiStep::Down), 1);
        assert_eq!(next_stage(4, 5, DpiStep::Cycle), 5);
        assert_eq!(next_stage(5, 5, DpiStep::Cycle), 1);
        assert_eq!(next_stage(1, 1, DpiStep::Cycle), 1);
    }
}
