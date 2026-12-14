//! Module drafts live independently of profile edits and of the running script host.
use super::*;
use editor::Op;

mod console;
mod view;

pub(crate) use console::Console;

const READING: &str = "Lecture des modules…";
const EXAMPLE: &str = r#"export function bonjour(event) {
  neuron.hud.text("Bonjour");
  setTimeout(() => neuron.hud.hide(), 800);
}
"#;

#[derive(Default)]
pub(super) struct Library {
    files: Vec<Document>,
    current: usize,
    previewing: bool,
    initialized: bool,
    pub console: Console,
    pub console_open: bool,
    pub runtime_error: Option<String>,
}

struct Document {
    name: String,
    saved: Option<String>,
    field: Option<Entity<EditorState>>,
    call: Option<Entity<InputState>>,
    check: Option<Result<(), String>>,
}

impl Document {
    fn dirty(&self, cx: &App) -> bool {
        let Some(saved) = &self.saved else { return true };
        self.field.as_ref().is_some_and(|field| field.read(cx).text() != saved.as_str())
    }

    fn new(name: String, saved: Option<String>) -> Self {
        Self { name, saved, field: None, call: None, check: None }
    }
}

// This is an editable starting point, not an export parser.
fn example_call(module: &str, code: &str) -> Option<String> {
    code.lines().find_map(|line| {
        let declaration = line.trim_start().strip_prefix("export ")?;
        let function = declaration.strip_prefix("async ").unwrap_or(declaration).strip_prefix("function ")?;
        let name = function.split_once('(')?.0.trim();
        neuron_script::module_name(name).then(|| format!("{module}.{name}(event)"))
    })
}

impl Library {
    fn active(&self) -> Option<&Document> {
        self.files.get(self.current)
    }

    pub fn call_focused(&self, w: &Window, cx: &App) -> bool {
        self.active().and_then(|d| d.call.as_ref()).is_some_and(|field| field.focus_handle(cx).is_focused(w))
    }

    pub fn demo_names(&self) -> Vec<String> {
        if !self.initialized {
            return vec!["precision".into()];
        }
        self.files.iter().filter(|d| d.saved.is_some()).map(|d| d.name.clone()).collect()
    }

    pub fn dirty(&self, cx: &App) -> bool {
        self.files.iter().any(|d| d.dirty(cx))
    }

    pub fn name(&self) -> &str {
        self.active().map_or("", |d| &d.name)
    }

    pub fn name_error(&self, name: &str) -> Option<&'static str> {
        if !neuron_script::module_name(name) {
            return Some("Commence par une lettre ou _. Utilise uniquement A–Z, a–z, 0–9 et _.");
        }
        if !neuron_script::available_module_name(name) {
            return Some("Ce nom est réservé. Choisis un autre nom.");
        }
        if self.files.iter().any(|d| d.name.eq_ignore_ascii_case(name)) {
            return Some("Ce module existe déjà.");
        }
        None
    }

    // Refresh clean files on entry. Keep each draft and the original it was
    // based on, even if an external editor changed or removed that file.
    fn merge(&mut self, files: Vec<(String, String)>, discard: bool, cx: &App) {
        let selected = self.name().to_owned();
        self.files.retain(|d| {
            let unchanged = files.iter().any(|(name, code)| name == &d.name && d.saved.as_ref() == Some(code));
            !(discard && d.name == selected) && (unchanged || d.dirty(cx))
        });
        for (name, code) in files {
            if !self.files.iter().any(|d| d.name == name) {
                self.files.push(Document::new(name, Some(code)));
            }
        }
        self.files.sort_by(|a, b| a.name.cmp(&b.name));
        self.current = self.files.iter().position(|d| d.name == selected).unwrap_or_default();
        self.initialized = true;
    }
}

impl Studio {
    pub(super) fn refreshing_modules(&self) -> bool {
        self.modules.initialized && self.live.as_ref().is_some_and(|l| l.pending == Some(READING))
    }

