//! Read-only check after leaving Synapse. Quit Neuron and connect one Tartarus V2 Pro.
//! cargo run --locked -p neuron-io --example tartarus_stick
//! No write option. The two alternative edits are only formatted for comparison.
use neuron_devices::razer::tartarus::{Orientation, StickAction, StickSide};
use neuron_io::DeviceService;

fn main() -> Result<(), &'static str> {
    if std::env::args_os().len() != 1 {
        return Err("This read-only example takes no arguments");
    }
    let devices = DeviceService::start();
    let pads = devices.scan(Some("1532:02eb"));
    let [pad] = pads.as_slice() else { return Err("Connect exactly one Tartarus V2 Pro") };
    if pad.location.is_none() || pad.asleep || pad.error.is_some() {
        return Err("No ready keypad at a known USB location");
    }
    let active = pad.onboard.as_ref().ok_or("Unknown active profile")?.active;
    let maps = pad.keymaps.as_ref().ok_or("Unknown keymap")?;
    let stored = devices
        .tartarus_sticks(&pad.id, &pad.address(), active, maps.active)
        .map_err(|_| "Cannot confirm the unit, profile and keymap")?;
    println!("Firmware {} · active slot {active} · keymap {}", pad.firmware.as_deref().unwrap_or("?"), maps.active);
    println!("Slot 0 is live. Stored readings do not identify their keymap.");
    for row in std::iter::once(&maps.stick).chain(&stored) {
        println!("{row:?}");
    }
    // A directional or incomplete reading is still useful for diagnosing the click.
    let (Some(side), Some(orientation)) = (maps.stick.side, maps.stick.orientation) else {
        println!("No preview without a complete live analog reading");
        return Ok(());
    };
    let other_side = if side == StickSide::Right { StickSide::Left } else { StickSide::Right };
    let other_orientation =
        if orientation == Orientation::Default { Orientation::Rotated } else { Orientation::Default };
    println!("Synapse targeted slots 1 and 4. Single-slot edits were checked only on firmware 1.02, slot 1, keymap 2.");
    for edit in [StickAction::Side(other_side), StickAction::Orientation(other_orientation)] {
        if let Some(pair) = edit.preview(active, maps, &stored)? {
            println!("Preview only · {edit:?}\n{pair}");
        }
    }
    Ok(())
}
