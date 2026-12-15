//! A separate launch path with no engine, device reader, menu or permission prompts.
use super::{startup::Startup, *};
use neuron_io::config::{Config, FileChange, RestorePlan};
use objc2_app_kit::{NSEvent, NSEventModifierFlags};
use std::{net::TcpListener, path::PathBuf};

pub(super) fn requested() -> bool {
    std::env::args_os().skip(1).any(|s| s == "--restore")
        || NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Option)
}

pub(super) struct Recovery {
    // Keep the normal single-instance lock for the whole session, without serving requests.
    _reservation: Option<TcpListener>,
    config: Option<Config>,
    step: Step,
    scroll: ScrollHandle,
    cursor: usize,
}

enum Step {
    Reading,
    Choose(Vec<String>),
    Review { folder: PathBuf, changes: Vec<(PathBuf, FileChange)>, plan: Option<RestorePlan>, trusted: bool },
    Saving,
    Done(Option<PathBuf>),
    Error(String),
}

fn review(config: Config, name: String) -> Result<Step, String> {
    let plan = config.plan_restore(&name).map_err(|e| e.to_string())?;
    for (path, code) in plan.modules() {
        neuron_script::check_module(code).map_err(|e| format!("{} · {e}", path.display()))?;
    }
    Ok(Step::Review { folder: plan.folder().to_owned(), changes: plan.changes(), plan: Some(plan), trusted: false })
}

impl Studio {
    pub(super) fn open_recovery(&mut self, cx: &mut Context<Self>) {
        let session = background::config_dir().and_then(|dir| {
            let lock = neuron_runtime::remote::reserve()
                .map_err(|_| "Quitte toute autre instance de Neuron avant de relancer la restauration.".to_string())?;
            Ok((Config::new(dir), lock))
        });
        let mut recovery = Recovery::new(Step::Reading);
        match session {
            Ok((config, lock)) => {
                recovery.config = Some(config);
                recovery._reservation = Some(lock);
            }
            Err(message) => recovery.step = Step::Error(message),
        }
        self.startup = Some(Startup::Recovery(Box::new(recovery)));
        self.list_backups(cx);
    }

    fn recovery(&mut self) -> Option<&mut Recovery> {
        match &mut self.startup {
            Some(Startup::Recovery(r)) => Some(r),
            _ => None,
        }
    }

