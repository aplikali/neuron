//! One key of a Razer keypad's profile (the Tartarus V2 Pro), as `02/92` reads it: profile, key,
//! layer (0 normal, 1 Hypershift), actuation and release points, action type, data length, data.
//!
//! cargo run -p neuron-io --example razerkey -- 1532:02eb 4 02 0          # read
//! cargo run -p neuron-io --example razerkey -- 1532:02eb 4 02 0 02 00,68 # write F13, read back
//!
//! Profile in decimal; key, layer, type and data in hex. A write keeps the points read, goes
//! through `02/12` (`CMD=0d`, or a key without points, through `02/0D`) and prints the key before
//! and after.
//! It writes to the keypad's memory: run it only on purpose.

use neuron_devices::razer::report::{Command, Status};
use neuron_io::razer::{Error, RazerControl};

fn hex(s: &str) -> u8 {
    u8::from_str_radix(s, 16).unwrap_or_else(|_| panic!("{s}: not a hex byte"))
}

/// The key as `02/92` reads it, or, for a key without points (`02/92` answers "failed"), as
/// `02/8D` does.
fn read(control: &RazerControl, profile: u8, key: u8, layer: u8) -> (Vec<u8>, bool) {
    match control.call(&Command::new(0x02, 0x92, 0x50, &[profile, key, layer]), 1) {
        Ok(reply) => {
            let len = usize::from(reply.args[6]);
            return (reply.args[..7 + len].to_vec(), true);
        }
        Err(Error::Status(Status::Failed)) => {}
        Err(e) => panic!("read: {e}"),
    }
    let reply = control.call(&Command::new(0x02, 0x8D, 0x50, &[profile, key, layer]), 1).expect("read");
    let len = usize::from(reply.args[4]);
    (reply.args[..5 + len].to_vec(), false)
}

fn show(what: &str, record: &[u8]) {
    let bytes: Vec<String> = record.iter().map(|b| format!("{b:02x}")).collect();
    println!("{what:<7} {}", bytes.join(" "));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (vendor, product) = args[0].split_once(':').expect("vendor:product");
    let (vendor, product) = (u16::from_str_radix(vendor, 16).unwrap(), u16::from_str_radix(product, 16).unwrap());
    let profile: u8 = args[1].parse().expect("profile");
    let (key, layer) = (hex(&args[2]), hex(&args[3]));
    let api = hidapi::HidApi::new().expect("hidapi");
    let (control, _) = RazerControl::open(&api, vendor, product, None).expect("open");
    let (before, points) = read(&control, profile, key, layer);
    show("before", &before);
    let Some(kind) = args.get(4).map(|t| hex(t)) else { return };
    let data: Vec<u8> = args.get(5).map_or_else(Vec::new, |d| d.split(',').map(hex).collect());
    let len = u8::try_from(data.len()).unwrap();
    let plain = !points || std::env::var("CMD").is_ok_and(|cmd| cmd == "0d");
    let command = if plain {
        let args = [&[profile, key, layer, kind, len][..], &data].concat();
        Command::new(0x02, 0x0D, 0x50, &args)
    } else {
        let args = [&[profile, key, layer, before[3], before[4], kind, len][..], &data].concat();
        Command::new(0x02, 0x12, 0x50, &args)
    };
    match control.call(&command, 1) {
        Ok(_) => println!("written ({})", if plain { "02/0D" } else { "02/12" }),
        Err(e) => println!("write: {e}"),
    }
    std::thread::sleep(std::time::Duration::from_millis(40));
    show("after", &read(&control, profile, key, layer).0);
}
