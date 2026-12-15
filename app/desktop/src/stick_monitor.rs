//! A passive view of changes on the existing stick reader, scoped to one open panel.
use super::*;
use gpui_kit::base::TestSupportExt;
use neuron_core::Direction;
use neuron_io::input::StickActivity;

pub struct Monitor {
    theme: Palette,
    sample: StickActivity,
    status: Option<&'static str>,
    _subscription: Option<Task<()>>,
}

impl Monitor {
    pub(super) fn listen(
        theme: Palette,
        updates: Result<async_channel::Receiver<StickActivity>, &'static str>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut monitor = Self { theme, sample: StickActivity::default(), status: None, _subscription: None };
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
            sample: StickActivity {
                direction,
                xinput: direction,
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

impl Render for Monitor {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        if let Some(message) = self.status {
            return col().id("stick-unavailable").test_support().child(text(message, 13., t.sub).line_height(px(20.)));
        }
        let a = self.sample;
        let mut pad = col().gap(px(5.));
        for (i, y) in [Direction::UP, Direction::NONE, Direction::DOWN].into_iter().enumerate() {
            let mut cells = row().gap(px(5.));
            for (j, x) in [Direction::LEFT, Direction::NONE, Direction::RIGHT].into_iter().enumerate() {
                let d = y | x;
                let center = d.is_empty();
                let lit = if center { a.pressed } else { a.direction == d };
                let symbol = if center { "●".to_string() } else { d.to_string() };
                cells = cells.child(
                    row()
                        .id(("stick-sector", 3 * i + j))
                        .test_support()
                        .aria_label(if center { "Clic".to_string() } else { symbol.clone() })
                        .aria_selected(lit)
                        .size(px(44.))
                        .rounded(px(11.))
                        .justify_center()
                        .bg(rgb(if lit { t.green } else { t.raised }))
                        .child(bold(symbol, 21., if lit { t.bg } else { t.sub })),
                );
            }
            pad = pad.child(cells);
        }
        let channel = |name: &'static str, d: Direction| {
            row().h(px(26.)).child(text(name, 13., t.sub)).child(gap()).child(bold(
                if d.is_empty() { "—".into() } else { d.to_string() },
                17.,
                if d.is_empty() { t.dim } else { t.green },
            ))
        };
        let details = col()
            .flex_1()
            .gap(px(6.))
            .child(channel("HID", a.hid))
            .child(channel("XInput", a.xinput))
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
                    "Les flèches suivent les réglages enregistrés dans Neuron. Le clic est transmis par XInput.",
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
        // Coalesce repaints. Click totals travel with the latest state even for fast taps.
        let (tx, rx) = async_channel::bounded(1);
        let updates = reader
            .engine
            .routing
            .observe_stick(&reading.address, move |sample| tx.force_send(sample).is_ok())
            .map(|()| rx);
        let monitor = cx.new(|cx| Monitor::listen(self.theme, updates, cx));
        self.open_op(editor::Op::StickMonitor(monitor), w, cx);
    }
}

#[cfg(all(test, feature = "snapshots"))]
mod tests {
    use super::{Monitor, StickActivity, editor, interactions, snapshots};
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{AppContext, TestAppContext};

    #[gpui_kit::test]
    fn live_stick_coalesces_updates_and_stops_with_the_panel(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 1060., 680.);
        let (tx, rx) = async_channel::bounded(1);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |studio, cx| {
                studio.prepare_live();
                studio.live.as_mut().unwrap().update(&mut studio.session, snapshots::reading(&["1532:02eb"]));
                let monitor = cx.new(|cx| Monitor::listen(studio.theme, Ok(rx), cx));
                studio.open_op(editor::Op::StickMonitor(monitor), w, cx);
            });
        })
        .unwrap();
        let pressed = StickActivity { pressed: true, presses: 1, ..Default::default() };
        let released = StickActivity { presses: 1, releases: 1, ..Default::default() };
        tx.force_send(pressed).unwrap();
        tx.force_send(released).unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find("stick-live").visible());
            for sector in 0..9usize {
                assert!(w.find(("stick-sector", sector)).visible());
            }
            assert!(w.find("back-keymaps").visible());
            let Some(editor::Op::StickMonitor(m)) = &view.read(cx).modal else { panic!() };
            assert_eq!(m.read(cx).sample, released);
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
