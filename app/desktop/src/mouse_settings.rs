//! Each choice previews one change. Selecting another row replaces that preview.
use super::*;
use editor::Op;
use neuron_devices::razer::mouse::{
    Setting::{self, *},
    Settings,
};
use neuron_io::MouseEdit;

pub(super) fn demo() -> Settings {
    [(Wheel, 0), (SmartReel, 0), (Acceleration, 1), (IdleMinutes, 15), (LowPowerPercent, 30)].into()
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Group {
    Wheel,
    Power,
}

impl Group {
    pub(super) fn of(setting: Setting) -> Self {
        match setting {
            Wheel | SmartReel | Acceleration => Self::Wheel,
            IdleMinutes | LowPowerPercent => Self::Power,
        }
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Wheel => "Molette",
            Self::Power => "Autonomie",
        }
    }

    fn settings(self) -> impl Iterator<Item = Setting> {
        Setting::ALL.into_iter().filter(move |&s| Self::of(s) == self)
    }
}

fn label(setting: Setting) -> &'static str {
    match setting {
        Wheel => "Mode",
        SmartReel => "Smart-Reel",
        Acceleration => "Accélération",
        IdleMinutes => "Mise en veille",
        LowPowerPercent => "Économie d’énergie",
    }
}

fn value(setting: Setting, n: u16) -> String {
    match setting {
        Wheel => if n == 0 { "Crantée" } else { "Roue libre" }.into(),
        SmartReel | Acceleration => if n == 0 { "Non" } else { "Oui" }.into(),
        IdleMinutes => format!("{n} min"),
        LowPowerPercent => format!("{n} %"),
    }
}

impl Studio {
    fn mouse_edit(&self, setting: Setting) -> Option<MouseEdit> {
        let unit = self.session.units.get(self.session.slot)?;
        let r = unit.reading.as_ref()?;
        if !self.session.device_ready() || !unit.identified || !r.mouse || r.bluetooth || !r.can_edit_mouse {
            return None;
        }
        let active = r.active?;
        if !r.razer.as_ref()?.slots.iter().any(|slot| slot.number == active) {
            return None;
        }
        let before = *r.mouse_settings.get(&setting)?;
        Some(MouseEdit { unit: unit.id.0.clone(), address: r.address.clone(), active, setting, before, after: before })
    }

    fn mouse_current(&self, edit: &MouseEdit) -> bool {
        self.mouse_edit(edit.setting).is_some_and(|mut now| {
            now.after = edit.after;
            &now == edit
        })
    }

    pub(super) fn mouse_settings_button(&self, group: Group, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let first = group.settings().find_map(|k| self.mouse_edit(k))?;
        let (id, symbol) = match group {
            Group::Wheel => ("mouse-wheel", "mouse"),
            Group::Power => ("mouse-power", "battery"),
        };
        let t = self.theme;
        Some(
            button(id, group.title(), cx, move |s, w, cx| {
                if !s.is_saving() && s.mouse_current(&first) {
                    s.open_op(Op::MouseSetting(first.clone()), w, cx)
                }
            })
            .w_full()
            .h(px(34.))
            .px(px(8.))
            .gap(px(8.))
            .hover(move |d| d.bg(rgb(t.raised)))
            .child(icon(symbol, 15., t.sub))
            .child(bold(group.title(), 13., t.text))
            .child(gap())
            .child(icon("chevron-right", 14., t.dim)),
        )
    }

    #[cfg(feature = "snapshots")]
    pub(super) fn preview_mouse(&mut self, setting: Setting, after: u16, w: &mut Window, cx: &mut Context<Self>) {
        let mut edit = self.mouse_edit(setting).unwrap();
        edit.after = after;
        self.open_op(Op::MouseSetting(edit), w, cx);
    }

