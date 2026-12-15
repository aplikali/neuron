//! Session-only output shared with the script host. At most one wakeup is
//! outstanding, even if a callback emits thousands of console.log calls.
use super::*;
use gpui_kit::base::TestSupportExt;
use std::{collections::VecDeque, sync::Mutex};

const LIMIT: usize = 100;
const MAX_BYTES: usize = 1024;

#[derive(Clone, Default)]
pub(crate) struct Console(Arc<Mutex<History>>);

#[derive(Default)]
struct History {
    lines: VecDeque<Entry>,
    next_id: usize,
    error: Option<String>,
    pending: bool,
}

#[derive(Clone)]
struct Entry {
    id: usize,
    message: Arc<str>,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Log,
    Error,
    Preview,
    PreviewError,
}

fn bounded(message: &str) -> String {
    if message.len() <= MAX_BYTES {
        return message.to_owned();
    }
    let end = message.floor_char_boundary(MAX_BYTES - '…'.len_utf8());
    format!("{}…", &message[..end])
}

impl History {
    fn append(&mut self, message: String, kind: Kind) {
        if self.lines.len() == LIMIT {
            self.lines.pop_back();
        }
        // Keep the copy action attached to the same entry as it moves down the list.
        let id = self.next_id;
        self.next_id = id.wrapping_add(1);
        self.lines.push_front(Entry { id, message: message.into(), kind });
    }
}

impl Console {
    pub(crate) fn push(&self, message: &str, error: bool) -> bool {
        let message = bounded(message);
        let mut history = self.0.lock().unwrap();
        if error {
            history.error = Some(message.clone());
        }
        history.append(message, if error { Kind::Error } else { Kind::Log });
        !std::mem::replace(&mut history.pending, true)
    }

    // Preview results arrive on the UI thread. They never change the live
    // error shown in the menu or consume a pending script-host wakeup.
    pub(super) fn preview(&self, name: &str, preview: neuron_script::Preview) {
        use neuron_script::PreviewCompletion;

        let mut history = self.0.lock().unwrap();
        for message in preview.messages {
            history.append(bounded(&message), Kind::Preview);
        }
        let (status, kind) = match preview.result {
            Err(error) => (format!("Échec · {error}"), Kind::PreviewError),
            Ok(PreviewCompletion::Finished) => ("Simulation terminée".into(), Kind::Preview),
            Ok(PreviewCompletion::Pending) => ("Promesse en attente · minuteries désactivées".into(), Kind::Preview),
        };
        history.append(bounded(&format!("{name}.js · {status}")), kind);
    }

    // The engine reports each failed module via Host::error before Host::loaded.
    // Keep the first failure in the menu without logging it twice.
    pub(crate) fn loaded(&self, first_error: Option<&str>) -> bool {
        let mut history = self.0.lock().unwrap();
        let error = first_error.map(bounded);
        if history.error == error {
            return false;
        }
        history.error = error;
        !std::mem::replace(&mut history.pending, true)
    }

    pub(crate) fn acknowledge(&self) -> Option<String> {
        let mut history = self.0.lock().unwrap();
        history.pending = false;
        history.error.clone()
    }
}

