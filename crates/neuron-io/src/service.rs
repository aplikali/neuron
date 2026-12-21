//! All device I/O goes through one long-lived thread.
//!
//! On macOS, hidapi initializes once per process and schedules its IOHIDManager on the run loop of
//! the thread that initializes it, without ever unscheduling it. If that thread exits, as a
//! blocking-pool worker can after sitting idle, the next enumeration touches a freed run loop
//! and the process is killed (EXC_BREAKPOINT in CFRunLoopAddSource, seen 2026-11-29). So hidapi is
//! only ever used from this thread, which lives as long as the app. It also serializes device
//! access: two scans can never talk to the same device at once.

mod remote;
pub(crate) use remote::Edge as RemoteEdge;
pub use remote::supports_remote_hold;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use hidapi::HidApi;
use neuron_core::DeviceCommand;
use neuron_devices::razer::tartarus::{self, StickSettings};

use crate::{LightingRead, LightingTarget, MouseLighting, PollingTarget, PresetTarget, TartarusKey};
use neuron_devices::defy::KeymapKey;
use neuron_devices::razer::mapping::Action;
use neuron_devices::razer::mouse::Setting;
use neuron_devices::razer::presets::{PresetEdit, Presets};

use crate::config::{Config, Settings, StickRoute, StickTuning};
use crate::defy_layer::{KeyChange, KeymapStatus, LayerHolds};
use crate::dpi::{self, DpiChange, DpiRequest, Holds};
use crate::onboard::ProfileSwitch;
use crate::razer_ble::{self, BluetoothMemory, BluetoothService};
use crate::razer_buttons::{ButtonChange, ProfileButtons, Usb};
use crate::scan::{DeviceStatus, razer_serial, scan_with};
use crate::units::{self, Units};
use crate::{defy_layer, onboard, razer_buttons};

struct ButtonSave {
    config: Config,
    changes: Vec<ButtonChange>,
    unit: Option<String>,
    keymap: Option<u8>,
}

type PadSelection = (u8, Vec<u8>, tartarus::Keymaps);

enum Request {
    Via(Option<crate::via::Save>, mpsc::Sender<Result<crate::ViaSnapshot, String>>),
    RemoteHold {
        unit: String,
        command: DeviceCommand,
        release: bool,
        reply: mpsc::Sender<Result<(), String>>,
    },
    EndRemoteHolds {
        stop: bool,
    },
    PadSelection {
        device: String,
        unit: String,
        reply: mpsc::Sender<Result<PadSelection, String>>,
    },
    Scan(Option<String>, mpsc::Sender<Vec<DeviceStatus>>),
    TartarusPoints(TartarusKey, mpsc::Sender<Result<Option<[u8; 2]>, String>>),
    TartarusSticks {
        device: String,
        unit: String,
        active: u8,
        keymap: u8,
        reply: mpsc::Sender<Result<Vec<StickSettings>, String>>,
    },
    SetStick {
        device: String,
        unit: String,
        change: tartarus::StickChange,
        config: Config,
        reply: mpsc::Sender<Result<(), String>>,
    },
    InspectPadLight(crate::PadTarget, mpsc::Sender<Result<crate::PadFrame, String>>),
    ApplyPadLight(Box<crate::PadEdit>, Config, mpsc::Sender<Result<(), String>>),
    InspectLighting(crate::LiveTarget, mpsc::Sender<Result<crate::LightingFrame, String>>),
    ApplyLighting(Box<crate::LightingEdit>, Config, mpsc::Sender<Result<(), String>>),
    MouseLighting(LightingTarget, LightingRead, mpsc::Sender<Result<MouseLighting, String>>),
    MouseEdit(crate::MouseEdit, Config, mpsc::Sender<Result<(), String>>),
    Polling {
        target: PollingTarget,
        hz: u16,
        config: Config,
        reply: mpsc::Sender<Result<(), String>>,
    },
    Presets {
        target: PresetTarget,
        save: Option<(PresetEdit, Config)>,
        reply: mpsc::Sender<Result<Presets, String>>,
    },
    SetDpi {
        device: String,
        unit: String,
        change: DpiChange,
        reply: mpsc::Sender<Result<(), String>>,
    },
    /// Carries out a `device` action, or ends a command that lasts while its input is held. Nobody
    /// waits for it, unless another program asked for it (`reply`).
    Command {
        device: String,
        /// The unit the command is for, which DPI holds are kept by: a mouse held at a DPI on its
        /// receiver and moved to its cable is put back there at the release.
        unit: String,
        command: DeviceCommand,
        release: bool,
        /// When the input was pressed or released.
        at: Instant,
        reply: Option<mpsc::Sender<Result<(), String>>>,
    },
    /// Puts a device on one of its profiles (a layer, on a keyboard), when routing starts or stops.
    Use {
        device: String,
        verify_unit: Option<String>,
        profile: u8,
        from: Option<u8>,
        reply: mpsc::Sender<Result<ProfileSwitch, String>>,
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
        /// The buttons to write, and the unit that must be at the address (`unit_there`).
        save: Option<ButtonSave>,
        reply: mpsc::Sender<Result<ProfileButtons, String>>,
    },
    /// Makes a button a Razer device handles itself send its signal in the profile in use, at the
    /// user's request.
    Reveal {
        device: String,
        /// The unit that must be at the address (`unit_there`).
        unit: Option<String>,
        input: String,
        /// The profile the page showed in use, and the button's action there, as the page read it.
        seen: (u8, Action, Option<u8>),
        config: Config,
        reply: mpsc::Sender<Result<(), String>>,
    },
    /// Creates a profile on a Razer device, or deletes the one in the slot given after a backup, at
    /// the user's request. Answers the new profile's slot.
    Profiles {
        device: String,
        /// The unit that must be at the address (`unit_there`).
        unit: Option<String>,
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
    /// Reads the serial number a Razer device gives at its address.
    Serial {
        device: String,
        reply: mpsc::Sender<Result<String, String>>,
    },
    /// Answered once everything asked before is done.
    Flush(mpsc::Sender<()>),
}

/// How long after a keyboard finished playing a macro the keys it typed may still reach Neuron:
/// the keys come through the system's event tap, the end of the macro through the serial port.
const MACRO_ECHO: Duration = Duration::from_millis(100);

/// Called with the id of a device Neuron changed (`DeviceService::watch`).
type Watcher = Box<dyn Fn(&str) + Send>;

/// Which unit each device is (`units`).
#[derive(Default)]
struct Identities {
    /// Where Neuron has met each unit.
    known: Units,
    /// The address each device connected now is reached at (`units::address`), by unit, as the scans
    /// found them: where `units::once_each` lists it among `read`.
    present: BTreeMap<String, String>,
    /// What the scans last read at each address, named by unit.
    read: BTreeMap<String, DeviceStatus>,
    // While the scan caller finishes Bluetooth and identification, a later USB
    // wheel command can already have completed on the device thread.
    wheels_during_scan: Option<BTreeMap<String, (String, Option<u16>)>>,
    cache_changed: Option<Arc<dyn Fn() + Send + Sync>>,
}

/// If an external route is configured, wait for the first scan before
/// claiming an unknown USB port. The other driver needs exclusive access.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StickInputs {
    pub(crate) ports: BTreeMap<u32, (StickSettings, StickTuning)>,
    pub(crate) wait_for_scan: bool,
}

