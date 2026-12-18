//! Neuron device actions are draft bindings. The only hardware access here is
//! the same read of stored macros as in the native Defy inspector.
use super::*;
use model::Unit;
use neuron_core::{DeviceCommand as Command, DeviceId, DpiStep, Signal};

fn available(unit: &Unit) -> bool {
    !unit.id.0.contains('@')
        && unit.reading.as_ref().is_some_and(|r| {
            r.status == live::State::Ready
                && match unit.kind {
                    Device::Keyboard => true,
                    Device::Mouse | Device::Naga => r.mouse && (!r.bluetooth || r.razer.is_some()),
                    Device::TartarusV2 => r.razer.is_some(),
                    _ => false,
                }
        })
}

impl Picker {
    fn command(&self) -> Option<Command> {
        match &self.choice {
            Some(Binding::Device { command, .. }) => Some(*command),
            _ => None,
        }
    }

    fn macros(&self) -> usize {
        match &self.stored {
            Some(Ok(stored)) => stored.macros.len().min(u8::MAX as usize),
            _ => 0,
        }
    }
}

impl Studio {
    fn can_hold(&self) -> bool {
        if let Some(edit) = self.shortcut_edit() {
            return edit.hold();
        }
        !matches!(self.inspected_signal(), None | Some(Signal::Wheel(_)))
    }

    pub(super) fn set_target(&self, p: &mut Picker, id: DeviceId, w: &mut Window, cx: &mut Context<Self>) {
        p.target = Some(id.clone());
        p.pad_page = tartarus::Page::for_command(p.command());
        w.focus(&self.focus, cx);
        let Some(unit) = self.session.units.iter().find(|u| u.id == id && available(u)) else { return };
        if unit.kind == Device::Keyboard {
            p.layer_mode = match p.command() {
                Some(Command::Layer { mode, .. })
                    if mode != LayerMode::OneShot && (mode != LayerMode::Hold || self.can_hold()) =>
                {
                    mode
                }
                _ if self.can_hold() => LayerMode::Hold,
                _ => LayerMode::Toggle,
            };
            self.load_stored(p, unit, cx);
        } else if unit.kind.is_mouse() && self.can_hold() && !unit.reading.as_ref().unwrap().bluetooth {
            let initial = match p.command() {
                Some(Command::DpiHold { dpi }) => dpi,
                _ => 400,
            };
            p.dpi = Some(Self::dpi_field(initial, w, cx));
        }
    }

    // Revalidate at Apply as an existing binding may refer to a missing slot,
    // a disconnected mouse or a command unavailable over its current transport.
    pub(super) fn device_assignment(&self, p: &Picker, cx: &App) -> Option<Binding> {
        let id = p.target.as_ref()?;
        let unit = self.session.units.iter().find(|u| &u.id == id && available(u))?;
        let r = unit.reading.as_ref()?;
        let mut command = p.command()?;
        if command.held() && !self.can_hold() {
            return None;
        }
        match command {
            Command::Wheel { .. }
                if unit.kind.is_mouse()
                    && !r.bluetooth
                    && r.can_edit_mouse
                    && r.mouse_settings.contains_key(&neuron_devices::razer::mouse::Setting::Wheel) => {}
            Command::DpiStage { stage }
                if unit.kind.is_mouse()
                    && !r.bluetooth
                    && r.can_select_dpi_stage
                    && (1..=r.stages.len()).contains(&usize::from(stage)) => {}
            Command::Dpi { .. } if unit.kind.is_mouse() && !r.bluetooth => {}
            Command::DpiHold { .. } if unit.kind.is_mouse() && !r.bluetooth => {
                let dpi = Self::read_dpi(p.dpi.as_ref()?, cx)?;
                if !(100..=30_000).contains(&dpi) || dpi % 50 != 0 {
                    return None;
                }
                command = Command::DpiHold { dpi };
            }
            Command::Tartarus { action } if tartarus::valid(unit, action) => {}
            Command::Profile { profile } if r.razer.as_ref()?.slots.iter().any(|s| s.number == profile) => {}
            Command::Layer { layer, mode }
                if unit.kind == Device::Keyboard
                    && mode != LayerMode::OneShot
                    && (1..=r.layers.len()).contains(&usize::from(layer)) => {}
            Command::Macro { number }
                if unit.kind == Device::Keyboard && (1..=p.macros()).contains(&usize::from(number)) => {}
            _ => return None,
        }
        Some(Binding::Device { device: id.clone(), command })
    }

