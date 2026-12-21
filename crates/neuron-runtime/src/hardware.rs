//! Edits come from the UI, explicit Tartarus bindings or their local URLs. Scans and previews never write.
use super::{ButtonActions, ButtonChange, DeviceKind, DeviceStatus, KeyChange, Reader};
use neuron_core::{DeviceCommand, DpiStep};
use neuron_devices::razer::presets::{PresetEdit, Presets};
use neuron_io::{DpiChange, PresetTarget};

#[derive(Clone, Debug)]
pub enum HardwareCommand {
    Activate { from: u8, to: u8 },
    Dpi(DpiStep),
    SetDpi(DpiChange),
    Polling(neuron_io::PollingTarget, u16),
    MouseSetting(neuron_io::MouseEdit),
    PadLighting(Box<neuron_io::PadEdit>),
    LiveLighting(Box<neuron_io::LightingEdit>),
    SavePresets(PresetTarget, PresetEdit),
    SetStick(neuron_devices::razer::tartarus::StickChange),
    Create,
    Delete(u8),
    Rename { slot: u8, name: String },
    Buttons { slot: u8, keymap: Option<u8>, changes: Vec<ButtonChange> },
    Keys(Vec<KeyChange>),
}

impl HardwareCommand {
    pub fn supports_stick_edit(d: &DeviceStatus) -> bool {
        d.connection == "1532:02eb"
            && d.kind == Some(DeviceKind::Keypad)
            && d.firmware.as_deref() == Some("1.02")
            && d.location.is_some()
            && !d.bluetooth
            && neuron_io::units::read_by_serial(d)
            && d.onboard.as_ref().is_some_and(|o| {
                o.slots == 4 && neuron_devices::razer::tartarus::valid_profiles(o.active, o.slots, &o.profiles)
            })
    }

    fn takes_profile_control(&self) -> bool {
        matches!(self, Self::Activate { .. } | Self::Delete(_))
    }

