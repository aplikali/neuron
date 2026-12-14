//! The script thread: one QuickJS runtime, the modules, the `neuron` API, calls and timers.

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use neuron_core::{Output, ScriptCall};
use rquickjs::function::{Opt, Rest};
use rquickjs::{
    CatchResultExt, CaughtError, Context, Ctx, Exception, Function, Module, Object, Persistent, Promise, Runtime, Value,
};

use crate::{Host, Job, press};

/// A module load, call or timer running longer than this is interrupted.
const TIME_LIMIT: Duration = Duration::from_secs(1);
const MEMORY_LIMIT: usize = 64 << 20;
const MAX_TIMERS: usize = 1000;

pub(crate) fn run(dir: &Path, host: &Arc<dyn Host>, inbox: &Receiver<Job>, pending: &AtomicUsize) {
    let mut engine = Engine::load(Some(dir), host.clone());
    loop {
        let job = match engine.next_timer() {
            Some(due) => match inbox.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Ok(job) => Some(job),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match inbox.recv() {
                Ok(job) => Some(job),
                Err(_) => return,
            },
        };
        match job {
            None => {
                let outputs = engine.run_timers();
                if !outputs.is_empty() {
                    host.post(outputs);
                }
            }
            Some(Job::Call(call, reply)) => {
                let outputs = engine.call(&call);
                pending.fetch_sub(1, Ordering::SeqCst);
                // The caller stopped waiting: post the output now.
                if let Err(unsent) = reply.send(outputs)
                    && !unsent.0.is_empty()
                {
                    host.post(unsent.0);
                }
            }
            Some(Job::Reload) => engine = Engine::load(Some(dir), host.clone()),
            // Without modules, nothing runs: no call does anything and no timer fires.
            Some(Job::Unload) => engine = Engine::load(None, host.clone()),
            Some(Job::Stop) => return,
        }
    }
}

struct Timer {
    id: u32,
    due: Instant,
    callback: Persistent<Function<'static>>,
}

/// What the API functions write to while a call runs.
#[derive(Default)]
struct Shared {
    outputs: Vec<Output>,
    timers: Vec<Timer>,
    next_timer: u32,
    /// The profile `neuron.profile.set` asked for, handed to the host once the call is over.
    profile: Option<String>,
}

struct Engine {
    shared: Rc<RefCell<Shared>>,
    deadline: Rc<Cell<Option<Instant>>>,
    host: Arc<dyn Host>,
    context: Context,
    /// Kept so that the runtime goes after the context.
    _runtime: Runtime,
}

impl Drop for Engine {
    fn drop(&mut self) {
        // Timers hold JavaScript functions, which must go before their runtime.
        self.shared.borrow_mut().timers.clear();
    }
}

impl Engine {
    /// A fresh runtime with the API and every module of `dir` (none without a folder). A module
    /// that fails to load is reported and left out; the others still load.
    fn load(dir: Option<&Path>, host: Arc<dyn Host>) -> Engine {
        let runtime = Runtime::new().expect("create the JavaScript runtime");
        runtime.set_memory_limit(MEMORY_LIMIT);
        let deadline = Rc::new(Cell::new(None::<Instant>));
        let watched = deadline.clone();
        runtime.set_interrupt_handler(Some(Box::new(move || watched.get().is_some_and(|d| Instant::now() > d))));
        let context = Context::full(&runtime).expect("create the JavaScript context");
        let shared = Rc::new(RefCell::new(Shared::default()));
        let engine = Engine { shared, deadline, host, context, _runtime: runtime };
        engine.context.with(|ctx| {
            if let Err(e) = install_api(&ctx, &engine.shared, &engine.host).catch(&ctx) {
                engine.host.error(format!("API : {e}"));
            }
        });
        let mut failed = Vec::new();
        for (name, source) in dir.map(modules).unwrap_or_default() {
            engine.deadline.set(Some(Instant::now() + TIME_LIMIT));
            let loaded = engine.context.with(|ctx| load_module(&ctx, &name, source));
            engine.deadline.set(None);
            if let Err(e) = loaded {
                engine.host.error(format!("{name}.js : {e}"));
                failed.push((name, e));
            }
        }
        if dir.is_some() {
            engine.host.loaded(failed);
        }
        // A module may type, set timers or ask for a profile while loading; there is no call to hand
        // its output to, and switching profile would load the modules again.
        engine.shared.borrow_mut().outputs.clear();
        engine.shared.borrow_mut().profile = None;
        engine
    }

    /// Runs a snippet and returns what it produced. The snippet is the body of a function taking
    /// `event`, so its declarations stay its own from one press to the next.
    fn call(&mut self, call: &ScriptCall) -> Vec<Output> {
        self.deadline.set(Some(Instant::now() + TIME_LIMIT));
        let result = self.context.with(|ctx| -> Result<(), String> {
            let event = event(&ctx, call).map_err(|e| e.to_string())?;
            let source = format!("(function (event) {{\n{}\n}})", call.code);
            let snippet = ctx.eval::<Function, _>(source).catch(&ctx).map_err(|e| e.to_string())?;
            snippet.call::<_, Value>((event,)).catch(&ctx).map_err(|e| e.to_string())?;
            run_jobs(&ctx)
        });
        self.deadline.set(None);
        if let Err(e) = result {
            let what = call.combo.as_deref().or(call.input.as_deref()).unwrap_or("script");
            self.host.error(format!("{what} : {e}"));
        }
        self.hand_profile();
        std::mem::take(&mut self.shared.borrow_mut().outputs)
    }