    fn targets(&self, cx: &App) -> Vec<&Unit> {
        Library::Devices
            .results(&self.session, &self.search.read(cx).value())
            .into_iter()
            .map(|i| &self.session.units[i])
            .filter(|u| available(u))
            .collect()
    }

    pub(crate) fn choosing_device(&self) -> bool {
        self.picker.as_ref().is_some_and(|p| p.kind == Kind::Device && p.target.is_none())
    }

    pub(crate) fn move_device_target(&mut self, down: bool, cx: &App) {
        let n = self.targets(cx).len();
        if n == 0 {
            return;
        }
        let p = self.picker.as_mut().unwrap();
        let i = if down { p.cursor.map_or(0, |i| (i + 1) % n) } else { (p.cursor.unwrap_or(0) + n - 1) % n };
        p.cursor = Some(i);
        p.scroll.scroll_to_item(i);
    }

    pub(super) fn accept_device(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.choosing_device() {
            let i = self.picker.as_ref().unwrap().cursor.unwrap_or(0);
            if let Some(unit) = self.targets(cx).get(i) {
                self.choose_target(unit.id.clone(), w, cx);
            }
        } else {
            self.apply(w, cx);
        }
    }

    pub(crate) fn choose_target(&mut self, id: DeviceId, w: &mut Window, cx: &mut Context<Self>) {
        let mut p = Picker::new(Kind::Device);
        p.offboard = self.offboard_key();
        self.set_target(&mut p, id, w, cx);
        self.picker = Some(p);
        cx.notify();
    }

    fn target_list(&self, p: &Picker, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let targets = self.targets(cx);
        let mut list =
            col().id("device-targets").track_scroll(&p.scroll).max_h(px(250.)).overflow_y_scroll().gap(px(5.));
        if targets.is_empty() {
            list = list.child(text(
                if self.session.units.iter().any(available) {
                    "Aucun appareil trouvé."
                } else {
                    "Connecte une souris Razer, un Tartarus V2 Pro ou un Defy."
                },
                13.,
                t.sub,
            ));
        }
        for (i, u) in targets.into_iter().enumerate() {
            let id = u.id.clone();
            let on = p.cursor == Some(i);
            list = list.child(
                button(("target", i), u.name.clone(), cx, move |s, w, cx| s.choose_target(id.clone(), w, cx))
                    .aria_selected(on)
                    .h(px(42.))
                    .px(px(12.))
                    .bg(rgb(if on { t.tint } else { t.raised }))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(icon(if u.kind.is_mouse() { "mouse" } else { "keyboard" }, 16., t.sub))
                    .child(bold(u.name.clone(), 13., t.text).truncate())
                    .child(gap())
                    .child(text(u.reading.as_ref().unwrap().connection, 12., t.dim))
                    .child(icon("chevron-right", 14., t.dim)),
            );
        }
        col().gap(px(12.)).child(Input::new(&self.search).aria_label("Rechercher un appareil")).child(list)
    }

