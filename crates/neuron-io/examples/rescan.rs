//! The app's refresh pattern: scans requested from short-lived threads, spaced out so that the
//! requesting threads are long gone. Must never crash (all HID work stays on the device thread).
use std::{thread, time::Duration};

fn main() {
    let service = neuron_io::DeviceService::start();
    for i in 1..=3 {
        let s = service.clone();
        let n = thread::spawn(move || s.scan(None).len()).join();
        eprintln!("scan {i} from a short-lived thread: {n:?}");
        thread::sleep(Duration::from_secs(2));
    }
    let (a, b) = (service.clone(), service.clone());
    let (a, b) = (thread::spawn(move || a.scan(None).len()), thread::spawn(move || b.scan(None).len()));
    eprintln!("two at once: {:?} / {:?}", a.join(), b.join());
}
