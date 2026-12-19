//! One physical layout. The selected native context determines the signals seen by Neuron.
use neuron_core::{
    Action, DeviceCommand, DeviceId, DpiStep, InputId, Key, Layer, LayerEngine, LayerMode, MediaKey, Output, Profile,
    Signal,
};

pub const MOUSE: &str = "1532:00ab";
pub const KEYBOARD: &str = "35ef:0010";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Mouse,
    Keyboard,
    MacKeyboard,
    ExternalKeyboard,
    Naga,
    Tartarus,
    TartarusV2,
    Other,
}

impl Device {
    pub fn is_mouse(self) -> bool {
        matches!(self, Self::Mouse | Self::Naga)
    }
    pub fn standard_keyboard(self) -> bool {
        matches!(self, Self::MacKeyboard | Self::ExternalKeyboard)
    }
    pub fn neuron_only(self) -> bool {
        self == Self::Tartarus || self.standard_keyboard()
    }
    pub fn list_only(self) -> bool {
        self == Self::Other
    }
    pub fn from_connection(id: &str) -> Self {
        match id {
            neuron_io::units::BUILT_IN_KEYBOARD => Self::MacKeyboard,
            MOUSE | "1532:00aa" | "068e:00ac" => Self::Mouse,
            KEYBOARD | "35ef:0012" => Self::Keyboard,
            "1532:00e8" => Self::Naga,
            "1532:0244" => Self::Tartarus,
            "1532:02eb" => Self::TartarusV2,
            _ => Self::Other,
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Mouse => MOUSE,
            Self::Keyboard => KEYBOARD,
            Self::MacKeyboard => neuron_io::units::BUILT_IN_KEYBOARD,
            Self::Naga => "1532:00e8",
            Self::Tartarus => "1532:0244",
            Self::TartarusV2 => "1532:02eb",
            Self::Other | Self::ExternalKeyboard => unreachable!("only simulated devices have a sample ID"),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Mouse => "Basilisk V3 Pro",
            Self::Keyboard => "Defy",
            Self::MacKeyboard => "Clavier intégré",
            Self::ExternalKeyboard => "Clavier externe",
            Self::Naga => "Naga V3 Pro",
            Self::Tartarus => "Tartarus Pro",
            Self::TartarusV2 => "Tartarus V2 Pro",
            Self::Other => unreachable!("only simulated devices have a sample name"),
        }
    }
}

#[derive(Clone)]
pub struct Control {
    pub id: InputId,
    pub name: String,
    pub signal: Option<Signal>,
    pub native: String,
    pub position: usize,
}

pub fn control_name(input: &neuron_core::InputDef) -> String {
    match input.id.0.as_str() {
        "left_click" => "Clic gauche",
        "right_click" => "Clic droit",
        "wheel_click" => "Clic molette",
        "wheel_up" => "Molette haut",
        "wheel_down" => "Molette bas",
        "tilt_left" => "Inclinaison G.",
        "tilt_right" => "Inclinaison D.",
        "scroll_mode" => "Défilement",
        "dpi_cycle" => "Bouton DPI",
        "trigger" => "Gâchette",
        "forward" => "Suivant",
        "back" => "Précédent",
        "below_wheel" => "Sous la molette",
        "dpi" => "Bouton DPI",
        "ring_click" => "Annulaire",
        "profile_button" => "Profil (dessous)",
        "thumb_key" => "Pouce",
        "stick_click" => "Clic du stick",
        "stick_up_left" => "Haut gauche",
        "stick_up_right" => "Haut droite",
        "stick_down_left" => "Bas gauche",
        "stick_down_right" => "Bas droite",
        "stick_up" | "dpad_up" => "Haut",
        "stick_down" | "dpad_down" => "Bas",
        "stick_left" | "dpad_left" => "Gauche",
        "stick_right" | "dpad_right" => "Droite",
        "hypershift" => "Hypershift",
        "profile_cycle" => "Profil suivant",
        "keymap_cycle" => "Disposition suivante",
        id if id.starts_with("key_") => return format!("Touche {}", &id[4..]),
        id if id.starts_with("side_") => return format!("Pavé 12 · {}", &id[5..]),
        "plate2_1" => "Précédent",
        "plate2_2" => "Suivant",
        id if id.starts_with("plate") => return format!("Pavé {}", id.trim_start_matches("plate").replace('_', " · ")),
        _ => &input.label,
    }
    .to_owned()
}

pub fn mouse() -> Vec<Control> {
    let model = neuron_devices::models::builtin().into_iter().find(|(id, _)| id.0 == MOUSE).unwrap().1;
    model
        .inputs
        .into_iter()
        .filter_map(|input| {
            let signal = input.signal?;
            let name = control_name(&input);
            let native = if let Signal::Key(key) = signal { key_label(key) } else { name.clone() };
            Some(Control { id: input.id, name, signal: Some(signal), native, position: input.button.unwrap() as usize })
        })
        .collect()
}