    pub(super) fn command_panel(&self, p: &Picker, cx: &Context<Self>) -> Div {
        let Some(id) = &p.target else { return self.target_list(p, cx) };
        let t = self.theme;
        let unit = self.session.units.iter().find(|u| &u.id == id);
        let name = unit.map_or("Appareil déconnecté", |u| u.name.as_str());
        let mut panel = col().gap(px(12.)).child(
            button("change-target", "Changer d’appareil", cx, |s, w, cx| {
                s.picker = Some(Picker { offboard: s.offboard_key(), ..Picker::new(Kind::Device) });
                s.search.update(cx, |field, cx| {
                    field.set_value("", w, cx);
                    field.focus(w, cx);
                });
            })
            .h(px(40.))
            .px(px(10.))
            .bg(rgb(t.raised))
            .hover(move |d| d.bg(rgb(t.hover)))
            .child(icon("chevron-left", 15., t.sub))
            .child(bold(name.to_owned(), 14., t.text).truncate())
            .child(gap())
            .child(text("Changer", 12., t.sub)),
        );
        let Some(unit) = unit.filter(|u| available(u)) else {
            return panel.child(text("Appareil indisponible. Reconnecte-le ou choisis un autre appareil.", 13., t.sub));
        };
        let r = unit.reading.as_ref().unwrap();
        let selected = p.command();
        let held = matches!(selected, Some(Command::DpiHold { .. }));
        let invalid = selected.is_some() && self.device_assignment(p, cx).is_none();
        if invalid
            && !(held && p.dpi.is_some())
            && !(matches!(selected, Some(Command::Macro { .. })) && p.stored.is_none())
        {
            panel = panel.child(text("Cette commande est indisponible. Choisis-en une autre.", 13., t.sub));
        }
        let option = |key: &'static str, i: usize, title: String, command: Command| {
            let on = selected == Some(command) || (held && matches!(command, Command::DpiHold { .. }));
            let device = id.clone();
            button((key, i), title.clone(), cx, move |s, w, cx| {
                let p = s.picker.as_mut().unwrap();
                p.choice = Some(Binding::Device { device: device.clone(), command });
                if matches!(command, Command::DpiHold { .. })
                    && let Some(field) = &p.dpi
                {
                    field.update(cx, |field, cx| {
                        field.focus(w, cx);
                        field.select_all(w, cx);
                    });
                } else {
                    w.focus(&s.focus, cx);
                }
            })
            .aria_selected(on)
            .h(px(34.))
            .flex_1()
            .min_w_0()
            .px(px(6.))
            .bg(rgb(if on { t.tint } else { t.raised }))
            .hover(move |d| d.bg(rgb(t.hover)))
            .child(bold(title, 13., if on { t.accent } else { t.text }).truncate())
        };
        let mut body = col().id("device-commands").max_h(px(284.)).overflow_y_scroll().gap(px(9.));
        if unit.kind != Device::Keyboard {
            if unit.kind.is_mouse() && !r.bluetooth {
                let mut steps = row().gap(px(6.)).flex_shrink_0();
                for (i, (step, label)) in
                    [(DpiStep::Down, "Baisser"), (DpiStep::Up, "Monter"), (DpiStep::Cycle, "Cycle")]
                        .into_iter()
                        .enumerate()
                {
                    steps = steps.child(option("dpi-step", i, label.into(), Command::Dpi { step }));
                }
                if p.dpi.is_some() {
                    steps = steps.child(option("dpi-hold", 0, "Maintenir".into(), Command::DpiHold { dpi: 400 }));
                }
                body = body.child(section("DPI", t)).child(steps);
                if held && let Some(field) = &p.dpi {
                    body = body.child(
                        row()
                            .gap(px(10.))
                            .flex_shrink_0()
                            .child(div().w(px(100.)).child(Input::new(field).aria_label("DPI maintenus")))
                            .child(if invalid {
                                bold("Saisis de 100 à 30 000 DPI par pas de 50.", 12., t.text)
                            } else {
                                text("DPI jusqu’au relâchement · 100 à 30 000 par 50", 12., t.sub)
                            }),
                    );
                }
                if r.can_select_dpi_stage {
                    let mut stages = row().gap(px(6.)).flex_shrink_0();
                    let mut title = row().justify_between().child(section("Palier du profil actif", t));
                    for (i, (x, y)) in r.stages.iter().zip(&r.live_stage_y).enumerate() {
                        let stage = (i + 1) as u8;
                        let command = Command::DpiStage { stage };
                        let axes = if x == y { x.to_string() } else { format!("{x} × {y}") };
                        let value = format!("{axes} DPI");
                        if selected == Some(command) {
                            title = title.child(bold(value.clone(), 13., t.accent));
                        }
                        stages = stages.child(
                            option("dpi-stage", i + 1, stage.to_string(), command)
                                .tooltip(move |w, cx| Tooltip::new(value.clone()).build(w, cx)),
                        );
                    }
                    body = body.child(title).child(stages);
                }
                if r.can_edit_mouse && r.mouse_settings.contains_key(&neuron_devices::razer::mouse::Setting::Wheel) {
                    use neuron_core::WheelMode::*;
                    let mut wheel = row().gap(px(6.)).flex_shrink_0();
                    for (i, (mode, name)) in
                        [(Tactile, "Crantée"), (FreeSpin, "Roue libre"), (Toggle, "Basculer")].into_iter().enumerate()
                    {
                        wheel = wheel.child(option("wheel-mode", i, name.into(), Command::Wheel { mode }));
                    }
                    body = body.child(section("Molette", t)).child(wheel);
                }
            } else if r.bluetooth {
                body = body.child(text("En Bluetooth, seuls les profils natifs sont disponibles.", 13., t.sub));
            }
            let pad = unit.kind == Device::TartarusV2 && r.supports_stick_edit;
            if pad {
                panel = panel.child(self.pad_tabs(p.pad_page, cx));
            }
            if (!pad || p.pad_page == tartarus::Page::Profiles)
                && let Some(profiles) = &r.razer
            {
                body = body.child(section("Profil natif", t));
                let columns = if unit.kind == Device::TartarusV2 { 2 } else { 3 };
                for slots in profiles.slots.chunks(columns) {
                    body = body.child(row().gap(px(6.)).flex_shrink_0().children(slots.iter().map(|slot| {
                        option(
                            "device-profile",
                            slot.number as usize,
                            slot.name.clone(),
                            Command::Profile { profile: slot.number },
                        )
                    })));
                }
            }
            if pad {
                body = self.pad_options(p.pad_page, unit, body, option);
            }
        } else {
            let mut modes = row().gap(px(6.)).flex_shrink_0();
            for (i, (mode, label)) in
                [(LayerMode::Hold, "Maintenir"), (LayerMode::Toggle, "Basculer"), (LayerMode::MoveTo, "Aller à")]
                    .into_iter()
                    .enumerate()
            {
                if mode == LayerMode::Hold && !self.can_hold() {
                    continue;
                }
                let on = mode == p.layer_mode;
                modes = modes.child(
                    button(("device-mode", i), label, cx, move |s, _, _| {
                        let p = s.picker.as_mut().unwrap();
                        p.layer_mode = mode;
                        if let Some(Binding::Device { command: Command::Layer { mode: m, .. }, .. }) = &mut p.choice {
                            *m = mode;
                        }
                    })
                    .aria_selected(on)
                    .flex_1()
                    .h(px(32.))
                    .bg(rgb(if on { t.tint } else { t.raised }))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(bold(label, 12., if on { t.accent } else { t.sub })),
                );
            }
            if !r.layers.is_empty() {
                body = body.child(section("Couche native", t)).child(modes);
                for (i, chunk) in r.layers.chunks(5).enumerate() {
                    body = body.child(row().gap(px(6.)).flex_shrink_0().children(chunk.iter().enumerate().map(
                        |(j, (name, _))| {
                            let n = i * 5 + j + 1;
                            option(
                                "device-layer",
                                n,
                                name.clone(),
                                Command::Layer { layer: n as u8, mode: p.layer_mode },
                            )
                        },
                    )));
                }
            }
            body = body.child(section("Macros du clavier", t));
            match &p.stored {
                None => body = body.child(text("Lecture des macros…", 13., t.dim)),
                Some(Err(message)) => body = body.child(text(format!("Lecture impossible · {message}"), 13., t.sub)),
                Some(Ok(stored)) if stored.macros.is_empty() => {
                    body = body.child(text("Aucune macro enregistrée.", 13., t.dim))
                }
                Some(Ok(_)) => {
                    for first in (1..=p.macros()).step_by(5) {
                        body = body.child(row().gap(px(6.)).flex_shrink_0().children(
                            (first..=(first + 4).min(p.macros())).map(|n| {
                                option("device-macro", n, format!("Macro {n}"), Command::Macro { number: n as u8 })
                            }),
                        ));
                    }
                }
            }
        }
        panel = panel.child(body);
        if let Some(Command::Macro { number }) = selected {
            panel = panel.children(p.macro_preview(number, t));
        }
        panel
    }
}
