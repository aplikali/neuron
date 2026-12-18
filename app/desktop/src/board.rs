use super::*;

impl Studio {
    pub(super) fn context_bar(&self, width: f32, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let unit = s.unit();
        let mut bar = row()
            .h(px(78.))
            .px(px(INSET))
            .gap(px(14.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(t.stroke))
            .child(self.device_title(width, cx));
        let via = self.via_available();
        if self.page == Page::Configure && (!unit.kind.neuron_only() || via) {
            let short = match unit.kind {
                Device::ExternalKeyboard if via => "VIA",
                Device::Keyboard => "Defy",
                Device::Mouse => "Basilisk",
                Device::Naga => "Naga",
                Device::Tartarus | Device::TartarusV2 => "Tartarus",
                Device::MacKeyboard | Device::ExternalKeyboard | Device::Other => "Appareil",
            };
            let mut target = row()
                .flex_shrink_0()
                .gap(px(3.))
                .rounded(px(10.))
                .p(px(3.))
                .bg(rgb(t.panel))
                .border_1()
                .border_color(rgb(t.stroke));
            for (native, id, label) in [(false, "neuron", "Neuron"), (true, "native", short)] {
                let on = (if via { self.via_mode() } else { s.native }) == native;
                let color = if on { t.bg } else { t.sub };
                let dirty = if native { s.native_count() > 0 } else { self.dirty(s.profile) };
                target = target.child(
                    button(id, format!("Modifier les assignations · {label}"), cx, move |s, w, cx| {
                        if via { s.set_via_mode(native, w, cx) } else { s.set_workspace(native, cx) }
                    })
                    .aria_selected(on)
                    .h(px(32.))
                    .gap(px(6.))
                    .px(px(12.))
                    .when(on, |d| d.bg(rgb(t.text)))
                    .when(!on, |d| d.hover(move |d| d.bg(rgb(t.hover))))
                    .when_else(
                        native,
                        |d| d.child(icon(if unit.kind.is_mouse() { "mouse" } else { "keyboard" }, 15., color)),
                        |d| d.child(img(self.logo.clone()).size(px(17.))),
                    )
                    .child(bold(label, 13., color))
                    .when(!on && dirty, |d| d.child(dot(color))),
                );
            }
            bar = bar.child(target);
        }
        let mut right = row().gap(px(8.)).justify_end().flex_shrink_0();
        let via_layer = s.via_preview().and_then(|p| p.names.get(p.layer));
        if s.has_native() || via_layer.is_some() {
            let razer = s.native_profiles().is_some();
            let current = via_layer.cloned().unwrap_or_else(|| s.native_name());
            let preview = unit.reading.as_ref().and_then(|r| r.active).is_some_and(|n| Some(n) != s.native_number());
            let hint = format!("{} · {current}", if razer { "Profil natif   ⇧⌘P" } else { "Couche du clavier   ⇧⌘L" });
            if preview && (width >= 1010. || !razer) {
                right = right.child(text("Aperçu", 12., t.dim));
            }
            right = right.child(
                button(if razer { "native-profiles" } else { "native-layers" }, hint.clone(), cx, move |s, w, cx| {
                    s.open_library(if razer { Library::NativeProfiles } else { Library::NativeLayers }, w, cx)
                })
                .h(px(33.))
                .px(px(10.))
                .gap(px(6.))
                .max_w(px(if razer && width < 920. { 112. } else { 164. }))
                .bg(rgb(t.raised))
                .hover(move |d| d.bg(rgb(t.hover)))
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                .child(icon("cpu", 14., t.dim))
                .child(bold(current, 12., t.text).truncate())
                .child(icon("chevron-down", 14., t.sub)),
            );
            if razer {
                let mut modes = row().gap(px(2.)).p(px(3.)).bg(rgb(t.panel)).rounded(px(9.));
                for (i, (name, _)) in s.native_layers().iter().enumerate() {
                    let on = i == unit.native_layer;
                    modes = modes.child(
                        button(("layer", i), name.clone(), cx, move |s, _, _| {
                            s.session.preview_layer(i);
                            s.hovered = None;
                        })
                        .aria_selected(on)
                        .h(px(28.))
                        .px(px(10.))
                        .when(on, |d| d.bg(rgb(t.hover)))
                        .when(!on, |d| d.hover(move |d| d.bg(rgb(t.raised))))
                        .child(bold(name.clone(), 12., if on { t.text } else { t.dim }))
                        .when(s.draft().is_some_and(|d| d.touches_layer(i)), |d| d.child(dot(t.accent))),
                    );
                }
                right = right.child(modes);
            }
            if !via && s.connected && s.device_ready() && self.page == Page::Configure {
                right = right.child(
                    button("manage-native", "Gérer la mémoire de l’appareil", cx, |s, w, cx| {
                        s.open_op(editor::Op::ManageNative, w, cx)
                    })
                    .size(px(29.))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(icon("ellipsis", 17., t.sub)),
                );
            }
        }
        if self.via_mode() {
            if self.can_find_via() {
                right = right.child(tool("search", "Rechercher dans cette couche   ⌘F", t, cx, |s, w, cx| {
                    s.open_library(Library::ViaKeys, w, cx)
                }));
            }
            let hint = "Relire le clavier   ⌘R";
            right = right.child(
                button("via-refresh", hint, cx, Studio::refresh)
                    .size(px(32.))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(icon("refresh-cw", 16., t.sub))
                    .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx)),
            );
        } else if unit.kind.standard_keyboard() && !self.refreshing_via_position() {
            let hint =
                if self.page == Page::Configure { "Rechercher une touche   ⌘F" } else { "Rechercher une touche" };
            right = right.child(
                button("find-key", "Rechercher une touche", cx, |studio, w, cx| {
                    studio.open_library(Library::Keys, w, cx)
                })
                .h(px(32.))
                .gap(px(7.))
                .when_else(via_layer.is_some(), |d| d.w(px(32.)), |d| d.px(px(12.)).bg(rgb(t.panel)))
                .hover(move |d| d.bg(rgb(t.hover)))
                .child(icon("search", 15., t.sub))
                .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
                .when(via_layer.is_none(), |d| d.child(bold("Rechercher une touche", 13., t.text))),
            );
        } else if !s.has_native() && !unit.kind.neuron_only() {
            right = right.child(text("Mémoire indisponible", 12., t.dim));
        }
        bar.child(right)
    }
    fn test_bar(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let desc = s.trace.as_ref().map_or_else(
            || "Clique sur une commande pour simuler un appui.".into(),
            |trace| format!("{}  →  {}", trace[0], trace[3]),
        );
        row()
            .h(px(44.))
            .flex_shrink_0()
            .px(px(INSET))
            .gap(px(12.))
            .bg(rgb(t.panel))
            .child(icon("activity", 15., t.sub))
            .child(bold(if s.held.is_some() { "Maintien simulé" } else { "Simulation" }, 13., t.text))
            .child(text(desc, 13., t.sub).truncate())
            .child(gap())
            .when(s.held.is_some(), |d| {
                d.child(
                    button("release", "Relâcher la touche", cx, |s, _, _| s.session.release_test())
                        .h(px(28.))
                        .px(px(12.))
                        .bg(rgb(t.hover))
                        .child(bold("Relâcher", 12., t.text)),
                )
            })
    }
    pub fn board(&self, w: &Window, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        self.control_center.set(None);
        let mouse = s.unit().kind.is_mouse();
        let width = f32::from(w.viewport_size().width) - NAV;
        let height = f32::from(w.viewport_size().height) - BAR - 142. - if self.page == Page::Test { 44. } else { 0. };
        if self.via_mode() || self.refreshing_via_position() {
            return self.via_board(width, height, cx);
        }
        let list = self.list || s.unit().kind.list_only();
        let offboard = s.offboard_keys();
        let scene = if s.controls().is_empty()
            && let Some(p) = s.native_profiles()
        {
            let slot = p.shown();
            if s.unit().reading.as_ref().unwrap().status != live::State::Ready {
                text("Appareil indisponible", 14., t.dim).into_any_element()
            } else if let razer::Load::Failed(e) = &slot.state {
                let detail = e.clone();
                col()
                    .items_center()
                    .gap(px(12.))
                    .child(text("Lecture du profil impossible", 14., t.sub))
                    .child(
                        button("retry-native", "Réessayer", cx, |s, _, cx| s.load_preview(cx))
                            .tooltip(move |w, cx| Tooltip::new(detail.clone()).build(w, cx))
                            .h(px(34.))
                            .px(px(14.))
                            .bg(rgb(t.raised))
                            .hover(move |d| d.bg(rgb(t.hover)))
                            .child(icon("refresh-cw", 15., t.sub))
                            .child(bold("Réessayer", 13., t.text)),
                    )
                    .into_any_element()
            } else {
                text(format!("Lecture du profil {}…", slot.number), 14., t.dim).into_any_element()
            }
        } else if s.controls().is_empty() {
            text("Aucune commande disponible pour cet appareil", 14., t.dim).into_any_element()
        } else if list {
            self.list_view(&offboard, cx).into_any_element()
        } else if s.unit().kind.standard_keyboard() {
            self.standard_keyboard(width, height, cx).into_any_element()
        } else if s.unit().kind == Device::Keyboard {
            self.keyboard_view(width, height, cx).into_any_element()
        } else if let Some(art) = &self.art {
            if mouse {
                self.mouse_view(art, width, height, cx).into_any_element()
            } else {
                self.keypad_view(art, width, height, cx).into_any_element()
            }
        } else {
            text("Préparation du schéma…", 14., t.dim).into_any_element()
        };
        let mut footer = row().w_full().h(px(64.)).px(px(23.)).gap(px(4.)).flex_shrink_0();
        for (id, label, list) in [("crosshair", "Schéma", false), ("list", "Liste", true)] {
            if s.unit().kind.list_only() && !list {
                continue;
            }
            let on = list == self.list || s.unit().kind.list_only();
            let color = if on { t.text } else { t.dim };
            footer = footer.child(
                button(id, label, cx, move |s, _, _| {
                    s.list = list;
                    s.key_focus = ControlFocus::None;
                    s.hovered = None;
                })
                .aria_selected(on)
                .px(px(12.))
                .h(px(32.))
                .when(on, |d| d.bg(rgb(t.raised)))
                .hover(move |d| d.bg(rgb(t.hover)))
                .child(icon(id, 15., color))
                .child(bold(label, 12., color)),
            );
        }
        if self.can_find_native() {
            footer = footer.child(
                button("find-native", "Rechercher une affectation", cx, |studio, w, cx| {
                    studio.open_library(Library::Keys, w, cx)
                })
                .h(px(32.))
                .px(px(8.))
                .hover(move |d| d.bg(rgb(t.raised)))
                .tooltip(|w, cx| Tooltip::new("Rechercher dans cette couche   ⌘F").build(w, cx))
                .child(icon("search", 15., t.sub))
                .when(list || width >= 940., |d| d.child(bold("Rechercher", 12., t.sub))),
            );
        }
        if s.unit().kind.standard_keyboard() {
            let hint = if self.via_available() {
                format!("Réglages Neuron partagés · {}", s.unit().id.0)
            } else if s.unit().kind == Device::ExternalKeyboard {
                format!("Réglages Neuron partagés par les claviers de même identifiant ({})", s.unit().id.0)
            } else if !list && self.french_diagram() {
                "Clavier français · Affectations en positions US".to_owned()
            } else {
                "Positions du clavier américain · Réglages dans Neuron".to_owned()
            };
            footer = footer.child(text(hint, 12., t.sub).truncate().min_w_0());
        }
        if !list && let Some(&first) = offboard.first() {
            footer = footer.child(
                button("offboard", "Afficher les affectations hors schéma", cx, move |s, _, _| {
                    s.list = true;
                    s.input_scroll = ScrollHandle::new();
                    s.hovered = None;
                    s.key_focus = ControlFocus::Offboard(first);
                })
                .px(px(12.))
                .h(px(32.))
                .hover(move |d| d.bg(rgb(t.raised)))
                .child(icon("keyboard", 15., t.sub))
                .child(bold("Hors schéma", 12., t.sub)),
            );
        }
        footer = footer.child(gap());
        if !list
            && mouse
            && !s.controls().is_empty()
            && let Some(art) = &self.art
        {
            footer = footer.child(self.mouse_switch(art, cx)).child(gap());
        }
        if !list && s.unit().kind.standard_keyboard() {
            footer = footer.child(self.keyboard_guide(cx).flex_shrink_0());
        } else if !list {
            let max = if mouse { 110 } else { 140 };
            for (id, title, step) in [("minus", "Réduire", -10), ("plus", "Agrandir", 10)] {
                let next = (self.zoom + step).clamp(70, max);
                if step > 0 {
                    footer = footer.child(
                        button("reset-zoom", "Taille par défaut", cx, |s, _, _| s.zoom = 100)
                            .w(px(52.))
                            .h(px(30.))
                            .hover(move |d| d.bg(rgb(t.raised)))
                            .child(text(format!("{} %", self.zoom), 12., t.sub)),
                    );
                }
                footer = footer.child(if next == self.zoom {
                    row().justify_center().size(px(32.)).opacity(0.38).child(icon(id, 16., t.dim)).into_any_element()
                } else {
                    tool(id, title, t, cx, move |s, _, _| s.zoom = next).into_any_element()
                });
            }
        }
        col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(self.context_bar(width, cx))
            .when(self.page == Page::Test, |d| d.child(self.test_bar(cx)))
            .child(
                row()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .justify_center()
                    .overflow_hidden()
                    .when(!list, |d| {
                        d.child(img(self.grid.clone()).object_fit(ObjectFit::Cover).absolute().size_full())
                    })
                    .child(scene),
            )
            .child(footer)
    }

    fn list_view(&self, offboard: &[Key], cx: &Context<Self>) -> Stateful<Div> {
        let t = self.theme;
        let s = &self.session;
        let standard = s.unit().kind.standard_keyboard();
        let focused = matches!(self.key_focus, ControlFocus::Offboard(key) if offboard.contains(&key));
        let mut list = col()
            .id(("inputs", s.slot))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.input_scroll)
            .px(px(24.))
            .gap(px(3.));
        if !offboard.is_empty() {
            list = list.child(
                row()
                    .h(px(42.))
                    .flex_shrink_0()
                    .px(px(14.))
                    .gap(px(8.))
                    .child(section("Hors schéma", t).w(px(132.)))
                    .child(text("Ces touches ne sont pas modifiables sur le schéma du Defy.", 13., t.sub)),
            );
            for &key in offboard {
                let input = neuron_core::Signal::Key(key).into();
                let Some((layer, action)) = s.profile().lookup(s.layer, &s.unit().id, &input) else { continue };
                let source = if layer == s.layer {
                    s.layer_name(layer).to_string()
                } else {
                    format!("Hérité de {}", s.layer_name(layer))
                };
                let name = model::key_label(key);
                let label = s.action_label(action);
                let on = self.key_focus == ControlFocus::Offboard(key);
                list = list.child(
                    button(
                        ("offboard-key", key.usage() as usize),
                        format!("{name} · {source} · {label}"),
                        cx,
                        move |studio, w, cx| studio.open_inspector(Some(key), w, cx),
                    )
                    .aria_selected(on)
                    .children(on.then(|| self.anchor()))
                    .justify_start()
                    .px(px(14.))
                    .h(px(42.))
                    .bg(rgb(if on { t.tint } else { t.panel }))
                    .hover(move |d| d.bg(rgb(t.raised)))
                    .child(bold(name, 13., if on { t.accent } else { t.text }).w(px(132.)))
                    .child(text(source, 13., t.sub).truncate().flex_1())
                    .child(bold(label, 13., t.text).truncate().flex_1())
                    .child(icon("chevron-right", 14., t.dim)),
                );
            }
        }
        list = list.child(
            row()
                .h(px(34.))
                .flex_shrink_0()
                .px(px(14.))
                .gap(px(8.))
                .when_else(
                    standard,
                    |d| d.child(section("Touche · Position US", t).flex_1()),
                    |d| d.child(section("Commande", t).w(px(132.))).child(section("Sur l’appareil", t).flex_1()),
                )
                .when(!s.native, |d| d.child(section("Avec Neuron", t).flex_1()))
                .child(div().w(px(14.))),
        );
        for i in 0..s.controls().len() {
            let on = self.control_selected(i);
            let name = s.list_name(i);
            let label = (!standard).then(|| s.native_detail(i));
            let hint = match &label {
                Some(label) if s.native => format!("{name} · {label}"),
                _ => name.clone(),
            };
            list = list.child(
                button(("input", i), hint, cx, move |s, w, cx| s.pick_control(i, w, cx))
                    .children((!focused && i == s.selected).then(|| self.anchor()))
                    .aria_selected(on)
                    .justify_start()
                    .px(px(14.))
                    .h(px(42.))
                    .when(on, |d| d.bg(rgb(t.tint)))
                    .hover(move |d| d.bg(rgb(t.raised)))
                    .child(bold(name, 13., if on { t.accent } else { t.text }).when_else(
                        standard,
                        |d| d.flex_1(),
                        |d| d.w(px(132.)),
                    ))
                    .when_some(label, |d, label| {
                        d.when(s.native, |d| {
                            let hint = label.clone();
                            d.tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                        })
                        .child(text(label, 13., if s.native { t.text } else { t.sub }).truncate().flex_1())
                    })
                    .when(!s.native, |d| {
                        d.child(
                            bold(
                                if standard && s.visible_binding(i).is_none() {
                                    "Par défaut".to_owned()
                                } else {
                                    s.visible_label(i)
                                },
                                13.,
                                if s.visible_binding(i).is_some() { t.text } else { t.dim },
                            )
                            .truncate()
                            .flex_1(),
                        )
                    })
                    .child(icon("chevron-right", 14., t.dim)),
            );
        }
        list
    }

    // Anchor Enter to the rendered control even after zooming or scrolling.
    pub(super) fn control_anchor(&self, index: usize) -> Option<impl IntoElement + use<>> {
        (index == self.session.selected).then(|| self.anchor())
    }

    fn anchor(&self) -> impl IntoElement + use<> {
        let center = self.control_center.clone();
        canvas(move |bounds, _, _| center.set(Some(bounds.center())), |_, _, _, _| {}).absolute().inset_0()
    }

    pub(super) fn focus_native_control(&mut self, control: usize) {
        self.session.selected = control;
        self.list = true;
        self.hovered = None;
        self.key_focus = ControlFocus::Physical;
        self.input_scroll.scroll_to_item(control + 1);
    }

    pub(super) fn reconcile_list_focus(&mut self) {
        let ControlFocus::Offboard(key) = self.key_focus else { return };
        let keys = self.session.offboard_keys();
        if let Err(index) = keys.binary_search(&key) {
            if let Some(&next) = keys.get(index).or_else(|| keys.last()) {
                self.key_focus = ControlFocus::Offboard(next);
            } else {
                self.key_focus = ControlFocus::Physical;
                self.input_scroll.scroll_to_item(self.session.selected + 1);
            }
        }
    }

    pub(super) fn step_control(&mut self, reverse: bool) {
        if self.via_mode() {
            let count = neuron_devices::via::POSITIONS.len();
            if let Some(p) = self.via_preview_mut() {
                let next =
                    if reverse { p.selected.unwrap_or(0) + count - 1 } else { p.selected.unwrap_or(count - 1) + 1 };
                p.select(next % count);
            }
            return;
        }
        let n = self.session.controls().len();
        if n == 0 {
            return;
        }
        self.popup = None;
        let kind = self.session.unit().kind;
        if self.list || kind.list_only() {
            let extra = self.session.offboard_keys();
            let current = extra
                .iter()
                .position(|&k| self.key_focus == ControlFocus::Offboard(k))
                .unwrap_or(extra.len() + self.session.selected);
            let total = n + extra.len();
            let next = (current + if reverse { total - 1 } else { 1 }) % total;
            if let Some(&key) = extra.get(next) {
                self.key_focus = ControlFocus::Offboard(key);
                self.input_scroll.scroll_to_item(next + 1);
            } else {
                self.session.selected = next - extra.len();
                self.key_focus = ControlFocus::Physical;
                self.remember_via_control();
                self.input_scroll.scroll_to_item(next + 1 + usize::from(!extra.is_empty()));
            }
            return;
        }
        self.key_focus = ControlFocus::Physical;
        if kind == Device::Mouse
            && self.show_thumb
            && let Some(art) = &self.art
            && art.basilisk_side.contains(&self.session)
        {
            art.basilisk_side.step(&mut self.session, reverse);
            return;
        }

        let step = if reverse { n - 1 } else { 1 };
        let plate = self.selected_side().map(|side| side.count);
        // The Naga's top view and each plate form separate navigation groups.
        for _ in 0..n {
            self.session.selected = (self.session.selected + step) % n;
            if self.keyboard_position_hidden(self.session.selected) {
                continue;
            }
            if kind != Device::Naga || self.selected_side().map(|side| side.count) == plate {
                break;
            }
        }
        self.remember_via_control();
    }

    pub(super) fn control_selected(&self, i: usize) -> bool {
        self.session.selected == i
            && (self.key_focus == ControlFocus::Physical
                || (self.popup.is_some()
                    && matches!(self.key_focus, ControlFocus::None | ControlFocus::SharedViaSignal)))
    }

    pub(super) fn control_lit(&self, i: usize) -> bool {
        self.hovered == Some(i) || self.control_selected(i)
    }

    pub(super) fn hover_control(index: usize, cx: &Context<Self>) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        cx.listener(move |studio, entered: &bool, _, cx| {
            if *entered || studio.hovered == Some(index) {
                studio.hovered = entered.then_some(index);
                cx.notify();
            }
        })
    }

    fn mouse_switch(&self, art: &DeviceArt, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let basilisk = self.session.unit().kind == Device::Mouse;
        let fitted = self.session.unit().reading.as_ref().and_then(|r| r.naga_plate_buttons).map(usize::from);
        let selected = if basilisk {
            if self.show_thumb && art.basilisk_side.contains(&self.session) { 3 } else { 0 }
        } else {
            self.selected_side().map_or(0, |p| p.count)
        };
        let mut switch =
            row().gap(px(4.)).p(px(3.)).rounded(px(11.)).bg(rgb(t.panel)).border_1().border_color(rgb(t.stroke));
        let top = if basilisk { &art.mouse } else { &art.naga };
        let views = std::iter::once((0, top))
            .chain(basilisk.then_some((3, &art.basilisk_side.image)))
            .chain(art.sides.iter().filter(|_| !basilisk).map(|p| (p.count, &p.image)));
        for (n, image) in views {
            let on = selected == n;
            let installed = !basilisk && n != 0 && fitted == Some(n);
            let (name, hint): (String, String) = match n {
                0 => ("Dessus".into(), "Vue de dessus".into()),
                3 => ("Côté".into(), "Vue latérale".into()),
                _ if installed => (n.to_string(), format!("Plaque installée · {n} boutons · Actualiser avec ⌘R")),
                _ => (n.to_string(), format!("Pavé latéral à {n} boutons")),
            };
            switch = switch.child(
                button(("plate", n), hint.clone(), cx, move |s, _, _| {
                    if !on {
                        if basilisk {
                            s.show_basilisk_side(n != 0);
                        } else {
                            s.show_plate(n);
                        }
                    }
                    s.key_focus = ControlFocus::None;
                    s.hovered = None;
                })
                .aria_selected(on)
                .h(px(38.))
                .px(px(11.))
                .gap(px(7.))
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                .when(on, |d| d.bg(rgb(t.tint)).border_1().border_color(rgb(t.sub)))
                .when(!on, |d| d.hover(move |d| d.bg(rgb(t.hover))))
                .child(
                    img(image.clone()).object_fit(ObjectFit::Contain).w(px(if n == 3 { 36. } else { 20. })).h(px(33.)),
                )
                .child(bold(name, 12., if on { t.text } else { t.sub }))
                .when(installed, |d| d.child(icon("check", 15., t.green))),
            );
        }
        switch
    }

    pub(super) fn leader(&self, points: [(f32, f32); 4], highlight: bool) -> impl IntoElement + use<> {
        let t = self.theme;
        canvas(
            |_, _, _| {},
            move |bounds, _, w, _| {
                let p = |x, y| bounds.origin + point(px(x), px(y));
                let mut path = PathBuilder::stroke(px(if highlight { 1.6 } else { 1. }));
                path.move_to(p(points[0].0, points[0].1));
                for &(x, y) in &points[1..] {
                    path.line_to(p(x, y));
                }
                if let Ok(path) = path.build() {
                    w.paint_path(path, if highlight { rgb(t.accent) } else { rgba(0x858995a0) });
                }
            },
        )
        .absolute()
        .size_full()
    }

    pub(super) fn mouse_tag(
        &self,
        i: usize,
        x: f32,
        y: f32,
        card: f32,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let s = &self.session;
        let t = self.theme;
        let c = &s.controls()[i];
        let on = self.control_selected(i);
        let highlight = on || self.hovered == Some(i);

        let assigned = s.visible_binding(i).is_some() || s.native_change(i).is_some();
        let detail = match s.visible_binding(i) {
            Some(Binding::Layer { mode: neuron_core::LayerMode::Hold, .. }) => {
                format!("Maintenir · {}", s.visible_label(i))
            }
            _ => s.visible_label(i),
        };
        button(("tag", i), c.name.clone(), cx, move |s, w, cx| s.pick_control(i, w, cx))
            .children(self.control_anchor(i))
            .aria_selected(self.control_selected(i))
            .on_hover(Self::hover_control(i, cx))
            .absolute()
            .left(px(x))
            .top(px(y - 24.))
            .w(px(card))
            .h(px(49.))
            .px(px(10.))
            .justify_start()
            .bg(rgb(if on || assigned { t.tint } else { t.panel }))
            .border_1()
            .border_color(rgb(if highlight { t.accent } else { t.stroke }))
            .child(
                col()
                    .w_full()
                    .gap(px(1.))
                    .child(bold(c.name.clone(), 13., if on { t.accent } else { t.text }))
                    .when(detail != c.name, |d| {
                        d.child(text(detail, 12., if assigned { t.text } else { t.dim }).truncate())
                    }),
            )
    }

    fn mouse_view(&self, art: &DeviceArt, width: f32, height: f32, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let naga = s.unit().kind == Device::Naga;
        let width = width.min(940.);
        let height = height.min(760.);
        if naga && let Some(side) = self.selected_side() {
            return self.side_view(side, width, height, cx);
        }
        if !naga && self.show_thumb && art.basilisk_side.contains(s) {
            return self.basilisk_side_view(&art.basilisk_side, width, height, cx);
        }
        let card = (width * 0.19).clamp(128., 178.);
        let pad = 32.;
        let scale = ((width - 2. * (pad + card)) / 292.).min(height / 510.).min(1.22) * self.zoom as f32 / 100.;
        let origin = ((width - 270. * scale) * 0.5, (height - 440. * scale) * 0.5);
        let mut scene = div().relative().w(px(width)).h(px(height)).flex_shrink_0().child(
            img(if naga { art.naga.clone() } else { art.mouse.clone() })
                .absolute()
                .top(px(origin.1))
                .left(px(origin.0))
                .w(px(270. * scale))
                .h(px(440. * scale)),
        );
        // Name, point in the illustration, side, vertical fraction of the label column.
        let wheel = if naga { 120.5 } else { 145. };
        let points: &[(&str, f32, f32, bool, f32)] = if naga {
            &[
                ("left_click", 66., 39., false, 0.08),
                ("forward", 31., 58., false, 0.245),
                ("back", 31., 96., false, 0.41),
                ("tilt_left", 95., 99., false, 0.575),
                ("wheel_click", wheel, 102., false, 0.74),
                ("dpi", wheel, 206., false, 0.905),
                ("right_click", 179., 41., true, 0.07),
                ("wheel_up", wheel, 69., true, 0.21),
                ("tilt_right", 147., 98., true, 0.35),
                ("ring_click", 232., 148., true, 0.49),
                ("wheel_down", wheel, 132., true, 0.63),
                ("below_wheel", wheel, 165., true, 0.77),
                ("profile_button", 198., 385., true, 0.91),
            ]
        } else {
            &[
                ("left_click", 90., 62., false, 0.07),
                ("wheel_click", wheel, 116., false, 0.21),
                ("tilt_left", 119., 123., false, 0.35),
                ("trigger", 39., 153., false, 0.49),
                ("forward", 44., 201., false, 0.63),
                ("back", 50., 251., false, 0.77),
                ("profile_button", 85., 399., false, 0.91),
                ("right_click", 194., 59., true, 0.08),
                ("wheel_up", wheel, 89., true, 0.245),
                ("tilt_right", 171., 119., true, 0.41),
                ("wheel_down", wheel, 150., true, 0.575),
                ("scroll_mode", wheel, 181., true, 0.74),
                ("dpi_cycle", wheel, 207., true, 0.905),
            ]
        };
        // The large primary buttons are clickable across their faces too.
        let faces: &[(&str, f32, f32, f32, f32)] = if naga {
            &[
                ("left_click", 46., 38., 48., 146.),
                ("right_click", 150., 40., 60., 144.),
                ("ring_click", 222., 132., 32., 94.),
            ]
        } else {
            &[("left_click", 56., 76., 69., 149.), ("right_click", 165., 55., 62., 99.)]
        };
        for &(name, x, y, w, h) in faces {
            let Some(i) = s.controls().iter().position(|c| c.id.0 == name) else { continue };
            scene = scene.child(
                button(("face", i), s.controls()[i].name.clone(), cx, move |s, w, cx| s.pick_control(i, w, cx))
                    .absolute()
                    .left(px(origin.0 + x * scale))
                    .top(px(origin.1 + y * scale))
                    .w(px(w * scale))
                    .h(px(h * scale))
                    .aria_selected(self.control_selected(i))
                    .on_hover(Self::hover_control(i, cx)),
            );
        }
        for &(name, x, y, right, fraction) in points {
            let Some(i) = s.controls().iter().position(|c| c.id.0 == name) else { continue };
            let dx = origin.0 + x * scale;
            let dy = origin.1 + y * scale;
            let x = if right { width - pad - card } else { pad };
            let y = height * fraction;
            let start = if right { x } else { x + card };
            let bend = start + (dx - start) * 0.42;
            // Keep the click leader clear of the tilt target on the wheel.
            let end = if name == "wheel_click" { dx - 10. * scale } else { dx + (bend - dx) * 0.23 };
            let leader = self.leader([(start, y), (bend, y), (end, dy), (dx, dy)], self.control_lit(i));
            scene = scene.child(leader).child(self.mouse_tag(i, x, y, card, cx));
        }
        // Put all targets above the leaders.
        for &(name, x, y, _, _) in points {
            let Some(i) = s.controls().iter().position(|c| c.id.0 == name) else { continue };
            let on = self.control_lit(i);
            let arrow = match name {
                "wheel_up" => Some("chevron-up"),
                "wheel_down" => Some("chevron-down"),
                _ => None,
            };
            scene = scene.child(
                button(("point", i), s.controls()[i].name.clone(), cx, move |s, w, cx| s.pick_control(i, w, cx))
                    // Wheel targets overlap the primary buttons' much larger hit boxes.
                    .occlude()
                    .aria_selected(self.control_selected(i))
                    .on_hover(Self::hover_control(i, cx))
                    .tooltip({
                        let desc = format!("{} · {}", s.controls()[i].name, s.visible_label(i));
                        move |w, cx| Tooltip::new(desc.clone()).build(w, cx)
                    })
                    .absolute()
                    .left(px(origin.0 + x * scale - 10.))
                    .top(px(origin.1 + y * scale - 10.))
                    .size(px(20.))
                    .rounded_full()
                    .hover(move |d| d.bg(rgb(t.accent)))
                    .when(on, |d| d.bg(rgba(0xffffff36)))
                    .child(if let Some(arrow) = arrow {
                        icon(arrow, 14., if on { t.accent } else { 0xffffff }).into_any_element()
                    } else {
                        div()
                            .size(px(if on { 12. } else { 9. }))
                            .rounded_full()
                            .border_2()
                            .border_color(rgb(if on { 0x9499a3 } else { 0x26282e }))
                            .bg(rgb(if on { 0xffffff } else { 0xd3d6dd }))
                            .into_any_element()
                    }),
            );
        }
        scene
    }
}
