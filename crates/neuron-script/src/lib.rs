//! Scripts: the user's JavaScript, run by an embedded QuickJS engine on a thread of its own. See
//! `docs/shortcuts-and-scripts.md`.
//!
//! Modules are the `*.js` files of a folder; each one's exports are reachable from snippets as
//! `<file name>.<export>`. A snippet is the code of a `script` action. Calls run one after the other
//! on the script thread; the caller (the input thread) waits a short while for each one, so what a
//! call types comes before the next key.

mod engine;
mod press;

pub use engine::preview::{Completion as PreviewCompletion, Preview, preview_module};
pub use engine::{available_module_name, check_module, check_snippet, module_name, module_names};

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use neuron_core::{Output, ScriptCall, ScriptRunner};

/// What scripts reach outside the engine. Called from the script thread: keep it quick.
pub trait Host: Send + Sync + 'static {
    /// Outputs produced outside of a waiting call (by a timer, or by a call that outran its wait):
    /// post them now.
    fn post(&self, outputs: Vec<Output>);
    fn hud_list(&self, items: Vec<String>, index: usize);
    fn hud_text(&self, text: String);
    fn hud_hide(&self);
    /// `console.log`.
    fn log(&self, line: String);
    /// A module or a call failed; the message says which.
    fn error(&self, message: String);
    /// The modules were loaded again: `failed` names those left out, with why.
    fn loaded(&self, failed: Vec<(String, String)>) {
        let _ = failed;
    }
    /// `neuron.profile.set`: put this profile in use, once the call is over.
    fn set_profile(&self, id: String) {
        let _ = id;
    }
}

/// How long the input waits for a call. A call running longer lets input go on, and its output is
/// posted when it is ready.
const WAIT: Duration = Duration::from_millis(100);

enum Job {
    Call(ScriptCall, mpsc::Sender<Vec<Output>>),
    Reload,
    Unload,
    Stop,
}

/// The script thread. Dropping it stops the thread.
pub struct Scripts {
    jobs: mpsc::Sender<Job>,
    /// Calls sent and not finished yet.
    pending: Arc<AtomicUsize>,
    thread: Option<JoinHandle<()>>,
}

impl Scripts {
    /// Starts the script thread with the modules of `dir`.
    pub fn start(dir: PathBuf, host: Arc<dyn Host>) -> Scripts {
        let (jobs, inbox) = mpsc::channel();
        let pending = Arc::new(AtomicUsize::new(0));
        let counter = pending.clone();
        let thread = thread::Builder::new()
            .name("neuron-scripts".into())
            .spawn(move || engine::run(&dir, &host, &inbox, &counter))
            .expect("spawn the script thread");
        Scripts { jobs, pending, thread: Some(thread) }
    }

    /// Loads the modules again: their state starts over and pending timers are dropped.
    pub fn reload(&self) {
        let _ = self.jobs.send(Job::Reload);
    }

    /// Drops the modules and their timers until the next `reload`, while Neuron is paused.
    pub fn unload(&self) {
        let _ = self.jobs.send(Job::Unload);
    }
}

impl ScriptRunner for Scripts {
    fn run(&self, call: ScriptCall) -> Vec<Output> {
        // A key held on a slow script would pile up calls: its repeats wait for the queue to empty.
        if call.repeat && self.pending.load(Ordering::SeqCst) > 0 {
            return Vec::new();
        }
        let (reply, answer) = mpsc::channel();
        self.pending.fetch_add(1, Ordering::SeqCst);
        if self.jobs.send(Job::Call(call, reply)).is_err() {
            self.pending.fetch_sub(1, Ordering::SeqCst);
            return Vec::new();
        }
        answer.recv_timeout(WAIT).unwrap_or_default()
    }
}

