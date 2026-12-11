//! All device I/O goes through one long-lived thread.
//!
//! On macOS, hidapi initializes once per process and schedules its IOHIDManager on the run loop of
//! the thread that initializes it, without ever unscheduling it. If that thread exits (a Tauri or
//! tokio blocking-pool thread does after a while), the next enumeration touches a freed run loop
//! and the process is killed (EXC_BREAKPOINT in CFRunLoopAddSource, seen 2026-11-29). So hidapi is
//! only ever used from this thread, which lives as long as the app. It also serializes device
//! access: two scans can never talk to the same device at once.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use hidapi::HidApi;
use neuron_core::DeviceCommand;

use neuron_devices::defy::KeymapKey;
use neuron_devices::razer::mapping::Action;

use crate::config::Config;
use crate::defy_layer::{KeyChange, KeymapStatus, LayerHolds};
use crate::dpi::{self, DpiRequest, Holds};
use crate::razer_ble::{self, BluetoothMemory, BluetoothService};
use crate::razer_buttons::{ButtonChange, ProfileButtons, Usb};
use crate::scan::{DeviceStatus, scan_with};
use crate::{defy_layer, onboard, razer_buttons};

enum Request {
    Scan(Option<String>, mpsc::Sender<Vec<DeviceStatus>>),
    /// Carries out a `device` action, or ends a command that lasts while its input is held. Nobody
    /// waits for it, unless another program asked for it (`reply`).
    Command {
        device: String,
        command: DeviceCommand,
        release: bool,
        /// When the input was pressed or released.
        at: Instant,
        reply: Option<mpsc::Sender<Result<(), String>>>,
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
        save: Option<(Config, Vec<KeyChange>)>,
        reply: mpsc::Sender<Result<KeymapStatus, String>>,
    },
    /// Reads a profile of a Razer device, or writes the buttons the user changed, for the device
    /// page.
    Buttons {
        device: String,
        profile: u8,
        save: Option<(Config, Vec<ButtonChange>)>,
        reply: mpsc::Sender<Result<ProfileButtons, String>>,
    },
    /// Makes a button a Razer device handles itself send its signal in the profile in use, at the
    /// user's request.
    Reveal {
        device: String,
        input: String,
        /// The profile the page showed in use, and the button's action there, as the page read it.
        seen: (u8, Action),
        config: Config,
        reply: mpsc::Sender<Result<(), String>>,
    },
    /// Creates a profile on a Razer device, or deletes the one in the slot given after a backup, at
    /// the user's request. Answers the new profile's slot.
    Profiles {
        device: String,
        delete: Option<(Config, u8)>,
        reply: mpsc::Sender<Result<u8, String>>,
    },
    /// Reads what each macro of a Dygma keyboard types, for the `macro` command's picker.
    Macros {
        device: String,
        reply: mpsc::Sender<Result<Vec<Vec<KeymapKey>>, String>>,
    },
    /// Reads the profile a device uses (the layer, on a keyboard).
    Active {
        device: String,
        reply: mpsc::Sender<Result<u8, String>>,
    },
    /// Answered once everything asked before is done.
    Flush(mpsc::Sender<()>),
}

/// How long after a keyboard finished playing a macro the keys it typed may still reach Neuron:
/// the keys come through the system's event tap, the end of the macro through the serial port.
const MACRO_ECHO: Duration = Duration::from_millis(100);

/// Called with the id of a device Neuron changed (`DeviceService::watch`).
type Watcher = Box<dyn Fn(&str) + Send>;

