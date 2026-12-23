//! Routes every key and button through a profile, and optionally a shortcut list, until Enter is
//! pressed:
//! `cargo run -p neuron-io --example remap -- crates/neuron-io/examples/hypershift.json
//! [--shortcuts shortcuts.json] [--all]`
//!
//! Prints the devices it sees and what Neuron changes; `--all` also prints the events that go
//! through unchanged. The profile's id is its file name. The terminal running it needs the
//! Accessibility permission.

#[cfg(target_os = "macos")]
fn main() {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Mutex;

    use neuron_core::{DeviceId, Output, Shortcuts};
    use neuron_io::config::parse_profile;
    use neuron_io::input::{Hooks, InputService, Observer, secure_input_enabled};

    fn read<T: serde::de::DeserializeOwned>(path: &str) -> T {
        let parsed = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|text| serde_json::from_str(&text).map_err(|e| e.to_string()));
        parsed.unwrap_or_else(|e| {
            eprintln!("{path}: {e}");
            std::process::exit(2);
        })
    }

    let mut path = None;
    let mut shortcuts_path = None;
    let mut all = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--all" => all = true,
            "--shortcuts" => shortcuts_path = args.next(),
            _ => path = Some(arg),
        }
    }
    let Some(path) = path else {
        eprintln!("usage: remap <profile.json> [--shortcuts <shortcuts.json>] [--all]");
        std::process::exit(2);
    };
    // Written by this version or an earlier one, as the app reads it.
    let profile = std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|text| parse_profile(&text));
    let profile = profile.unwrap_or_else(|e| {
        eprintln!("{path}: {e}");
        std::process::exit(2);
    });
    for problem in profile.problems() {
        eprintln!("warning: {problem:?}");
    }
    let shortcuts: Shortcuts = shortcuts_path.as_deref().map(read).unwrap_or_default();
    for problem in shortcuts.problems() {
        eprintln!("warning: {problem:?}");
    }
    let name = profile.name.clone();
    let id = std::path::Path::new(&path).file_stem().and_then(|s| s.to_str()).unwrap_or("profile").to_string();

    let models = neuron_devices::models::builtin();
    let names: BTreeMap<DeviceId, String> = models.iter().map(|(id, model)| (id.clone(), model.name.clone())).collect();
    let seen = Mutex::new(BTreeSet::new());
    let describe = |output: &Output| match output {
        Output::KeyDown(key) => format!("{key}↓"),
        Output::KeyRepeat(key) => format!("{key}↻"),
        Output::KeyUp(key) => format!("{key}↑"),
        Output::MediaDown(media) => format!("{media:?}↓"),
        Output::MediaRepeat(media) => format!("{media:?}↻"),
        Output::MediaUp(media) => format!("{media:?}↑"),
        Output::ButtonDown(button) => format!("button {button}↓"),
        Output::ButtonUp(button) => format!("button {button}↑"),
        Output::Scroll(direction) => format!("scroll {}", direction.name()),
        Output::Text(text) => format!("“{text}”"),
        Output::Script(call) => format!("script {}", call.code),
        Output::Profile(id) => format!("profile {id}"),
        Output::Device { device, command } => format!("{command:?} on {device}"),
        Output::DeviceRelease { device, command } => format!("{command:?} released on {device}"),
    };
    let observer: Observer = Box::new(move |trace| {
        let device = trace.device.as_ref().map_or("(no known device)".to_string(), |id| id.to_string());
        if let Some(id) = &trace.device
            && seen.lock().unwrap().insert(id.clone())
        {
            let model = names.get(id).map_or("no model".to_string(), |name| format!("model: {name}"));
            println!("new device {id} ({model})");
        }
        if !all && trace.outputs.is_none() && !trace.layer_changed {
            return;
        }
        let arrow = if trace.pressed { "↓" } else { "↑" };
        let outputs = match &trace.outputs {
            None => "unchanged".to_string(),
            Some(outputs) if outputs.is_empty() => "nothing".to_string(),
            Some(outputs) => outputs.iter().map(describe).collect::<Vec<_>>().join(" "),
        };
        let layer = if trace.layer_changed {
            format!("   [layer: {}]", trace.layer.as_ref().map_or("?".to_string(), |l| l.to_string()))
        } else {
            String::new()
        };
        // The signal too when a model names the input, which helps write or check a model.
        let input = trace.input.to_string();
        let signal = trace.signal.to_string();
        let input = if input == signal { input } else { format!("{input} ({signal})") };
        println!("{device} {input}{arrow} → {outputs}{layer}");
    });

    // Interrupted, the example puts Caps Lock back the next time it runs.
    let caps_lock = std::env::temp_dir().join("neuron-remap-caps-lock.json");
    let hooks = Hooks { observer: Some(observer), ..Hooks::default() };
    let service = match InputService::start((id, profile), Default::default(), shortcuts, models, caps_lock, hooks) {
        Ok(service) => service,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    println!("Routing input through \"{name}\". Press Enter to stop.");
    if secure_input_enabled() {
        println!(
            "warning: secure keyboard entry is on (password field, terminal option…): keys are hidden from Neuron"
        );
    }
    let _ = std::io::stdin().read_line(&mut String::new());
    drop(service);
    println!("Stopped: every key is back to normal.");
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("input routing is only implemented on macOS for now");
}
