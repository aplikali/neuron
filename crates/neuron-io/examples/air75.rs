//! Read-only VIA check. The summary contains no macro content or captured input.
fn main() -> Result<(), String> {
    let service = neuron_io::DeviceService::start();
    let devices = service.scan(Some(neuron_devices::via::AIR75));
    println!("Keyboard scan: {:?}", devices.iter().map(|d| d.keyboard_transport).collect::<Vec<_>>());
    let map = service.via_keymap()?.map;
    println!("VIA {} · {} layers", map.version, map.layers.len());
    for (i, codes) in map.layers.iter().enumerate() {
        println!(
            "Layer {i}: {} non-empty matrix cells. Fn {:04x} · Esc {:04x} · Enter {:04x}",
            codes.iter().filter(|&&c| c > 0).count(),
            map.code(i, neuron_devices::via::FN).unwrap(),
            map.code(i, 0).unwrap(),
            map.code(i, 58).unwrap()
        );
    }
    Ok(())
}
