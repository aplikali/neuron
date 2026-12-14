//! An explicit dry run gets a fresh context with no filesystem, live host,
//! shell or input bindings. Only the supplied module and expression are used.
use super::*;
use rquickjs::promise::MaybePromise;

#[derive(Default, Debug)]
pub struct Preview {
    pub messages: Vec<String>,
    pub error: Option<String>,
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
    let deadline = Instant::now() + TIME_LIMIT;
    let result = run_preview(name, source, expression, output.clone(), deadline);
    let error = if Instant::now() >= deadline {
        Some("Délai de simulation dépassé.".to_string())
    } else {
        result.err().map(limited)
    };
    Preview { messages: output.take(), error }
}

fn run_preview(
    name: &str,
    source: String,
    expression: &str,
    output: Rc<RefCell<Vec<String>>>,
    deadline: Instant,
) -> Result<(), String> {
    let runtime = Runtime::new().map_err(|e| e.to_string())?;
    runtime.set_memory_limit(MEMORY_LIMIT);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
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
        setup.call::<_, ()>((log, check)).catch(&ctx).map_err(|e| e.to_string())?;
        let call_error = |error| syntax_message(error, &format!("{name}:"), 0, &source);
        load_module(&ctx, name, source.clone())?;
        let expression = expression.trim().trim_end_matches(';').trim();
        if !expression.is_empty() {
            let call = ScriptCall { combo: Some("f13".into()), ..Default::default() };
            let event = event(&ctx, &call).map_err(|e| e.to_string())?;
            let source = snippet_source(&format!("return (\n{expression}\n);"));
            let function: Function = ctx.eval(source).catch(&ctx).map_err(call_error)?;
            let result: MaybePromise = function.call((event,)).catch(&ctx).map_err(call_error)?;
            let value: Value = result.finish().catch(&ctx).map_err(|e| match e {
                CaughtError::Error(rquickjs::Error::WouldBlock) => {
                    "Promesse en attente · minuteries désactivées".into()
                }
                _ => call_error(e),
            })?;
            if !value.is_undefined() {
                let text = limited(display(&value));
                output.borrow_mut().push(format!("Résultat · {text}"));
            }
        }
        run_jobs(&ctx)
    })
}

#[cfg(test)]
mod tests {
    use super::{MAX_MESSAGES, preview_module};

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
            assert_eq!(preview.error, None);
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
            ("throw new Error('init');", "", "init"),
            ("export const x = 1;", "missing()", "missing"),
            ("", "Promise.reject(new Error('async'))", "async"),
            ("", "neuron.press('no_such_key')", "unknown key"),
            ("", "new Promise(() => {})", "Promesse en attente"),
        ] {
            let preview = preview_module("tools", code.into(), expr);
            assert!(preview.error.as_deref().is_some_and(|e| e.contains(error)), "{preview:?}");
        }
    }

    #[test]
    fn preview_limits_output_and_interrupts_runaway_code() {
        let result = preview_module("tools", "for(let i=0;i<500;i++) console.log('é'.repeat(800));".into(), "");
        assert_eq!(result.messages.len(), MAX_MESSAGES + 1);
        assert!(result.messages[0].ends_with('…') && result.messages[0].len() <= 1024);
        let result = preview_module("tools", "while (true) {}".into(), "");
        assert!(result.error.unwrap().contains("Délai"));
    }
}
