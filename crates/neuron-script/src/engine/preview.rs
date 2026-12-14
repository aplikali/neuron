//! An explicit dry run gets a fresh context with no filesystem, live host,
//! shell or input bindings. Only the supplied module and expression are used.
use super::*;
use rquickjs::promise::MaybePromise;

#[derive(Debug)]
pub struct Preview {
    pub messages: Vec<String>,
    pub result: Result<Completion, String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Completion {
    Finished,
    Pending,
}

const MAX_MESSAGES: usize = 48;

fn limited(mut text: String) -> String {
    if text.len() > 1024 {
        text.truncate(text.floor_char_boundary(1021));
        text.push('…');
        text.shrink_to_fit();
    }
    text
}

pub fn preview_module(name: &str, source: String, expression: &str) -> Preview {
    let output = Rc::new(RefCell::new(Vec::new()));
    let interrupted = Rc::new(Cell::new(false));
    let result = run_preview(name, source, expression, output.clone(), interrupted.clone());
    let result =
        if interrupted.get() { Err("Délai de simulation dépassé.".to_string()) } else { result.map_err(limited) };
    Preview { messages: output.take(), result }
}

fn run_preview(
    name: &str,
    source: String,
    expression: &str,
    output: Rc<RefCell<Vec<String>>>,
    interrupted: Rc<Cell<bool>>,
) -> Result<Completion, String> {
    let runtime = Runtime::new().map_err(|e| e.to_string())?;
    runtime.set_memory_limit(MEMORY_LIMIT);
    // GPUI dispatches previews to macOS workers with a 512 KiB stack.
    // Leave room for the dispatcher, Rust callbacks and error handling.
    runtime.set_max_stack_size(256 * 1024);
    let deadline = Instant::now() + TIME_LIMIT;
    runtime.set_interrupt_handler(Some(Box::new(move || {
        let expired = Instant::now() >= deadline;
        interrupted.set(expired);
        expired
    })));
    let context = Context::full(&runtime).map_err(|e| e.to_string())?;
    context.with(|ctx| {
        let messages = output.clone();
        let record = move |text: String| {
            let mut rows = messages.borrow_mut();
            if rows.len() < MAX_MESSAGES {
                rows.push(limited(text));
            } else if rows.len() == MAX_MESSAGES {
                rows.push("Messages suivants ignorés…".into());
            }
        };
        let validate = |ctx: Ctx<'_>, keys: String| {
            if keys.len() > 256 {
                return Err(Exception::throw_message(&ctx, "Raccourci trop long"));
            }
            press::outputs(&keys).map(|_| ()).map_err(|e| Exception::throw_message(&ctx, &e))
        };
        let setup: Function = ctx.eval(include_str!("preview.js")).catch(&ctx).map_err(|e| e.to_string())?;
        let log = Function::new(ctx.clone(), record).map_err(|e| e.to_string())?;
        let check = Function::new(ctx.clone(), validate).map_err(|e| e.to_string())?;
        let delay =
            Function::new(ctx.clone(), |ctx: Ctx<'_>, delay: Opt<f64>| timer_deadline(&ctx, delay).map(|(ms, _)| ms))
                .map_err(|e| e.to_string())?;
        setup.call::<_, ()>((log, check, delay)).catch(&ctx).map_err(|e| e.to_string())?;
        let describe = |error| syntax_message(error, &format!("{name}:"), 0, &source);
        load_module(&ctx, name, source.clone(), describe)?;
        let expression = expression.trim().trim_end_matches(';').trim();
        if !expression.is_empty() {
            let call = ScriptCall { combo: Some("f13".into()), ..Default::default() };
            let event = event(&ctx, &call).map_err(|e| e.to_string())?;
            let source = snippet_source(&format!("return (\n{expression}\n);"));
            let function: Function = ctx.eval(source).catch(&ctx).map_err(describe)?;
            let result: MaybePromise = function.call((event,)).catch(&ctx).map_err(describe)?;
            let value: Value = match result.finish().catch(&ctx) {
                Ok(value) => value,
                Err(CaughtError::Error(rquickjs::Error::WouldBlock)) => return Ok(Completion::Pending),
                Err(e) => return Err(describe(e)),
            };
            if !value.is_undefined() {
                let text = limited(display(&value));
                output.borrow_mut().push(format!("Résultat · {text}"));
            }
        }
        run_jobs(&ctx)?;
        Ok(Completion::Finished)
    })
}

#[cfg(test)]
mod tests {
    use super::{Completion, MAX_MESSAGES, preview_module};

