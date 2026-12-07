//! What scripts reach in the app: the HUD, the input service for what they produce outside of a
//! call, and the menu bar for their errors.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError, mpsc};

use neuron_core::Output;
use tauri::{AppHandle, Manager};

use crate::hud::Hud;

/// The last script error, shown in the menu bar until the configuration is reloaded.
#[derive(Default)]
pub struct ScriptErrors(Mutex<Option<String>>);

impl ScriptErrors {
    pub fn last(&self) -> Option<String> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn set(&self, error: Option<String>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = error;
    }
}

/// The modules that failed at the last load, with why: the editor shows each one by its module.
#[derive(Default)]
pub struct ModuleErrors(Mutex<BTreeMap<String, String>>);

impl ModuleErrors {
    pub fn get(&self) -> BTreeMap<String, String> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

pub struct ScriptHost {
    app: AppHandle,
    /// Output produced outside of a call goes to a thread of its own, so the script thread never
    /// waits for the input thread, which may itself be waiting for a script.
    posts: mpsc::Sender<Vec<Output>>,
}

impl ScriptHost {
    pub fn new(app: AppHandle, posts: mpsc::Sender<Vec<Output>>) -> ScriptHost {
        ScriptHost { app, posts }
    }
}

impl neuron_script::Host for ScriptHost {
    fn post(&self, outputs: Vec<Output>) {
        let _ = self.posts.send(outputs);
    }

    fn hud_list(&self, items: Vec<String>, index: usize) {
        self.app.state::<Hud>().list(items, index);
    }

    fn hud_text(&self, text: String) {
        self.app.state::<Hud>().text(text);
    }

    fn hud_hide(&self) {
        self.app.state::<Hud>().hide();
    }

    fn log(&self, line: String) {
        eprintln!("[script] {line}");
    }

    fn error(&self, message: String) {
        eprintln!("[script] {message}");
        self.app.state::<ScriptErrors>().set(Some(message));
        let app = self.app.clone();
        let _ = self.app.run_on_main_thread(move || crate::changed(&app));
    }

    fn set_profile(&self, id: String) {
        // On the main thread, after the call: switching profile reloads the modules.
        let app = self.app.clone();
        let _ = self.app.run_on_main_thread(move || crate::act(&app, crate::Request::Select(id)));
    }

    fn loaded(&self, failed: Vec<(String, String)>) {
        *self.app.state::<ModuleErrors>().0.lock().unwrap_or_else(PoisonError::into_inner) =
            failed.into_iter().collect();
        let app = self.app.clone();
        let _ = self.app.run_on_main_thread(move || crate::changed(&app));
    }
}