    /// A profile switch waits for the end of the call or timer that asked for it, so that the
    /// rest of the script still runs under the profile it started in.
    fn hand_profile(&self) {
        let asked = self.shared.borrow_mut().profile.take();
        if let Some(id) = asked {
            self.host.set_profile(id);
        }
    }

    fn next_timer(&self) -> Option<Instant> {
        self.shared.borrow().timers.iter().map(|t| t.due).min()
    }

    /// Runs the timers that are due, earliest first, and returns what they produced. One at a
    /// time, so that a timer can still clear another one that is due.
    fn run_timers(&mut self) -> Vec<Output> {
        let now = Instant::now();
        loop {
            let timer = {
                let mut shared = self.shared.borrow_mut();
                let due = (shared.timers.iter().enumerate())
                    .filter(|(_, t)| t.due <= now)
                    .min_by_key(|(_, t)| t.due)
                    .map(|(i, _)| i);
                match due {
                    Some(i) => shared.timers.remove(i),
                    None => break,
                }
            };
            self.deadline.set(Some(Instant::now() + TIME_LIMIT));
            let result = self.context.with(|ctx| -> Result<(), String> {
                let callback = timer.callback.restore(&ctx).map_err(|e| e.to_string())?;
                callback.call::<_, Value>(()).catch(&ctx).map_err(|e| e.to_string())?;
                run_jobs(&ctx)
            });
            self.deadline.set(None);
            if let Err(e) = result {
                self.host.error(format!("setTimeout : {e}"));
            }
            self.hand_profile();
        }
        std::mem::take(&mut self.shared.borrow_mut().outputs)
    }
}

/// Runs the promise jobs a script left behind (the rest of an `async` function, `.then`). Waiting
/// for a promise that never settles runs every job, then reports that it would block.
fn run_jobs(ctx: &Ctx<'_>) -> Result<(), String> {
    let never: Promise = ctx.eval("new Promise(() => {})").map_err(|e| e.to_string())?;
    match never.finish::<Value>().catch(ctx) {
        Err(CaughtError::Error(rquickjs::Error::WouldBlock)) | Ok(_) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

/// Compile a strict function body with the same argument as Engine::call.
/// Pass the body as data to the built-in constructor. Never evaluate a source
/// string assembled from editor input, even in this isolated context.
pub fn check_snippet(code: &str) -> Result<(), String> {
    let runtime = Runtime::new().map_err(|e| e.to_string())?;
    runtime.set_memory_limit(MEMORY_LIMIT);
    let context = Context::full(&runtime).map_err(|e| e.to_string())?;
    context.with(|ctx| {
        let constructor: Function = ctx.globals().get("Function").map_err(|e| e.to_string())?;
        constructor.call::<_, Function>(("event", format!("\"use strict\";\n{code}"))).catch(&ctx).map(drop).map_err(
            |e| match e {
                CaughtError::Exception(ex) => ex.message().unwrap_or_else(|| ex.to_string()),
                _ => e.to_string(),
            },
        )
    })
}

fn module_name(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn module_files(dir: &Path) -> impl Iterator<Item = (String, PathBuf)> {
    fs::read_dir(dir).into_iter().flatten().filter_map(Result::ok).filter_map(|entry| {
        let path = entry.path();
        if path.extension()? != "js" || !path.is_file() {
            return None;
        }
        Some((path.file_stem()?.to_str()?.to_owned(), path))
    })
}

/// Names for editor suggestions. Listing files does not read or evaluate their contents.
pub fn module_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = module_files(dir).map(|(name, _)| name).filter(|name| module_name(name)).collect();
    names.sort();
    names
}

/// The `*.js` files of `dir`, by name. A missing folder has none.
fn modules(dir: &Path) -> Vec<(String, String)> {
    let mut modules: Vec<_> =
        module_files(dir).filter_map(|(name, path)| Some((name, fs::read_to_string(path).ok()?))).collect();
    modules.sort();
    modules
}

/// Evaluates a module and makes its exports a global named after the file.
fn load_module(ctx: &Ctx<'_>, name: &str, source: String) -> Result<(), String> {
    if !module_name(name) {
        return Err("le nom du fichier doit être un identifiant JavaScript (lettres, chiffres, _)".into());
    }
    let declared = Module::declare(ctx.clone(), name, source).catch(ctx).map_err(|e| e.to_string())?;
    let (module, promise) = declared.eval().catch(ctx).map_err(|e| e.to_string())?;
    promise.finish::<()>().catch(ctx).map_err(|e| e.to_string())?;
    let exports = module.namespace().catch(ctx).map_err(|e| e.to_string())?;
    ctx.globals().set(name, exports).map_err(|e| e.to_string())
}

/// The `event` object a snippet sees.
fn event<'js>(ctx: &Ctx<'js>, call: &ScriptCall) -> rquickjs::Result<Object<'js>> {
    let text = |value: &Option<String>| -> rquickjs::Result<Value<'js>> {
        match value {
            Some(value) => rquickjs::String::from_str(ctx.clone(), value).map(Value::from),
            None => Ok(Value::new_null(ctx.clone())),
        }
    };
    let event = Object::new(ctx.clone())?;
    event.set("combo", text(&call.combo)?)?;
    event.set("input", text(&call.input)?)?;
    event.set("device", text(&call.device)?)?;
    event.set("capsLock", call.caps_lock)?;
    event.set("repeat", call.repeat)?;
    event.set("release", call.release)?;
    Ok(event)
}

