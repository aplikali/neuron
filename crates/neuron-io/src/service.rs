//! All device I/O goes through one long-lived thread.
//!
//! On macOS, hidapi initializes once per process and schedules its IOHIDManager on the run loop of
//! the thread that initializes it, without ever unscheduling it. If that thread exits (a Tauri or
//! tokio blocking-pool thread does after a while), the next enumeration touches a freed run loop
//! and the process is killed (EXC_BREAKPOINT in CFRunLoopAddSource, seen 2026-11-29). So hidapi is
//! only ever used from this thread, which lives as long as the app. It also serializes device
//! access: two scans can never talk to the same device at once.

use std::sync::mpsc;
use std::thread;

use hidapi::HidApi;

use crate::config::Config;
use crate::onboard;
use crate::scan::{DeviceStatus, scan_with};

enum Request {
    Scan(mpsc::Sender<Vec<DeviceStatus>>),
    /// Sets (or with `restore`, puts back) the buttons a device's model sets on the device.
    Onboard {
        device: String,
        config: Config,
        restore: bool,
        reply: mpsc::Sender<Result<(), String>>,
    },
}

/// Handle to the device thread. Cheap to clone; every clone talks to the same thread.
#[derive(Clone)]
pub struct DeviceService {
    requests: mpsc::Sender<Request>,
}

impl DeviceService {
    pub fn start() -> DeviceService {
        let (requests, inbox) = mpsc::channel::<Request>();
        thread::Builder::new()
            .name("neuron-devices".into())
            .spawn(move || {
                let mut api: Option<HidApi> = None;
                for request in inbox {
                    match request {
                        Request::Scan(reply) => {
                            let result = match ensure_api(&mut api) {
                                Ok(api) => scan_with(api),
                                Err(e) => {
                                    vec![DeviceStatus { name: "HID".into(), error: Some(e), ..Default::default() }]
                                }
                            };
                            let _ = reply.send(result);
                        }
                        Request::Onboard { device, config, restore, reply } => {
                            let models = neuron_devices::models::builtin();
                            let result = ensure_api(&mut api).and_then(|api| {
                                if restore {
                                    onboard::restore(api, &device, &models, &config)
                                } else {
                                    onboard::prepare(api, &device, &models, &config)
                                }
                            });
                            let _ = reply.send(result);
                        }
                    }
                }
            })
            .expect("spawn the device thread");
        DeviceService { requests }
    }

    /// Snapshot of every connected device. Blocks until the device thread answers.
    pub fn scan(&self) -> Vec<DeviceStatus> {
        let (reply, answer) = mpsc::channel();
        if self.requests.send(Request::Scan(reply)).is_err() {
            return Vec::new();
        }
        answer.recv().unwrap_or_default()
    }

    /// Sets the buttons the model of `device` (`1532:00e8`) sets on the device itself, keeping in
    /// the configuration folder what they did. It writes to the device's memory: only on the user's
    /// request. Blocks until done.
    pub fn prepare(&self, device: &str, config: Config) -> Result<(), String> {
        self.onboard(device, config, false)
    }

    /// Puts back what the buttons `prepare` set did before.
    pub fn restore(&self, device: &str, config: Config) -> Result<(), String> {
        self.onboard(device, config, true)
    }

    fn onboard(&self, device: &str, config: Config, restore: bool) -> Result<(), String> {
        let (reply, answer) = mpsc::channel();
        let request = Request::Onboard { device: device.to_string(), config, restore, reply };
        self.requests.send(request).map_err(|_| "the device thread stopped".to_string())?;
        answer.recv().map_err(|_| "the device thread stopped".to_string())?
    }
}

/// Creates the HidApi on first use (on this thread), then refreshes its device list.
fn ensure_api(api: &mut Option<HidApi>) -> Result<&HidApi, String> {
    match api {
        Some(existing) => {
            existing.refresh_devices().map_err(|e| e.to_string())?;
        }
        None => *api = Some(HidApi::new().map_err(|e| e.to_string())?),
    }
    Ok(api.as_ref().expect("just set"))
}
