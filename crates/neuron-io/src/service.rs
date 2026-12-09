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
use neuron_core::DeviceCommand;
use neuron_devices::defy::KeymapKey;

use crate::config::Config;
use crate::defy_layer::{KeymapStatus, LayerHolds};
use crate::dpi::{self, DpiRequest, Holds};
use crate::scan::{DeviceStatus, scan_with};
use crate::{defy_layer, onboard};

/// The layers the user changed in the keymap editor: `(layer from 1, its keys by position)`.
type LayerChanges = Vec<(u8, Vec<KeymapKey>)>;

enum Request {
    Scan(Option<Config>, mpsc::Sender<Vec<DeviceStatus>>),
    /// Acts on Neuron's profile in a device's memory.
    Onboard {
        device: String,
        config: Config,
        action: Onboard,
        reply: mpsc::Sender<Result<(), String>>,
    },
    /// Carries out a `device` action, or ends a command that lasts while its input is held. Nobody
    /// waits for it.
    Command {
        device: String,
        command: DeviceCommand,
        release: bool,
    },
    /// Puts a device on one of its profiles (a layer, on a keyboard), when routing starts or stops.
    Use {
        device: String,
        profile: u8,
        from: Option<u8>,
        reply: mpsc::Sender<Result<Option<u8>, String>>,
    },
    /// Reads a Dygma keyboard's layers, or writes those the user changed, for the keymap editor.
    Keymap {
        device: String,
        save: Option<(Config, LayerChanges)>,
        reply: mpsc::Sender<Result<KeymapStatus, String>>,
    },
    /// Reads the profile a device uses (the layer, on a keyboard).
    Active {
        device: String,
        reply: mpsc::Sender<Result<u8, String>>,
    },
    /// Answered once everything asked before is done.
    Flush(mpsc::Sender<()>),
}