// A sample set of distinct HID signals at the 70 physical positions of a Defy.
pub fn keyboard() -> Vec<Control> {
    use neuron_devices::defy::{KEYS_PER_LAYER, is_key};
    let names = "escape 1 2 3 4 5 grave minus 6 7 8 9 0 backspace
        tab q w e r t left_bracket right_bracket y u i o p backslash
        caps_lock a s d f g home end h j k l semicolon quote
        left_shift z x c v b n m comma period slash right_shift
        left_control left_alt left_gui space f1 f2 left down up right f3 f4 enter right_gui right_alt right_control";
    let mut keys = names.split_whitespace();
    (0..KEYS_PER_LAYER)
        .filter(|&p| is_key(p))
        .map(|position| {
            let k = Key::from_name(keys.next().unwrap()).unwrap();
            let signal = Signal::Key(k);
            Control { id: signal.into(), signal: Some(signal), name: key_label(k), native: key_label(k), position }
        })
        .collect()
}

pub fn key_label(key: Key) -> String {
    let Some(name) = key.name() else { return key.to_string() };
    match name {
        "left_shift" => "⇧",
        "right_shift" => "⇧ D",
        "left_alt" => "⌥",
        "right_alt" => "⌥ D",
        "left_gui" => "⌘",
        "right_gui" => "⌘ D",
        "left_control" => "⌃",
        "right_control" => "⌃ D",
        "enter" => "↩",
        "escape" => "Esc",
        "tab" => "⇥",
        "space" => "Espace",
        "caps_lock" => "⇪",
        "left" => "←",
        "right" => "→",
        "up" => "↑",
        "down" => "↓",
        "backspace" => "⌫",
        "left_bracket" => "[",
        "right_bracket" => "]",
        "minus" => "−",
        "equal" => "=",
        "slash" => "/",
        "backslash" => "＼",
        "semicolon" => ";",
        "quote" => "'",
        "comma" => ",",
        "period" => ".",
        "grave" => "`",
        "home" => "↖",
        "end" => "↘",
        "delete" => "⌦",
        "page_up" => "⇞",
        "page_down" => "⇟",
        other => return other.to_uppercase(),
    }
    .to_string()
}

pub fn button_name(n: u8) -> String {
    match n {
        1 => "Clic gauche",
        2 => "Clic droit",
        3 => "Clic molette",
        4 => "Précédent",
        5 => "Suivant",
        9 => "Molette haut",
        10 => "Molette bas",
        104 => "Défiler à gauche",
        105 => "Défiler à droite",
        _ => return format!("Bouton {n}"),
    }
    .into()
}

pub fn media_label(media: MediaKey) -> &'static str {
    match media {
        MediaKey::PlayPause => "Lecture / pause",
        MediaKey::NextTrack => "Suivant",
        MediaKey::PreviousTrack => "Précédent",
        MediaKey::VolumeUp => "Volume +",
        MediaKey::VolumeDown => "Volume −",
        MediaKey::Mute => "Muet",
        MediaKey::BrightnessDown => "Luminosité −",
        MediaKey::BrightnessUp => "Luminosité +",
    }
}

pub fn text_preview(text: &str) -> String {
    let mut chars = text.chars();
    let mut preview = chars.by_ref().take(24).collect::<String>().replace('\n', "↵").replace('\t', "⇥");
    if chars.next().is_some() {
        preview.push('…');
    }
    preview
}

// Prefer an explicit comment title or a simple function name. Keep arguments
// and arbitrary JavaScript out of diagrams and the simulation trace.
pub fn script_title(code: &str) -> Option<String> {
    let line = code.trim_start().lines().next()?;
    if let Some(title) = line.strip_prefix("//").map(str::trim).filter(|s| !s.is_empty()) {
        return Some(text_preview(title));
    }
    let name = line.split_once('(')?.0.trim();
    (!matches!(name, "" | "if" | "while" | "switch" | "for" | "return" | "function")
        && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '$')))
    .then(|| text_preview(name))
}

fn pad_label(action: neuron_core::TartarusAction) -> String {
    use neuron_core::{LocalStick, StickSetting as Setting, TartarusAction::*};
    match action {
        NextProfile => "Profil suivant",
        PreviousProfile => "Profil précédent",
        Keymap { number } => return format!("Disposition {number}"),
        NextKeymap => "Disposition suivante",
        PreviousKeymap => "Disposition précédente",
        Stick { setting, .. } => match setting {
            Setting::Analog => "Analogique pur",
            Setting::FourWay => "4 directions",
            Setting::EightWay => "8 directions",
            Setting::CycleMode => "Mode suivant",
            Setting::DefaultOrientation => "Orientation par défaut",
            Setting::Rotated => "Orientation pivotée",
            Setting::ToggleOrientation => "Basculer l’orientation",
            Setting::LeftStick => "Stick gauche",
            Setting::RightStick => "Stick droit",
            Setting::ToggleSide => "Basculer gauche/droite",
        },
        Local { setting } => match setting {
            LocalStick::Neuron => "Sortie Neuron",
            LocalStick::Gamepad => "Sortie manette",
            LocalStick::Both => "Sortie Neuron + manette",
            LocalStick::CycleRoute => "Sortie suivante",
            LocalStick::NoTurn => "Sans rotation",
            LocalStick::Left => "Rotation 90° à gauche",
            LocalStick::Right => "Rotation 90° à droite",
            LocalStick::Half => "Rotation 180°",
            LocalStick::CycleTurn => "Rotation suivante",
        },
    }
    .into()
}

