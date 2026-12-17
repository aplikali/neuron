//! A passive view of changes on the existing stick reader, scoped to one open panel.
use super::*;
use gpui_kit::base::TestSupportExt;
use neuron_core::Direction;
use neuron_devices::razer::tartarus::StickMode;
use neuron_io::input::StickActivity;
use std::time::Duration;

pub struct Monitor {
    theme: Palette,
    mode: Option<StickMode>,
    sample: StickActivity,
    status: Option<&'static str>,
    _subscription: Option<Task<()>>,
}

impl Monitor {
    pub(super) fn listen(
        theme: Palette,
        mode: Option<StickMode>,
        updates: Result<async_channel::Receiver<StickActivity>, &'static str>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut monitor = Self { theme, mode, sample: StickActivity::default(), status: None, _subscription: None };
        match updates {
            Err(message) => monitor.status = Some(message),
            Ok(rx) => {
                monitor._subscription = Some(cx.spawn(async move |view, cx| {
                    while let Ok(sample) = rx.recv().await {
                        if view
                            .update(cx, |monitor, cx| {
                                monitor.sample = sample;
                                cx.notify();
                            })
                            .is_err()
                        {
                            return;
                        }
                        // Motion can arrive at USB speed. Keep only the latest sample
                        // between frames and sleep on the channel when the stick is still.
                        cx.background_executor().timer(Duration::from_millis(33)).await;
                    }
                    let _ = view.update(cx, |monitor, cx| {
                        monitor.status =
                            Some("Lecture interrompue. Vérifie le pavé et le profil actif, puis rouvre ce panneau.");
                        cx.notify();
                    });
                }));
            }
        }
        monitor
    }

    #[cfg(feature = "snapshots")]
    pub(super) fn example(theme: Palette) -> Self {
        let direction = Direction::UP | Direction::RIGHT;
        Self {
            theme,
            mode: Some(StickMode::Analog),
            sample: StickActivity {
                direction,
                xinput: direction,
                xinput_axes: (52, 68),
                pressed: true,
                presses: 3,
                releases: 2,
                ..Default::default()
            },
            status: None,
            _subscription: None,
        }
    }
}

fn axis(label: &'static str, value: i8, t: Palette) -> Div {
    let color = if value == 0 { t.dim } else { t.text };
    let number = if value == 0 { "0 %".to_string() } else { format!("{value:+} %") };
    let shift = f32::from(value) * 0.44;
    let track = div()
        .relative()
        .h(px(4.))
        .w(px(88.))
        .bg(rgb(t.stroke))
        .rounded_full()
        .child(
            div().absolute().left(px(44. + shift.min(0.))).w(px(shift.abs())).h_full().bg(rgb(t.green)).rounded_full(),
        )
        .child(div().absolute().left(px(43.5)).top(px(-2.)).w(px(1.)).h(px(8.)).bg(rgb(t.dim)));
    col()
        .gap(px(5.))
        .child(row().child(text(label, 12., t.sub)).child(gap()).child(bold(number, 12., color)))
        .child(track)
}