/// Handle to the device thread. Cheap to clone; every clone talks to the same thread.
#[derive(Clone)]
pub struct DeviceService {
    requests: mpsc::Sender<Request>,
    /// Razer devices over Bluetooth, on a thread of their own (`razer_ble`).
    bluetooth: BluetoothService,
    /// Told the id of each device whose profile in use or buttons Neuron changed (`watch`).
    changes: Arc<Mutex<Option<Watcher>>>,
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
                // Until when each keyboard's macro presses are ignored, after it played one.
                let mut playing: HashMap<String, Instant> = HashMap::new();
                for request in inbox {
                    match request {
                        Request::Scan(only, reply) => {
                            let result = match ensure_api(&mut api) {
                                Ok(api) => scan_with(api, only.as_deref()),
                                Err(e) => {
                                    vec![DeviceStatus { name: "HID".into(), error: Some(e), ..Default::default() }]
                                }
                            };
                            let _ = reply.send(result);
                        }
                        Request::Command { device, command, release, at, reply } => {
                            let result = match command {
                                DeviceCommand::Layer { layer, mode } if defy_layer::is_dygma(&device) => {
                                    defy_layer::command(&device, &mut layers, layer, mode, release)
                                }
                                DeviceCommand::Layer { .. } => {
                                    Err("Neuron engages the layers of Dygma keyboards".into())
                                }
                                // Played at the press: a macro does not last while held.
                                DeviceCommand::Macro { .. } if release => Ok(()),
                                // Pressed while the keyboard played a macro, or just after: the press
                                // may be one of the keys the macro typed, and a macro typing a key
                                // that plays it would never stop. Another program's request is no
                                // key press.
                                DeviceCommand::Macro { .. }
                                    if reply.is_none() && playing.get(&device).is_some_and(|&end| at < end) =>
                                {
                                    Ok(())
                                }
                                DeviceCommand::Macro { number } if defy_layer::is_dygma(&device) => {
                                    let played = defy_layer::play_macro(&device, number);
                                    playing.insert(device.clone(), Instant::now() + MACRO_ECHO);
                                    played
                                }
                                DeviceCommand::Macro { .. } => Err("Neuron plays the macros of Dygma keyboards".into()),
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
                            match reply {
                                Some(reply) => {
                                    let _ = reply.send(result);
                                }
                                None => {
                                    if let Err(e) = result {
                                        eprintln!("[device] {device}: {e}");
                                    }
                                }
                            }
                        }
                        Request::Use { device, profile, from, reply } if defy_layer::is_dygma(&device) => {
                            let result = defy_layer::use_layer(&device, profile, from);
                            // The keyboard is on that layer alone: the layers inputs hold are off,
                            // none is Neuron's to turn off at their release.
                            if matches!(result, Ok(Some(_))) {
                                layers.disown(&device, None);
                            }
                            let _ = reply.send(result);
                        }
                        Request::Use { device, profile, from, reply } => {
                            let result =
                                ensure_api(&mut api).and_then(|api| onboard::use_profile(api, &device, profile, from));
                            let _ = reply.send(result);
                        }
                        Request::Keymap { device, save, reply } => {
                            let result = match save {
                                _ if !defy_layer::is_defy(&device) => {
                                    Err("Neuron edits the layers of the Dygma Defy".into())
                                }
                                Some((config, changes)) => defy_layer::save_keys(&device, &config, &changes),
                                None => defy_layer::keymap(&device),
                            };
                            let _ = reply.send(result);
                        }
                        // Never a Razer request to a keyboard that is no Razer device.
                        Request::Buttons { device, reply, .. } if defy_layer::is_dygma(&device) => {
                            let _ = reply.send(Err("Neuron edits the profiles of Razer devices".into()));
                        }
                        Request::Buttons { device, profile, save, reply } => {
                            let result = ensure_api(&mut api).and_then(|api| match save {
                                Some((config, changes)) => Usb::open(api, &device).and_then(|mut usb| {
                                    razer_buttons::save(&mut usb, &device, &config, profile, &changes)
                                }),
                                None => {
                                    Usb::open(api, &device).and_then(|mut usb| razer_buttons::read(&mut usb, profile))
                                }
                            });
                            let _ = reply.send(result);
                        }
                        Request::Reveal { device, reply, .. } if defy_layer::is_dygma(&device) => {
                            let _ = reply.send(Err("Neuron edits the profiles of Razer devices".into()));
                        }
                        Request::Reveal { device, input, seen: (profile, action), config, reply } => {
                            let result = ensure_api(&mut api).and_then(|api| {
                                Usb::open(api, &device).and_then(|mut usb| {
                                    razer_buttons::reveal(&mut usb, &device, &config, &input, profile, &action)
                                })
                            });
                            let _ = reply.send(result);
                        }
                        Request::Profiles { device, reply, .. } if defy_layer::is_dygma(&device) => {
                            let _ = reply.send(Err("Neuron edits the profiles of Razer devices".into()));
                        }
                        Request::Profiles { device, delete, reply } => {
                            let result = ensure_api(&mut api).and_then(|api| match delete {
                                Some((config, slot)) => {
                                    razer_buttons::delete(api, &device, &config, slot).map(|()| slot)
                                }
                                None => razer_buttons::create(api, &device),
                            });
                            let _ = reply.send(result);
                        }
                        Request::Macros { device, reply } => {
                            let result = if defy_layer::is_dygma(&device) {
                                defy_layer::macros(&device)
                            } else {
                                Err("Neuron reads the macros of Dygma keyboards".into())
                            };
                            let _ = reply.send(result);
                        }
                        Request::Active { device, reply } if defy_layer::is_dygma(&device) => {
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
        DeviceService { requests, bluetooth: BluetoothService::start(), changes: Arc::default() }
    }

    /// Calls `changes` with the id of each device whose profile in use or buttons Neuron changes
    /// from now on, once the change is asked of the device: a scan asked then comes after it.
    pub fn watch(&self, changes: impl Fn(&str) + Send + 'static) {
        *self.changes.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(changes));
    }

    fn changed(&self, device: &str) {
        if let Some(changes) = &*self.changes.lock().unwrap_or_else(PoisonError::into_inner) {
            changes(device);
        }
    }

    /// Snapshot of every connected device, or only of the one `only` names (`1532:00e8`): none when
    /// it is gone. Blocks until the device thread answers, like the calls below, and the Bluetooth
    /// thread for a Razer device over Bluetooth.
    pub fn scan(&self, only: Option<&str>) -> Vec<DeviceStatus> {
        let (reply, answer) = mpsc::channel();
        if self.requests.send(Request::Scan(only.map(str::to_string), reply)).is_err() {
            return Vec::new();
        }
        let statuses = answer.recv().unwrap_or_default();
        (statuses.into_iter())
            .map(|status| {
                if !status.bluetooth {
                    return status;
                }
                let id = status.id.clone();
                let read = self.bluetooth.run(move |link| {
                    let mut status = status;
                    if let Err(e) = razer_ble::read_status(link, &mut status) {
                        status.error = Some(e);
                    }
                    status
                });
                read.unwrap_or_else(|e| DeviceStatus { id, error: Some(e), bluetooth: true, ..Default::default() })
            })
            .collect()
    }

    /// Sends `command` to `device` (`1532:00e8`), for a `device` action, without waiting: the device
    /// thread does it after what it is busy with, in order. With `release`, ends a command that lasts
    /// while its input is held (`DeviceCommand::held`).
    pub fn command(&self, device: &str, command: DeviceCommand, release: bool) {
        if razer_ble::is_bluetooth(device) {
            if !release {
                let device = device.to_string();
                let at = device.clone();
                self.bluetooth.spawn(move |link| {
                    if let Err(e) = bluetooth_command(link, &device, command) {
                        eprintln!("[device] {device}: {e}");
                    }
                });
                if matches!(command, DeviceCommand::Profile { .. }) {
                    self.changed(&at);
                }
            }
            return;
        }
        let request =
            Request::Command { device: device.to_string(), command, release, at: Instant::now(), reply: None };
        let _ = self.requests.send(request);
        if matches!(command, DeviceCommand::Profile { .. }) && !release {
            self.changed(device);
        }
    }

    /// Carries out `command` on `device`, as a press, for another program (`remote` in the app), and
    /// answers how it went. A command that lasts while its input is held has no release here.
    pub fn run_command(&self, device: &str, command: DeviceCommand) -> Result<(), String> {
        let result = self.run_command_now(device, command);
        if result.is_ok() && matches!(command, DeviceCommand::Profile { .. }) {
            self.changed(device);
        }
        result
    }

    fn run_command_now(&self, device: &str, command: DeviceCommand) -> Result<(), String> {
        if razer_ble::is_bluetooth(device) {
            let device = device.to_string();
            return self.bluetooth.run(move |link| bluetooth_command(link, &device, command))?;
        }
        let (reply, answer) = mpsc::channel();
        let at = Instant::now();
        let request = Request::Command { device: device.to_string(), command, release: false, at, reply: Some(reply) };
        self.requests.send(request).map_err(|_| "the device thread stopped".to_string())?;
        answer.recv().map_err(|_| "the device thread stopped".to_string())?
    }

    /// Puts `device` on its profile `profile` (a layer, on a keyboard), only while it uses the
    /// profile `from`, if given. Returns the profile it used, or `None` when it used another one than
    /// `from`. Nothing is written to the device's memory.
    pub fn use_profile(&self, device: &str, profile: u8, from: Option<u8>) -> Result<Option<u8>, String> {
        let result = self.use_profile_now(device, profile, from);
        if matches!(result, Ok(Some(used)) if used != profile) {
            self.changed(device);
        }
        result
    }

    fn use_profile_now(&self, device: &str, profile: u8, from: Option<u8>) -> Result<Option<u8>, String> {
        if razer_ble::is_bluetooth(device) {
            let device = device.to_string();
            return self.bluetooth.run(move |link| razer_ble::use_profile(link, &device, profile, from))?;
        }
        let (reply, answer) = mpsc::channel();
        let request = Request::Use { device: device.to_string(), profile, from, reply };
        self.requests.send(request).map_err(|_| "the device thread stopped".to_string())?;
        answer.recv().map_err(|_| "the device thread stopped".to_string())?
    }

    /// The layers of the Dygma keyboard `device`, for the keymap editor.
    pub fn keymap(&self, device: &str) -> Result<KeymapStatus, String> {
        self.ask_keymap(device, None)
    }

    /// Writes the keys the user changed in the keymap editor, after a backup of the keymap in the
    /// configuration folder; returns the layers as the keyboard holds them then. It writes to the
    /// keyboard's memory: only on the user's request.
    pub fn save_keymap(&self, device: &str, config: Config, changes: Vec<KeyChange>) -> Result<KeymapStatus, String> {
        self.ask_keymap(device, Some((config, changes)))
    }

    fn ask_keymap(&self, device: &str, save: Option<(Config, Vec<KeyChange>)>) -> Result<KeymapStatus, String> {
        let (reply, answer) = mpsc::channel();
        let request = Request::Keymap { device: device.to_string(), save, reply };
        self.requests.send(request).map_err(|_| "the device thread stopped".to_string())?;
        answer.recv().map_err(|_| "the device thread stopped".to_string())?
    }

    /// What each button of the Razer device `device` does in `profile`, on both layers.
    pub fn buttons(&self, device: &str, profile: u8) -> Result<ProfileButtons, String> {
        self.ask_buttons(device, profile, None)
    }

    /// Writes the buttons the user changed in `profile`, after a backup of the profile in the
    /// configuration folder; returns the profile as the device holds it then. It writes to the
    /// device's memory: only on the user's request.
    pub fn save_buttons(
        &self,
        device: &str,
        profile: u8,
        config: Config,
        changes: Vec<ButtonChange>,
    ) -> Result<ProfileButtons, String> {
        let result = self.ask_buttons(device, profile, Some((config, changes)));
        // A save refused halfway may have written some buttons already.
        self.changed(device);
        result
    }

    fn ask_buttons(
        &self,
        device: &str,
        profile: u8,
        save: Option<(Config, Vec<ButtonChange>)>,
    ) -> Result<ProfileButtons, String> {
        if razer_ble::is_bluetooth(device) {
            let device = device.to_string();
            return self.bluetooth.run(move |link| {
                let mut memory = BluetoothMemory::new(link, &device)?;
                match save {
                    Some((config, changes)) => razer_buttons::save(&mut memory, &device, &config, profile, &changes),
                    None => razer_buttons::read(&mut memory, profile),
                }
            })?;
        }
        let (reply, answer) = mpsc::channel();
        let request = Request::Buttons { device: device.to_string(), profile, save, reply };
        self.requests.send(request).map_err(|_| "the device thread stopped".to_string())?;
        answer.recv().map_err(|_| "the device thread stopped".to_string())?
    }

    /// Makes `input` of the Razer device `device`, a button it handles itself at the factory, send
    /// its signal in `profile`, the profile in use, so that Neuron sees it, after a backup of that
    /// profile. Nothing is written when the device is on another profile or the button does
    /// something else than `action`, as the page read it. It writes to the device's memory: only on
    /// the user's request.
    pub fn reveal(&self, device: &str, config: Config, input: &str, profile: u8, action: Action) -> Result<(), String> {
        let result = self.reveal_now(device, config, input, profile, action);
        self.changed(device);
        result
    }

    fn reveal_now(&self, device: &str, config: Config, input: &str, profile: u8, action: Action) -> Result<(), String> {
        if razer_ble::is_bluetooth(device) {
            let (device, input) = (device.to_string(), input.to_string());
            return self.bluetooth.run(move |link| {
                let mut memory = BluetoothMemory::new(link, &device)?;
                razer_buttons::reveal(&mut memory, &device, &config, &input, profile, &action)
            })?;
        }
        let (reply, answer) = mpsc::channel();
        let seen = (profile, action);
        let request = Request::Reveal { device: device.to_string(), input: input.to_string(), seen, config, reply };
        self.requests.send(request).map_err(|_| "the device thread stopped".to_string())?;
        answer.recv().map_err(|_| "the device thread stopped".to_string())?
    }

    /// Creates a profile on the Razer device `device`, in its first empty slot, or deletes the one
    /// in `delete`, after a backup in the configuration folder; returns the slot. It writes to the
    /// device's memory: only on the user's request.
    pub fn edit_profiles(&self, device: &str, delete: Option<(Config, u8)>) -> Result<u8, String> {
        let result = self.edit_profiles_now(device, delete);
        if result.is_ok() {
            self.changed(device);
        }
        result
    }

    fn edit_profiles_now(&self, device: &str, delete: Option<(Config, u8)>) -> Result<u8, String> {
        if razer_ble::is_bluetooth(device) {
            let device = device.to_string();
            return self.bluetooth.run(move |link| match delete {
                Some((config, slot)) => razer_ble::delete_profile(link, &device, &config, slot).map(|()| slot),
                None => razer_ble::create_profile(link, &device),
            })?;
        }
        let (reply, answer) = mpsc::channel();
        let request = Request::Profiles { device: device.to_string(), delete, reply };
        self.requests.send(request).map_err(|_| "the device thread stopped".to_string())?;
        answer.recv().map_err(|_| "the device thread stopped".to_string())?
    }

    /// What each macro of the Dygma keyboard `device` types, numbered from 1 in this order.
    pub fn macros(&self, device: &str) -> Result<Vec<Vec<KeymapKey>>, String> {
        let (reply, answer) = mpsc::channel();
        let request = Request::Macros { device: device.to_string(), reply };
        self.requests.send(request).map_err(|_| "the device thread stopped".to_string())?;
        answer.recv().map_err(|_| "the device thread stopped".to_string())?
    }

    /// The profile `device` uses (the layer in effect, on a keyboard), numbered from 1.
    pub fn active_profile(&self, device: &str) -> Result<u8, String> {
        if razer_ble::is_bluetooth(device) {
            let device = device.to_string();
            return self.bluetooth.run(move |link| razer_ble::active_profile(link, &device))?;
        }
        let (reply, answer) = mpsc::channel();
        let request = Request::Active { device: device.to_string(), reply };
        self.requests.send(request).map_err(|_| "the device thread stopped".to_string())?;
        answer.recv().map_err(|_| "the device thread stopped".to_string())?
    }

    /// Waits until the device thread and the Bluetooth one have done everything asked before, such
    /// as the commands asked without waiting.
    pub fn flush(&self) {
        let (reply, answer) = mpsc::channel();
        if self.requests.send(Request::Flush(reply)).is_ok() {
            let _ = answer.recv();
        }
        let _ = self.bluetooth.run(|_| ());
    }
}

/// Carries out `command` on the Razer device `device` over Bluetooth, as a press: only a profile's
/// for now.
fn bluetooth_command(
    link: &mut dyn razer_ble::BluetoothLink,
    device: &str,
    command: DeviceCommand,
) -> Result<(), String> {
    match command {
        DeviceCommand::Profile { profile } => razer_ble::use_profile(link, device, profile, None).map(drop),
        _ => Err("over Bluetooth, Neuron only switches a mouse's profile".into()),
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
