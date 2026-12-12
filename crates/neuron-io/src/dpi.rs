//! The DPI of a Razer mouse, for the `dpi` and `dpi_hold` commands of `device` actions. Everything
//! goes to profile 0, the volatile copy of the profile in use: a change takes effect at once and
//! never writes to the device's memory. It stays while the mouse sleeps, and the profile's own
//! stages come back when the device switches profile.

use std::collections::HashMap;

use hidapi::HidApi;
use neuron_core::DpiStep;
use neuron_devices::razer::{
    self,
    report::{commands, commands::LIVE, decode},
};

use crate::onboard::{self, ids, read_dpi_stages, write_dpi_stages};
use crate::razer::RazerControl;

/// What a `dpi` or `dpi_hold` command asks of a mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DpiRequest {
    /// Move to another stage. Nothing while a `Hold` lasts: the held DPI wins.
    Step(DpiStep),
    /// Hold the mouse at this DPI until the `Release` at the same DPI.
    Hold(u16),
    /// End a `Hold` at this DPI. The latest hold still on is back in effect, and once none is left,
    /// the stages the mouse had before the first one.
    Release(u16),
}

/// A mouse held at a DPI.
#[derive(Default)]
struct Held {
    /// The DPI of each hold still on, oldest first: the last one is in effect.
    dpis: Vec<u16>,
    /// The onboard profile in use and its stages before the first hold, to put back. Kept until
    /// they are, so that a mouse that did not answer then gets them back later.
    before: Option<(u8, Vec<u8>)>,
}

impl Held {
    /// Ends the hold at `dpi`. Returns the DPI now in effect, if a hold is still on.
    fn release(&mut self, dpi: u16) -> Option<u16> {
        if let Some(i) = self.dpis.iter().rposition(|&held| held == dpi) {
            self.dpis.remove(i);
        }
        self.dpis.last().copied()
    }
}

/// The mice held at a DPI, by unit: a mouse moved to another connection keeps its holds.
#[derive(Default)]
pub(crate) struct Holds(HashMap<String, Held>);

/// Carries out `request` on the mouse `unit`, on the connection `device` (`1532:00e8`). Holds and
/// releases are counted before talking to the mouse, so that one it cannot reach leaves no hold
/// behind. A mouse that switched onboard profile since the first hold got that profile's own stages:
/// the holds from before no longer apply, and their releases leave it alone. Only call it from the
/// device thread.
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
        DpiRequest::Hold(dpi) => {
            let held = holds.0.entry(unit.to_string()).or_default();
            held.dpis.push(dpi);
            let control = open(api?, device)?;
            let active = active_profile(&control)?;
            if held.before.as_ref().is_none_or(|(profile, _)| *profile != active) {
                // Held on another profile before: those holds no longer apply.
                if held.before.is_some() {
                    held.dpis = vec![dpi];
                }
                held.before = Some((active, read_dpi_stages(&control, LIVE)?));
            }
            set_dpi(&control, dpi)
        }
        DpiRequest::Release(dpi) => {
            let Some(held) = holds.0.get_mut(unit) else { return Ok(()) };
            let still = held.release(dpi);
            let before = held.before.as_ref().map(|(profile, _)| *profile);
            let control = open(api?, device)?;
            match still {
                None => put_back(&control, holds, unit),
                Some(dpi) => {
                    if before.is_some() && before != Some(active_profile(&control)?) {
                        holds.0.remove(unit);
                        return Ok(());
                    }
                    set_dpi(&control, dpi)
                }
            }
        }
    }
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

/// Opens the control channel of the Razer mouse `device`, for a command: never another device's.
pub(crate) fn open(api: &HidApi, device: &str) -> Result<RazerControl, String> {
    let (vendor, product) = ids(device)?;
    // Other devices do not speak the Razer protocol: nothing to send them.
    if vendor != razer::VENDOR_ID {
        return Err("Neuron sends this command to Razer mice only".into());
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

/// Sets the DPI on both axes, and checks it took.
fn set_dpi(control: &RazerControl, dpi: u16) -> Result<(), String> {
    control.call(&commands::set_dpi(LIVE, dpi, dpi), 1).map_err(|e| format!("DPI: {e}"))?;
    let reply = control.call(&commands::dpi(), 1).map_err(|e| format!("DPI: {e}"))?;
    if decode::dpi(&reply) != (dpi, dpi) {
        return Err(format!("the mouse did not take {dpi} DPI"));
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
    fn the_latest_hold_still_on_wins() {
        let mut held = Held { dpis: vec![400, 800, 400], before: None };
        assert_eq!(held.release(800), Some(400));
        assert_eq!(held.release(400), Some(400));
        // A release whose hold never counted changes nothing.
        assert_eq!(held.release(1600), Some(400));
        assert_eq!(held.release(400), None);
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
