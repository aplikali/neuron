//! Moves a Razer mouse through its DPI stages, for `dpi` actions. Only the stage in use changes,
//! in profile 0, the volatile copy of the profile in use: the change takes effect at once and
//! never writes to the device's memory. It stays while the mouse sleeps, and the profile's own
//! stage comes back when the device switches profile.

use hidapi::HidApi;
use neuron_core::DpiStep;
use neuron_devices::razer::{self, report::commands::LIVE};

use crate::onboard::{ids, read_dpi_stages, write_dpi_stages};
use crate::razer::RazerControl;

/// Moves the mouse `device` (`1532:00e8`) one stage. Only call it from the device thread.
pub(crate) fn step(api: &HidApi, device: &str, step: DpiStep) -> Result<(), String> {
    let (vendor, product) = ids(device)?;
    // Other devices do not speak the Razer protocol: nothing to send them.
    if vendor != razer::VENDOR_ID {
        return Err("Neuron cannot change the DPI of this device".into());
    }
    // A mouse the press just woke up may still answer "asleep" for a moment: the reads below ask
    // again.
    let (control, _) = RazerControl::open(api, vendor, product).map_err(|e| e.to_string())?;
    let mut table = read_dpi_stages(&control, LIVE)?;
    let (stage, count) = (table[1], table[2]);
    let next = next_stage(stage, count, step);
    if next == stage {
        return Ok(());
    }
    table[1] = next;
    write_dpi_stages(&control, LIVE, table)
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
