use super::*;
use gpui_kit::component::input::Input;
use neuron_runtime::changes::HostStatus;

const EXAMPLES: &[(&str, &str)] = &[
    ("Afficher un message", "neuron.hud.text(\"Bonjour\");"),
    ("Masquer le message", "neuron.hud.hide();"),
    ("Saisir du texte", "neuron.type(\"Été\");"),
    ("Envoyer un raccourci", "neuron.press(\"gui+c\");"),
    ("Écrire dans le journal", "console.log(event.input);"),
    ("Ignorer les répétitions", "if (event.repeat) return;"),
];

impl Studio {
    fn module_list(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut files = col().id("module-list").flex_1().min_h_0().overflow_y_scroll().gap(px(4.));
        for (i, d) in self.modules.files.iter().enumerate() {
            let selected = self.modules.current == i;
            let name = format!("{}.js", d.name);
            files = files.child(
                button(("module", i), name.clone(), cx, move |s, w, cx| s.select_module(i, w, cx))
                    .aria_selected(selected)
                    .h(px(38.))
                    .px(px(10.))
                    .justify_start()
                    .when_else(selected, |b| b.bg(rgb(t.tint)), |b| b.hover(move |b| b.bg(rgb(t.hover))))
                    .child(icon("file-code", 16., if selected { t.text } else { t.sub }))
                    .child(bold(name, 13., if selected { t.text } else { t.sub }).flex_1().truncate())
                    .when(d.dirty(cx), |b| b.child(dot(t.text))),
            );
        }
        col()
            .w(px(NAV))
            .flex_shrink_0()
            .bg(rgb(t.panel))
            .border_r_1()
            .border_color(rgb(t.stroke))
            .p(px(12.))
            .gap(px(10.))
            .child(
                row()
                    .px(px(8.))
                    .h(px(34.))
                    .gap(px(6.))
                    .child(section("Modules", t))
                    .child(text(
                        if self.refreshing_modules() { "…".into() } else { self.modules.files.len().to_string() },
                        12.,
                        t.dim,
                    ))
                    .child(gap())
                    .child(tool("refresh-cw", "Actualiser les fichiers", t, cx, |s, w, cx| {
                        s.load_modules(false, w, cx)
                    })),
            )
            .child(files)
            .child(line(t))
            .child(
                button("module-new", "Nouveau module", cx, |s, w, cx| s.open_op(Op::AddModule, w, cx))
                    .h(px(36.))
                    .bg(rgb(t.raised))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(icon("plus", 15., t.sub))
                    .child(bold("Nouveau module", 13., t.text)),
            )
    }

    fn module_help(&self, d: &Document, cx: &Context<Self>) -> Stateful<Div> {
        let t = self.theme;
        let busy = self.modules.previewing;
        let label = if busy { "Simulation…" } else { "Simuler" };
        let mut help = col()
            .id("module-help")
            .w(px(264.))
            .flex_shrink_0()
            .overflow_y_scroll()
            .bg(rgb(t.panel))
            .border_l_1()
            .border_color(rgb(t.stroke))
            .p(px(18.))
            .gap(px(12.))
            .child(section("Appel d’essai", t))
            .child(Input::new(d.call.as_ref().unwrap()).id("module-call").aria_label("Appel d’essai"))
            .child(
                button("module-preview", label, cx, |s, _, cx| s.preview_module(cx))
                    .h(px(34.))
                    .bg(rgb(t.raised))
                    .when_else(busy, |b| b.opacity(0.55).cursor_default(), |b| b.hover(move |b| b.bg(rgb(t.hover))))
                    .child(icon("play", 15., t.sub))
                    .child(bold(label, 13., t.text)),
            )
            .child(text(
                "Simule un appui sur F13 avec ce module seul. Les effets s’affichent dans la console.",
                13.,
                t.sub,
            ))
            .child(line(t))
            .child(section("Insérer dans le code", t));
        for (i, &(label, code)) in EXAMPLES.iter().enumerate() {
            help = help.child(
                button(("module-example", i), label, cx, move |s, w, cx| {
                    if let Some(field) = s.modules.active().and_then(|d| d.field.as_ref()) {
                        field.update(cx, |field, cx| {
                            field.replace(code.to_owned(), w, cx);
                            cx.emit(InputEvent::Change);
                            field.focus(w, cx);
                        });
                    }
                })
                .justify_start()
                .hover(move |b| b.bg(rgb(t.hover)))
                .child(col().gap(px(2.)).child(bold(label, 13., t.text)).child(text(code, 12., t.sub))),
            );
        }
        let fields = "event.device  ·  Appareil\nevent.input  ·  Entrée\nevent.combo  ·  Raccourci\nevent.release  ·  Relâchement";
        help.child(line(t)).child(section("Événement", t)).child(text(fields, 12., t.sub).line_height(px(20.)))
    }