impl Identities {
    // A queued binding or a bookmarked URL can outlive the controls that
    // offered it. A missing reading still gets the usual live check.
    fn read_only_wheel(&self, address: &str, unit: &str) -> bool {
        self.read.get(address).is_some_and(|d| {
            d.id == unit && d.mouse_settings.get(&Setting::Wheel).is_some_and(|&n| !Setting::Wheel.can_change_from(n))
        })
    }

    fn set_wheel(d: &mut DeviceStatus, unit: &str, mode: Option<u16>) -> bool {
        use neuron_devices::razer::mouse::Setting::Wheel;
        if d.id != unit || !d.can_edit_mouse() || d.mouse_settings.get(&Wheel).copied() == mode {
            return false;
        }
        if let Some(value) = mode {
            d.mouse_settings.insert(Wheel, value);
        } else {
            d.mouse_settings.remove(&Wheel);
        }
        true
    }

    fn wheel_read(&mut self, address: &str, unit: &str, mode: Option<u16>) -> Option<Arc<dyn Fn() + Send + Sync>> {
        if let Some(pending) = &mut self.wheels_during_scan {
            pending.insert(address.to_owned(), (unit.to_owned(), mode));
        }
        let d = self.read.get_mut(address)?;
        if Self::set_wheel(d, unit, mode) { self.cache_changed.clone() } else { None }
    }

    fn finish_wheels(&mut self, statuses: &mut [DeviceStatus]) {
        if let Some(pending) = self.wheels_during_scan.take() {
            for status in statuses {
                if let Some((unit, value)) = pending.get(&status.address()) {
                    Self::set_wheel(status, unit, *value);
                }
            }
        }
    }

    fn stick_inputs(&self, settings: &Settings) -> BTreeMap<u32, (StickSettings, StickTuning)> {
        let unambiguous = self.read.values().filter(|d| d.connection == "1532:02eb").count() == 1;
        self.read
            .values()
            .filter_map(|d| {
                if d.connection != "1532:02eb" {
                    return None;
                }
                let stick = d.keymaps.as_ref().map(|k| k.stick).unwrap_or_default();
                let tuning = settings
                    .stick_tuning
                    .get(&d.id)
                    .filter(|_| (d.id == d.connection && unambiguous) || self.known.confirmed(d))
                    .and_then(|slots| slots.get(&d.onboard.as_ref()?.active))
                    .copied()
                    .unwrap_or_default();
                Some((d.location?, (stick, tuning)))
            })
            .collect()
    }
}

/// Handle to the device thread. Cheap to clone; every clone talks to the same thread.
#[derive(Clone)]
pub struct DeviceService {
    requests: mpsc::Sender<Request>,
    /// Razer devices over Bluetooth, on a thread of their own (`razer_ble`).
    bluetooth: BluetoothService,
    /// Told the id of each device whose profile in use or buttons Neuron changed (`watch`).
    changes: Arc<Mutex<Option<Watcher>>>,
    identities: Arc<Mutex<Identities>>,
    /// Held for a whole scan: one scan at a time, so that an older one, waiting on Bluetooth,
    /// cannot name the units after a newer one did.
    scanning: Arc<Mutex<()>>,
}