    #[test]
    fn preview_traces_effects_without_installing_the_live_api() {
        let source = r#"
            neuron.shell("ignored");
            let calls = 0;
            export async function go(event) {
                console.log(event.combo, event.repeat);
                neuron.type("Été");
                neuron.press("gui+c");
                neuron.profile.set("desk");
                neuron.hud.text("Bonjour");
                setTimeout(() => { throw new Error("never"); }, 0);
                return await Promise.resolve(++calls);
            }
        "#;
        for _ in 0..2 {
            let preview = preview_module("tools", source.into(), "tools.go(event);");
            assert_eq!(preview.result, Ok(Completion::Finished));
            assert_eq!(
                preview.messages,
                [
                    "Commande système ignorée",
                    "f13 false",
                    "Saisie · Été",
                    "Raccourci · gui+c",
                    "Profil · desk",
                    "HUD · Bonjour",
                    "Minuterie ignorée · 0 ms",
                    "Résultat · 1",
                ]
            );
        }
    }

    #[test]
    fn preview_reports_load_call_and_async_failures() {
        for (code, expr, error) in [
            ("\nthrow new Error('init');", "", "Ligne 2 · init"),
            ("export const x = 1;", "missing()", "missing"),
            ("", "Promise.reject(new Error('async'))", "async"),
            ("", "neuron.press('no_such_key')", "unknown key"),
        ] {
            let preview = preview_module("tools", code.into(), expr);
            assert!(preview.result.as_ref().is_err_and(|e| e.contains(error)), "{preview:?}");
        }
    }

    #[test]
    fn preview_distinguishes_a_pending_timer_from_a_failed_call() {
        let preview = preview_module("tools", String::new(), "new Promise(done => setTimeout(done, 10))");
        assert_eq!(preview.result, Ok(Completion::Pending));
        assert_eq!(preview.messages, ["Minuterie ignorée · 10 ms"]);
    }

    #[test]
    fn preview_rejects_mistyped_api_arguments_before_reporting_effects() {
        for expr in [
            "neuron.type(42)",
            "neuron.hud.text()",
            "neuron.hud.list([1, 2])",
            "neuron.hud.list(['a'], '1')",
            "neuron.profile.set(null)",
            "neuron.shell({})",
            "neuron.press(1)",
            "setTimeout(() => {}, '30')",
            "clearTimeout('1')",
        ] {
            let preview = preview_module("tools", String::new(), expr);
            assert!(preview.result.is_err() && preview.messages.is_empty(), "{expr}: {preview:?}");
        }
    }

    #[test]
    fn preview_reports_recursion_on_a_macos_worker_sized_stack() {
        let preview = std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(|| preview_module("tools", "export function f(n) { return f(n + 1) + 1; }".into(), "tools.f(0)"))
            .unwrap()
            .join()
            .unwrap();
        assert!(preview.result.as_ref().is_err_and(|e| e.contains("call stack")), "{preview:?}");
    }

    #[test]
    fn preview_has_no_import_loader_and_bounds_js_allocations() {
        for source in ["import './other.js';", "new ArrayBuffer(65 * 1024 * 1024);"] {
            let preview = preview_module("tools", source.into(), "");
            assert!(preview.result.is_err(), "{preview:?}");
        }
    }

    #[test]
    fn preview_limits_output_and_interrupts_runaway_code() {
        let preview = preview_module("tools", "for(let i=0;i<500;i++) console.log('é'.repeat(800));".into(), "");
        assert_eq!(preview.messages.len(), MAX_MESSAGES + 1);
        assert!(preview.messages[0].ends_with('…') && preview.messages[0].len() <= 1024);
        let preview = preview_module("tools", "while (true) {}".into(), "");
        assert!(preview.result.unwrap_err().contains("Délai"));
    }
}