    fn validate(&self, d: &DeviceStatus) -> Result<(), String> {
        if d.id.is_empty() || d.asleep || d.error.is_some() || d.id.contains('@') {
            return Err("Appareil indisponible ou non identifié.".into());
        }
        let mouse = d.kind == Some(DeviceKind::Mouse);
        if matches!(self, Self::Dpi(_)) {
            return if mouse && !d.bluetooth && !d.dpi_stages.is_empty() {
                Ok(())
            } else {
                Err("Paliers DPI indisponibles.".into())
            };
        }
        let o = d.onboard.as_ref().ok_or("Mémoire de l’appareil inaccessible.")?;
        let holds = |n: &u8| (1..=o.slots).contains(n) && o.profiles.contains(n);
        let valid = match self {
            Self::Activate { from, to } => o.active == *from && holds(to),
            Self::SetStick(change) => {
                Self::supports_stick_edit(d) && d.keymaps.as_ref().is_some_and(|maps| change.matches(o.active, maps))
            }
            Self::PadLighting(edit) => edit.before.target.matches(d),
            Self::LiveLighting(edit) => edit.before.target.matches(d),
            Self::MouseSetting(edit) => {
                mouse
                    && !d.bluetooth
                    && edit.valid()
                    && edit.unit == d.id
                    && edit.address == d.address()
                    && neuron_io::units::read_by_serial(d)
                    && edit.active == o.active
                    && holds(&o.active)
                    && edit.setting.can_change(&d.mouse_settings)
                    && d.mouse_settings.get(&edit.setting) == Some(&edit.before)
            }
            Self::Polling(target, hz) => {
                mouse
                    && !d.bluetooth
                    && target.supported()
                    && target.unit == d.id
                    && target.address == d.address()
                    && neuron_io::units::read_by_serial(d)
                    && target.active == o.active
                    && holds(&o.active)
                    && d.polling_hz == Some(target.hz)
                    && *hz != target.hz
                    && neuron_devices::razer::report::commands::set_polling_rate(*hz).is_some()
            }
            Self::SavePresets(target, edit) => {
                mouse
                    && !d.bluetooth
                    && target.supported()
                    && target.unit == d.id
                    && target.address == d.address()
                    && neuron_io::units::read_by_serial(d)
                    && target.active == o.active
                    && holds(&o.active)
                    && holds(&target.profile)
                    && edit.before().profile() == target.profile
            }
            Self::SetDpi(change) => {
                mouse
                    && !d.bluetooth
                    && change.valid()
                    && change.profile == o.active
                    && holds(&o.active)
                    && d.dpi_stage == Some(change.stage)
                    && (1..=d.dpi_stages.len()).contains(&usize::from(change.stage))
                    && d.dpi.zip(d.live_dpi_y) == Some(change.before)
            }
            Self::Create => mouse && o.profiles.len() < o.slots as usize,
            Self::Delete(slot) => {
                mouse && holds(slot) && o.active != *slot && o.profiles.len() > 1 && !(d.bluetooth && *slot == 1)
            }
            Self::Rename { slot, .. } => holds(slot),
            Self::Buttons { slot, keymap, changes } => {
                let target = match d.kind {
                    Some(DeviceKind::Mouse) => keymap.is_none(),
                    Some(DeviceKind::Keypad) => {
                        o.active == *slot && d.keymaps.as_ref().is_some_and(|m| Some(m.active) == *keymap)
                    }
                    _ => false,
                };
                target && holds(slot) && !changes.is_empty()
            }
            Self::Keys(changes) => {
                d.kind == Some(DeviceKind::Keyboard)
                    && !d.layer_codes.is_empty()
                    && !changes.is_empty()
                    && changes.iter().all(|c| {
                        holds(&c.layer)
                            && neuron_devices::defy::is_key(c.position)
                            && d.layer_codes.get(usize::from(c.layer) - 1).is_some_and(|row| c.position < row.len())
                            && c.key.code().is_ok()
                    })
            }
            Self::Dpi(_) => unreachable!(),
        };
        valid.then_some(()).ok_or_else(|| "Cette opération n’est plus disponible. Actualise l’appareil.".into())
    }
}

pub struct StoredActions {
    pub superkeys: Vec<neuron_devices::defy::Superkey>,
    pub macros: Vec<Vec<neuron_devices::defy::KeymapKey>>,
}

impl Reader {
    pub fn inspect_pad_light(&self, target: neuron_io::PadTarget) -> Result<neuron_io::PadFrame, String> {
        self.devices.inspect_pad_light(target)
    }

    pub fn inspect_lighting(&self, target: neuron_io::LiveTarget) -> Result<neuron_io::LightingFrame, String> {
        self.devices.inspect_lighting(target)
    }

    pub fn mouse_lighting(
        &self,
        target: neuron_io::LightingTarget,
        kind: neuron_io::LightingRead,
    ) -> Result<neuron_io::MouseLighting, String> {
        self.devices.mouse_lighting(target, kind)
    }

    pub fn dpi_presets(&self, target: PresetTarget) -> Result<Presets, String> {
        self.devices.dpi_presets(target, None)
    }

    pub fn preset_backups(
        &self,
        target: &PresetTarget,
        before: &Presets,
    ) -> std::io::Result<Vec<neuron_io::PresetBackup>> {
        self.config.preset_backups(target, before)
    }

    /// Archive an already decoded profile locally, without reading the device.
    pub fn save_mouse_snapshot(
        &self,
        target: &PresetTarget,
        buttons: &[ButtonActions],
        dpi: &Presets,
    ) -> std::io::Result<()> {
        self.config.save_mouse_snapshot(target, buttons, dpi)
    }

    /// Local copies for this mouse, slot and button inventory, newest first.
    pub fn mouse_snapshots(
        &self,
        target: &PresetTarget,
        buttons: &[ButtonActions],
    ) -> std::io::Result<Vec<neuron_io::MouseSnapshot>> {
        self.config.mouse_snapshots(target, buttons)
    }