pub fn command_legend(command: DeviceCommand) -> String {
    match command {
        DeviceCommand::Tartarus { action } => pad_label(action),
        DeviceCommand::Dpi { step: DpiStep::Up } => "DPI+".into(),
        DeviceCommand::Dpi { step: DpiStep::Down } => "DPI−".into(),
        DeviceCommand::Dpi { step: DpiStep::Cycle } => "DPI↻".into(),
        DeviceCommand::Wheel { mode } => match mode {
            neuron_core::WheelMode::Tactile => "Crantée",
            neuron_core::WheelMode::FreeSpin => "Libre",
            neuron_core::WheelMode::Toggle => "Molette ↻",
        }
        .into(),
        DeviceCommand::DpiStage { stage } => format!("DPI {stage}"),
        DeviceCommand::DpiHold { dpi } => dpi.to_string(),
        DeviceCommand::Profile { profile } => format!("P{profile}"),
        DeviceCommand::Layer { layer, .. } => format!("C{layer}"),
        DeviceCommand::Macro { number } => format!("M{number}"),
    }
}

fn label(action: &Action, profile: Option<&Profile>) -> String {
    match action {
        Action::Keys { keys } => keys.iter().copied().map(key_label).collect::<Vec<_>>().join(" "),
        Action::Button { button } => button_name(*button),
        Action::Media { media } => media_label(*media).into(),
        Action::Layer { layer, .. } => profile
            .and_then(|p| p.layers.get(p.layer_index(layer)?))
            .map_or_else(|| "Couche inconnue".into(), |l| l.name.clone()),
        Action::Disabled => "Désactivé".into(),
        Action::CombineDirections => "Directions combinées".into(),
        Action::Text { text } => format!("« {} »", text_preview(text)),
        Action::Script { code } => {
            script_title(code).map_or_else(|| "Script".into(), |title| format!("Script · {title}"))
        }
        Action::Scroll { direction } => {
            use neuron_core::Cardinal::*;
            match direction {
                Up => "Défiler vers le haut",
                Down => "Défiler vers le bas",
                Left => "Défiler à gauche",
                Right => "Défiler à droite",
            }
            .into()
        }
        Action::Profile { profile } => format!("Profil · {profile}"),
        Action::Device { command, .. } => command_legend(*command),
    }
}

pub struct Unit {
    pub kind: Device,
    pub name: String,
    pub id: DeviceId,
    pub identified: bool,
    pub switching: neuron_io::config::Switching,
    pub stick_tuning: neuron_io::config::StickTuning,
    pub shared_switching: bool,
    pub native_layer: usize,
    pub last_key: usize,
    pub reading: Option<crate::live::Reading>,
}

pub struct Session {
    pub drafts: crate::native::Drafts,
    pub connected: bool,
    pub profiles: Vec<Profile>,
    // Only on-disk targets are routable. Draft names and indexes can change independently.
    pub saved_profiles: std::collections::BTreeMap<String, String>,
    pub profile: usize,
    pub layer: usize,
    pub units: Vec<Unit>,
    pub device_names: std::collections::BTreeMap<String, String>,
    pub slot: usize,
    pub native: bool,
    pub selected: usize,
    history: Vec<Edit>,
    future: Vec<Edit>,
    engine: Option<LayerEngine>,
    pub held: Option<(DeviceId, InputId, Signal)>,
    test_start: usize,
    pub trace: Option<[String; 4]>,
}

struct Edit {
    profile: usize,
    layer: usize,
    slot: usize,
    selected: usize,
    native_layer: usize,
    slot_number: Option<u8>,
    signal: Signal,
    before: Option<Action>,
    after: Option<Action>,
}

