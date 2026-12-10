//! Probe: sends Razer "get" commands (command id with bit 7 set) to one device and prints each
//! reply. Set commands are refused, unless `WRITE=1` is given on purpose.
//!
//! cargo run -p neuron-io --example razerget -- 1532:02eb 02:8d:50:01,1a,00 05:81:50
//!
//! Each command is `class:id:size[:args]`, in hex, args separated by commas. `TID=ff` sends another
//! transaction id than the usual 0x1f, `IFACE=1` asks that interface only.

use std::thread;
use std::time::Duration;

use hidapi::{HidApi, HidDevice};
use neuron_devices::razer::report::{Command, REPORT_LEN, Reply, Status, commands};

fn hex(s: &str) -> u8 {
    u8::from_str_radix(s, 16).unwrap_or_else(|_| panic!("{s}: not a hex byte"))
}

/// Sends `command` and returns the reply's status and args, or `None` without a reply.
fn call(device: &HidDevice, command: &Command, tid: u8) -> Option<(Status, Vec<u8>)> {
    let mut out = [0u8; REPORT_LEN + 1];
    out[1..].copy_from_slice(&command.to_report(tid));
    device.send_feature_report(&out).ok()?;
    for _ in 0..20 {
        thread::sleep(Duration::from_millis(12));
        let mut buf = [0u8; REPORT_LEN + 1];
        if device.get_feature_report(&mut buf).ok()? < REPORT_LEN + 1 {
            continue;
        }
        let Some(reply) = Reply::parse(&buf[1..]) else { continue };
        if !reply.answers(command) || matches!(reply.status, Status::New | Status::Busy) {
            continue;
        }
        return Some((reply.status, reply.args.to_vec()));
    }
    None
}

fn main() {
    let mut args = std::env::args().skip(1);
    let id = args.next().expect("device id, such as 1532:02eb");
    let (vendor, product) = id.split_once(':').expect("vendor:product");
    let (vendor, product) = (u16::from_str_radix(vendor, 16).unwrap(), u16::from_str_radix(product, 16).unwrap());
    let tid = std::env::var("TID").map_or(0x1f, |t| hex(&t));
    let api = HidApi::new().expect("hidapi");
    let mut paths: Vec<_> = (api.device_list())
        .filter(|d| d.vendor_id() == vendor && d.product_id() == product)
        .map(|d| (d.path().to_owned(), d.interface_number(), d.usage_page(), d.usage()))
        .collect();
    paths.sort();
    paths.dedup_by(|a, b| a.0 == b.0);
    // The first interface that answers the firmware version is the control one.
    let device = paths
        .iter()
        .filter(|(_, _, page, _)| *page < 0xff00)
        .filter(|(_, number, ..)| std::env::var("IFACE").map_or(true, |i| i.parse() == Ok(*number)))
        .find_map(|(path, number, page, usage)| {
            let device = api.open_path(path).ok()?;
            let (status, args) = call(&device, &commands::firmware(), tid)?;
            println!("interface {number} ({page:#x}/{usage:#x}): firmware {status:?} {:02x}.{:02x}", args[0], args[1]);
            Some(device)
        })
        .expect("no interface answered");
    for spec in args {
        let parts: Vec<&str> = spec.split(':').collect();
        let (class, id, size) = (hex(parts[0]), hex(parts[1]), hex(parts[2]));
        let write = std::env::var("WRITE").is_ok_and(|w| w == "1");
        assert!(id & 0x80 != 0 || write, "{spec}: not a get command, refused without WRITE=1");
        let data: Vec<u8> = parts.get(3).map_or_else(Vec::new, |a| a.split(',').map(hex).collect());
        match call(&device, &Command::new(class, id, size, &data), tid) {
            Some((Status::Ok, args)) => {
                let last = args.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
                let bytes: Vec<String> = args[..last.max(4)].iter().map(|b| format!("{b:02x}")).collect();
                println!("{spec:<24} ok   {}", bytes.join(" "));
            }
            Some((status, _)) => println!("{spec:<24} {status:?}"),
            None => println!("{spec:<24} no reply"),
        }
    }
}
