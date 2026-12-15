//! Preferences for the next routing transition. The engine owns activation and restoration.
use super::*;
use editor::Op;
use neuron_core::DeviceId;
use neuron_io::config::{OnStart, OnStop, Switching};

#[derive(Clone, PartialEq, Eq)]
pub struct Draft {
    pub id: DeviceId,
    pub rule: Switching,
    pub error: Option<String>,
    stop: bool,
}

impl Session {
    pub fn can_switch_automatically(&self) -> bool {
        self.device_ready()
            && self.unit().identified
            && self.unit().reading.as_ref().is_some_and(|r| r.active_name().is_some())
    }
}

// Stop offers the same choices as start plus restoration of the previous slot.
fn choice(rule: Switching, stop: bool) -> OnStop {
    if stop {
        return rule.stop;
    }
    match rule.start {
        OnStart::Keep => OnStop::Keep,
        OnStart::Profile(n) => OnStop::Profile(n),
    }
}

fn options(s: &Session, stop: bool) -> Vec<(OnStop, String)> {
    let mut list = vec![(OnStop::Keep, "Ne rien changer".into())];
    let unit = s.unit();
    let kind = if unit.kind == Device::Keyboard { "Couche" } else { "Profil" };
    for (n, name) in unit.reading.as_ref().unwrap().choices() {
        let mut label = format!("{kind} {n}");
        if label != name {
            label.push_str(" · ");
            label.push_str(name);
        }
        list.push((OnStop::Profile(n), label));
    }
    if stop {
        let label = if unit.kind == Device::Keyboard { "Couche précédente" } else { "Profil précédent" };
        list.push((OnStop::Previous, label.into()));
    }
    list
}

impl Draft {
    fn select(&mut self, stop: bool, value: OnStop) {
        self.error = None;
        self.stop = stop;
        if stop {
            self.rule.stop = value;
        } else {
            self.rule.start = match value {
                OnStop::Keep => OnStart::Keep,
                OnStop::Profile(n) => OnStart::Profile(n),
                OnStop::Previous => return,
            };
        }
    }

    pub fn available(&self, s: &Session) -> bool {
        s.can_switch_automatically() && s.unit().id == self.id
    }

    pub fn can_save(&self, s: &Session) -> bool {
        if !self.available(s) {
            return false;
        }
        let saved = s.unit().switching;
        // A missing saved slot can be left alone when changing the other column.
        saved != self.rule
            && [false, true].into_iter().all(|stop| {
                let selected = choice(self.rule, stop);
                selected == choice(saved, stop) || options(s, stop).iter().any(|(v, _)| *v == selected)
            })
    }

    pub fn hint(&self, s: &Session, demo: bool) -> &str {
        if let Some(error) = &self.error {
            error
        } else if demo {
            "Mode démo · Ces choix restent en mémoire."
        } else if s.unit().shared_switching {
            "Une ancienne règle s’applique aussi à cette connexion partagée. Ces choix ne la remplacent pas."
        } else if self.rule.stop == OnStop::Previous && matches!(self.rule.start, OnStart::Profile(_)) {
            if s.unit().kind == Device::Keyboard {
                "Neuron rétablit la couche précédente si celle qu’il a activée est toujours en cours."
            } else {
                "Neuron rétablit le profil précédent si celui qu’il a activé est toujours en cours."
            }
        } else {
            "Ces réglages prendront effet au prochain démarrage ou arrêt du routage."
        }
    }
}

impl Studio {
    pub(super) fn open_switching(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Configure || self.is_saving() || !self.session.can_switch_automatically() {
            return;
        }
        let unit = self.session.unit();
        let draft = Draft { id: unit.id.clone(), rule: unit.switching, stop: false, error: None };
        self.open_op(Op::Automatic(draft), w, cx);
    }

    pub(super) fn switching_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(Op::Automatic(draft)) = &mut self.modal else { return };
        if !draft.available(&self.session) {
            return;
        }
        match key {
            "left" | "right" => draft.stop = key == "right",
            "up" | "down" => {
                let list = options(&self.session, draft.stop);
                let current = list.iter().position(|(v, _)| *v == choice(draft.rule, draft.stop));
                let next = if key == "down" {
                    current.map_or(0, |i| (i + 1) % list.len())
                } else {
                    (current.unwrap_or(0) + list.len() - 1) % list.len()
                };
                draft.select(draft.stop, list[next].0);
            }
            _ => return,
        }
        cx.notify();
    }

    pub(super) fn switching_panel(&self, draft: &Draft, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let keyboard = s.unit().kind == Device::Keyboard;
        let mut columns = row().items_start().gap(px(12.));
        for stop in [false, true] {
            let (id, heading, glyph) = if stop {
                ("routing-stop", "Pause ou arrêt de Neuron", "pause")
            } else {
                ("routing-start", "Lancement ou reprise", "play")
            };
            let selected = choice(draft.rule, stop);
            let mut list = options(s, stop);
            let available = list.len();
            if let OnStop::Profile(n) = selected
                && !list.iter().any(|(v, _)| *v == selected)
            {
                let kind = if keyboard { "Couche" } else { "Profil" };
                list.push((selected, format!("{kind} {n} · Indisponible")));
            }
            let mut column = col().flex_1().min_w_0().gap(px(3.)).child(
                row()
                    .gap(px(7.))
                    .h(px(26.))
                    .px(px(4.))
                    .child(icon(glyph, 14., t.sub))
                    .child(bold(heading, 13., t.text)),
            );
            let mut items = col()
                .gap(px(2.))
                .p(px(5.))
                .rounded(px(11.))
                .border_1()
                .border_color(rgb(if draft.stop == stop { t.dim } else { t.stroke }));
            for (i, (value, label)) in list.into_iter().enumerate() {
                let on = value == selected;
                let missing = i >= available;
                let color = if missing {
                    t.dim
                } else if on {
                    t.text
                } else {
                    t.sub
                };
                let key: ElementId = match value {
                    OnStop::Keep => (id, 0usize).into(),
                    OnStop::Previous => "routing-previous".into(),
                    OnStop::Profile(_) if missing => (if stop { "missing-stop" } else { "missing-start" }).into(),
                    OnStop::Profile(n) => (id, n as usize).into(),
                };
                items = items.child(
                    button(key, format!("{heading} · {label}"), cx, move |studio, _, _| {
                        if !missing && let Some(Op::Automatic(d)) = &mut studio.modal {
                            d.select(stop, value);
                        }
                    })
                    .aria_selected(on)
                    .h(px(30.))
                    .px(px(8.))
                    .justify_start()
                    .when(on, |d| d.bg(rgb(t.tint)))
                    .when(!on, |d| d.hover(move |d| d.bg(rgb(t.hover))))
                    .when(missing, |d| d.cursor_default())
                    .child(text(label.clone(), 13., color).flex_1().min_w_0().truncate())
                    .when(on, |d| d.child(icon("check", 14., color)))
                    .tooltip(move |w, cx| Tooltip::new(label.clone()).build(w, cx)),
                );
            }
            column = column.child(items);
            columns = columns.child(column);
        }
        col()
            .gap(px(12.))
            .child(
                row()
                    .gap(px(7.))
                    .child(icon(if s.unit().kind.is_mouse() { "mouse" } else { "keyboard" }, 15., t.sub))
                    .child(bold(s.unit().name.clone(), 13., t.sub).truncate()),
            )
            .child(columns)
    }
}