impl Session {
    pub fn new() -> Self {
        let profile = |name: &str, base: Layer| Profile {
            name: name.into(),
            layers: vec![
                base.bind(MOUSE, "key:f19", Action::layer(LayerMode::Hold, "shift")),
                Layer::new("shift", "Shift")
                    .bind(MOUSE, "button:4", Action::Media { media: MediaKey::PlayPause })
                    .bind(MOUSE, "button:5", Action::Media { media: MediaKey::NextTrack })
                    .bind(KEYBOARD, "key:w", Action::keys(&[Key::UP]))
                    .bind(KEYBOARD, "key:a", Action::keys(&[Key::LEFT]))
                    .bind(KEYBOARD, "key:s", Action::keys(&[Key::DOWN]))
                    .bind(KEYBOARD, "key:d", Action::keys(&[Key::RIGHT])),
                Layer::new("media", "Média")
                    .bind(MOUSE, "wheel:up", Action::Media { media: MediaKey::VolumeUp })
                    .bind(MOUSE, "wheel:down", Action::Media { media: MediaKey::VolumeDown })
                    .bind(MOUSE, "key:f13", Action::Media { media: MediaKey::Mute }),
            ],
        };
        let base = Layer::new("base", "Base");
        let profiles = vec![
            profile("Bureau", base.clone().bind(MOUSE, "button:4", Action::keys(&[Key(0xe3), Key(0x2f)]))),
            profile(
                "Gaming",
                base.clone()
                    .bind(MOUSE, "button:4", Action::keys(&[Key::LEFT_SHIFT, Key::Q]))
                    .bind(MOUSE, "button:5", Action::keys(&[Key::E]))
                    .bind(MOUSE, "key:f13", Action::keys(&[Key(0x15)]))
                    .bind(MOUSE, "key:f14", Action::keys(&[Key::from_name("m").unwrap()]))
                    .bind(KEYBOARD, "key:space", Action::keys(&[Key::LEFT_SHIFT])),
            ),
            profile(
                "Création",
                base.bind(MOUSE, "button:4", Action::keys(&[Key(0xe3), Key(0x1d)])).bind(
                    MOUSE,
                    "button:5",
                    Action::keys(&[Key(0xe3), Key::LEFT_SHIFT, Key(0x1d)]),
                ),
            ),
        ];
        let units = vec![crate::demo::unit(Device::Mouse), crate::demo::unit(Device::Keyboard)];
        Self {
            drafts: Default::default(),
            connected: false,
            saved_profiles: profiles.iter().map(|p| (p.name.clone(), p.name.clone())).collect(),
            profiles,
            profile: 1,
            layer: 0,
            slot: 0,
            selected: units[0].last_key,
            units,
            device_names: Default::default(),
            native: false,
            history: vec![],
            future: vec![],
            engine: None,
            held: None,
            test_start: 0,
            trace: None,
        }
    }

    pub fn profile(&self) -> &Profile {
        &self.profiles[self.profile]
    }
    pub fn controls(&self) -> &[Control] {
        let Some(unit) = self.units.get(self.slot) else { return &[] };
        let Some(read) = &unit.reading else { return &[] };
        if read.layers().is_empty() {
            return &read.base;
        }
        read.layers().get(unit.native_layer).map_or(&[], |(_, controls)| controls)
    }
    pub fn control(&self) -> &Control {
        &self.controls()[self.selected]
    }
    pub fn input(&self, index: usize, layer: usize) -> Option<InputId> {
        self.signal_input(self.signal(index)?, layer)
    }
    fn signal_input(&self, signal: Signal, layer: usize) -> Option<InputId> {
        Some(self.profiles.get(self.profile)?.binding_input(layer, &self.unit().id, signal, self.legacy_input(signal)))
    }
    fn legacy_input(&self, signal: Signal) -> Option<&InputId> {
        self.unit()
            .reading
            .as_ref()
            .filter(|_| self.unit().kind != Device::Keyboard && !self.unit().kind.standard_keyboard())
            .and_then(|r| r.base.iter().find(|c| c.signal == Some(signal)).map(|c| &c.id))
    }
    pub fn resolve(&self, index: usize, layer: usize) -> Option<(usize, &Action)> {
        self.profiles.get(self.profile)?.lookup(layer, &self.unit().id, &self.input(index, layer)?)
    }
    pub fn action_label(&self, action: &Action) -> String {
        if let Action::Profile { profile } = action {
            return self
                .saved_profiles
                .get(profile)
                .map_or_else(|| format!("Profil introuvable · {profile}"), |name| format!("Profil · {name}"));
        }
        if let Action::Device { device, command } = action {
            let unit = self.units.iter().find(|u| &u.id == device);
            let name = unit.map_or("Appareil déconnecté", |u| u.name.as_str());
            let reading = unit.and_then(|u| u.reading.as_ref());
            let command = match *command {
                DeviceCommand::Tartarus { action } => match action {
                    neuron_core::TartarusAction::Stick { profile, keymap, .. } => {
                        format!("{} · P{profile} · D{keymap}", pad_label(action))
                    }
                    _ => pad_label(action),
                },
                DeviceCommand::Profile { profile } => reading
                    .and_then(|r| r.razer.as_ref())
                    .and_then(|p| p.slots.iter().find(|s| s.number == profile))
                    .map_or_else(|| format!("Profil {profile}"), |s| s.name.clone()),
                DeviceCommand::Layer { layer, mode } => {
                    let verb = match mode {
                        LayerMode::Hold => "Maintenir",
                        LayerMode::Toggle => "Basculer",
                        LayerMode::MoveTo => "Aller à",
                        LayerMode::OneShot => "Une fois",
                    };
                    let title = reading
                        .and_then(|r| r.layers.get(usize::from(layer.checked_sub(1)?)))
                        .map_or_else(|| format!("Couche {layer}"), |(name, _)| name.clone());
                    format!("{verb} · {title}")
                }
                DeviceCommand::Macro { number } => format!("Macro {number}"),
                DeviceCommand::Wheel { mode } => match mode {
                    neuron_core::WheelMode::Tactile => "Molette crantée",
                    neuron_core::WheelMode::FreeSpin => "Roue libre",
                    neuron_core::WheelMode::Toggle => "Basculer le mode de la molette",
                }
                .into(),
                DeviceCommand::DpiStage { stage } => format!("Palier DPI {stage}"),
                DeviceCommand::DpiHold { dpi } => format!("Maintenir {dpi} DPI"),
                DeviceCommand::Dpi { step: DpiStep::Cycle } => "Cycle DPI".into(),
                DeviceCommand::Dpi { .. } => command_legend(*command),
            };
            return format!("{command} · {name}");
        }
        label(action, self.profiles.get(self.profile))
    }
    pub fn display(&self, index: usize, layer: usize) -> String {
        self.binding_label(index, layer, self.resolve(index, layer))
    }