impl Studio {
    pub(super) fn script_console(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let open = self.modules.console_open;
        let lines = open.then(|| self.modules.console.0.lock().unwrap().lines.clone());
        let warning = if self.preferences.light { 0xb43225 } else { 0xff988b };
        let mut toggle = button("script-console", "Console des scripts", cx, |s, _, _| {
            s.modules.console_open = !s.modules.console_open;
        })
        .flex_1()
        .min_w_0()
        .h(px(36.))
        .px(px(10.))
        .justify_start()
        .hover(move |d| d.bg(rgb(t.hover)))
        .child(icon(if open { "chevron-down" } else { "chevron-up" }, 14., t.sub))
        .child(icon("terminal", 16., t.sub))
        .child(bold("Console", 13., t.text));
        if let Some(error) = &self.modules.runtime_error {
            toggle = toggle.child(icon("circle-alert", 14., warning));
            // Clearing or rolling over the log does not resolve an engine error.
            let visible = lines.as_ref().is_some_and(|lines| {
                lines.iter().any(|entry| entry.kind == Kind::Error && entry.message.as_ref() == error)
            });
            if !visible {
                toggle = toggle.child(
                    text(error.replace(['\n', '\r'], " "), 12., warning)
                        .truncate()
                        .flex_1()
                        .id("console-error")
                        .test_support(),
                );
            }
        }
        let mut header = row().bg(rgb(t.panel)).px(px(4.)).child(toggle);
        if lines.as_ref().is_some_and(|lines| !lines.is_empty()) {
            header = header.child(tool("eraser", "Effacer la console", t, cx, |s, _, _| {
                s.modules.console.0.lock().unwrap().lines.clear();
            }));
        }
        let panel = col()
            // Clicking console tools should keep editing shortcuts in the code field.
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .flex_shrink_0()
            .rounded(px(10.))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(t.stroke))
            .child(header);
        let Some(lines) = lines else {
            return panel;
        };
        let mut output = col().id("console-output").h(px(138.)).overflow_y_scroll().p(px(6.));
        if lines.is_empty() {
            output = output.items_center().justify_center().child(text(
                "Les messages de console.log et les erreurs apparaîtront ici.",
                13.,
                t.sub,
            ));
        }
        for entry in lines {
            let message = entry.message;
            let preview = message.replace(['\n', '\r'], " ");
            let (label, color) = match entry.kind {
                Kind::Log => ("Log", t.sub),
                Kind::Error => ("Erreur", warning),
                Kind::Preview => ("Essai", t.green),
                Kind::PreviewError => ("Essai", warning),
            };
            let title = format!("{label} · {preview}");
            output = output.child(
                button(("console-copy", entry.id), format!("Copier · {title}"), cx, move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(message.to_string()));
                })
                .w_full()
                .h(px(30.))
                .px(px(8.))
                .justify_start()
                .hover(move |d| d.bg(rgb(t.hover)))
                .child(bold(label, 12., color).w(px(46.)).flex_shrink_0())
                .child(text(preview, 12., t.text).font_family("Menlo").flex_1().truncate())
                .child(icon("copy", 13., t.dim))
                .tooltip(move |w, cx| Tooltip::new(title.clone()).max_w(px(460.)).build(w, cx)),
            );
        }
        panel.child(line(t)).child(output)
    }
}

#[cfg(test)]
mod tests {
    use super::{Console, LIMIT, MAX_BYTES, bounded};

    #[test]
    fn console_bounds_messages_and_coalesces_wakeups() {
        let console = Console::default();
        assert!(console.push("first", false));
        for n in 1..=1000 {
            assert!(!console.push(&n.to_string(), false));
        }
        assert_eq!(console.acknowledge(), None);
        let history = console.0.lock().unwrap();
        assert_eq!(history.lines.len(), LIMIT);
        assert_eq!(&*history.lines[0].message, "1000");
        assert_eq!(&*history.lines[LIMIT - 1].message, "901");
        drop(history);
        let long = "😅".repeat(MAX_BYTES);
        assert!(console.push(&long, true));
        let error = console.acknowledge().unwrap();
        assert!(error.ends_with('…') && error.len() <= MAX_BYTES);
        assert_eq!(error, bounded(&long));
    }

    #[test]
    fn preview_preserves_the_pending_live_error_and_wakeup() {
        let console = Console::default();
        assert!(console.push("live", true));
        console.preview("draft", neuron_script::Preview { messages: vec![], result: Err("preview".into()) });
        assert!(!console.push("more", false));
        assert_eq!(console.acknowledge().as_deref(), Some("live"));
        assert!(console.push("next", false));
    }

    #[test]
    fn console_retains_failures_after_a_successful_reload() {
        let console = Console::default();
        assert!(console.push("a.js failed", true));
        assert!(!console.push("b.js failed", true));
        assert!(!console.loaded(Some("a.js failed")));
        assert_eq!(console.acknowledge().as_deref(), Some("a.js failed"));
        assert!(console.loaded(None));
        assert_eq!(console.acknowledge(), None);
        assert_eq!(console.0.lock().unwrap().lines.len(), 2);
    }
}
