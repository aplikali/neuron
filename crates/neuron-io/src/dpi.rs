//! The DPI of a Razer mouse, for `dpi` and `dpi_hold` actions. Everything goes to profile 0, the
//! volatile copy of the profile in use: a change takes effect at once and never writes to the
//! device's memory. It stays while the mouse sleeps, and the profile's own stages come back when the
//! device switches profile.

use std::collections::HashMap;

use hidapi::HidApi;
use neuron_core::DpiStep;
use neuron_devices::razer::{
    self,
    report::{commands, commands::LIVE, decode},
};

use crate::onboard::{ids, read_dpi_stages, write_dpi_stages};
use crate::razer::RazerControl;

/// What a `dpi` or `dpi_hold` action asks of a mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DpiRequest {
    /// Move to another stage.
    Step(DpiStep),
    /// Hold the mouse at this DPI until `Release`.
    Hold(u16),
    /// Put back the DPI the mouse had before `Hold`.
    Release,
}

/// For each mouse held at a DPI, by device id: its stages as they were before, to put back, and
/// how many presses hold it.
#[derive(Default)]
pub(crate) struct Holds(HashMap<String, (Vec<u8>, u32)>);

/// Carries out `request` on the mouse `device` (`1532:00e8`). Only call it from the device thread.
pub(crate) fn apply(api: &HidApi, holds: &mut Holds, device: &str, request: DpiRequest) -> Result<(), String> {
    match request {
        DpiRequest::Step(step) => move_stage(&open(api, device)?, step),
        DpiRequest::Hold(dpi) => {
            let control = open(api, device)?;
            match holds.0.get_mut(device) {
                Some((_, presses)) => *presses += 1,
                None => {
                    let stages = read_dpi_stages(&control, LIVE)?;
                    holds.0.insert(device.to_string(), (stages, 1));
                }
            }
            set_dpi(&control, dpi)
        }
        DpiRequest::Release => {
            // Counted before talking to the mouse, so that a failure leaves no hold behind.
            let Some((_, presses)) = holds.0.get_mut(device) else { return Ok(()) };
            *presses -= 1;
            if *presses > 0 {
                return Ok(());
            }
            let Some((stages, _)) = holds.0.remove(device) else { return Ok(()) };
            write_dpi_stages(&open(api, device)?, LIVE, stages)
        }
    }
}

/// Opens the control channel of the Razer mouse `device`.
fn open(api: &HidApi, device: &str) -> Result<RazerControl, String> {
    let (vendor, product) = ids(device)?;
    // Other devices do not speak the Razer protocol: nothing to send them.
    if vendor != razer::VENDOR_ID {
        return Err("Neuron cannot change the DPI of this device".into());
    }
    // A mouse the press just woke up may still answer "asleep" for a moment: the calls that follow
    // ask again.
    let (control, _) = RazerControl::open(api, vendor, product).map_err(|e| e.to_string())?;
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