    pub fn inherited_label(&self, index: usize) -> String {
        // Only the corner is inherited. Its two axes still use the current layer.
        let lower = self.layer.checked_sub(1).and_then(|layer| self.resolve(index, layer));
        self.binding_label(index, self.layer, lower)
    }

    fn binding_label(&self, index: usize, layer: usize, binding: Option<(usize, &Action)>) -> String {
        match binding {
            None | Some((_, Action::CombineDirections)) => self.default_label(index, layer),
            Some((_, action)) => self.action_label(action),
        }
    }

    pub fn default_label(&self, index: usize, layer: usize) -> String {
        let Some(Signal::StickDiagonal(d)) = self.signal(index) else { return self.native_label(index) };
        d.axes().map(|axis| self.axis_label(axis, layer)).join(" + ")
    }

    fn axis_label(&self, axis: neuron_core::Cardinal, layer: usize) -> String {
        let signal = Signal::Stick(axis);
        self.signal_input(signal, layer)
            .and_then(|input| self.profile().lookup(layer, &self.unit().id, &input))
            .map_or_else(|| crate::live::signal_name(signal), |(_, a)| self.action_label(a))
    }
    pub fn unit(&self) -> &Unit {
        &self.units[self.slot]
    }

    pub fn select_slot(&mut self, slot: usize) {
        self.units[self.slot].last_key = self.selected;
        self.slot = slot;
        if self.unit().kind.neuron_only() {
            self.native = false;
        }
        self.selected = self.unit().last_key;
    }

    pub fn select_profile(&mut self, index: usize) {
        if index != self.profile {
            self.profile = index;
            self.layer = 0;
            self.test_mode(self.engine.is_some());
        }
    }

    pub fn expand_demo(&mut self) {
        for name in [
            "Photo",
            "Montage",
            "Musique",
            "Dessin",
            "Développement",
            "Écriture",
            "Streaming",
            "Lecture",
            "Tableur",
            "Navigation",
            "Présentation",
            "Voyage",
        ] {
            let mut profile = self.profiles[0].clone();
            profile.name = name.into();
            // Exercise both a medium row that fits on wide screens and a long layer menu.
            let extra: &[&str] = match name {
                "Photo" => &["Retouche", "Export"],
                "Montage" => &[
                    "Découpe",
                    "Lecture",
                    "Transitions",
                    "Audio",
                    "Titres",
                    "Effets",
                    "Étalonnage",
                    "Mixage",
                    "Export",
                ],
                _ => &[],
            };
            for (i, title) in extra.iter().enumerate() {
                profile.layers.push(Layer::new(&format!("extra-{i}"), title));
            }
            self.saved_profiles.insert(name.into(), name.into());
            self.profiles.push(profile);
        }
        for i in 2..15 {
            let kind = match i {
                2 => Device::Naga,
                _ if i % 2 == 0 => Device::Mouse,
                _ => Device::Keyboard,
            };
            let mut unit = crate::demo::unit(kind);
            unit.name = format!("Poste {} · {}", i / 2 + 1, kind.name());
            unit.id = DeviceId(format!("demo-{i}"));
            // Resetting a demo name should also restore its station number.
            unit.reading.as_mut().unwrap().model = unit.name.clone();
            for profile in &mut self.profiles {
                for layer in &mut profile.layers {
                    if let Some(actions) = layer.devices.get(&kind.id().into()).cloned() {
                        layer.devices.insert(unit.id.clone(), actions);
                    }
                }
            }
            self.units.push(unit);
        }
    }

    pub fn can_edit(&self) -> bool {
        self.can_configure_neuron() && self.signal(self.selected).is_some()
    }

