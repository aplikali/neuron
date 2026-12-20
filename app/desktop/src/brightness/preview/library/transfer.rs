//! File dialogs belong to a particular library opening. A cancelled or stale prompt
//! must never start file I/O for a different selection.
use super::*;
use std::path::PathBuf;

#[derive(Default)]
pub(super) enum Transfer {
    #[default]
    Idle,
    Waiting,
    Review(Model, Entity<InputState>),
    Message(&'static str),
}

impl Studio {
    fn transfer_panel(&mut self, token: u64, target: &LightingTarget) -> Option<&mut Panel> {
        if self.lighting.1.revision != token {
            return None;
        }
        let current = matches!(&self.modal, Some(Op::LightingPreview(t, _)) if t == target)
            && self.brightness_target().as_ref() == Some(target);
        let panel = self.lighting.1.panel.as_mut()?;
        if !matches!(panel.transfer, Transfer::Waiting) {
            return None;
        }
        if !current {
            panel.transfer = Transfer::Idle;
            return None;
        }
        if self.preferences.lighting_models() != Some(encode(panel.models.as_ref()?)) {
            panel.models = None;
            panel.transfer = Transfer::Idle;
            return None;
        }
        Some(panel)
    }

    pub(super) fn choose_model_file(
        &mut self,
        target: LightingTarget,
        export: Option<Model>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let token = self.lighting.1.revision;
        if self.live.is_none() {
            // The offline demo never opens a system file dialog or touches the filesystem.
            if let Some(panel) = self.transfer_panel(token, &target) {
                if export.is_some() {
                    panel.transfer = Transfer::Message("Simulation · Aucun fichier créé.");
                } else {
                    let light = Field::sample();
                    panel.review(
                        Model {
                            name: "Aurore".into(),
                            naga: false,
                            zones: vec![
                                light,
                                Light { color: 0x548bff, ..light },
                                Light { motion: Motion::Breathing, ..light },
                            ],
                        },
                        w,
                        cx,
                    );
                }
            }
            return;
        }
        let path = if export.is_some() {
            let home = std::env::home_dir().unwrap_or_else(std::env::temp_dir);
            let prompt = cx.prompt_for_new_path(&home, Some("neuron-lighting.json"));
            cx.spawn(async move |_, _| prompt.await.ok()?.ok()?)
        } else {
            let prompt = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Aperçu du modèle".into()),
            });
            cx.spawn(async move |_, _| {
                let mut files = prompt.await.ok()?.ok()??;
                if files.len() == 1 { files.pop() } else { None }
            })
        };
        cx.spawn_in(w, async move |view, cx| {
            let chosen: Option<PathBuf> = path.await;
            let ready = view.update_in(cx, |studio, _, cx| {
                cx.notify();
                let panel = studio.transfer_panel(token, &target)?;
                match chosen {
                    Some(path) => Some(path),
                    None => {
                        panel.transfer = Transfer::Idle;
                        None
                    }
                }
            });
            let Ok(Some(path)) = ready else { return };
            let result = cx
                .background_spawn(async move {
                    match export {
                        Some(model) => file::export(&path, &model).map(|_| None),
                        None => file::read(&path).map(Some),
                    }
                })
                .await;
            let _ = view.update_in(cx, |studio, w, cx| {
                cx.notify();
                let Some(panel) = studio.transfer_panel(token, &target) else { return };
                match result {
                    Ok(Some(model)) => panel.review(model, w, cx),
                    Ok(None) => panel.transfer = Transfer::Message("Modèle exporté au format JSON."),
                    Err(error) => panel.transfer = Transfer::Message(error),
                }
            });
        })
        .detach();
    }
}

impl Panel {
    fn review(&mut self, mut model: Model, w: &mut Window, cx: &mut Context<Studio>) {
        let Some(models) = &self.models else { return };
        if check_name(models, &model.name).is_err() {
            model = model.duplicate(models);
        }
        let field = Studio::editor_field(&model.name, w, cx);
        field.update(cx, |f, cx| {
            f.focus(w, cx);
            f.select_all(w, cx);
        });
        self.transfer = Transfer::Review(model, field);
    }
}