    fn recovery_task(
        &mut self,
        step: Step,
        job: impl FnOnce() -> Result<Step, String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(r) = self.recovery() else { return };
        r.step = step;
        let task = cx.background_spawn(async move { job().unwrap_or_else(Step::Error) });
        cx.spawn(async move |view, cx| {
            let next = task.await;
            let _ = view.update(cx, |studio, cx| {
                if let Some(r) = studio.recovery() {
                    r.scroll = ScrollHandle::new();
                    r.cursor = 0;
                    r.step = next;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn list_backups(&mut self, cx: &mut Context<Self>) {
        let Some(config) = self.recovery().and_then(|r| r.config.clone()) else { return };
        self.recovery_task(
            Step::Reading,
            move || config.configuration_backups().map(Step::Choose).map_err(|e| e.to_string()),
            cx,
        );
    }

    fn inspect_backup(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(Recovery { config: Some(config), step: Step::Choose(names), .. }) = self.recovery() else { return };
        let Some(name) = names.get(i).cloned() else { return };
        let config = config.clone();
        self.recovery_task(
            Step::Reading,
            move || {
                // Give the QuickJS parser a Rust thread's stack instead of the smaller GCD stack.
                std::thread::Builder::new()
                    .spawn(move || review(config, name))
                    .map_err(|e| e.to_string())?
                    .join()
                    .map_err(|_| "Impossible de vérifier les fichiers.".to_string())?
            },
            cx,
        );
    }

    fn toggle_trust(&mut self) {
        if let Some(Recovery { step: Step::Review { trusted, .. }, .. }) = self.recovery() {
            *trusted = !*trusted;
        }
    }

    fn restore_backup(&mut self, cx: &mut Context<Self>) {
        let Some(Recovery { step: Step::Review { plan, trusted: true, changes, .. }, .. }) = self.recovery() else {
            return;
        };
        if changes.is_empty() {
            return;
        }
        let Some(plan) = plan.take() else { return };
        self.recovery_task(Step::Saving, move || plan.restore().map(Step::Done).map_err(|e| e.to_string()), cx);
    }

    pub(super) fn recovery_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(r) = self.recovery() else { return };
        let key = ev.keystroke.key.as_str();
        if r.saving() {
            return;
        }
        if ev.keystroke.modifiers.platform && matches!(key, "w" | "q") {
            cx.quit();
        } else if ev.keystroke.modifiers == Modifiers::default() {
            match (&r.step, key) {
                (Step::Choose(_) | Step::Review { .. }, "up" | "down") => {
                    let len = match &r.step {
                        Step::Choose(names) => names.len(),
                        Step::Review { changes, .. } => changes.len(),
                        _ => unreachable!(),
                    };
                    if len == 0 {
                        return;
                    }
                    r.cursor = (r.cursor + if key == "up" { len - 1 } else { 1 }) % len;
                    r.scroll.scroll_to_item(r.cursor);
                }
                (Step::Choose(_), "enter") if !ev.is_held => {
                    let i = r.cursor;
                    self.inspect_backup(i, cx);
                }
                (Step::Review { .. } | Step::Error(_), "escape") if !ev.is_held => self.list_backups(cx),
                (Step::Review { .. }, "space") if !ev.is_held => self.toggle_trust(),
                (Step::Review { .. }, "enter") if !ev.is_held => self.restore_backup(cx),
                _ => return,
            }
            cx.notify();
        }
    }
}

impl Recovery {
    fn new(step: Step) -> Self {
        Self { _reservation: None, config: None, step, scroll: ScrollHandle::new(), cursor: 0 }
    }

    pub(super) fn saving(&self) -> bool {
        matches!(self.step, Step::Saving)
    }

    pub(super) fn panel(&self, t: Palette, cx: &Context<Studio>) -> Div {
        let (title, help) = match &self.step {
            Step::Choose(names) if names.is_empty() => {
                ("Aucune sauvegarde locale", "Crée une sauvegarde dans les réglages de Neuron.")
            }
            Step::Choose(_) => (
                "Restaurer la configuration",
                "Choisis une sauvegarde de ce Mac pour vérifier les fichiers avant de les remplacer.",
            ),
            Step::Reading => ("Lecture des sauvegardes…", "Vérification des fichiers enregistrés."),
            Step::Saving => ("Restauration en cours…", "Laisse Neuron ouvert pendant la copie."),
            Step::Review { changes, .. } if changes.is_empty() => {
                ("Configuration identique", "Tous les fichiers sont déjà à jour.")
            }
            Step::Review { .. } => (
                "Vérifier les changements",
                "Les fichiers existants seront sauvegardés avant le remplacement. La mémoire des appareils restera intacte.",
            ),
            Step::Error(e) => ("Restauration impossible", e.as_str()),
            Step::Done(_) => (
                "Configuration restaurée",
                "Quitte puis relance Neuron. Un essai de 15 secondes te permettra de vérifier tes commandes.",
            ),
        };
        let mut body = col()
            .w(px(552.))
            .gap(px(14.))
            .child(row().gap(px(8.)).child(dot(t.dim)).child(section("Routage arrêté", t)))
            .child(bold(title, 23., t.text))
            .child(text(help.to_owned(), 14., t.sub));
        let mut actions = row().gap(px(12.));
        let mut list =
            col().id("recovery-files").track_scroll(&self.scroll).max_h(px(224.)).overflow_y_scroll().gap(px(4.));
        let mut reveal = None;
        match &self.step {
            Step::Choose(names) if !names.is_empty() => {
                for (i, name) in names.iter().enumerate() {
                    let label = date_label(name);
                    list = list.child(
                        button(("backup", i), label.clone(), cx, move |s, _, cx| s.inspect_backup(i, cx))
                            .aria_selected(self.cursor == i)
                            .h(px(48.))
                            .px(px(14.))
                            .bg(rgb(t.panel))
                            .border_1()
                            .border_color(rgb(if self.cursor == i { t.dim } else { t.stroke }))
                            .hover(move |d| d.bg(rgb(t.hover)))
                            .child(icon("copy", 16., t.sub))
                            .child(bold(label, 14., t.text))
                            .child(gap())
                            .child(icon("chevron-right", 16., t.sub)),
                    );
                }
                body = body.child(list);
            }
            Step::Review { folder, changes, trusted, .. } => {
                reveal = Some((folder.as_path(), "Voir la sauvegarde"));
                let date = date_label(&folder.file_name().unwrap().to_string_lossy());
                body = body.child(row().child(section(&date, t)).child(gap()).when(changes.len() > 6, |d| {
                    d.child(text(format!("{} fichiers · ↑ ↓ pour parcourir", changes.len()), 12., t.dim))
                }));
                if !changes.is_empty() {
                    for (file, change) in changes {
                        let label = match change {
                            FileChange::Remove => "Supprimer",
                            FileChange::Add => "Ajouter",
                            FileChange::Replace => "Remplacer",
                        };
                        list = list.child(
                            row()
                                .h(px(34.))
                                .flex_shrink_0()
                                .px(px(10.))
                                .rounded(px(6.))
                                .bg(rgb(t.panel))
                                .gap(px(8.))
                                .child(text(file.display().to_string(), 13., t.text).flex_1().min_w_0().truncate())
                                .child(bold(label, 12., t.sub)),
                        );
                    }
                    body = body
                        .child(list)
                        .child(text("Les scripts restaurés pourront s’exécuter lors du prochain essai.", 13., t.sub))
                        .child(
                            button("trust-backup", "Je fais confiance à cette sauvegarde", cx, |s, _, _| {
                                s.toggle_trust()
                            })
                            .role(Role::CheckBox)
                            .aria_toggled(if *trusted { accesskit::Toggled::True } else { accesskit::Toggled::False })
                            .justify_start()
                            .h(px(28.))
                            .child(
                                row()
                                    .size(px(17.))
                                    .border_1()
                                    .border_color(rgb(t.dim))
                                    .rounded(px(4.))
                                    .justify_center()
                                    .when(*trusted, |d| d.bg(rgb(t.text)).child(icon("check", 13., t.bg))),
                            )
                            .child(bold(
                                "Je fais confiance à cette sauvegarde",
                                13.,
                                t.text,
                            )),
                        );
                }
            }
            Step::Done(Some(folder)) => {
                reveal = Some((folder.as_path(), "Voir la copie de secours"));
                body = body.child(text(
                    "Pour revenir en arrière, choisis la copie de secours au démarrage avec ⌥. Si elle contient un fichier invalide, récupère les fichiers manuellement dans le Finder, Neuron fermé.",
                    13., t.sub,
                ));
            }
            Step::Error(_) => {
                if let Some(config) = &self.config {
                    reveal = Some((config.dir(), "Voir le dossier de configuration"));
                }
            }
            _ => {}
        }
        if let Some((folder, label)) = reveal {
            let folder = folder.to_owned();
            actions = actions.child(
                button("show-backup", label, cx, move |_, _, cx| cx.reveal_path(&folder))
                    .h(px(36.))
                    .child(bold(label, 13., t.sub)),
            );
        }
        if !self.saving() {
            let back = matches!(self.step, Step::Review { .. })
                || matches!(self.step, Step::Error(_)) && self.config.is_some();
            let label = if back { "Retour" } else { "Quitter" };
            actions = actions.child(gap()).child(
                button("recovery-back", label, cx, move |s, _, cx| if back { s.list_backups(cx) } else { cx.quit() })
                    .h(px(36.))
                    .px(px(16.))
                    .bg(rgb(t.raised))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(bold(label, 13., t.text)),
            );
            if let Step::Review { trusted, changes, .. } = &self.step
                && !changes.is_empty()
            {
                let action = bold("Restaurer", 13., t.bg);
                actions = if *trusted {
                    actions.child(
                        button("restore", "Restaurer", cx, |s, _, cx| s.restore_backup(cx))
                            .h(px(36.))
                            .px(px(18.))
                            .bg(rgb(t.text))
                            .hover(|d| d.opacity(0.9))
                            .child(action),
                    )
                } else {
                    actions.child(
                        row()
                            .id("restore-disabled")
                            .role(Role::Button)
                            .aria_label("Restaurer, indisponible")
                            .aria_description("Confirme d’abord que tu fais confiance à cette sauvegarde.")
                            .h(px(36.))
                            .px(px(18.))
                            .rounded(px(8.))
                            .bg(rgb(t.dim))
                            .opacity(0.55)
                            .child(action),
                    )
                };
            }
            body = body.child(line(t)).child(actions);
        }
        col().flex_1().items_center().justify_center().child(body)
    }
}

fn date_label(name: &str) -> String {
    let s = &name[7..];
    let mut label =
        format!("{}/{}/{}  ·  {}:{}:{} UTC", &s[8..10], &s[5..7], &s[..4], &s[11..13], &s[13..15], &s[15..17]);
    if s.len() > 17 {
        label.push_str(&format!("  ·  Copie {}", &s[18..]));
    }
    label
}

#[cfg(feature = "snapshots")]
pub(super) fn example(scene: &str) -> Startup {
    use FileChange::*;
    let name = "neuron-2026-12-15-095215";
    let step = match scene {
        "list" => Step::Choose(vec![name.into(), "neuron-2026-12-14-151009".into(), "neuron-2026-12-10-184310".into()]),
        "review" => Step::Review {
            folder: name.into(),
            changes: vec![
                ("profiles/bureau.json".into(), Replace),
                ("profiles/jeu.json".into(), Add),
                ("profiles/test.json".into(), Remove),
                ("scripts/precision.js".into(), Replace),
                ("settings.json".into(), Replace),
                ("shortcuts.json".into(), Replace),
            ],
            plan: None,
            trusted: true,
        },
        "done" => Step::Done(Some("neuron-2026-12-15-110204".into())),
        _ => unreachable!(),
    };
    Startup::Recovery(Box::new(Recovery::new(step)))
}

#[cfg(all(test, feature = "snapshots"))]
mod tests {
    use super::{Config, Recovery, Startup, Step, interactions, startup};
    use gpui_kit::{AppContext, TestAppContext};
    #[gpui_kit::test]
    fn offline_recovery_checks_scripts_requires_trust_and_returns_to_preflight(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt;
        use std::{
            fs,
            time::{SystemTime, UNIX_EPOCH},
        };
        let dir = std::env::temp_dir().join(format!(
            "neuron-recovery-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        let config = Config::new(&dir);
        let source = dir.join("backups/neuron-2026-12-15-110204/scripts");
        fs::create_dir_all(&source).unwrap();
        let script = source.join("sample.js");
        fs::write(&script, "export function broken(").unwrap();
        fs::write(startup::marker(&dir), "confirmed").unwrap();
        fs::write(dir.join("settings.json"), "{}").unwrap();
        let (window, view) = interactions::mount(cx, 1060., 680.);
        cx.update_window(window, |_, _, cx| {
            view.update(cx, |studio, cx| {
                let mut r = Recovery::new(Step::Reading);
                r.config = Some(config.clone());
                studio.startup = Some(Startup::Recovery(Box::new(r)));
                studio.list_backups(cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click(("backup", 0usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |s, _| {
                assert!(matches!(&s.recovery().unwrap().step,Step::Error(e) if e.contains("sample.js")))
            });
            w.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();
        fs::write(&script, "throw new Error('never run')").unwrap();
        cx.update_window(window, |_, w, cx| w.press("enter", cx)).unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.press("enter", cx);
            assert!(w.find("trust-backup").visible());
            assert_eq!(w.find("trust-backup").role(), Some(gpui_kit::Role::CheckBox));
            assert_eq!(w.find("trust-backup").checked(), Some(false));
            assert!(startup::marker(&dir).exists());
            assert_eq!(config.configuration_backups().unwrap().len(), 1);
            w.click("trust-backup", cx);
            assert_eq!(w.find("trust-backup").checked(), Some(true));
            w.click("restore", cx);
            view.update(cx, |s, cx| assert!(!s.allow_close(w, cx)));
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.press("enter", cx);
            view.update(cx, |s, _| {
                assert!(s.live.is_none() && s.menu.is_none());
                assert!(matches!(s.recovery().unwrap().step, Step::Done(Some(_))));
            });
        })
        .unwrap();
        assert!(!startup::marker(&dir).exists());
        assert_eq!(config.configuration_backups().unwrap().len(), 2);
        assert_eq!(fs::read(dir.join("scripts/sample.js")).unwrap(), fs::read(script).unwrap());
        assert!(!dir.join("settings.json").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