    pub(super) fn can_configure_neuron(&self) -> bool {
        !self.native
            && self.engine.is_none()
            && !self.profiles.is_empty()
            && self.device_ready()
            && self.native_profiles().is_none_or(|p| p.shown().state == crate::razer::Load::Ready)
    }

    pub fn can_undo(&self, redo: bool) -> bool {
        !(if redo { &self.future } else { &self.history }).is_empty()
    }
    #[cfg(any(test, feature = "snapshots"))]
    pub fn edit(&mut self, after: Option<Action>) {
        if self.can_edit() {
            self.edit_signal(self.signal(self.selected).unwrap(), after);
        }
    }
    pub(super) fn edit_signal(&mut self, signal: Signal, after: Option<Action>) {
        let input = self.signal_input(signal, self.layer).unwrap();
        let before = self
            .profile()
            .lookup(self.layer, &self.unit().id, &input)
            .filter(|(l, _)| *l == self.layer)
            .map(|(_, a)| a.clone());
        if before == after {
            return;
        }
        self.history.push(Edit {
            profile: self.profile,
            layer: self.layer,
            slot: self.slot,
            selected: self.selected,
            native_layer: self.unit().native_layer,
            slot_number: self.native_number(),
            signal,
            before,
            after: after.clone(),
        });
        self.future.clear();
        self.write(signal, after);
    }
    pub(super) fn write(&mut self, signal: Signal, action: Option<Action>) {
        // Removing the signal must not expose a shadowed legacy binding in this layer.
        let previous =
            if action.is_none() { self.legacy_input(signal).cloned() } else { self.signal_input(signal, self.layer) };
        self.write_signal(signal, previous, action);
    }
    fn write_signal(&mut self, signal: Signal, previous: Option<InputId>, action: Option<Action>) {
        let key = InputId::from(signal);
        let id = self.unit().id.clone();
        let devices = &mut self.profiles[self.profile].layers[self.layer].devices;
        // Replace a legacy key only when this specific binding is edited.
        if let Some(previous) = previous
            && previous != key
            && let Some(bindings) = devices.get_mut(&id)
        {
            bindings.remove(&previous);
        }
        if let Some(action) = action {
            devices.entry(id).or_default().insert(key, action);
        } else if let Some(bindings) = devices.get_mut(&id) {
            bindings.remove(&key);
            if bindings.is_empty() {
                devices.remove(&id);
            }
        }
    }
    pub fn undo(&mut self, redo: bool) {
        if self.native || self.engine.is_some() {
            return;
        }
        let Some(e) = (if redo { &mut self.future } else { &mut self.history }).pop() else { return };
        self.select_profile(e.profile);
        self.layer = e.layer;
        self.select_slot(e.slot);
        self.selected = e.selected;
        self.preview_layer(e.native_layer);
        if let Some(p) = self.units[e.slot].reading.as_mut().and_then(|r| r.razer.as_mut())
            && let Some(i) = p.slots.iter().position(|v| Some(v.number) == e.slot_number)
        {
            p.selected = i;
        }
        // The native draft may have changed what the same button sends since the edit.
        self.write_signal(e.signal, None, if redo { e.after.clone() } else { e.before.clone() });
        if redo { self.history.push(e) } else { self.future.push(e) }
    }

    pub fn test_mode(&mut self, on: bool) {
        if on {
            self.native = false;
        }
        if !on && self.engine.is_some() {
            self.layer = self.test_start;
        }
        self.test_start = self.layer;
        self.held = None;
        self.engine = on.then(|| {
            let mut e = LayerEngine::new(self.profile().clone());
            e.move_to(&self.profile().layers[self.layer].id);
            e
        });
        self.trace = None;
    }
    pub fn release_test(&mut self) {
        if let Some((device, input, _)) = self.held.take()
            && let Some(engine) = &mut self.engine
        {
            engine.release(&device, &input);
            self.layer = engine.current_layer();
            self.trace = None;
        }
    }

    // Like the router, resolve a dedicated corner after releasing this stick's
    // previous motion. An unassigned corner can keep a shared axis held.
    fn test_motion_layer(&mut self, index: usize, signal: Signal) -> usize {
        let Some((device, input, held @ (Signal::Stick(_) | Signal::StickDiagonal(_)))) = &self.held else {
            return self.layer;
        };
        if device != &self.unit().id || !matches!(signal, Signal::Stick(_) | Signal::StickDiagonal(_)) {
            return self.layer;
        }
        let layer = self.engine.as_ref().unwrap().layer_without(|d, i| d == device && i == input);
        if let (Signal::StickDiagonal(diagonal), Signal::Stick(axis)) = (signal, held)
            && diagonal.axes().contains(axis)
            && Action::combines_directions(self.resolve(index, layer).map(|(_, a)| a))
        {
            return layer;
        }
        self.release_test();
        self.layer
    }

