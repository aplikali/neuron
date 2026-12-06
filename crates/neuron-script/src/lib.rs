//! Scripts: the user's JavaScript, run by an embedded QuickJS engine on a thread of its own. See
//! `docs/shortcuts-and-scripts.md`.
//!
//! Modules are the `*.js` files of a folder; each one's exports are reachable from snippets as
//! `<file name>.<export>`. A snippet is the code of a `script` action. Calls run one after the other
//! on the script thread; the caller (the input thread) waits a short while for each one, so what a
//! call types comes before the next key.

mod engine;
mod press;

use std::path::PathBuf;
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
}

/// How long the input waits for a call. A call running longer lets input go on, and its output is
/// posted when it is ready.
const WAIT: Duration = Duration::from_millis(100);

enum Job {
    Call(ScriptCall, mpsc::Sender<Vec<Output>>),
    Reload,
    Stop,
}

/// The script thread. Dropping it stops the thread.
pub struct Scripts {
    jobs: mpsc::Sender<Job>,
    thread: Option<JoinHandle<()>>,
}

impl Scripts {
    /// Starts the script thread with the modules of `dir`.
    pub fn start(dir: PathBuf, host: Arc<dyn Host>) -> Scripts {
        let (jobs, inbox) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("neuron-scripts".into())
            .spawn(move || engine::run(&dir, &host, &inbox))
            .expect("spawn the script thread");
        Scripts { jobs, thread: Some(thread) }
    }

    /// Loads the modules again: their state starts over and pending timers are dropped.
    pub fn reload(&self) {
        let _ = self.jobs.send(Job::Reload);
    }
}

impl ScriptRunner for Scripts {
    fn run(&self, call: ScriptCall) -> Vec<Output> {
        let (reply, answer) = mpsc::channel();
        if self.jobs.send(Job::Call(call, reply)).is_err() {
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
    fn the_accent_picker_cycles_then_types_on_commit() {
        let (s, host) = scripts("picker", &[("chars.js", CHARS)]);
        let next = call("chars.next(event, \"éèêë€\")", "alt+e");
        assert_eq!(s.run(next.clone()), vec![]);
        assert_eq!(s.run(next), vec![]);
        assert_eq!(s.run(call("chars.commit()", "alt")), typed("è"));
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
    fn reloading_starts_modules_over() {
        let (s, _host) =
            scripts("reload", &[("count.js", "let n = 0; export function next() { n += 1; neuron.type(String(n)); }")]);
        assert_eq!(s.run(call("count.next()", "f13")), typed("1"));
        assert_eq!(s.run(call("count.next()", "f13")), typed("2"));
        s.reload();
        assert_eq!(s.run(call("count.next()", "f13")), typed("1"));
    }
}