impl Render for Monitor {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        if let Some(message) = self.status {
            return col().id("stick-unavailable").test_support().child(text(message, 13., t.sub).line_height(px(20.)));
        }
        let a = self.sample;
        let digital = matches!(self.mode, Some(StickMode::FourWay | StickMode::EightWay));
        let mut pad = col().gap(px(5.));
        let mut detected = 0;
        for (i, y) in [Direction::UP, Direction::NONE, Direction::DOWN].into_iter().enumerate() {
            let mut cells = row().gap(px(5.));
            for (j, x) in [Direction::LEFT, Direction::NONE, Direction::RIGHT].into_iter().enumerate() {
                let d = y | x;
                if self.mode == Some(StickMode::FourWay) && d.diagonal().is_some() {
                    cells = cells.child(div().size(px(44.)));
                    continue;
                }
                let center = d.is_empty();
                let lit = if center { a.pressed } else { a.direction == d };
                let seen = digital && a.dpad_seen.contains(d);
                if seen {
                    detected += 1;
                }
                let symbol = if center { "●".to_string() } else { d.to_string() };
                let label = if center {
                    "Clic".to_string()
                } else if seen {
                    format!("{symbol} · Détectée")
                } else {
                    symbol.clone()
                };
                cells = cells.child(
                    row()
                        .id(("stick-sector", 3 * i + j))
                        .test_support()
                        .aria_label(label)
                        .aria_selected(lit)
                        .size(px(44.))
                        .rounded(px(11.))
                        .justify_center()
                        .bg(rgb(if lit { t.green } else { t.raised }))
                        .when(seen && !lit, |cell| cell.border_1().border_color(rgb(t.green)))
                        .child(bold(
                            symbol,
                            21.,
                            if lit {
                                t.bg
                            } else if seen {
                                t.green
                            } else {
                                t.sub
                            },
                        )),
                );
            }
            pad = pad.child(cells);
        }
        let channel = |name: &'static str, d: Direction, (x, y): (i8, i8)| {
            row()
                .id(name)
                .test_support()
                .aria_label(format!("{name} · X {x} % · Y {y} %"))
                .h(px(45.))
                .child(col().w(px(55.)).child(text(name, 12., t.sub)).child(bold(
                    if d.is_empty() { "—".into() } else { d.to_string() },
                    17.,
                    if d.is_empty() { t.dim } else { t.green },
                )))
                .child(gap())
                .child(axis("X", x, t))
                .child(gap())
                .child(axis("Y", y, t))
        };
        let details = col()
            .flex_1()
            .gap(px(6.))
            .when_else(
                digital,
                |details| {
                    let total = if self.mode == Some(StickMode::FourWay) { 4 } else { 8 };
                    let progress = format!("{detected} / {total}");
                    details
                        .child(
                            row()
                                .id("live-dpad")
                                .test_support()
                                .child(bold(format!("D-Pad · {total} directions"), 14., t.text))
                                .child(gap())
                                .child(bold(
                                    if a.direction.is_empty() {
                                        "Au repos".to_string()
                                    } else {
                                        a.direction.to_string()
                                    },
                                    18.,
                                    t.green,
                                )),
                        )
                        .child(
                            row()
                                .id("dpad-progress")
                                .test_support()
                                .aria_label(format!("Directions détectées · {progress}"))
                                .child(text("Directions détectées", 13., t.sub))
                                .child(gap())
                                .child(bold(progress, 14., if detected == total { t.green } else { t.text })),
                        )
                },
                |details| {
                    details.child(channel("HID", a.hid, a.hid_axes)).child(channel("XInput", a.xinput, a.xinput_axes))
                },
            )
            .child(line(t))
            .child(row().child(text("Clic", 13., t.sub)).child(gap()).child(bold(
                if a.pressed { "Enfoncé" } else { "Au repos" },
                13.,
                if a.pressed { t.green } else { t.text },
            )))
            .child(text(format!("Appuis  {}    ·    Relâchements  {}", a.presses, a.releases), 12., t.sub));
        col()
            .id("stick-live")
            .test_support()
            .gap(px(16.))
            .child(text("Les actions du profil restent actives pendant l’observation.", 13., t.text))
            .child(row().gap(px(26.)).child(pad).child(details))
            .child(
                text(
                    if digital {
                        "Fais le tour du stick. Les flèches détectées après rotation restent entourées jusqu’à la fermeture. Le compteur XInput exclut les clics affectés à une touche."
                    } else {
                        "X augmente vers la droite et Y vers le haut. Les valeurs indiquent le mouvement avant la zone morte. Le clic vient de XInput."
                    },
                    13.,
                    t.sub,
                )
                .line_height(px(19.)),
            )
    }
}

impl Studio {
    pub fn observe_stick(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(unit) = self.session.units.get(self.session.slot) else { return };
        let Some(reading) = unit.reading.as_ref() else { return };
        if unit.kind != Device::TartarusV2 || !self.session.device_ready() {
            return;
        }
        let Some(reader) = self.live.as_ref().and_then(|l| l.reader.as_ref()) else { return };
        // Coalesce repaints. Click totals and D-pad sectors travel with the latest state.
        let (tx, rx) = async_channel::bounded(1);
        use neuron_io::config::StickRoute;
        let mode = self.session.stick_mode();
        let route = unit.stick_tuning.route_for(mode);
        let updates = if route == StickRoute::Gamepad {
            Err(
                "Le stick est réservé à la manette. Choisis « Les deux » dans « Régler dans Neuron » pour l’observer ici.",
            )
        } else {
            reader
            .engine
            .routing
            .observe_stick(&reading.address, move |sample| tx.force_send(sample).is_ok())
            .map(|()| rx).map_err(|error| {
                if route == StickRoute::Both && reader.engine.routing.running() {
                    "Vérifie qu’OpenJoystickDriver est ouvert, qu’un seul Tartarus V2 Pro est branché et que le profil contient une action du stick. Actualise avec ⌘R."
                } else { error }
            })
        };
        let monitor = cx.new(|cx| Monitor::listen(self.theme, mode, updates, cx));
        self.open_op(editor::Op::StickMonitor(monitor), w, cx);
    }
}

#[cfg(all(test, feature = "snapshots"))]
mod tests {
    use super::{Monitor, StickActivity, editor, interactions, snapshots};
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{AppContext, TestAppContext};