    pub fn select(&mut self, index: usize) {
        self.selected = index;
        if self.engine.is_none() {
            return;
        }
        let device = self.unit().id.clone();
        let Some(signal) = self.signal(index) else {
            self.trace = Some([self.control().name.clone(), String::new(), String::new(), self.native_label(index)]);
            return;
        };
        if self.held.as_ref().is_some_and(|(id, _, held)| *id == device && *held == signal) {
            self.release_test();
            return;
        }
        let inactive = matches!(signal, Signal::StickDiagonal(_)) && self.stick_cardinal_only();
        let layer = if inactive { self.layer } else { self.test_motion_layer(index, signal) };
        let c = self.control();
        if let Signal::StickDiagonal(d) = signal
            && (inactive || Action::combines_directions(self.resolve(index, layer).map(|(_, a)| a)))
        {
            let mut trace = [
                format!("{} · {}", self.unit().name, c.name),
                Signal::StickDiagonal(d).to_string(),
                self.profile().layers[self.layer].name.clone(),
                "Diagonales désactivées".into(),
            ];
            if !inactive {
                let mut pressed = Vec::new();
                // The first direction can switch layers for the second. Leave
                // any input already held in Tester alone when ending this tap.
                trace[3] = d
                    .axes()
                    .map(|axis| {
                        let label = self.axis_label(axis, self.layer);
                        let input = self.signal_input(Signal::Stick(axis), self.layer).unwrap();
                        let engine = self.engine.as_mut().unwrap();
                        if !engine.is_pressed(&device, &input) {
                            engine.press(&device, &input);
                            self.layer = engine.current_layer();
                            pressed.push(input);
                        }
                        label
                    })
                    .join(" + ");
                let engine = self.engine.as_mut().unwrap();
                for input in pressed {
                    engine.release(&device, &input);
                }
                self.layer = engine.current_layer();
            }
            self.trace = Some(trace);
            return;
        }
        let input = self.signal_input(signal, self.layer).unwrap();
        let hold = !matches!(signal, Signal::Wheel(_))
            && match self.resolve(index, self.layer) {
                Some((_, Action::Layer { mode: LayerMode::Hold, .. })) => true,
                Some((_, Action::Device { command, .. })) => command.held(),
                _ => false,
            };
        if hold && self.held.is_some() {
            return;
        }
        let mut trace = [
            format!("{} · {}", self.unit().name, c.name),
            signal.to_string(),
            self.profile().layers[self.layer].name.clone(),
            self.native_label(index),
        ];
        let engine = self.engine.as_mut().unwrap();
        let press = engine.press(&device, &input);
        if hold {
            self.held = Some((device, input, signal));
        } else {
            engine.release(&device, &input);
        }
        self.layer = engine.current_layer();
        // Report the engine's reaction, including the direction of a toggle.
        trace[3] = if press.pass_through {
            format!("{} · origine", trace[3])
        } else if press.layer_changed {
            format!("→ {}", self.profile().layers[self.layer].name)
        } else if press.outputs.is_empty() {
            if matches!(self.resolve(index, self.layer), Some((_, Action::Disabled))) {
                "Désactivé".into()
            } else {
                "Aucun changement".into()
            }
        } else {
            press
                .outputs
                .into_iter()
                .map(|output| match output {
                    Output::Text(text) => self.action_label(&Action::Text { text }),
                    Output::Device { device, command } => self.action_label(&Action::Device { device, command }),
                    Output::Script(call) => self.action_label(&Action::Script { code: call.code }),
                    Output::Profile(profile) => self.action_label(&Action::Profile { profile }),
                    Output::KeyDown(k) => key_label(k),
                    Output::ButtonDown(button) => label(&Action::Button { button }, Some(self.profile())),
                    Output::MediaDown(media) => label(&Action::Media { media }, Some(self.profile())),
                    _ => "Autre sortie".into(),
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        self.trace = Some(trace);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn simulated_devices_have_distinct_inputs() {
        for (controls, n) in [(mouse(), 12), (keyboard(), 70)] {
            let ids: std::collections::BTreeSet<_> = controls.iter().map(|c| &c.id).collect();
            assert_eq!(ids.len(), n);
        }
    }
    #[test]
    fn clearing_a_signal_does_not_restore_a_shadowed_legacy_action() {
        let mut s = Session::new();
        s.layer = 0;
        let signal = s.signal(s.selected).unwrap();
        let old = s.legacy_input(signal).unwrap().clone();
        let id = s.unit().id.clone();
        let keys = s.profiles[s.profile].layers[0].devices.entry(id).or_default();
        keys.insert(old, Action::Disabled);
        keys.insert(signal.into(), Action::keys(&[Key::A]));
        s.write(s.signal(s.selected).unwrap(), None);
        assert!(s.resolve(s.selected, 0).is_none());
    }
    #[test]
    fn history_recovers_selection_and_inheritance() {
        let mut s = Session::new();
        s.layer = 2;
        assert_eq!(s.resolve(s.selected, 2).unwrap().0, 1);
        s.edit(Some(Action::Disabled));
        s.select_slot(1);
        s.profile = 2;
        s.undo(false);
        assert_eq!(s.control().id.0, "back");
        assert_eq!(s.resolve(s.selected, 2).unwrap().0, 1);
        s.undo(true);
        assert_eq!(s.display(s.selected, 2), "Désactivé");
        s.edit(None);
        assert_eq!(s.resolve(s.selected, 2).unwrap().0, 1);
    }
    #[test]
    fn tester_releases_stick_motion_for_a_dedicated_corner_but_keeps_click_and_shared_axis() {
        let mut s = Session::new();
        let mut inv = crate::snapshots::reading(&["1532:02eb"]);
        s.units[0] = crate::live::read_unit(inv.devices.remove(0), None, &inv.units);
        let pad = "1532:02eb";
        s.profiles[s.profile].layers = vec![
            Layer::new("base", "Base")
                .bind(pad, "stick:up", Action::layer(LayerMode::Hold, "game"))
                .bind(pad, "stick:click", Action::layer(LayerMode::Hold, "game"))
                .bind(pad, "stick:up_right", Action::keys(&[Key::E])),
            Layer::new("game", "Game")
                .bind(pad, "stick:up_right", Action::keys(&[Key::D]))
                .bind(pad, "stick:up_left", Action::Disabled)
                .bind(pad, "stick:left", Action::keys(&[Key::A])),
        ];
        let select = |s: &mut Session, id: &str| {
            let i = s.controls().iter().position(|c| c.id.0 == id).unwrap();
            s.select(i);
        };
        s.test_mode(true);
        select(&mut s, "stick_up");
        assert_eq!(s.layer, 1);
        select(&mut s, "stick_up_left");
        assert!(s.trace.as_ref().unwrap()[3].ends_with(" + A"));
        assert_eq!(s.layer, 1);
        select(&mut s, "stick_up_right");
        assert_eq!(s.trace.as_ref().unwrap()[3], "E");
        assert_eq!(s.layer, 0);
        assert!(s.held.is_none());
        select(&mut s, "stick_click");
        select(&mut s, "stick_up_right");
        assert_eq!(s.trace.as_ref().unwrap()[3], "D");
        assert_eq!(s.layer, 1);
        select(&mut s, "stick_click");
        assert_eq!(s.layer, 0);
    }

    #[test]
    fn test_layer_crosses_devices_without_changing_bindings() {
        let mut s = Session::new();
        let original = s.profile().clone();
        s.test_mode(true);
        s.select(s.controls().iter().position(|c| c.id.0 == "trigger").unwrap());
        s.select_slot(1);
        s.select(s.selected);
        assert_eq!(s.layer, 1);
        assert_eq!(s.trace.as_ref().unwrap()[3], "↑");
        s.edit(Some(Action::Disabled));
        assert_eq!(&original, s.profile());
    }
}

#[cfg(test)]
mod signal_tests {
    use super::*;
    use crate::native::Value;
    use neuron_devices::razer::mapping::Action as R;

    #[test]
    fn internal_actions_chords_and_unobservable_keys_do_not_get_bindings() {
        let mut s = Session::new();
        let initial = s.profile().clone();
        for action in [
            R::Dpi { step: 1 },
            R::Hypershift,
            R::Disabled,
            R::Key { modifiers: 1, key: Key::Q },
            R::Key { modifiers: 0, key: Key(0x70) },
        ] {
            s.native = true;
            s.stage(Value::Button(action));
            s.native = false;
            assert!(s.signal(s.selected).is_none());
            assert!(!s.can_edit());
            s.edit(Some(Action::Disabled));
            assert_eq!(s.profile(), &initial);
        }
    }

    #[test]
    fn undo_uses_the_signal_at_edit_time_even_after_native_remapping() {
        let mut s = Session::new();
        let original = s.profile().clone();
        s.edit(Some(Action::Disabled));
        s.native = true;
        s.stage(Value::Button(R::Key { modifiers: 0, key: Key::from_name("f13").unwrap() }));
        s.native = false;
        assert_eq!(s.visible_label(s.selected), "R");
        s.undo(false);
        assert_eq!(s.profile(), &original);
    }

    #[test]
    fn duplicate_defy_keys_share_a_binding_and_different_devices_do_not() {
        let mut s = Session::new();
        s.select_slot(1);
        s.preview_layer(1);
        let copies: Vec<_> = (0..s.controls().len()).filter(|&i| s.signal(i) == Some(Signal::Key(Key::UP))).collect();
        assert_eq!(copies.len(), 2);
        s.selected = copies[0];
        s.edit(Some(Action::Disabled));
        assert_eq!(s.visible_label(copies[1]), "Désactivé");
        s.select_slot(0);
        s.native = true;
        s.stage(Value::Button(R::Key { modifiers: 0, key: Key::UP }));
        s.native = false;
        assert_eq!(s.visible_label(s.selected), "↑");
    }
}