    pub(super) fn mouse_panel(&self, edit: &MouseEdit, cx: &Context<Self>) -> Div {
        let t = self.theme;
        if !self.mouse_current(edit) {
            return text("La souris ou ses réglages ont changé. Rouvre les réglages.", 13., t.sub);
        }
        let mut menu = col().w(px(224.)).gap(px(4.));
        for item in Group::of(edit.setting).settings().filter_map(|k| self.mouse_edit(k)) {
            let key = item.setting;
            let active = edit.setting == key;
            let current = value(key, item.before);
            menu = menu.child(
                button(("mouse-option", key as usize), label(key), cx, move |s, w, cx| {
                    if !active && s.mouse_current(&item) {
                        s.open_op(Op::MouseSetting(item.clone()), w, cx)
                    }
                })
                .w_full()
                .px(px(9.))
                .h(px(35.))
                .aria_selected(active)
                .when(active, |d| d.bg(rgb(t.raised)))
                .hover(move |d| d.bg(rgb(t.hover)))
                .child(bold(label(key), 13., if active { t.text } else { t.sub }))
                .child(gap())
                .child(text(current, 12., if active { t.accent } else { t.sub })),
            );
        }
        let key = edit.setting;
        let blocked = key == SmartReel && self.mouse_edit(Wheel).is_none_or(|m| m.before != 0);
        let hint = match key {
            Wheel => "Choisis une rotation par crans ou sans résistance. Ce changement est temporaire.",
            SmartReel if blocked => "Choisis d’abord le mode cranté pour régler Smart-Reel.",
            SmartReel => "Passe automatiquement en roue libre quand tu fais tourner la molette rapidement.",
            Acceleration => "Augmente la distance parcourue quand tu accélères le défilement.",
            IdleMinutes => "La souris se met en veille après cette durée sans mouvement ni clic.",
            LowPowerPercent => "La souris passe en économie d’énergie quand la batterie atteint ce seuil.",
        };
        let mut detail = col()
            .flex_1()
            .min_w_0()
            .gap(px(12.))
            .pt(px(6.))
            .child(bold(label(key), 16., t.text))
            .child(text(hint, 13., t.sub));
        if !blocked {
            let mut options = segments(t);
            for &n in key.choices() {
                let selected = edit.after == n;
                let name = value(key, n);
                options = options.child(
                    segment(t, selected, ("mouse-value", usize::from(n)), name.clone(), cx, move |s, _, _| {
                        if let Some(Op::MouseSetting(e)) = &mut s.modal
                            && e.setting == key
                        {
                            e.after = n
                        }
                    })
                    .flex_1()
                    .child(bold(name, 13., t.segment_ink(selected))),
                );
            }
            detail = detail.child(options);
        }
        let demo = self.live.is_none();
        let enabled = !blocked && edit.before != edit.after && !self.is_saving();
        let action = if demo { "Simuler" } else { "Appliquer" };
        let target = edit.clone();
        let caption = if enabled {
            format!("{} · {} → {}", label(key), value(key, edit.before), value(key, edit.after))
        } else {
            self.session.unit().name.clone()
        };
        col()
            .gap(px(14.))
            .child(
                row()
                    .gap(px(18.))
                    .items_stretch()
                    .child(menu)
                    .child(div().w(px(1.)).flex_shrink_0().bg(rgb(t.stroke)))
                    .child(detail),
            )
            .child(line(t))
            .child(
                row()
                    .gap(px(8.))
                    .child(bold(caption, 13., t.sub).truncate())
                    .child(gap())
                    .child(
                        button("cancel-op", "Annuler", cx, Self::close_op)
                            .h(px(35.))
                            .px(px(12.))
                            .child(bold("Annuler", 13., t.sub)),
                    )
                    .child(
                        button_with_click("apply-mouse", action, cx, move |s, event, w, cx| {
                            if enabled
                                && event.click_count() == 1
                                && !s.is_saving()
                                && s.mouse_current(&target)
                                && matches!(&s.modal,Some(Op::MouseSetting(e)) if e==&target)
                            {
                                s.close_op(w, cx);
                                s.run(neuron_runtime::HardwareCommand::MouseSetting(target.clone()), cx);
                            }
                        })
                        .h(px(35.))
                        .px(px(14.))
                        .bg(rgb(t.text))
                        .when(!enabled, |d| d.opacity(0.4).cursor_default())
                        .child(bold(action, 13., t.bg)),
                    ),
            )
    }
}
