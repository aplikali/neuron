//! Only explicit readings on the same inspected key can be compared.
use super::*;
use neuron_io::TartarusKey;

pub(crate) struct Reading {
    key: TartarusKey,
    state: State,
    other: Option<[u8; 2]>,
}

enum State {
    Unread,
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

    // Called only on a direct Standard / Hypershift switch. In-flight requests
    // and missing readings never become a reference, even on a round trip.
    pub(super) fn previous_layer_points(&self) -> Option<Reading> {
        let Reading { key, state: State::Ready(Some(points)), .. } = self.key_points.as_ref()? else {
            return None;
        };
        let next = TartarusKey { hypershift: !key.hypershift, ..key.clone() };
        (self.inspected_key()? == next).then_some(Reading { key: next, state: State::Unread, other: Some(*points) })
    }

    fn read_key_points(&mut self, key: &TartarusKey, cx: &mut Context<Self>) {
        if self.inventory_pending()
            || self.is_saving()
            || self.inspected_key().as_ref() != Some(key)
            || matches!(&self.key_points, Some(Reading { key: pending, state: State::Loading(_), .. }) if pending == key)
        {
            return;
        }
        let other = self.key_points.as_ref().filter(|r| r.key == *key).and_then(|r| r.other);
        let Some(live) = &mut self.live else {
            self.key_points = Some(Reading { key: key.clone(), state: State::Ready(demo::key_points(key)), other });
            return;
        };
        live.preview_token += 1;
        let token = live.preview_token;
        self.key_points = Some(Reading { key: key.clone(), state: State::Loading(token), other });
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
        let Some(Reading { key, state: State::Loading(request), other }) = &self.key_points else { return };
        if *request != token {
            return;
        }
        if self.inventory_pending() || self.is_saving() || self.inspected_key().as_ref() != Some(key) {
            self.key_points = None;
        } else {
            self.key_points =
                Some(Reading { key: key.clone(), state: result.map_or(State::Failed, State::Ready), other: *other });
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
        let reading = self.key_points.as_ref().filter(|r| r.key == key);
        let state = reading.map(|r| &r.state);
        let other = reading.and_then(|r| r.other);
        let hypershift = key.hypershift;
        let scope = format!("Profil {} · Disposition {}", key.profile, key.keymap);
        let header = row().h(px(26.)).child(text(scope.clone(), 12., t.sub)).child(gap());
        let header = if matches!(state, Some(State::Loading(_))) {
            header.child(text("Lecture…", 12., t.sub))
        } else {
            let label = match state {
                Some(State::Unread) => "Lire et comparer",
                None => "Lire les seuils",
                _ => "Relire",
            };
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
                if let Some(previous) = other {
                    let current = [*press, *release];
                    let [normal, shifted] = if hypershift { [previous, current] } else { [current, previous] };
                    let standard = self.session.layer_name(0).to_owned();
                    let hypershift_name = self.session.layer_name(1).to_owned();
                    let description = format!(
                        "{title} · Activation / Relâchement · {standard} {} / {} · {hypershift_name} {} / {}",
                        normal[0], normal[1], shifted[0], shifted[1]
                    );
                    let pair = |name, values: [u8; 2], active| {
                        let ink = if active { t.text } else { t.sub };
                        row()
                            .h(px(19.))
                            .child(text(name, 12., ink).flex_1())
                            .children(values.map(|n| bold(n.to_string(), 13., ink).w(px(83.)).text_center()))
                    };
                    return Some(
                        panel.child(
                            col()
                                .id("point-comparison")
                                .test_support()
                                .aria_label(description)
                                .child(section(title, t))
                                .child(
                                    row().child(gap()).children(
                                        ["Activation", "Relâchement"]
                                            .map(|label| text(label, 12., t.sub).w(px(83.)).text_center()),
                                    ),
                                )
                                .child(pair(standard, normal, !hypershift))
                                .child(pair(hypershift_name, shifted, hypershift)),
                        ),
                    );
                }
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
            Some(State::Failed) => "Lecture impossible. Ferme ce panneau, actualise avec ⌘R puis réessaie.",
            _ => return Some(panel),
        };
        Some(panel.child(text(message, 12., t.text).id("key-points").test_support().aria_label(message)))
    }
}