    #[gpui_kit::test]
    fn live_stick_keeps_a_brief_diagonal_when_only_the_center_reaches_the_frame(cx: &mut TestAppContext) {
        use super::{Direction, StickMode};
        let (window, view) = interactions::mount(cx, 1060., 680.);
        let (tx, rx) = async_channel::bounded(1);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |studio, cx| {
                studio.prepare_live();
                studio.live.as_mut().unwrap().update(&mut studio.session, snapshots::reading(&["1532:02eb"]));
                let monitor = cx.new(|cx| Monitor::listen(studio.theme, Some(StickMode::EightWay), Ok(rx), cx));
                studio.open_op(editor::Op::StickMonitor(monitor), w, cx);
            });
        })
        .unwrap();

        let direction = Direction::UP | Direction::RIGHT;
        let mut brief = StickActivity { direction, xinput: direction, ..Default::default() };
        brief.dpad_seen.insert(direction);
        let centered = StickActivity { dpad_seen: brief.dpad_seen, ..Default::default() };
        tx.force_send(brief).unwrap();
        assert_eq!(tx.force_send(centered).unwrap(), Some(brief));
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find("dpad-progress").label(), Some("Directions détectées · 1 / 8"));
            let corner = w.find(("stick-sector", 2usize));
            assert_eq!(corner.selected(), Some(false));
            assert!(corner.label().unwrap().ends_with("Détectée"));
            for index in [1usize, 5] {
                assert!(!w.find(("stick-sector", index)).label().unwrap().contains("Détectée"));
            }
            w.press("escape", cx);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn live_stick_coalesces_updates_and_stops_with_the_panel(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 1060., 680.);
        let (tx, rx) = async_channel::bounded(1);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |studio, cx| {
                studio.prepare_live();
                studio.live.as_mut().unwrap().update(&mut studio.session, snapshots::reading(&["1532:02eb"]));
                let monitor = cx.new(|cx| Monitor::listen(studio.theme, studio.session.stick_mode(), Ok(rx), cx));
                studio.open_op(editor::Op::StickMonitor(monitor), w, cx);
            });
        })
        .unwrap();
        let pressed = StickActivity { pressed: true, presses: 1, ..Default::default() };
        let released = StickActivity { presses: 1, releases: 1, xinput_axes: (-10, 5), ..Default::default() };
        tx.force_send(pressed).unwrap();
        tx.force_send(released).unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find("stick-live").visible());
            assert!(w.try_find("dpad-progress").is_none());
            assert_eq!(w.find("HID").label(), Some("HID · X 0 % · Y 0 %"));
            assert_eq!(w.find("XInput").label(), Some("XInput · X -10 % · Y 5 %"));
            for sector in 0..9usize {
                assert!(w.find(("stick-sector", sector)).visible());
            }
            assert!(w.find("back-keymaps").visible());
            let Some(editor::Op::StickMonitor(m)) = &view.read(cx).modal else { panic!() };
            assert_eq!(m.read(cx).sample, released);
        })
        .unwrap();
        tx.force_send(StickActivity { pressed: true, presses: 2, ..released }).unwrap();
        tx.force_send(StickActivity { presses: 2, releases: 2, hid_axes: (100, -100), ..Default::default() }).unwrap();
        cx.executor().advance_clock(std::time::Duration::from_millis(40));
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let Some(editor::Op::StickMonitor(m)) = &view.read(cx).modal else { panic!() };
            assert_eq!(m.read(cx).sample.releases, 2);
            assert_eq!(w.find("HID").label(), Some("HID · X 100 % · Y -100 %"));
            let m = m.clone();
            for mode in [super::StickMode::FourWay, super::StickMode::EightWay] {
                m.update(cx, |monitor, cx| {
                    use super::Direction as D;
                    monitor.mode = Some(mode);
                    monitor.sample = StickActivity { direction: D::RIGHT, ..Default::default() };
                    monitor.sample.dpad_seen.insert(D::UP);
                    monitor.sample.dpad_seen.insert(D::RIGHT);
                    if mode == super::StickMode::EightWay {
                        monitor.sample.dpad_seen.insert(D::UP | D::RIGHT);
                    }
                    cx.notify();
                });
                w.render_frame(cx);
                assert!(w.find("live-dpad").visible());
                let expected = if mode == super::StickMode::FourWay { "2 / 4" } else { "3 / 8" };
                assert_eq!(w.find("dpad-progress").label().unwrap(), format!("Directions détectées · {expected}"));
                let up = w.find(("stick-sector", 1usize));
                assert_eq!(up.selected(), Some(false));
                assert!(up.label().unwrap().ends_with("Détectée"));
                assert_eq!(w.find(("stick-sector", 5usize)).selected(), Some(true));
                assert_eq!(w.find(("stick-sector", 4usize)).label(), Some("Clic"));
                assert!(!w.find(("stick-sector", 3usize)).label().unwrap().contains("Détectée"));
                if mode == super::StickMode::EightWay {
                    assert!(w.find(("stick-sector", 2usize)).label().unwrap().ends_with("Détectée"));
                }
                assert!(w.try_find("XInput").is_none());
                assert!(w.try_find("HID").is_none());
                assert_eq!(w.try_find(("stick-sector", 0usize)).is_some(), mode == super::StickMode::EightWay);
            }
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(view.read(cx).modal.is_none());
            assert!(!view.read(cx).session.native_dirty());
            assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        })
        .unwrap();
        cx.run_until_parked();
        assert!(tx.is_closed());
    }
}