impl DeviceService {
    pub fn start() -> DeviceService {
        let (requests, inbox) = mpsc::channel::<Request>();
        let identities = Arc::new(Mutex::new(Identities::default()));
        let inventory = identities.clone();
        thread::Builder::new()
            .name("neuron-devices".into())
            .spawn(move || {
                let mut api: Option<HidApi> = None;
                let mut holds = Holds::default();
                let mut layers = LayerHolds::default();
                // Until when each keyboard's macro presses are ignored, after it played one.
                let mut playing: HashMap<String, Instant> = HashMap::new();
                let mut remote = remote::RemoteHolds::default();
                let read_only_wheel = |address: &str, unit: &str| {
                    inventory.lock().unwrap_or_else(PoisonError::into_inner).read_only_wheel(address, unit)
                };
                loop {
                    let mut io = remote::Devices {
                        api: &mut api,
                        holds: &mut holds,
                        layers: &mut layers,
                        identities: &inventory,
                    };
                    let Some(request) = remote.next(&inbox, &mut io) else { break };
                    match request {
                        Request::RemoteHold { unit, command, release, reply } => {
                            let _ = reply.send(remote.command(&mut io, &unit, command, release));
                        }
                        Request::EndRemoteHolds { stop } => remote.cancel(&mut io, stop),
                        Request::Scan(only, reply) => {
                            let result = match ensure_api(&mut api) {
                                Ok(api) => scan_with(api, only.as_deref()),
                                Err(e) => {
                                    vec![DeviceStatus { name: "HID".into(), error: Some(e), ..Default::default() }]
                                }
                            };
                            inventory.lock().unwrap_or_else(PoisonError::into_inner).wheels_during_scan =
                                Some(BTreeMap::new());
                            let _ = reply.send(result);
                        }
                        Request::PadSelection { device, unit, reply } => {
                            let result = ensure_api(&mut api)
                                .and_then(|api| crate::tartarus_stick::current(api, &device, &unit));
                            let _ = reply.send(result);
                        }
                        Request::Via(save, reply) => {
                            let _ = reply.send(ensure_api(&mut api).and_then(|api| crate::via::keymap(api, save)));
                        }
                        Request::TartarusPoints(key, reply) => {
                            let _ = reply.send(ensure_api(&mut api).and_then(|api| key.read(api)));
                        }
                        Request::TartarusSticks { device, unit, active, keymap, reply } => {
                            let result = ensure_api(&mut api).and_then(|api| {
                                if unit.starts_with("razer:") {
                                    unit_there(razer_serial(api, &device), &device, Some(&unit))?;
                                }
                                let control = onboard::open(api, &device)?;
                                let (capacity, slots, profile) =
                                    onboard::read_profiles(&control).map_err(onboard::text)?;
                                if profile != active {
                                    return Err("Le profil actif a changé. Actualise le pavé avec ⌘R.".into());
                                }
                                tartarus::stick_settings(active, keymap, capacity, &slots, |c| {
                                    Some(control.call(&c, 0).ok()?.payload()?.to_vec())
                                })
                                .ok_or_else(|| "Lecture incohérente. Actualise le pavé avec ⌘R.".into())
                            });
                            let _ = reply.send(result);
                        }
                        Request::SetStick { device, unit, change, config, reply } => {
                            let result = ensure_api(&mut api)
                                .and_then(|api| crate::tartarus_stick::save(api, &device, &unit, change, &config));
                            let _ = reply.send(result);
                        }
                        Request::InspectPadLight(target, reply) => {
                            let _ = reply.send(ensure_api(&mut api).and_then(|api| target.read(api)));
                        }
                        Request::ApplyPadLight(edit, config, reply) => {
                            let _ = reply.send(ensure_api(&mut api).and_then(|api| edit.run(api, &config)));
                        }
                        Request::InspectLighting(target, reply) => {
                            let _ = reply.send(ensure_api(&mut api).and_then(|api| target.read(api)));
                        }
                        Request::ApplyLighting(edit, config, reply) => {
                            let _ = reply.send(ensure_api(&mut api).and_then(|api| edit.run(api, &config)));
                        }
                        Request::MouseLighting(target, kind, reply) => {
                            let result = ensure_api(&mut api)
                                .map_err(|_| crate::mouse_brightness::STALE.to_owned())
                                .and_then(|api| target.read(api, kind));
                            let _ = reply.send(result);
                        }
                        Request::MouseEdit(edit, config, reply) => {
                            let result = if matches!(edit.setting, Setting::Wheel | Setting::SmartReel)
                                && read_only_wheel(&edit.address, &edit.unit)
                            {
                                Err(crate::mouse_settings::READ_ONLY.into())
                            } else {
                                ensure_api(&mut api).and_then(|api| edit.run(api, &config))
                            };
                            let _ = reply.send(result);
                        }
                        Request::Polling { target, hz, config, reply } => {
                            let result = ensure_api(&mut api).and_then(|api| target.run(api, hz, &config));
                            let _ = reply.send(result);
                        }
                        Request::Presets { target, save, reply } => {
                            let result = ensure_api(&mut api).and_then(|api| target.run(api, &holds, save));
                            let _ = reply.send(result);
                        }
                        Request::SetDpi { device, unit, change, reply } => {
                            let result = ensure_api(&mut api).and_then(|api| {
                                if unit.starts_with("razer:") {
                                    unit_there(razer_serial(api, &device), &device, Some(&unit))?;
                                }
                                dpi::set_current(api, &mut holds, &unit, &device, change)
                            });
                            let _ = reply.send(result);
                        }
                        Request::Command { device, unit, command, release, at, reply } => {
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
                                DeviceCommand::Wheel { .. } if release => Ok(()),
                                DeviceCommand::Wheel { .. } if read_only_wheel(&device, &unit) => {
                                    Err(crate::mouse_settings::READ_ONLY.into())
                                }
                                DeviceCommand::Wheel { mode } => {
                                    let mut observed = None;
                                    let result = ensure_api(&mut api).and_then(|api| {
                                        crate::mouse_settings::wheel(api, &unit, &device, mode, |n| observed = Some(n))
                                    });
                                    let notify = inventory
                                        .lock()
                                        .unwrap_or_else(PoisonError::into_inner)
                                        .wheel_read(&device, &unit, observed);
                                    if let Some(notify) = notify {
                                        notify()
                                    }
                                    result
                                }
                                DeviceCommand::DpiStage { .. } if release => Ok(()),
                                DeviceCommand::DpiStage { stage } => {
                                    dpi::select_stage(ensure_api(&mut api), &holds, &unit, &device, stage)
                                }
                                DeviceCommand::Dpi { step } => {
                                    dpi::apply(ensure_api(&mut api), &mut holds, &unit, &device, DpiRequest::Step(step))
                                }
                                DeviceCommand::DpiHold { dpi } => {
                                    let press = dpi::Press::Input(dpi);
                                    let request =
                                        if release { DpiRequest::Release(press) } else { DpiRequest::Hold(press) };
                                    dpi::apply(ensure_api(&mut api), &mut holds, &unit, &device, request)
                                }
                                // The desktop engine must resolve the live keymap, backups and local preferences.
                                DeviceCommand::Tartarus { .. } => {
                                    Err("Tartarus actions require desktop routing".into())
                                }
                                DeviceCommand::Profile { profile } => ensure_api(&mut api)
                                    .and_then(|api| onboard::use_profile(api, &device, profile, None))
                                    .and_then(ProfileSwitch::checked)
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
                        Request::Use { device, profile, from, reply, .. } if defy_layer::is_dygma(&device) => {
                            let result = defy_layer::use_layer(&device, profile, from);
                            // The keyboard is on that layer alone: the layers inputs hold are off,
                            // none is Neuron's to turn off at their release.
                            if matches!(result, Ok(Some(_))) {
                                layers.disown(&device, None);
                            }
                            let _ = reply.send(
                                result.map(|previous| previous.map_or(ProfileSwitch::Skipped, ProfileSwitch::Selected)),
                            );
                        }
                        Request::Use { device, verify_unit, profile, from, reply } => {
                            let result = ensure_api(&mut api).and_then(|api| {
                                if let Some(unit) = verify_unit {
                                    unit_there(razer_serial(api, &device), &device, Some(&unit))?;
                                }
                                onboard::use_profile(api, &device, profile, from)
                            });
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
                                Some(ButtonSave { config, changes, unit, keymap }) => {
                                    unit_there(razer_serial(api, &device), &device, unit.as_deref())?;
                                    Usb::open(api, &device).and_then(|mut usb| {
                                        usb.expect_keymap(profile, keymap)?;
                                        razer_buttons::save(&mut usb, &device, &config, profile, &changes)
                                    })
                                }
                                None => {
                                    Usb::open(api, &device).and_then(|mut usb| razer_buttons::read(&mut usb, profile))
                                }
                            });
                            let _ = reply.send(result);
                        }
                        Request::Reveal { device, reply, .. } if defy_layer::is_dygma(&device) => {
                            let _ = reply.send(Err("Neuron edits the profiles of Razer devices".into()));
                        }
                        Request::Reveal { device, unit, input, seen: (profile, action, keymap), config, reply } => {
                            let result = ensure_api(&mut api).and_then(|api| {
                                unit_there(razer_serial(api, &device), &device, unit.as_deref())?;
                                Usb::open(api, &device).and_then(|mut usb| {
                                    usb.expect_keymap(profile, keymap)?;
                                    razer_buttons::reveal(&mut usb, &device, &config, &input, profile, &action)
                                })
                            });
                            let _ = reply.send(result);
                        }
                        Request::Profiles { device, reply, .. } if defy_layer::is_dygma(&device) => {
                            let _ = reply.send(Err("Neuron edits the profiles of Razer devices".into()));
                        }
                        Request::Profiles { device, unit, delete, reply } => {
                            let result = ensure_api(&mut api).and_then(|api| {
                                unit_there(razer_serial(api, &device), &device, unit.as_deref())?;
                                Ok(api)
                            });
                            let result = result.and_then(|api| match delete {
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
                        Request::Serial { device, reply } => {
                            let _ = reply.send(ensure_api(&mut api).and_then(|api| razer_serial(api, &device)));
                        }
                        Request::Flush(reply) => {
                            let _ = reply.send(());
                        }
                    }
                }
            })
            .expect("spawn the device thread");
        DeviceService {
            requests,
            bluetooth: BluetoothService::start(),
            changes: Arc::default(),
            identities,
            scanning: Arc::default(),
        }
    }

    /// Where Neuron met each unit before (`settings.json`): a device that gives no serial number
    /// now, as a wireless mouse asleep, is taken for the unit last met on its connection.
    pub fn set_units(&self, units: Units) {
        self.identities().known = units;
    }

    /// Where Neuron has met each unit, the scans included.
    pub fn units(&self) -> Units {
        self.identities().known.clone()
    }

    fn identities(&self) -> MutexGuard<'_, Identities> {
        self.identities.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Where `device` is reached (`units::address`), and the unit there: for a unit, where the last
    /// scan listed it; for an address, the device the scans read there; for a connection, the one
    /// device the scans read on it. Refused for a connection they read several devices on, as two
    /// identical mice on their receivers: either could get what was meant for the other.
    fn reach(&self, device: &str) -> Result<(String, String), String> {
        let identities = self.identities();
        let Some((connection, location)) = units::split_address(device) else {
            let address = identities.present.get(device).ok_or_else(|| format!("{device}: not connected"))?;
            return Ok((address.clone(), device.to_string()));
        };
        let device = device.to_ascii_lowercase();
        let unit_at =
            |address: &str| identities.read.get(address).map_or_else(|| device.clone(), |read| read.id.clone());
        if location.is_some() {
            return Ok((device.clone(), unit_at(&device)));
        }
        let mut on =
            (identities.read.keys()).filter(|address| units::connection(address).eq_ignore_ascii_case(connection));
        match (on.next(), on.next()) {
            (Some(address), None) => Ok((address.clone(), unit_at(address))),
            (None, _) => Ok((device.clone(), device.clone())),
            (Some(_), Some(_)) => Err(format!("{device}: several devices are on this connection, nothing done")),
        }
    }

    /// The address `device` is reached at (`reach`).
    fn address(&self, device: &str) -> Result<String, String> {
        self.reach(device).map(|(address, _)| address)
    }

    /// The unit `device` names: itself, or the one at the address or on the connection it names
    /// (`reach`).
    fn unit(&self, device: &str) -> String {
        self.reach(device).map_or_else(|_| device.to_string(), |(_, unit)| unit)
    }

    /// Whether the last scan listed `device` (`units::once_each`): a device named by a connection
    /// whose unit Neuron has read since is not.
    pub fn listed(&self, device: &str) -> bool {
        self.identities().present.contains_key(device)
    }

    /// Calls `changes` with the id of each device whose profile in use or buttons Neuron changes
    /// from now on, once the change is asked of the device: a scan asked then comes after it.
    pub fn watch(&self, changes: impl Fn(&str) + Send + 'static) {
        *self.changes.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(changes));
    }

    pub fn cached_wheel(&self, unit: &str, address: &str) -> Option<u16> {
        let ids = self.identities();
        let d = ids.read.get(address)?;
        if d.id != unit || !d.can_edit_mouse() {
            return None;
        }
        d.mouse_settings.get(&Setting::Wheel).copied()
    }

    /// Notify the desktop after a small verified cache update. No device scan is needed.
    pub fn watch_cache(&self, changed: impl Fn() + Send + Sync + 'static) {
        self.identities().cache_changed = Some(Arc::new(changed));
    }

    fn changed(&self, device: &str) {
        let unit = self.unit(device);
        if let Some(changes) = &*self.changes.lock().unwrap_or_else(PoisonError::into_inner) {
            changes(&unit);
        }
    }

    /// Snapshot of every connected device, or only of the one `only` names, a unit
    /// (`razer:PM2414H26300793`), an address (`units::address`) or a connection (`1532:00e8`, each
    /// device on it): none when it is gone. Each is named by its unit (`units::identify`). Blocks
    /// until the device thread answers, like the calls below, and the Bluetooth thread for a Razer
    /// device over Bluetooth.
    pub fn scan(&self, only: Option<&str>) -> Vec<DeviceStatus> {
        let _scanning = self.scanning.lock().unwrap_or_else(PoisonError::into_inner);
        // A connection names every device on it.
        let only = match only {
            Some(device) if units::split_address(device).is_some() => Some(device.to_ascii_lowercase()),
            Some(device) => match self.identities().present.get(device) {
                Some(address) => Some(address.clone()),
                None => return Vec::new(),
            },
            None => None,
        };
        let (reply, answer) = mpsc::channel();
        if self.requests.send(Request::Scan(only.clone(), reply)).is_err() {
            return Vec::new();
        }
        let statuses: Vec<DeviceStatus> = (answer.recv().unwrap_or_default().into_iter())
            .map(|status| {
                if !status.bluetooth {
                    return status;
                }
                let (id, connection) = (status.id.clone(), status.connection.clone());
                let read = self.bluetooth.run(move |link| {
                    let mut status = status;
                    if let Err(e) = razer_ble::read_status(link, &mut status) {
                        status.error = Some(e);
                    }
                    status
                });
                read.unwrap_or_else(|e| DeviceStatus {
                    id,
                    connection,
                    error: Some(e),
                    bluetooth: true,
                    ..Default::default()
                })
            })
            .collect();
        let mut identities = self.identities();
        let mut statuses = units::identify(statuses, &mut identities.known);
        identities.finish_wheels(&mut statuses);
        let read = statuses.iter().map(|status| (status.address(), status.clone()));
        match &only {
            None => identities.read = read.collect(),
            Some(only) => {
                identities.read.retain(|address, _| !units::names(only, address));
                // A unit read somewhere is no longer elsewhere on the same connection, as a receiver
                // moved to another port.
                for status in statuses.iter().filter(|status| units::read_by_serial(status)) {
                    let address = status.address();
                    identities.read.retain(|at, read| {
                        *at == address || read.id != status.id || read.connection != status.connection
                    });
                }
                identities.read.extend(read);
            }
        }
        let listed = units::once_each(identities.read.values().cloned());
        identities.present = listed.into_iter().map(|status| (status.id.clone(), status.address())).collect();
        // A unit is where it is listed: a mouse also read over Bluetooth stays on its cable.
        statuses.into_iter().filter(|status| identities.present.get(&status.id) == Some(&status.address())).collect()
    }

    /// One reading per physical address, including receivers whose unit is still unknown.
    /// For inventory and detecting ambiguous targets before resolving a command.
    /// Always verify the resolved unit through the service before acting on a reading.
    pub fn last_read_by_address(&self) -> Vec<DeviceStatus> {
        self.identities().read.values().cloned().collect()
    }

    /// XInput reports identify a USB port. Use the complete inventory even
    /// after a partial scan, so updating a mouse cannot reset a keypad.
    pub fn stick_inputs(&self, settings: &Settings) -> StickInputs {
        StickInputs {
            ports: self.identities().stick_inputs(settings),
            wait_for_scan: settings
                .stick_tuning
                .values()
                .flat_map(|slots| slots.values())
                .any(|t| t.route != StickRoute::Neuron || t.dpad_route != StickRoute::Neuron),
        }
    }

    /// What the last scans read of each device, without asking any, each unit where it is listed:
    /// shown while a scan runs. None before the first scan ends. In the order a scan lists them, by
    /// connection and place, so that a window showing it keeps its first device when the scan's list
    /// comes.
    pub fn last_read(&self) -> Vec<DeviceStatus> {
        let mut listed = units::once_each(self.identities().read.values().cloned());
        listed.sort_by(|a, b| (&a.connection, a.location).cmp(&(&b.connection, b.location)));
        listed
    }

    /// Sends `command` to `device`, a unit or a connection, for a `device` action, without waiting:
    /// the device thread does it after what it is busy with, in order. With `release`, ends a command
    /// that lasts while its input is held (`DeviceCommand::held`).
    pub fn command(&self, device: &str, command: DeviceCommand, release: bool) {
        let (at, unit) = match self.reach(device) {
            Ok(pair) => pair,
            Err(e) => return eprintln!("[device] {e}"),
        };
        if razer_ble::is_bluetooth(&at) {
            if !release {
                self.bluetooth.spawn(move |link| {
                    if let Err(e) = bluetooth_command(link, &at, command) {
                        eprintln!("[device] {at}: {e}");
                    }
                });
                if matches!(command, DeviceCommand::Profile { .. }) {
                    self.changed(device);
                }
            }
            return;
        }
        let request = Request::Command { device: at, unit, command, release, at: Instant::now(), reply: None };
        let _ = self.requests.send(request);
        if matches!(command, DeviceCommand::Profile { .. }) && !release {
            self.changed(device);
        }
    }

    /// Read the single wired Air75 V2, independently of local bindings.
    pub fn via_keymap(&self) -> Result<crate::ViaSnapshot, String> {
        let (reply, answer) = mpsc::channel();
        self.ask(Request::Via(None, reply), answer)
    }

    /// Save a single reviewed assignment to the same USB keyboard.
    pub fn save_via(
        &self,
        before: crate::ViaSnapshot,
        edit: neuron_devices::via::Change,
        config: Config,
    ) -> Result<crate::ViaSnapshot, String> {
        let (reply, answer) = mpsc::channel();
        self.ask(Request::Via(Some(crate::via::Save { before, edit, config }), reply), answer)
    }

    /// Inspect raw actuation and release bytes without selecting a profile or keymap.
    pub fn tartarus_points(&self, key: TartarusKey) -> Result<Option<[u8; 2]>, String> {
        {
            let ids = self.identities();
            if !key.matches(ids.present.get(&key.unit).map(String::as_str), ids.read.get(&key.address)) {
                return Err("Actualise la connexion du Tartarus.".into());
            }
        }
        let (reply, answer) = mpsc::channel();
        self.ask(Request::TartarusPoints(key, reply), answer)
    }

    /// Compare the keypad's stored settings only on demand. No profile activation.
    pub fn tartarus_sticks(
        &self,
        id: &str,
        address: &str,
        active: u8,
        keymap: u8,
    ) -> Result<Vec<StickSettings>, String> {
        let (device, unit) = self.reach(id)?;
        if unit != id || device != address || id.contains('@') || units::connection(&device) != "1532:02eb" {
            return Err("Actualise la connexion du Tartarus.".into());
        }
        let (reply, answer) = mpsc::channel();
        self.ask(Request::TartarusSticks { device, unit, active, keymap, reply }, answer)
    }

    /// Confirm profile, available slots, keymap and mode without changing the editing selector.
    pub fn tartarus_selection(&self, id: &str, address: &str) -> Result<PadSelection, String> {
        let (device, unit) = self.reach(id)?;
        if unit != id || device != address || !unit.starts_with("razer:") {
            return Err("Actualise la connexion du Tartarus.".into());
        }
        let (reply, answer) = mpsc::channel();
        self.ask(Request::PadSelection { device, unit, reply }, answer)
    }

    pub fn set_tartarus_stick(
        &self,
        id: &str,
        address: &str,
        change: tartarus::StickChange,
        config: Config,
    ) -> Result<(), String> {
        let (device, unit) = self.reach(id)?;
        if unit != id || device != address || !unit.starts_with("razer:") {
            return Err("Actualise la connexion du Tartarus.".into());
        }
        let (reply, answer) = mpsc::channel();
        self.ask(Request::SetStick { device, unit, change, config, reply }, answer)
    }

    pub fn mouse_lighting(&self, target: LightingTarget, kind: LightingRead) -> Result<MouseLighting, String> {
        // Keep the listed route stable through the reply, including the Bluetooth
        // phase of a scan, which happens outside the device thread.
        let _scan = self.scanning.try_lock().map_err(|_| "Actualisation en cours. Réessaie dans un instant.")?;
        {
            let ids = self.identities();
            if !target.allows(kind)
                || !target.matches(ids.present.get(&target.unit).map(String::as_str), ids.read.get(&target.address))
            {
                return Err(crate::mouse_brightness::STALE.into());
            }
        }
        let (reply, answer) = mpsc::channel();
        self.ask(Request::MouseLighting(target, kind, reply), answer)
    }

    fn check_pad_target(&self, target: &crate::PadTarget) -> Result<(), String> {
        let ids = self.identities();
        if ids.present.get(&target.unit) != Some(&target.address)
            || !ids.read.get(&target.address).is_some_and(|d| target.matches(d))
        {
            return Err("Actualise la connexion du Tartarus.".into());
        }
        Ok(())
    }

    pub fn inspect_pad_light(&self, target: crate::PadTarget) -> Result<crate::PadFrame, String> {
        let _scan = self.scanning.try_lock().map_err(|_| "Actualisation en cours. Réessaie dans un instant.")?;
        self.check_pad_target(&target)?;
        let (reply, answer) = mpsc::channel();
        self.ask(Request::InspectPadLight(target, reply), answer)
    }

    pub fn apply_pad_light(&self, edit: Box<crate::PadEdit>, config: Config) -> Result<(), String> {
        let _scan = self.scanning.try_lock().map_err(|_| "Actualisation en cours. Réessaie dans un instant.")?;
        self.check_pad_target(&edit.before.target)?;
        let (reply, answer) = mpsc::channel();
        self.ask(Request::ApplyPadLight(edit, config, reply), answer)
    }

    fn check_light_target(&self, target: &crate::LiveTarget) -> Result<(), String> {
        let ids = self.identities();
        if ids.present.get(&target.mouse.unit) != Some(&target.mouse.address)
            || !ids.read.get(&target.mouse.address).is_some_and(|d| target.matches(d))
        {
            return Err(crate::mouse_brightness::STALE.into());
        }
        Ok(())
    }

    pub fn inspect_lighting(&self, target: crate::LiveTarget) -> Result<crate::LightingFrame, String> {
        let _scan = self.scanning.try_lock().map_err(|_| "Actualisation en cours. Réessaie dans un instant.")?;
        self.check_light_target(&target)?;
        let (reply, answer) = mpsc::channel();
        self.ask(Request::InspectLighting(target, reply), answer)
    }

    pub fn apply_lighting(&self, edit: Box<crate::LightingEdit>, config: Config) -> Result<(), String> {
        let _scan = self.scanning.try_lock().map_err(|_| "Actualisation en cours. Réessaie dans un instant.")?;
        self.check_light_target(&edit.before.target)?;
        let (reply, answer) = mpsc::channel();
        self.ask(Request::ApplyLighting(edit, config, reply), answer)
    }

    pub fn edit_mouse(&self, edit: crate::MouseEdit, config: Config) -> Result<(), String> {
        if !edit.valid() || self.reach(&edit.unit)? != (edit.address.clone(), edit.unit.clone()) {
            return Err("Actualise la connexion de la souris.".into());
        }
        let (reply, answer) = mpsc::channel();
        self.ask(Request::MouseEdit(edit, config, reply), answer)
    }

    pub fn set_polling_rate(&self, target: PollingTarget, hz: u16, config: Config) -> Result<(), String> {
        let (device, unit) = self.reach(&target.unit)?;
        if device != target.address || unit != target.unit || !target.supported() {
            return Err("Actualise la connexion de la souris.".into());
        }
        let (reply, answer) = mpsc::channel();
        self.ask(Request::Polling { target, hz, config, reply }, answer)
    }

    pub fn dpi_presets(&self, target: PresetTarget, save: Option<(PresetEdit, Config)>) -> Result<Presets, String> {
        let (device, unit) = self.reach(&target.unit)?;
        if device != target.address || unit != target.unit || !target.supported() {
            return Err("Actualise la connexion de la souris.".into());
        }
        let (reply, answer) = mpsc::channel();
        self.ask(Request::Presets { target, save, reply }, answer)
    }

    /// Direct sensitivity edits only apply to the mouse on the connection the editor showed.
    pub fn set_current_dpi(&self, id: &str, address: &str, change: DpiChange) -> Result<(), String> {
        let (device, unit) = self.reach(id)?;
        if unit != id || device != address || razer_ble::is_bluetooth(&device) || !change.valid() {
            return Err("Vérifie la connexion et les réglages de la souris.".into());
        }
        let (reply, answer) = mpsc::channel();
        self.ask(Request::SetDpi { device, unit, change, reply }, answer)
    }

    /// Remote presses and releases are paired on the device thread, including the timeout.
    pub fn remote_hold(&self, unit: &str, command: DeviceCommand, release: bool) -> Result<(), String> {
        if !command.held() {
            return Err("Cette commande ne peut pas être maintenue.".into());
        }
        let (reply, answer) = mpsc::channel();
        self.ask(Request::RemoteHold { unit: unit.to_string(), command, release, reply }, answer)
    }

    pub fn end_remote_holds(&self, stop: bool) {
        let _ = self.requests.send(Request::EndRemoteHolds { stop });
    }

    /// Carries out `command` on `device`, as a press, for another program (`remote` in the app), and
    /// answers how it went. A command that lasts while its input is held has no release here.
    pub fn run_command(&self, device: &str, command: DeviceCommand) -> Result<(), String> {
        if command.held() {
            return Err("Utilise les commandes d’appui et de relâchement.".into());
        }
        let (at, unit) = self.reach(device)?;
        let result = self.run_command_now(&at, unit, command);
        if result.is_ok() && matches!(command, DeviceCommand::Profile { .. }) {
            self.changed(device);
        }
        result
    }

    fn run_command_now(&self, at: &str, unit: String, command: DeviceCommand) -> Result<(), String> {
        if razer_ble::is_bluetooth(at) {
            let at = at.to_string();
            return self.bluetooth.run(move |link| bluetooth_command(link, &at, command))?;
        }
        let (reply, answer) = mpsc::channel();
        let request = Request::Command {
            device: at.to_string(),
            unit,
            command,
            release: false,
            at: Instant::now(),
            reply: Some(reply),
        };
        self.ask(request, answer)
    }

    /// Puts `device` on its profile `profile` (a layer, on a keyboard), only while it uses the
    /// profile `from`, if given. Returns the profile it used, or `None` when it used another one than
    /// `from`. Nothing is written to the device's memory.
    pub fn use_profile(&self, device: &str, profile: u8, from: Option<u8>) -> Result<Option<u8>, String> {
        self.switch_profile(device, profile, from)?.checked()
    }

    /// Like `use_profile`, retaining a confirmed missing slot for automatic switching.
    pub fn switch_profile(&self, device: &str, profile: u8, from: Option<u8>) -> Result<ProfileSwitch, String> {
        let at = self.address(device)?;
        let result = if razer_ble::is_bluetooth(&at) {
            self.bluetooth.run(move |link| razer_ble::use_profile(link, &at, profile, from))?
        } else {
            let (reply, answer) = mpsc::channel();
            let verify_unit =
                (units::connection(&at) == "1532:02eb" && device.starts_with("razer:")).then(|| device.to_string());
            self.ask(Request::Use { device: at, verify_unit, profile, from, reply }, answer)
        };
        if matches!(result, Ok(ProfileSwitch::Selected(used)) if used != profile) {
            self.changed(device);
        }
        result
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
        self.ask(Request::Keymap { device: self.address(device)?, save, reply }, answer)
    }

    /// What each button of the Razer device `device` does in `profile`, on both layers.
    pub fn buttons(&self, device: &str, profile: u8) -> Result<ProfileButtons, String> {
        self.ask_buttons(&self.address(device)?, profile, None)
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
        let at = self.address(device)?;
        let keymap = self.scanned_keymap(&at, profile);
        self.save_buttons_at(device, &at, profile, config, changes, keymap)
    }

    // Older callers have no keymap in their draft. Require the active selection
    // from the last scan and recheck it on the device thread before writing.
    fn scanned_keymap(&self, at: &str, profile: u8) -> Option<u8> {
        let identities = self.identities();
        let read = identities.read.get(at)?;
        if read.onboard.as_ref()?.active != profile {
            return None;
        }
        Some(read.keymaps.as_ref()?.active)
    }

    /// The desktop editor supplies the live Tartarus keymap captured by the draft.
    pub fn save_buttons_in_keymap(
        &self,
        device: &str,
        profile: u8,
        config: Config,
        changes: Vec<ButtonChange>,
        keymap: Option<u8>,
    ) -> Result<ProfileButtons, String> {
        self.save_buttons_at(device, &self.address(device)?, profile, config, changes, keymap)
    }

    fn save_buttons_at(
        &self,
        device: &str,
        at: &str,
        profile: u8,
        config: Config,
        changes: Vec<ButtonChange>,
        keymap: Option<u8>,
    ) -> Result<ProfileButtons, String> {
        let unit = units::split_address(device).is_none().then(|| device.to_string());
        let result = self.ask_buttons(at, profile, Some(ButtonSave { config, changes, unit, keymap }));
        // A save refused halfway may have written some buttons already.
        self.changed(device);
        result
    }

    fn ask_buttons(&self, at: &str, profile: u8, save: Option<ButtonSave>) -> Result<ProfileButtons, String> {
        if razer_ble::is_bluetooth(at) {
            let at = at.to_string();
            return self.bluetooth.run(move |link| match save {
                Some(ButtonSave { keymap: Some(_), .. }) => Err("Invalid keypad connection".into()),
                Some(ButtonSave { config, changes, unit, .. }) => {
                    unit_there(razer_ble::serial(link, &at), &at, unit.as_deref())?;
                    razer_buttons::save(&mut BluetoothMemory::new(link, &at)?, &at, &config, profile, &changes)
                }
                None => razer_buttons::read(&mut BluetoothMemory::new(link, &at)?, profile),
            })?;
        }
        let (reply, answer) = mpsc::channel();
        self.ask(Request::Buttons { device: at.to_string(), profile, save, reply }, answer)
    }

    /// Makes `input` of the Razer device `device`, a button it handles itself at the factory, send
    /// its signal in `profile`, the profile in use, so that Neuron sees it, after a backup of that
    /// profile. Nothing is written when the device is on another profile or the button does
    /// something else than `action`, as the page read it. It writes to the device's memory: only on
    /// the user's request.
    pub fn reveal(&self, device: &str, config: Config, input: &str, profile: u8, action: Action) -> Result<(), String> {
        let unit = units::split_address(device).is_none().then(|| device.to_string());
        let result = self.reveal_now(&self.address(device)?, unit, config, input, profile, action);
        self.changed(device);
        result
    }

    fn reveal_now(
        &self,
        at: &str,
        unit: Option<String>,
        config: Config,
        input: &str,
        profile: u8,
        action: Action,
    ) -> Result<(), String> {
        if razer_ble::is_bluetooth(at) {
            let (at, input) = (at.to_string(), input.to_string());
            return self.bluetooth.run(move |link| {
                unit_there(razer_ble::serial(link, &at), &at, unit.as_deref())?;
                let mut memory = BluetoothMemory::new(link, &at)?;
                razer_buttons::reveal(&mut memory, &at, &config, &input, profile, &action)
            })?;
        }
        let (reply, answer) = mpsc::channel();
        let seen = (profile, action, self.scanned_keymap(at, profile));
        let input = input.to_string();
        self.ask(Request::Reveal { device: at.to_string(), unit, input, seen, config, reply }, answer)
    }

    /// Creates a profile on the Razer device `device`, in its first empty slot, or deletes the one
    /// in `delete`, after a backup in the configuration folder; returns the slot. It writes to the
    /// device's memory: only on the user's request.
    pub fn edit_profiles(&self, device: &str, delete: Option<(Config, u8)>) -> Result<u8, String> {
        let unit = units::split_address(device).is_none().then(|| device.to_string());
        let result = self.edit_profiles_now(&self.address(device)?, unit, delete);
        if result.is_ok() {
            self.changed(device);
        }
        result
    }

    fn edit_profiles_now(&self, at: &str, unit: Option<String>, delete: Option<(Config, u8)>) -> Result<u8, String> {
        if razer_ble::is_bluetooth(at) {
            let at = at.to_string();
            return self.bluetooth.run(move |link| {
                unit_there(razer_ble::serial(link, &at), &at, unit.as_deref())?;
                match delete {
                    Some((config, slot)) => razer_ble::delete_profile(link, &at, &config, slot).map(|()| slot),
                    None => razer_ble::create_profile(link, &at),
                }
            })?;
        }
        let (reply, answer) = mpsc::channel();
        self.ask(Request::Profiles { device: at.to_string(), unit, delete, reply }, answer)
    }

    /// What each macro of the Dygma keyboard `device` types, numbered from 1 in this order.
    pub fn macros(&self, device: &str) -> Result<Vec<Vec<KeymapKey>>, String> {
        let (reply, answer) = mpsc::channel();
        self.ask(Request::Macros { device: self.address(device)?, reply }, answer)
    }

    /// The profile `device` uses (the layer in effect, on a keyboard), numbered from 1.
    pub fn active_profile(&self, device: &str) -> Result<u8, String> {
        let at = self.address(device)?;
        if razer_ble::is_bluetooth(&at) {
            return self.bluetooth.run(move |link| razer_ble::active_profile(link, &at))?;
        }
        let (reply, answer) = mpsc::channel();
        self.ask(Request::Active { device: at, reply }, answer)
    }

    /// Whether the Razer device at `address` (`units::address`) is a unit the last scan did not find
    /// there, as one plugged in since, or only took for the unit last met there, as a mouse asleep
    /// then: a scan then names it, notes where it is, and reads it. Asks only its serial number,
    /// where a scan reads every button. A device that gives none, as a wireless mouse asleep, is not
    /// one, nor one the last scan found there but lists elsewhere, as a mouse on its cable and over
    /// Bluetooth.
    pub fn is_new_unit(&self, address: &str) -> bool {
        let at = address.to_ascii_lowercase();
        let serial = if razer_ble::is_bluetooth(&at) {
            let device = at.clone();
            self.bluetooth.run(move |link| razer_ble::serial(link, &device)).and_then(|serial| serial)
        } else {
            let (reply, answer) = mpsc::channel();
            self.ask(Request::Serial { device: at.clone(), reply }, answer)
        };
        let Some(unit) = serial.ok().as_deref().and_then(units::razer_unit) else { return false };
        // Found there by its serial number, not only taken for it.
        let found = |read: &DeviceStatus| read.id == unit && units::read_by_serial(read);
        !self.identities().read.get(&at).is_some_and(found)
    }

    /// Sends `request` to the device thread and waits for its answer.
    fn ask<T>(&self, request: Request, answer: mpsc::Receiver<Result<T, String>>) -> Result<T, String> {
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
        DeviceCommand::Profile { profile } => razer_ble::use_profile(link, device, profile, None)?.checked().map(drop),
        _ => Err("over Bluetooth, Neuron only switches a mouse's profile".into()),
    }
}

/// Refuses a write to the device at `at` unless it is `unit`, when the user edits a unit: another
/// device of the same model may have taken its place there since the last scan.
/// `serial` is the serial number the device there gives.
fn unit_there(serial: Result<String, String>, at: &str, unit: Option<&str>) -> Result<(), String> {
    let Some(unit) = unit else { return Ok(()) };
    let there = serial.map_err(|e| format!("{at}: cannot tell which device is there ({e}), nothing written"))?;
    match units::razer_unit(&there) {
        Some(there) if there == unit => Ok(()),
        _ => Err(format!("{unit} is no longer on {at}, nothing written: read the devices again")),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::onboard::OnboardStatus;
    use tartarus::{Keymaps, Orientation, StickMode, StickSide};

    #[test]
    fn mouse_settings_wheel_updates_only_the_verified_receiver_even_during_scan() {
        use neuron_devices::razer::mouse::Setting::{Acceleration, Wheel};
        let mut ids = Identities::default();
        let mut d = DeviceStatus {
            id: "razer:MOUSE".into(),
            serial: Some("MOUSE".into()),
            connection: "1532:00e8".into(),
            location: Some(1),
            kind: Some(crate::DeviceKind::Mouse),
            ..Default::default()
        };
        d.mouse_settings.insert(Wheel, 0);
        d.mouse_settings.insert(Acceleration, 1);
        let at = d.address();
        ids.read.insert(at.clone(), d.clone());
        ids.cache_changed = Some(Arc::new(|| {}));
        assert!(ids.wheel_read(&at, "razer:OTHER", Some(1)).is_none());
        assert!(ids.wheel_read(&at, &d.id, Some(0)).is_none());
        ids.wheels_during_scan = Some(BTreeMap::new());
        assert!(ids.wheel_read(&at, &d.id, Some(1)).is_some());
        assert_eq!(ids.read[&at].mouse_settings[&Wheel], 1);
        ids.finish_wheels(std::slice::from_mut(&mut d));
        assert_eq!(d.mouse_settings[&Wheel], 1);
        assert!(!ids.read_only_wheel(&at, &d.id));
        assert!(ids.wheel_read(&at, &d.id, Some(2)).is_some());
        assert!(ids.read_only_wheel(&at, &d.id));
        assert!(!ids.read_only_wheel(&at, "razer:OTHER"));
        assert!(!ids.read[&at].can_set_wheel());
        assert!(ids.wheel_read(&at, &d.id, None).is_some());
        assert!(!ids.read_only_wheel(&at, &d.id));
        assert!(!ids.read[&at].mouse_settings.contains_key(&Wheel));
        assert_eq!(ids.read[&at].mouse_settings[&Acceleration], 1);
    }

    #[test]
    fn stick_inputs_follow_each_keypads_active_slot_and_usb_location() {
        let left = StickSettings {
            mode: Some(StickMode::Analog),
            side: Some(StickSide::Left),
            orientation: Some(Orientation::Rotated),
            ..Default::default()
        };
        let right = StickSettings {
            mode: Some(StickMode::Analog),
            side: Some(StickSide::Right),
            orientation: Some(Orientation::Default),
            ..Default::default()
        };
        let keypad = |serial: &str, location, active, stick| DeviceStatus {
            id: format!("razer:{serial}"),
            serial: Some(serial.into()),
            connection: "1532:02eb".into(),
            location: Some(location),
            onboard: Some(OnboardStatus { slots: 4, profiles: vec![1, 4], active, items: vec![], buttons: vec![] }),
            keymaps: Some(Keymaps { click: None, active: 1, names: vec![], stick }),
            ..Default::default()
        };
        let mut ids = Identities::default();
        let mut settings = Settings::default();
        let tuning = StickTuning { cardinal_only: true, ..Default::default() };
        settings.stick_tuning.insert("razer:LEFT".into(), [(4, tuning)].into());
        let a = keypad("LEFT", 1, 4, left);
        let b = keypad("R2222", 2, 4, right);
        let address = a.address();
        ids.read.insert(address.clone(), a);
        ids.read.insert(b.address(), b);
        let inputs = ids.stick_inputs(&settings);
        assert_eq!(inputs[&1], (left, tuning));
        assert_eq!(inputs[&2], (right, StickTuning::default()));
        ids.read.insert(address.clone(), keypad("LEFT", 1, 1, right));
        assert_eq!(ids.stick_inputs(&settings)[&1], (right, StickTuning::default()));
        let mut unknown = keypad("LEFT", 1, 4, left);
        unknown.serial = None;
        ids.read.insert(address, unknown);
        assert_eq!(ids.stick_inputs(&settings)[&1], (left, StickTuning::default()));
    }
}