    pub fn via_keymap(&self) -> Result<neuron_io::ViaSnapshot, String> {
        self.devices.via_keymap()
    }

    pub fn save_via(
        &self,
        before: neuron_io::ViaSnapshot,
        edit: neuron_devices::via::Change,
    ) -> Result<neuron_io::ViaSnapshot, String> {
        self.devices.save_via(before, edit, self.config.clone())
    }

    pub fn tartarus_points(&self, key: neuron_io::TartarusKey) -> Result<Option<[u8; 2]>, String> {
        self.devices.tartarus_points(key)
    }

    pub fn tartarus_sticks(
        &self,
        id: &str,
        address: &str,
        active: u8,
        keymap: u8,
    ) -> Result<Vec<neuron_devices::razer::tartarus::StickSettings>, String> {
        self.devices.tartarus_sticks(id, address, active, keymap)
    }

    /// Only requested when the Defy stored-action picker opens. No extra reads during a scan.
    pub fn stored_actions(&self, id: &str, address: &str) -> Result<StoredActions, String> {
        if !self.devices.last_read().iter().any(|d| {
            d.id == id
                && d.address() == address
                && d.kind == Some(DeviceKind::Keyboard)
                && !d.asleep
                && d.error.is_none()
        }) {
            return Err("Actualise la connexion du clavier.".into());
        }
        let map = self.devices.keymap(id)?;
        Ok(StoredActions { superkeys: map.superkeys, macros: map.macros })
    }

