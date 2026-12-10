//! Prints the device scan as JSON: `cargo run -p neuron-io --example scan`
fn main() {
    let devices = neuron_io::DeviceService::start().scan(None);
    println!("{}", serde_json::to_string_pretty(&devices).unwrap());
}