enum Onboard {
    Prepare { replace: bool },
    Enter,
    Leave,
    Remove,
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
                let mut holds = Holds::default();
                let mut layers = LayerHolds::default();
                for request in inbox {
                    match request {
                        Request::Scan(config, reply) => {
                            let result = match ensure_api(&mut api) {
                                Ok(api) => scan_with(api, config.as_ref()),
                                Err(e) => {
                                    vec![DeviceStatus { name: "HID".into(), error: Some(e), ..Default::default() }]
                                }
                            };
                            let _ = reply.send(result);
                        }
                        // Never a Razer request to a keyboard that is no Razer device. Neuron keeps
                        // no layer on Dygma keyboards: switching to it, from the record an earlier
                        // version left, does nothing rather than fail at each start and stop.
                        Request::Onboard { device, action, reply, .. } if defy_layer::handles(&device) => {
                            let _ = reply.send(match action {
                                Onboard::Enter | Onboard::Leave => Ok(()),
                                Onboard::Prepare { .. } | Onboard::Remove => {
                                    Err("Neuron keeps no profile on Dygma keyboards".into())
                                }
                            });
                        }
                        Request::Onboard { device, config, action, reply } => {
                            let models = neuron_devices::models::builtin();
                            let result = ensure_api(&mut api).and_then(|api| match action {
                                Onboard::Prepare { replace } => {
                                    onboard::prepare(api, &device, &models, &config, replace)
                                }
                                Onboard::Enter => onboard::enter(api, &device, &models, &config),
                                Onboard::Leave => onboard::leave(api, &device, &config),
                                Onboard::Remove => onboard::remove(api, &device, &models, &config),
                            });
                            let _ = reply.send(result);
                        }
                        Request::Command { device, command, release } => {
                            let result = match command {
                                DeviceCommand::Layer { layer, mode } if defy_layer::handles(&device) => {
                                    defy_layer::command(&device, &mut layers, layer, mode, release)
                                }
                                DeviceCommand::Layer { .. } => {
                                    Err("Neuron engages the layers of Dygma keyboards".into())
                                }
                                DeviceCommand::Dpi { step } => {
                                    dpi::apply(ensure_api(&mut api), &mut holds, &device, DpiRequest::Step(step))
                                }
                                DeviceCommand::DpiHold { dpi } => {
                                    let request =
                                        if release { DpiRequest::Release(dpi) } else { DpiRequest::Hold(dpi) };
                                    dpi::apply(ensure_api(&mut api), &mut holds, &device, request)
                                }
                                DeviceCommand::Profile { profile } => ensure_api(&mut api)
                                    .and_then(|api| onboard::use_profile(api, &device, profile, None))
                                    .map(drop),
                            };
                            if let Err(e) = result {
                                eprintln!("[device] {device}: {e}");
                            }
                        }
                        Request::Use { device, profile, from, reply } if defy_layer::handles(&device) => {
                            let _ = reply.send(defy_layer::use_layer(&device, profile, from));
                        }
                        Request::Use { device, profile, from, reply } => {
                            let result =
                                ensure_api(&mut api).and_then(|api| onboard::use_profile(api, &device, profile, from));
                            let _ = reply.send(result);
                        }
                        Request::Keymap { device, save, reply } => {
                            let result = if !defy_layer::handles(&device) {
                                Err("Neuron edits the layers of Dygma keyboards".into())
                            } else {
                                // Read back once written: the editor shows what the keyboard holds.
                                (save.as_ref())
                                    .map_or(Ok(()), |(config, changes)| {
                                        defy_layer::save_layers(&device, config, changes)
                                    })
                                    .and_then(|_| defy_layer::keymap(&device))
                            };
                            let _ = reply.send(result);
                        }
                        Request::Active { device, reply } if defy_layer::handles(&device) => {
                            let _ = reply.send(defy_layer::active_layer(&device));
                        }
                        Request::Active { device, reply } => {
                            let _ =
                                reply.send(ensure_api(&mut api).and_then(|api| onboard::active_profile(api, &device)));
                        }
                        Request::Flush(reply) => {
                            let _ = reply.send(());
                        }
                    }
                }
            })
            .expect("spawn the device thread");
        DeviceService { requests }
    }

    /// Snapshot of every connected device. Blocks until the device thread answers. With `config`,
    /// the profile each device keeps for Neuron is checked against Neuron's record of it.
    pub fn scan(&self, config: Option<Config>) -> Vec<DeviceStatus> {
        let (reply, answer) = mpsc::channel();
        if self.requests.send(Request::Scan(config, reply)).is_err() {
            return Vec::new();
        }
        answer.recv().unwrap_or_default()
    }

    /// Creates Neuron's profile in the last slot of `device` (`1532:00e8`), or brings it up to date,
    /// and switches the device to it. A profile in that slot that is not Neuron's is replaced only
    /// with `replace`. It writes to the device's memory: only on the user's request. Blocks until done,
    /// like the calls below.
    pub fn prepare(&self, device: &str, config: Config, replace: bool) -> Result<(), String> {
        self.onboard(device, config, Onboard::Prepare { replace })
    }

    /// Switches `device` to Neuron's profile, if it holds one.
    pub fn enter(&self, device: &str, config: Config) -> Result<(), String> {
        self.onboard(device, config, Onboard::Enter)
    }

    /// Switches `device` back to the profile it used before Neuron's, unless the user picked
    /// another one since.
    pub fn leave(&self, device: &str, config: Config) -> Result<(), String> {
        self.onboard(device, config, Onboard::Leave)
    }

    /// Deletes Neuron's profile from `device`, after switching back to the profile used before.
    pub fn remove(&self, device: &str, config: Config) -> Result<(), String> {
        self.onboard(device, config, Onboard::Remove)
    }

    /// Sends `command` to `device` (`1532:00e8`), for a `device` action, without waiting: the device
    /// thread does it after what it is busy with, in order. With `release`, ends a command that lasts
    /// while its input is held (`DeviceCommand::held`).
    pub fn command(&self, device: &str, command: DeviceCommand, release: bool) {
        let _ = self.requests.send(Request::Command { device: device.to_string(), command, release });
    }

    /// Puts `device` on its profile `profile` (a layer, on a keyboard), only while it uses the
    /// profile `from`, if given. Returns the profile it used, or `None` when it used another one than
    /// `from`. Nothing is written to the device's memory.
    pub fn use_profile(&self, device: &str, profile: u8, from: Option<u8>) -> Result<Option<u8>, String> {
        let (reply, answer) = mpsc::channel();
        let request = Request::Use { device: device.to_string(), profile, from, reply };
        self.requests.send(request).map_err(|_| "the device thread stopped".to_string())?;
        answer.recv().map_err(|_| "the device thread stopped".to_string())?
    }

    /// The layers of the Dygma keyboard `device`, for the keymap editor.
    pub fn keymap(&self, device: &str) -> Result<KeymapStatus, String> {
        self.ask_keymap(device, None)
    }

    /// Writes the layers the user changed in the keymap editor, `(layer from 1, its keys by
    /// position)`, after a backup of the keymap in the configuration folder; returns the layers as
    /// the keyboard holds them then. It writes to the keyboard's memory: only on the user's request.
    pub fn save_keymap(&self, device: &str, config: Config, changes: LayerChanges) -> Result<KeymapStatus, String> {
        self.ask_keymap(device, Some((config, changes)))
    }

    fn ask_keymap(&self, device: &str, save: Option<(Config, LayerChanges)>) -> Result<KeymapStatus, String> {
        let (reply, answer) = mpsc::channel();
        let request = Request::Keymap { device: device.to_string(), save, reply };
        self.requests.send(request).map_err(|_| "the device thread stopped".to_string())?;
        answer.recv().map_err(|_| "the device thread stopped".to_string())?
    }

    /// The profile `device` uses (the layer in effect, on a keyboard), numbered from 1.
    pub fn active_profile(&self, device: &str) -> Result<u8, String> {
        let (reply, answer) = mpsc::channel();
        let request = Request::Active { device: device.to_string(), reply };
        self.requests.send(request).map_err(|_| "the device thread stopped".to_string())?;
        answer.recv().map_err(|_| "the device thread stopped".to_string())?
    }

    /// Waits until the device thread has done everything asked before, such as the commands asked
    /// without waiting.
    pub fn flush(&self) {
        let (reply, answer) = mpsc::channel();
        if self.requests.send(Request::Flush(reply)).is_ok() {
            let _ = answer.recv();
        }
    }

    fn onboard(&self, device: &str, config: Config, action: Onboard) -> Result<(), String> {
        let (reply, answer) = mpsc::channel();
        let request = Request::Onboard { device: device.to_string(), config, action, reply };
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