    pub(super) fn load_modules(&mut self, discard: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = &mut self.live else {
            if !self.modules.initialized {
                self.modules.merge(
                    vec![("precision".into(), include_str!("../assets/precision.js").into())],
                    false,
                    cx,
                );
            } else if discard && let Some(d) = self.modules.files.get_mut(self.modules.current) {
                if d.saved.is_none() {
                    self.remove_module(w, cx);
                    return;
                }
                d.field = None;
                d.call = None;
                d.check = None;
            }
            self.select_module(self.modules.current, w, cx);
            return;
        };
        let Some(reader) = live.reader.clone() else {
            self.open_op(Op::Error("Le moteur est indisponible.".into()), w, cx);
            return;
        };
        w.focus(&self.focus, cx);
        live.pending = Some(READING);
        let task = cx.background_spawn(async move { reader.script_files() });
        cx.spawn_in(w, async move |view, cx| {
            let result = task.await;
            let _ = view.update_in(cx, |s, w, cx| {
                s.live.as_mut().unwrap().pending = None;
                match result {
                    Ok(files) => {
                        s.modules.merge(files, discard, cx);
                        s.select_module(s.modules.current, w, cx);
                    }
                    Err(e) => s.open_op(Op::Error(e), w, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn select_module(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.modules.current = i;
        let Some(d) = self.modules.files.get_mut(i) else {
            w.focus(&self.focus, cx);
            return;
        };
        let field = d.field.get_or_insert_with(|| {
            let code = d.saved.as_deref().unwrap_or(EXAMPLE).to_owned();
            let field = cx.new(|cx| {
                EditorState::new(w, cx).language("javascript").line_number(true).soft_wrap(true).default_value(code)
            });
            cx.subscribe(&field, |s, field, event, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(d) = s.modules.files.iter_mut().find(|d| d.field.as_ref() == Some(&field))
                {
                    d.check = None;
                    cx.notify();
                }
            })
            .detach();
            field
        });
        field.update(cx, |f, cx| f.focus(w, cx));
        d.call.get_or_insert_with(|| {
            let code = field.read(cx).value();
            let initial = example_call(&d.name, &code).unwrap_or_default();
            cx.new(|cx| InputState::new(w, cx).placeholder("Module seul").default_value(initial))
        });
        cx.notify();
    }

    pub(super) fn preview_module(&mut self, cx: &mut Context<Self>) {
        if self.modules.previewing || self.is_saving() {
            return;
        }
        let Some(d) = self.modules.active() else { return };
        let name = d.name.clone();
        let code = d.field.as_ref().unwrap().read(cx).value().to_string();
        let call = d.call.as_ref().unwrap().read(cx).value().to_string();
        self.modules.previewing = true;
        self.modules.console_open = true;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let (name, result) = cx
                .background_spawn(async move {
                    let result = neuron_script::preview_module(&name, code, &call);
                    (name, result)
                })
                .await;
            let _ = view.update(cx, |s, cx| {
                s.modules.previewing = false;
                s.modules.console.preview(&name, result);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn add_module(&mut self, name: String, w: &mut Window, cx: &mut Context<Self>) {
        self.modules.files.insert(0, Document::new(name, None));
        self.select_module(0, w, cx);
    }

    fn remove_module(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let i = self.modules.current;
        self.modules.files.remove(i);
        self.select_module(i.min(self.modules.files.len().saturating_sub(1)), w, cx);
    }

    pub(super) fn check_module(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.modules.files.get_mut(self.modules.current)
            && let Some(field) = &d.field
        {
            d.check = Some(neuron_script::check_module(&field.read(cx).value()));
            cx.notify();
        }
    }

    pub(super) fn write_module(&mut self, delete: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.is_saving() {
            return;
        }
        let Some(d) = self.modules.active() else { return };
        let code = if delete {
            if d.saved.is_none() {
                return;
            }
            None
        } else {
            if !d.dirty(cx) {
                return;
            }
            let code = d.field.as_ref().unwrap().read(cx).value().to_string();
            if let Err(e) = neuron_script::check_module(&code) {
                self.modules.files[self.modules.current].check = Some(Err(e));
                cx.notify();
                return;
            }
            Some(code)
        };
        let Some(live) = &mut self.live else {
            self.finish_module(code, w, cx);
            return;
        };
        let Some(reader) = live.reader.clone() else {
            self.open_op(Op::Error("Le moteur est indisponible.".into()), w, cx);
            return;
        };
        let name = d.name.clone();
        let original = d.saved.clone();
        live.pending = Some(if delete { "Suppression du module…" } else { "Enregistrement du module…" });
        w.focus(&self.focus, cx);
        let task = cx.background_spawn(async move {
            let routing = &reader.engine.routing;
            match &original {
                Some(saved) => routing.change_script_if_current(&name, saved, code.as_deref())?,
                None => routing.create_script(&name, code.as_deref().unwrap())?,
            }
            Ok::<_, String>(code)
        });
        cx.spawn_in(w, async move |view, cx| {
            let result = task.await;
            let _ = view.update_in(cx, |s, w, cx| {
                s.live.as_mut().unwrap().pending = None;
                match result {
                    Ok(code) => s.finish_module(code, w, cx),
                    Err(e) => s.open_op(Op::Error(e), w, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn finish_module(&mut self, code: Option<String>, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(code) = code {
            let d = &mut self.modules.files[self.modules.current];
            d.saved = Some(code);
            d.check = None;
            self.select_module(self.modules.current, w, cx);
        } else {
            self.remove_module(w, cx);
        }
    }
}
