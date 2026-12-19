//! One on-demand reading, scoped to the current native key inspector.
use super::*;
use neuron_io::TartarusKey;

pub(crate) struct Reading {
    key: TartarusKey,
    state: State,
}

enum State {
    Loading(u64),
    Ready(Option<[u8; 2]>),
    Failed,
}

impl Studio {
    fn inspected_key(&self) -> Option<TartarusKey> {
        let s = &self.session;
        let profile = s.stick_slot()?;
        let r = s.unit().reading.as_ref()?;
        let profiles = r.razer.as_ref()?;
        if self.popup.is_none() || !r.supports_stick_edit || !s.native_editable() || profiles.active != profile {
            return None;
        }
        Some(TartarusKey {
            unit: s.unit().id.0.clone(),
            address: r.address.clone(),
            profile,
            keymap: s.keymaps()?.active,
            key: *profiles.buttons.get(&s.control().id)?,
            hypershift: s.active_layer() == 1,
        })
    }

    fn read_key_points(&mut self, key: &TartarusKey, cx: &mut Context<Self>) {
        if self.inventory_pending()
            || self.is_saving()
            || self.inspected_key().as_ref() != Some(key)
            || matches!(self.key_points, Some(Reading { state: State::Loading(_), .. }))
        {
            return;
        }
        let Some(live) = &mut self.live else {
            self.key_points = Some(Reading { key: key.clone(), state: State::Ready(demo::key_points(key)) });
            return;
        };
        live.preview_token += 1;
        let token = live.preview_token;
        self.key_points = Some(Reading { key: key.clone(), state: State::Loading(token) });
        // Interaction tests supply the reply without starting a transport.
        let Some(reader) = live.reader.clone() else { return };
        let key = key.clone();
        let task = cx.background_spawn(async move { reader.tartarus_points(key) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |studio, cx| studio.finish_key_points(token, result, cx));
        })
        .detach();
    }

    pub(crate) fn finish_key_points(
        &mut self,
        token: u64,
        result: Result<Option<[u8; 2]>, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(Reading { key, state: State::Loading(request) }) = &self.key_points else { return };
        if *request != token {
            return;
        }
        if self.inventory_pending() || self.is_saving() || self.inspected_key().as_ref() != Some(key) {
            self.key_points = None;
        } else {
            self.key_points = Some(Reading { key: key.clone(), state: result.map_or(State::Failed, State::Ready) });
        }
        cx.notify();
    }

    pub(super) fn key_points_panel(&self, cx: &Context<Self>) -> Option<Div> {
        let key = self.inspected_key()?;
        let t = self.theme;
        let panel = col().mx(px(7.)).mt(px(3.)).gap(px(4.)).flex_shrink_0();
        if self.inventory_pending() || self.is_saving() {
            return Some(panel.child(text("Ferme ce panneau pour actualiser le pavé.", 12., t.sub)));
        }
        let state = self.key_points.as_ref().filter(|r| r.key == key).map(|r| &r.state);
        let scope = format!("Profil {} · Disposition {}", key.profile, key.keymap);
        let header = row().h(px(26.)).child(text(scope.clone(), 12., t.sub)).child(gap());
        let header = if matches!(state, Some(State::Loading(_))) {
            header.child(text("Lecture…", 12., t.sub))
        } else {
            let label = if state.is_some() { "Relire" } else { "Lire les seuils" };
            let hint = format!("{label} · {scope} · {}", self.session.layer_name(self.session.active_layer()));
            header.child(
                button("read-key-points", hint, cx, move |s, _, cx| s.read_key_points(&key, cx))
                    .h(px(25.))
                    .px(px(8.))
                    .bg(rgb(t.raised))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(bold(label, 12., t.text)),
            )
        };
        let panel = panel.child(header);
        let message = match state {
            Some(State::Ready(Some([press, release]))) => {
                let title = if self.live.is_none() { "Valeurs brutes · Démo" } else { "Valeurs brutes" };
                let value = |label, n: u8| {
                    row().gap(px(5.)).child(text(label, 12., t.sub)).child(bold(n.to_string(), 13., t.text))
                };
                let values = col()
                    .id("key-points")
                    .test_support()
                    .aria_label(format!("{title} · Activation {press} · Relâchement {release}"))
                    .child(section(title, t))
                    .child(
                        row()
                            .justify_between()
                            .child(value("Activation", *press))
                            .child(value("Relâchement", *release)),
                    );
                return Some(panel.child(values));
            }
            Some(State::Ready(None)) => "Aucun seuil signalé pour cette touche.",
            Some(State::Failed) => {
                "Lecture impossible. Les dispositions active et d’édition doivent correspondre. Ferme ce panneau et actualise avec ⌘R."
            }
            _ => return Some(panel),
        };
        Some(panel.child(text(message, 12., t.text).id("key-points").test_support().aria_label(message)))
    }
}