    pub(crate) fn scripts(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let page = row().items_stretch().flex_1().min_h_0().child(self.module_list(cx));
        let Some(d) = self.modules.active() else {
            return page.child(
                col()
                    .flex_1()
                    .min_w_0()
                    .p(px(18.))
                    .child(
                        col()
                            .flex_1()
                            .items_center()
                            .justify_center()
                            .gap(px(12.))
                            .child(icon("file-code", 32., t.sub))
                            .child(bold("Aucun module", 19., t.text))
                            .child(text("Crée un module pour partager du code entre plusieurs actions.", 14., t.sub)),
                    )
                    .child(self.script_console(cx)),
            );
        };
        let mut bar = row()
            .gap(px(10.))
            .h(px(36.))
            .flex_shrink_0()
            .child(bold(format!("{}.js", d.name), 17., t.text).truncate())
            .child(gap());
        if d.dirty(cx) {
            bar = bar.child(tool("undo-2", "Abandonner le brouillon", t, cx, |s, w, cx| {
                s.open_op(Op::DiscardModule, w, cx)
            }));
        }
        if d.saved.is_some() {
            bar = bar.child(tool("trash", "Supprimer le module", t, cx, |s, w, cx| s.open_op(Op::DeleteModule, w, cx)));
        }
        bar = bar
            .child(
                button("module-check", "Vérifier la syntaxe", cx, |s, _, cx| s.check_module(cx))
                    .h(px(34.))
                    .px(px(12.))
                    .border_1()
                    .border_color(rgb(t.stroke))
                    .hover(move |b| b.bg(rgb(t.hover)))
                    .child(icon("shield-check", 15., t.sub))
                    .child(bold("Vérifier", 13., t.text)),
            )
            .child(
                button("module-save", "Enregistrer le module", cx, |s, w, cx| s.write_module(false, w, cx))
                    .h(px(34.))
                    .px(px(12.))
                    .bg(rgb(t.text))
                    .when(!d.dirty(cx), |b| b.opacity(0.35).cursor_default())
                    .child(bold("Enregistrer", 13., t.bg)),
            );
        let note = match &self.live {
            None => "Démo · Modifications en mémoire uniquement.",
            Some(l) if matches!(l.host, HostStatus::Paused | HostStatus::Interrupted) => {
                "En pause · Les modules seront chargés à la reprise."
            }
            _ => {
                "Enregistrer ou supprimer recharge tous les modules. Le code hors fonction peut s’exécuter immédiatement."
            }
        };
        let status = match &d.check {
            Some(Ok(())) => "Syntaxe valide".to_owned(),
            Some(Err(e)) => format!("Syntaxe à corriger · {e}"),
            None if d.dirty(cx) => "Brouillon · ⌘S pour enregistrer".into(),
            None => "JavaScript  ·  ⌘Entrée pour vérifier la syntaxe".into(),
        };
        let content = col().flex_1().min_w_0().p(px(18.)).gap(px(14.)).child(bar).child(
            col()
                .flex_1()
                .min_h_0()
                .rounded(px(10.))
                .border_1()
                .border_color(rgb(t.stroke))
                .overflow_hidden()
                .child(Editor::new(d.field.as_ref().unwrap()).h(relative(1.)).aria_label("Code du module"))
                .child(line(t))
                .child(
                    row()
                        .h(px(36.))
                        .flex_shrink_0()
                        .px(px(12.))
                        .bg(rgb(t.panel))
                        .gap(px(8.))
                        .child(dot(if matches!(d.check, Some(Ok(()))) { t.green } else { t.sub }))
                        .child(
                            text(status.clone(), 13., t.text)
                                .truncate()
                                .id("module-status")
                                .tooltip(move |w, cx| Tooltip::new(status.clone()).build(w, cx)),
                        ),
                ),
        );
        page.child(content.child(self.script_console(cx)).child(text(note, 12., t.sub))).child(self.module_help(d, cx))
    }
}