    /// Returns the newly allocated slot, if any. The service rechecks assignments and
    /// backs up firmware data before writing.
    pub fn run_hardware(&self, id: &str, address: &str, command: HardwareCommand) -> Result<Option<u8>, String> {
        let d = self
            .devices
            .last_read()
            .into_iter()
            .find(|d| d.id == id && d.address() == address)
            .ok_or("L’appareil a changé de connexion. Actualise la liste.")?;
        command.validate(&d)?;
        // Finish any automatic switch and cancel its retries before rechecking the active slot.
        if command.takes_profile_control() {
            self.engine.forget(id);
        }
        match command {
            HardwareCommand::Activate { from, to } => {
                self.devices
                    .use_profile(id, to, Some(from))?
                    .ok_or("La sélection active a changé sur l’appareil. Réessaie.")?;
            }
            HardwareCommand::Dpi(step) => self.devices.run_command(id, DeviceCommand::Dpi { step })?,
            HardwareCommand::SetStick(change) => {
                self.devices.set_tartarus_stick(id, address, change, self.config.clone())?;
            }
            HardwareCommand::SetDpi(change) => self.devices.set_current_dpi(id, address, change)?,
            HardwareCommand::PadLighting(edit) => self.devices.apply_pad_light(edit, self.config.clone())?,
            HardwareCommand::LiveLighting(edit) => self.devices.apply_lighting(edit, self.config.clone())?,
            HardwareCommand::MouseSetting(edit) => self.devices.edit_mouse(edit, self.config.clone())?,
            HardwareCommand::Polling(target, hz) => self.devices.set_polling_rate(target, hz, self.config.clone())?,
            HardwareCommand::SavePresets(target, edit) => {
                self.devices.dpi_presets(target, Some((edit, self.config.clone())))?;
            }
            HardwareCommand::Create => return self.devices.edit_profiles(id, None).map(Some),
            HardwareCommand::Delete(slot) => {
                if self.devices.active_profile(id)? == slot {
                    return Err("Active un autre profil avant de supprimer celui-ci.".into());
                }
                self.devices.edit_profiles(id, Some((self.config.clone(), slot)))?;
                self.engine
                    .routing
                    .set_layer_name(id, slot, "")
                    .map_err(|e| format!("Profil supprimé, mais son nom local subsiste. {e}"))?;
            }
            HardwareCommand::Rename { slot, name } => self.engine.routing.set_layer_name(id, slot, &name)?,
            HardwareCommand::Buttons { slot, keymap, changes } => {
                self.devices.save_buttons_in_keymap(id, slot, self.config.clone(), changes, keymap)?;
            }
            HardwareCommand::Keys(changes) => {
                self.devices.save_keymap(id, self.config.clone(), changes)?;
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::HardwareCommand::*;
    use super::*;
    use crate::OnboardStatus;
    use neuron_devices::defy::KeymapKey;

    fn device(kind: DeviceKind) -> DeviceStatus {
        DeviceStatus {
            id: "unit".into(),
            kind: Some(kind),
            onboard: Some(OnboardStatus { slots: 3, profiles: vec![1, 3], active: 3, items: vec![], buttons: vec![] }),
            ..Default::default()
        }
    }

    #[test]
    fn only_activation_and_deletion_take_over_automatic_switching() {
        assert!(Activate { from: 1, to: 3 }.takes_profile_control());
        assert!(Delete(1).takes_profile_control());
        assert!(!Create.takes_profile_control());
        assert!(!Rename { slot: 1, name: "Office".into() }.takes_profile_control());
        assert!(!Dpi(DpiStep::Up).takes_profile_control());
        assert!(!Buttons { slot: 1, keymap: None, changes: vec![] }.takes_profile_control());
        assert!(!Keys(vec![]).takes_profile_control());
    }

    #[test]
    fn tartarus_button_changes_require_the_live_profile_and_keymap() {
        use neuron_devices::razer::{mapping::Action, tartarus::Keymaps};
        let mut d = device(DeviceKind::Keypad);
        let edit = |slot, keymap| Buttons {
            slot,
            keymap,
            changes: vec![ButtonChange {
                button: 2,
                hypershift: false,
                was: Action::Disabled,
                action: Action::Hypershift,
            }],
        };
        assert!(edit(3, None).validate(&d).is_err());
        assert!(edit(3, Some(8)).validate(&d).is_err());
        d.keymaps =
            Some(Keymaps { click: None, active: 8, names: vec![(8, "Default".into())], stick: Default::default() });
        assert!(edit(3, Some(8)).validate(&d).is_ok());
        assert!(edit(1, Some(8)).validate(&d).is_err());
        assert!(edit(3, Some(1)).validate(&d).is_err());
        assert!(edit(3, None).validate(&d).is_err());
        d.kind = Some(DeviceKind::Mouse);
        assert!(edit(3, Some(8)).validate(&d).is_err());
        assert!(edit(3, None).validate(&d).is_ok());
    }

    #[test]
    fn stick_edit_requires_identified_usb_keypad_and_exact_live_analog_reading() {
        use neuron_devices::razer::tartarus::*;
        let mut d = device(DeviceKind::Keypad);
        d.id = "razer:TEST".into();
        d.serial = Some("TEST".into());
        d.firmware = Some("1.02".into());
        d.connection = "1532:02eb".into();
        d.location = Some(42);
        d.onboard.as_mut().unwrap().slots = 4;
        d.onboard.as_mut().unwrap().active = 1;
        let before = StickSettings {
            profile: 0,
            mode: Some(StickMode::Analog),
            side: Some(StickSide::Right),
            orientation: Some(Orientation::Default),
        };
        d.keymaps = Some(Keymaps { click: None, active: 2, names: vec![(2, String::new())], stick: before });
        let cmd = SetStick(StickChange { profile: 1, keymap: 2, before, edit: StickAction::Side(StickSide::Left) });
        assert!(cmd.validate(&d).is_ok());
        assert!(!cmd.takes_profile_control());
        let reject = |modify: fn(&mut DeviceStatus)| {
            let mut other = d.clone();
            modify(&mut other);
            assert!(cmd.validate(&other).is_err());
        };
        reject(|d| d.serial = None);
        reject(|d| d.firmware = None);
        reject(|d| d.location = None);
        reject(|d| d.bluetooth = true);
        reject(|d| d.connection = "1532:0244".into());
        reject(|d| d.onboard.as_mut().unwrap().slots = 3);
        reject(|d| d.onboard.as_mut().unwrap().profiles = vec![1, 1]);
        reject(|d| d.onboard.as_mut().unwrap().profiles = vec![1, 5]);
        reject(|d| d.onboard.as_mut().unwrap().profiles = vec![2, 4]);
        reject(|d| d.onboard.as_mut().unwrap().active = 3);
        reject(|d| d.keymaps.as_mut().unwrap().active = 3);
        reject(|d| d.keymaps.as_mut().unwrap().stick.orientation = Some(Orientation::Rotated));
        reject(|d| d.keymaps.as_mut().unwrap().stick.mode = Some(StickMode::EightWay));
    }

    #[test]
    fn mouse_settings_read_only_wheel_invalidates_pending_mode_and_smart_reel_commands() {
        use neuron_devices::razer::mouse::Setting::*;
        let mut d = device(DeviceKind::Mouse);
        d.id = "razer:MOUSE".into();
        d.serial = Some("MOUSE".into());
        d.connection = "1532:00e8".into();
        d.location = Some(42);
        d.mouse_settings = [(Wheel, 0), (SmartReel, 0), (Acceleration, 0)].into();
        let change = |setting, before| {
            MouseSetting(neuron_io::MouseEdit {
                unit: d.id.clone(),
                address: d.address(),
                active: 3,
                setting,
                before,
                after: 1,
            })
        };
        let wheel = change(Wheel, 0);
        let precision = change(Wheel, 2);
        let smart = change(SmartReel, 0);
        let acceleration = change(Acceleration, 0);
        assert!(wheel.validate(&d).is_ok());
        assert!(smart.validate(&d).is_ok());
        d.mouse_settings.insert(Wheel, 2);
        assert!(wheel.validate(&d).is_err());
        assert!(precision.validate(&d).is_err());
        assert!(smart.validate(&d).is_err());
        assert!(acceleration.validate(&d).is_ok());
    }

    #[test]
    fn polling_requires_the_live_mouse_port_profile_and_rate() {
        let mut d = device(DeviceKind::Mouse);
        d.id = "razer:TEST123".into();
        d.serial = Some("TEST123".into());
        d.location = Some(42);
        d.polling_hz = Some(1000);
        for connection in ["1532:00e8", "1532:00aa", "1532:00ab"] {
            d.connection = connection.into();
            let target = neuron_io::PollingTarget { unit: d.id.clone(), address: d.address(), active: 3, hz: 1000 };
            let cmd = Polling(target, 500);
            assert!(cmd.validate(&d).is_ok());
            let reject = |mutate: fn(&mut DeviceStatus)| {
                let mut other = d.clone();
                mutate(&mut other);
                assert!(cmd.validate(&other).is_err());
            };
            reject(|d| d.polling_hz = Some(125));
            reject(|d| d.serial = None);
            reject(|d| d.location = Some(43));
            reject(|d| d.bluetooth = true);
            reject(|d| d.onboard.as_mut().unwrap().active = 1);
        }
    }

    #[test]
    fn stored_dpi_presets_need_the_original_unit_port_and_both_slots() {
        let mut d = device(DeviceKind::Mouse);
        d.id = "razer:TEST123".into();
        d.serial = Some("TEST123".into());
        d.connection = "1532:00ab".into();
        d.location = Some(42);
        d.onboard.as_mut().unwrap().slots = 5;
        let target = PresetTarget { unit: d.id.clone(), address: d.address(), active: 3, profile: 1 };
        let table = Presets::parse(1, &[1, 1, 1, 1, 1, 144, 1, 144, 0, 0]).unwrap();
        let cmd = SavePresets(target, table.edit(&[(450, 400)]).unwrap());
        assert!(cmd.validate(&d).is_ok());
        assert!(!cmd.takes_profile_control());
        let reject = |mutate: fn(&mut DeviceStatus)| {
            let mut other = d.clone();
            mutate(&mut other);
            assert!(cmd.validate(&other).is_err());
        };
        reject(|d| d.serial = None);
        reject(|d| d.location = Some(43));
        reject(|d| d.bluetooth = true);
        reject(|d| d.onboard.as_mut().unwrap().profiles = vec![3]);
        reject(|d| d.onboard.as_mut().unwrap().active = 1);
    }

    #[test]
    fn direct_dpi_requires_a_matching_live_mouse_reading() {
        let mut d = device(DeviceKind::Mouse);
        d.dpi_stages = vec![800, 1600, 3200];
        d.dpi_stage = Some(2);
        d.dpi = Some(1600);
        let cmd = SetDpi(DpiChange { profile: 3, stage: 2, before: (1600, 1600), after: (2400, 2400) });
        assert!(cmd.validate(&d).is_err());
        d.live_dpi_y = Some(1600);
        assert!(cmd.validate(&d).is_ok());
        assert!(!cmd.takes_profile_control());
        d.bluetooth = true;
        assert!(cmd.validate(&d).is_err());
        d.bluetooth = false;
        d.kind = Some(DeviceKind::Keypad);
        assert!(cmd.validate(&d).is_err());
        d.kind = Some(DeviceKind::Mouse);
        d.dpi_stage = Some(1);
        assert!(cmd.validate(&d).is_err());
    }

    #[test]
    fn changes_require_a_current_reading_and_valid_slot() {
        let mut d = device(DeviceKind::Mouse);
        assert!(Activate { from: 3, to: 1 }.validate(&d).is_ok());
        assert!(Activate { from: 1, to: 3 }.validate(&d).is_err());
        assert!(Activate { from: 3, to: 2 }.validate(&d).is_err());
        assert!(Create.validate(&d).is_ok());
        assert!(Delete(1).validate(&d).is_ok());
        assert!(Delete(3).validate(&d).is_err());
        assert!(Buttons { slot: 3, keymap: None, changes: vec![] }.validate(&d).is_err());
        d.onboard.as_mut().unwrap().profiles.push(2);
        assert!(Create.validate(&d).is_err());
        d.dpi_stages = vec![800, 1600];
        assert!(Dpi(DpiStep::Up).validate(&d).is_ok());
        d.bluetooth = true;
        assert!(Dpi(DpiStep::Up).validate(&d).is_err());
        assert!(Delete(1).validate(&d).is_err());
        d.asleep = true;
        assert!(Delete(2).validate(&d).is_err());
        d.asleep = false;
        d.id = "1532:00ab@12345678".into();
        assert!(Delete(2).validate(&d).is_err());
    }

    #[test]
    fn fixed_slots_can_switch_but_only_defy_accepts_keymaps() {
        let mut d = device(DeviceKind::Keypad);
        assert!(Create.validate(&d).is_err());
        assert!(Delete(1).validate(&d).is_err());
        assert!(Activate { from: 3, to: 1 }.validate(&d).is_ok());
        let keys = |layer, position| {
            Keys(vec![KeyChange { layer, position, was: KeymapKey::Disabled, key: KeymapKey::Transparent }])
        };
        assert!(keys(1, 0).validate(&d).is_err());
        d.kind = Some(DeviceKind::Keyboard);
        d.layer_codes = vec![vec![0; 80]; 3];
        assert!(keys(1, 0).validate(&d).is_ok());
        assert!(keys(3, 0).validate(&d).is_ok());
        assert!(keys(0, 0).validate(&d).is_err());
        assert!(keys(1, 80).validate(&d).is_err());
        assert!(Keys(vec![]).validate(&d).is_err());
    }
}
