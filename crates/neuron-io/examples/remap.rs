//! Routes every key and button through a profile until Enter is pressed:
//! `cargo run -p neuron-io --example remap -- crates/neuron-io/examples/hypershift.json [--all]`
//!
//! Prints the devices it sees and what Neuron changes; `--all` also prints the events that go
//! through unchanged. The terminal running it needs the Accessibility permission.

#[cfg(target_os = "macos")]
fn main() {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Mutex;

    use neuron_core::{DeviceId, Output, Profile};
    use neuron_io::input::{InputService, Observer, secure_input_enabled};

    let mut path = None;
    let mut all = false;
    for arg in std::env::args().skip(1) {
        if arg == "--all" {
            all = true;
        } else {
            path = Some(arg);
        }
    }
    let Some(path) = path else {
        eprintln!("usage: remap <profile.json> [--all]");
        std::process::exit(2);
    };
    let profile: Profile = match std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|text| serde_json::from_str(&text).map_err(|e| e.to_string()))
    {
        Ok(profile) => profile,
        Err(e) => {
            eprintln!("{path}: {e}");
            std::process::exit(2);
        }
    };
    for problem in profile.problems() {
        eprintln!("warning: {problem:?}");
    }
    let name = profile.name.clone();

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
        println!("{device} {}{arrow} → {outputs}{layer}", trace.input);
    });

    let service = match InputService::start(profile, models, Some(observer)) {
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