/// The globals scripts get: `neuron`, `console`, `setTimeout` and `clearTimeout`.
fn install_api<'js>(ctx: &Ctx<'js>, shared: &Rc<RefCell<Shared>>, host: &Arc<dyn Host>) -> rquickjs::Result<()> {
    let neuron = Object::new(ctx.clone())?;

    let s = shared.clone();
    let type_text = move |text: String| s.borrow_mut().outputs.push(Output::Text(text));
    neuron.set("type", Function::new(ctx.clone(), type_text)?)?;

    let s = shared.clone();
    let press = move |ctx: Ctx<'js>, combo: String| -> rquickjs::Result<()> {
        let outputs = press::outputs(&combo).map_err(|e| Exception::throw_message(&ctx, &e))?;
        s.borrow_mut().outputs.extend(outputs);
        Ok(())
    };
    neuron.set("press", Function::new(ctx.clone(), press)?)?;

    neuron.set("shell", Function::new(ctx.clone(), shell)?)?;

    let hud = Object::new(ctx.clone())?;
    let h = host.clone();
    let list = move |items: Vec<String>, index: Opt<f64>| {
        // A float index from JavaScript; anything odd shows the first item.
        let index = index.0.filter(|i| i.is_finite() && *i >= 0.0).map_or(0, |i| i as usize);
        h.hud_list(items, index);
    };
    hud.set("list", Function::new(ctx.clone(), list)?)?;
    let h = host.clone();
    hud.set("text", Function::new(ctx.clone(), move |text: String| h.hud_text(text))?)?;
    let h = host.clone();
    hud.set("hide", Function::new(ctx.clone(), move || h.hud_hide())?)?;
    neuron.set("hud", hud)?;

    let profile = Object::new(ctx.clone())?;
    let s = shared.clone();
    profile.set("set", Function::new(ctx.clone(), move |id: String| s.borrow_mut().profile = Some(id))?)?;
    neuron.set("profile", profile)?;
    ctx.globals().set("neuron", neuron)?;

    let console = Object::new(ctx.clone())?;
    let h = host.clone();
    let log = move |values: Rest<Value<'js>>| {
        let line = values.0.iter().map(display).collect::<Vec<_>>().join(" ");
        h.log(line);
    };
    console.set("log", Function::new(ctx.clone(), log)?)?;
    ctx.globals().set("console", console)?;

    let s = shared.clone();
    let set_timeout = move |ctx: Ctx<'js>, callback: Function<'js>, delay: Opt<f64>| -> rquickjs::Result<u32> {
        let mut shared = s.borrow_mut();
        if shared.timers.len() >= MAX_TIMERS {
            return Err(Exception::throw_message(&ctx, "too many timers"));
        }
        let delay = delay.0.filter(|d| d.is_finite() && *d > 0.0).unwrap_or(0.0);
        shared.next_timer = shared.next_timer.wrapping_add(1);
        let id = shared.next_timer;
        let callback = Persistent::save(&ctx, callback);
        shared.timers.push(Timer { id, due: Instant::now() + Duration::from_secs_f64(delay / 1000.0), callback });
        Ok(id)
    };
    ctx.globals().set("setTimeout", Function::new(ctx.clone(), set_timeout)?)?;
    let s = shared.clone();
    let clear_timeout = move |id: Opt<u32>| {
        if let Some(id) = id.0 {
            s.borrow_mut().timers.retain(|t| t.id != id);
        }
    };
    ctx.globals().set("clearTimeout", Function::new(ctx.clone(), clear_timeout)?)?;
    Ok(())
}

/// Runs a command with the system shell, without waiting for it.
fn shell(command: String) {
    if let Ok(mut child) = Command::new("/bin/sh").arg("-c").arg(command).spawn() {
        // Collect its exit status so it does not linger as a zombie.
        thread::spawn(move || child.wait());
    }
}

/// A value as `console.log` prints it.
fn display(value: &Value<'_>) -> String {
    if let Some(text) = value.as_string() {
        return text.to_string().unwrap_or_default();
    }
    value
        .ctx()
        .json_stringify(value.clone())
        .ok()
        .flatten()
        .and_then(|json| json.to_string().ok())
        .unwrap_or_else(|| format!("{value:?}"))
}
