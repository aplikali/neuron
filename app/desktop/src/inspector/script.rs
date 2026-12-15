//! Edit a JavaScript function body independently of the running script host.
use super::*;

pub(super) struct Snippet {
    pub field: Entity<EditorState>,
    pub error: Option<String>,
    modules: Vec<String>,
}

impl Studio {
    pub(super) fn open_snippet(&self, p: &mut Picker, w: &mut Window, cx: &mut Context<Self>) {
        let initial = match p.choice.take() {
            Some(Binding::Script { code }) => code,
            _ => String::new(),
        };
        let field = cx.new(|cx| {
            completion::JavaScript::Action
                .editor(w, cx)
                .placeholder("neuron.hud.text(event.input)")
                .default_value(initial)
        });
        cx.subscribe(&field, |s, editor, event, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(script) = s.picker.as_mut().and_then(|p| p.script.as_mut())
                && script.field == editor
            {
                script.error = None;
                cx.notify();
            }
        })
        .detach();
        field.update(cx, |field, cx| field.focus(w, cx));
        let mut modules = vec![];
        if let Some(reader) = self.live.as_ref().and_then(|l| l.reader.as_ref()) {
            let dir = reader.engine.routing.config_dir().join("scripts");
            let task = cx.background_spawn(async move { neuron_script::module_names(&dir) });
            p.loading = Some(cx.spawn(async move |view, cx| {
                let names = task.await;
                let _ = view.update(cx, |studio, cx| {
                    if let Some(script) = studio.picker.as_mut().and_then(|p| p.script.as_mut()) {
                        script.modules = names;
                        cx.notify();
                    }
                });
            }));
        } else if self.live.is_none() {
            modules = self.modules.demo_names();
        }
        p.script = Some(Snippet { field, error: None, modules });
    }

    pub(super) fn snippet_panel(&self, script: &Snippet, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut inserts = row()
            .id("script-inserts")
            .flex_wrap()
            .gap(px(6.))
            .max_h(px(68.))
            .overflow_y_scroll()
            .child(text("Insérer", 12., t.sub).mr(px(4.)));
        for (i, name) in ["neuron", "event"].into_iter().chain(script.modules.iter().map(String::as_str)).enumerate() {
            let prefix = format!("{name}.");
            let label = prefix.clone();
            inserts = inserts.child(
                button(("script-prefix", i), format!("Insérer {prefix}"), cx, move |s, w, cx| {
                    if let Some(script) = s.picker.as_mut().and_then(|p| p.script.as_mut()) {
                        script.error = None;
                        script.field.update(cx, |field, cx| {
                            field.replace(prefix.clone(), w, cx);
                            field.focus(w, cx);
                            field.show_completions(w, cx);
                        });
                    }
                })
                .h(px(28.))
                .px(px(10.))
                .max_w(px(210.))
                .bg(rgb(t.raised))
                .hover(move |d| d.bg(rgb(t.hover)))
                .child(bold(label, 12., t.text).truncate()),
            );
        }
        col()
            .gap(px(12.))
            .child(row().child(section("JavaScript", t)).child(gap()).child(text("⌘Entrée pour valider", 12., t.sub)))
            .child(
                div()
                    .h(px(200.))
                    // GPUI propagates Escape after dismissing a completion. Consume it before the picker.
                    .when(script.field.read(cx).completion_menu_state().open, |d| {
                        d.on_action(|_: &gpui_kit::component::input::Escape, _, cx| cx.stop_propagation())
                    })
                    .child(Editor::new(&script.field).h(relative(1.)).aria_label("Code JavaScript")),
            )
            .child(inserts)
            .child(if let Some(error) = &script.error {
                bold(format!("Syntaxe à corriger · {error}"), 13., t.text).truncate()
            } else {
                text(
                    "À chaque appui, le script reçoit event. Le mode Test simule l’appui sans exécuter le code.",
                    13.,
                    t.sub,
                )
            })
    }
}