impl Drop for Scripts {
    fn drop(&mut self) {
        let _ = self.jobs.send(Job::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Mutex;
    use std::time::Instant;

    /// Records what scripts reach.
    #[derive(Default)]
    struct TestHost {
        events: Mutex<Vec<String>>,
        posted: Mutex<Vec<Output>>,
    }

    impl TestHost {
        fn events(&self) -> Vec<String> {
            self.events.lock().unwrap().clone()
        }

        fn record(&self, event: String) {
            self.events.lock().unwrap().push(event);
        }
    }

    impl Host for TestHost {
        fn post(&self, outputs: Vec<Output>) {
            self.posted.lock().unwrap().extend(outputs);
        }
        fn hud_list(&self, items: Vec<String>, index: usize) {
            self.record(format!("list {} {index}", items.join("")));
        }
        fn hud_text(&self, text: String) {
            self.record(format!("text {text}"));
        }
        fn hud_hide(&self) {
            self.record("hide".into());
        }
        fn log(&self, line: String) {
            self.record(format!("log {line}"));
        }
        fn error(&self, message: String) {
            self.record(format!("error {message}"));
        }
        fn set_profile(&self, id: String) {
            self.record(format!("profile {id}"));
        }
    }

    /// The accent picker of `docs/shortcuts-and-scripts.md`, as shipped in the examples.
    const CHARS: &str = include_str!("../../neuron-io/examples/scripts/chars.js");

    fn scripts(name: &str, modules: &[(&str, &str)]) -> (Scripts, Arc<TestHost>) {
        let dir = std::env::temp_dir().join(format!("neuron-scripts-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for (file, source) in modules {
            fs::write(dir.join(file), source).unwrap();
        }
        let host = Arc::new(TestHost::default());
        (Scripts::start(dir, host.clone()), host)
    }

    fn call(code: &str, combo: &str) -> ScriptCall {
        ScriptCall { code: code.into(), combo: Some(combo.into()), ..ScriptCall::default() }
    }

    fn typed(text: &str) -> Vec<Output> {
        vec![Output::Text(text.into())]
    }

    #[test]
    fn editor_compiles_strict_function_bodies_without_running_them() {
        check_snippet("if (event.repeat) return;\nchars.commit();").unwrap();
        check_snippet("throw new Error('must never run')").unwrap();
        assert!(check_snippet("if (").is_err());
        assert!(check_snippet("with (event) {}").is_err());
        check_snippet("}); throw new Error('outside'); (function () {").unwrap();
        let err = check_snippet("const x = 1;\nconst y = ;\nreturn x;").unwrap_err();
        assert!(err.starts_with("Ligne 2 · "), "{err}");
        let err = check_snippet("const x = 1;\nif (").unwrap_err();
        assert!(err.starts_with("Ligne 2 · "), "{err}");
    }

    #[test]
    fn editor_checks_module_syntax_without_evaluating_initializers() {
        check_module("throw new Error('must not run'); export const answer = 42;").unwrap();
        assert!(check_module("export function example() {\n  const = 1;\n}").unwrap_err().starts_with("Ligne 2"));
        assert!(check_module("return 42;").is_err());
    }

    #[test]
    fn modules_cannot_replace_builtins_or_the_neuron_api() {
        let (s, host) = scripts(
            "globals",
            &[
                ("Promise.js", "console.log('must not run');"),
                ("Math.js", "export const x = 1;"),
                ("neuron.js", "export const y = 2;"),
            ],
        );
        assert_eq!(s.run(call("neuron.type(String(Math.max(1, 2)))", "f13")), typed("2"));
        let events = host.events();
        assert_eq!(events.len(), 3, "{events:?}");
        for (error, name) in events.iter().zip(["Math", "Promise", "neuron"]) {
            assert!(error.starts_with(&format!("error {name}.js : ")), "{error}");
        }
    }

    #[test]
    fn suggestions_only_include_module_filenames() {
        let dir = std::env::temp_dir().join(format!("neuron-suggestions-{}", std::process::id()));
        fs::create_dir_all(dir.join("folder.js")).unwrap();
        for file in ["notes.txt", "a.js", "1bad.js", "invalid-name.js", "z.js"] {
            fs::write(dir.join(file), "throw new Error('never loaded')").unwrap();
        }
        assert_eq!(module_names(&dir), ["a", "z"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_accent_picker_cycles_then_types_on_commit() {
        let (s, host) = scripts("picker", &[("chars.js", CHARS)]);
        let next = call("chars.next(event, \"éèêë€\")", "alt+e");
        assert_eq!(s.run(next.clone()), vec![]);
        assert_eq!(s.run(next), vec![]);
        // A held key's repeat neither moves on nor reopens the picker once committed.
        let repeat = ScriptCall { repeat: true, ..call("chars.next(event, \"éèêë€\")", "alt+e") };
        s.run(repeat.clone());
        assert_eq!(s.run(call("chars.commit()", "alt")), typed("è"));
        s.run(repeat);
        assert_eq!(s.run(call("chars.commit()", "alt")), vec![]);
        assert_eq!(host.events(), ["list éèêë€ 0", "list éèêë€ 1", "hide"]);
        // With Caps Lock on, the capitals.
        let caps = ScriptCall { caps_lock: true, ..call("chars.next(event, \"àâ\")", "alt+a") };
        s.run(caps);
        assert_eq!(s.run(call("chars.commit()", "alt")), typed("À"));
    }

    #[test]
    fn errors_are_reported_and_the_rest_keeps_working() {
        let (s, host) = scripts("errors", &[("broken.js", "export function f( {"), ("ok.js", "export const x = 1;")]);
        assert_eq!(s.run(call("neuron.type(String(ok.x))", "f13")), typed("1"));
        assert_eq!(s.run(call("missing.f()", "f14")), vec![]);
        let events = host.events();
        assert!(events[0].starts_with("error broken.js : "), "{events:?}");
        assert!(events[1].starts_with("error f14 : "), "{events:?}");
    }

    #[test]
    fn press_console_and_bad_input() {
        let (s, host) = scripts("press", &[]);
        assert_eq!(s.run(call("neuron.press(\"f13\")", "f13")).len(), 2);
        s.run(call("console.log(\"hello\", 2, { a: 1 })", "f13"));
        s.run(call("neuron.press(\"nope\")", "f13"));
        let events = host.events();
        assert_eq!(events[0], "log hello 2 {\"a\":1}");
        assert!(events[1].contains("unknown key 'nope'"), "{events:?}");
    }

    #[test]
    fn a_script_switches_profile_through_the_host() {
        // Asked for while loading, it is dropped: switching would load the module again.
        let (s, host) = scripts("profile", &[("boot.js", "neuron.profile.set(\"desk\");")]);
        // Handed over once the call is over: what the call shows after asking comes first.
        s.run(call("neuron.profile.set(\"elden\"); neuron.hud.text(\"ok\")", "f13"));
        assert_eq!(host.events(), vec!["text ok".to_string(), "profile elden".to_string()]);
    }

    #[test]
    fn out_of_range_timers_leave_the_script_worker_and_timer_ids_intact() {
        let (s, host) = scripts("timer-range", &[]);
        let delays = [
            "1e300", // Exceeds Duration on every platform.
            #[cfg(unix)]
            "1e22", // Fits Duration but exceeds the signed seconds range of the Unix clock.
        ];
        for delay in delays {
            let code = format!("setTimeout(() => neuron.type('unexpected'), {delay})");
            let preview = preview_module("tools", String::new(), &code);
            assert!(preview.messages.is_empty());
            assert_eq!(preview.result.unwrap_err(), "setTimeout delay out of range");
            assert!(s.run(call(&code, "f13")).is_empty());
        }
        let events = host.events();
        assert_eq!(events.len(), delays.len(), "{events:?}");
        for event in events {
            assert!(event.contains("setTimeout delay out of range"), "{event}");
        }
        let caught = "try { setTimeout(() => {}, 1e300) } catch (e) { neuron.type(e.name) }";
        assert_eq!(s.run(call(caught, "f13")), typed("RangeError"));
        let next = "const id = setTimeout(() => {}, 10); clearTimeout(id); neuron.type(String(id))";
        assert_eq!(s.run(call(next, "f14")), typed("1"));
        assert!(host.posted.lock().unwrap().is_empty());
    }

    #[test]
    fn timer_delays_require_a_number_when_supplied() {
        let (s, _) = scripts("timer-types", &[]);
        for delay in ["'100'", "null", "undefined"] {
            let code = format!("setTimeout(() => {{}}, {delay})");
            let caught = format!("try {{ {code} }} catch (e) {{ neuron.type(e.name) }}");
            assert_eq!(s.run(call(&caught, "f13")), typed("TypeError"), "{delay}");
            let preview = preview_module("tools", String::new(), &code);
            assert_eq!(preview.result.unwrap_err(), "Nombre attendu");
        }
    }

    #[test]
    fn timer_delays_keep_zero_defaults_and_fractional_milliseconds() {
        for (args, ms) in [("", "0"), (", -1", "0"), (", NaN", "0"), (", Infinity", "0"), (", 1.5", "1.5")] {
            let source = format!("setTimeout(() => {{}}{args});");
            let preview = preview_module("tools", source, "");
            assert_eq!(preview.result, Ok(PreviewCompletion::Finished));
            assert_eq!(preview.messages, [format!("Minuterie ignorée · {ms} ms")]);
        }
    }

    #[test]
    fn timers_post_what_they_type() {
        let (s, host) = scripts("timers", &[]);
        s.run(call(
            "setTimeout(() => neuron.type(\"t\"), 20); clearTimeout(setTimeout(() => neuron.type(\"x\"), 10))",
            "f13",
        ));
        let start = Instant::now();
        while host.posted.lock().unwrap().is_empty() && start.elapsed() < Duration::from_secs(2) {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(*host.posted.lock().unwrap(), typed("t"));
    }

    #[test]
    fn a_runaway_script_is_interrupted() {
        let (s, host) = scripts("runaway", &[]);
        let start = Instant::now();
        // The caller stops waiting, then the script is cut off at the time limit.
        assert_eq!(s.run(call("while (true) {}", "f13")), vec![]);
        assert!(start.elapsed() < Duration::from_millis(500));
        assert_eq!(s.run(call("neuron.type(\"ok\")", "f13")), vec![]);
        let start = Instant::now();
        while host.posted.lock().unwrap().is_empty() && start.elapsed() < Duration::from_secs(3) {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(*host.posted.lock().unwrap(), typed("ok"));
        assert!(host.events()[0].contains("interrupted"), "{:?}", host.events());
    }

    #[test]
    fn snippets_keep_their_declarations_and_await_works() {
        let (s, host) = scripts("scope", &[]);
        // Twice the same declaration: each run has a scope of its own.
        let snippet = call("const key = \"x\"; neuron.type(key)", "f13");
        assert_eq!(s.run(snippet.clone()), typed("x"));
        assert_eq!(s.run(snippet), typed("x"));
        // The rest of an async function runs before the call returns.
        let awaiting = call("(async () => { await null; neuron.type(event.combo) })()", "f14");
        assert_eq!(s.run(awaiting), typed("f14"));
        assert!(host.events().is_empty(), "{:?}", host.events());
    }

    #[test]
    fn a_timer_can_clear_another_one_that_is_due() {
        let (s, host) = scripts("clear", &[]);
        s.run(call("let b; setTimeout(() => clearTimeout(b), 0); b = setTimeout(() => neuron.type(\"b\"), 0); setTimeout(() => neuron.type(\"c\"), 30)", "f13"));
        let start = Instant::now();
        while host.posted.lock().unwrap().is_empty() && start.elapsed() < Duration::from_secs(2) {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(*host.posted.lock().unwrap(), typed("c"));
    }

    #[test]
    fn resetting_scripts_hides_old_lists_before_initializing_new_modules() {
        let (s, host) = scripts("reset-hud", &[("tools.js", "neuron.hud.text('ready')")]);
        s.run(call("neuron.hud.list(['a'], 0)", "f13"));
        s.reload();
        s.run(call("neuron.hud.list(['b'], 0)", "f13"));
        s.unload();
        drop(s); // Join the script thread after it processes the unload.
        assert_eq!(host.events(), ["text ready", "list a 0", "hide", "text ready", "list b 0", "hide"]);
    }

    #[test]
    fn unloaded_scripts_do_nothing_until_reloaded() {
        let (s, host) = scripts("unload", &[("count.js", "export function next() { neuron.type(\"n\"); }")]);
        s.unload();
        assert_eq!(s.run(call("count.next()", "f13")), vec![]);
        let events = host.events();
        assert_eq!(events[0], "hide");
        assert!(events[1].contains("count"), "{events:?}");
        s.reload();
        assert_eq!(s.run(call("count.next()", "f13")), typed("n"));
    }

    #[test]
    fn reloading_starts_modules_over() {
        let (s, _host) =
            scripts("reload", &[("count.js", "let n = 0; export function next() { n += 1; neuron.type(String(n)); }")]);
        assert_eq!(s.run(call("count.next()", "f13")), typed("1"));
        assert_eq!(s.run(call("count.next()", "f13")), typed("2"));
        s.reload();
        assert_eq!(s.run(call("count.next()", "f13")), typed("1"));
    }
}
