//! No device service, scripts, event tap or permission prompts before preflight.
//! The first live session has a deadline independent of the GPUI event loop.
use super::*;
use neuron_io::input::{accessibility_granted, input_monitoring_granted};
use neuron_runtime::Engine;
use std::{path::PathBuf, sync::mpsc, thread, time::Duration};

pub(super) enum Startup {
    Recovery(Box<recovery::Recovery>),
    Monitoring,
    Accessibility,
    Ready,
    Confirm(Trial),
    Paused,
    Error(String),
}

pub(super) struct Trial {
    keep: mpsc::SyncSender<()>,
    marker: PathBuf,
}

pub(super) fn marker(dir: &std::path::Path) -> PathBuf {
    dir.join(neuron_io::config::INPUT_CONFIRMATION)
}

fn preflight(monitoring: bool, accessibility: bool, confirmed: bool) -> Option<Startup> {
    if !monitoring {
        Some(Startup::Monitoring)
    } else if !accessibility {
        Some(Startup::Accessibility)
    } else if !confirmed {
        Some(Startup::Ready)
    } else {
        None
    }
}

pub(super) fn check(dir: &std::path::Path, requested: bool) -> Option<Startup> {
    preflight(input_monitoring_granted(), accessibility_granted(false), requested || marker(dir).is_file())
}

fn watchdog(duration: Duration, pause: impl FnOnce() + Send + 'static) -> mpsc::SyncSender<()> {
    // A rendezvous makes a late click fail instead of confirming an expired test.
    let (keep, signal) = mpsc::sync_channel(0);
    thread::spawn(move || {
        if signal.recv_timeout(duration).is_err() {
            pause();
        }
    });
    keep
}

impl Trial {
    pub(super) fn begin(app: Arc<Engine>, marker: PathBuf, expired: impl FnOnce() + Send + 'static) -> Self {
        let keep = watchdog(Duration::from_secs(15), move || {
            app.routing.safety_pause();
            app.notify();
            expired();
        });
        Self { keep, marker }
    }
}

impl Studio {
    pub(super) fn startup_panel(&self, state: &Startup, cx: &Context<Self>) -> Div {
        use Startup::*;
        let t = self.theme;
        let (title, details, action) = match state {
            Recovery(recovery) => return recovery.panel(t, cx),
            Monitoring => (
                "Surveillance de l’entrée",
                "Pour lire tes appareils, autorise Neuron dans Confidentialité et sécurité → Surveillance de l’entrée. Si nécessaire, ajoute Neuron.app avec le bouton +. Le clavier et la souris restent sous le contrôle de macOS.",
                "Vérifier l’accès",
            ),
            Accessibility => (
                "Accessibilité",
                "Autorise Neuron dans Confidentialité et sécurité → Accessibilité pour utiliser tes assignations. Le routage reste arrêté en attendant.",
                "Vérifier l’accès",
            ),
            Ready => (
                "Vérifions tes commandes",
                "Le premier essai dure 15 secondes. Si tu ne peux plus cliquer, attends sans rien faire. Neuron mettra le routage en pause automatiquement.",
                "Tester pendant 15 s",
            ),
            Confirm(_) => (
                "Le clic fonctionne ?",
                "Clique sur le bouton ci-dessous pour conserver les assignations actives. Sans confirmation dans les 15 secondes, Neuron repasse en pause.",
                "Oui, garder le routage",
            ),
            Paused => (
                "Routage en pause",
                "L’essai s’est arrêté. Tu peux examiner tes profils sans activer les assignations.",
                "Continuer en pause",
            ),
            Error(message) => ("Le moteur n’a pas démarré", message.as_str(), "Réessayer"),
        };
        let pane = match state {
            Monitoring => Some("Privacy_ListenEvent"),
            Accessibility => Some("Privacy_Accessibility"),
            _ => None,
        };
        col()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(16.))
            .child(img(self.logo.clone()).size(px(44.)))
            .child(bold(title, 22., t.text))
            .child(div().max_w(px(448.)).text_center().child(text(details, 14., t.sub)))
            .child(
                row()
                    .gap(px(10.))
                    .when_some(pane, |bar, pane| {
                        bar.child(
                            button("privacy-settings", "Ouvrir les réglages", cx, move |_, _, cx| {
                                cx.open_url(&format!("x-apple.systempreferences:com.apple.preference.security?{pane}"));
                            })
                            .px(px(18.))
                            .h(px(36.))
                            .bg(rgb(t.raised))
                            .child(bold("Ouvrir les réglages", 13., t.text)),
                        )
                    })
                    .child(
                        button("retry-start", action, cx, Self::continue_startup)
                            .h(px(36.))
                            .px(px(20.))
                            .bg(rgb(t.text))
                            .hover(|d| d.opacity(0.9))
                            .child(bold(action, 13., t.bg)),
                    ),
            )
    }

    pub(super) fn continue_startup(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.startup, Some(Startup::Recovery(_))) {
            return;
        }
        match self.startup.take() {
            Some(Startup::Confirm(trial)) => {
                let running =
                    self.live.as_ref().and_then(|l| l.reader.as_ref()).is_some_and(|r| r.engine.routing.running());
                if running && trial.keep.try_send(()).is_ok() {
                    if let Err(e) = std::fs::write(trial.marker, b"confirmed\n") {
                        eprintln!("[startup] {e}");
                    }
                } else {
                    self.startup = Some(Startup::Paused);
                }
            }
            Some(Startup::Paused) | None => {}
            Some(state) => self.start_background(matches!(state, Startup::Ready), w, cx),
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, Startup, mpsc, preflight, watchdog};
    #[test]
    fn permission_checks_precede_both_automatic_and_manual_start() {
        for ready in [true, false] {
            assert!(matches!(preflight(false, true, ready), Some(Startup::Monitoring)));
            assert!(matches!(preflight(false, false, ready), Some(Startup::Monitoring)));
            assert!(matches!(preflight(true, false, ready), Some(Startup::Accessibility)));
        }
        assert!(matches!(preflight(true, true, false), Some(Startup::Ready)));
        assert!(preflight(true, true, true).is_none());
    }
    #[test]
    fn timeout_pauses_without_the_ui_and_rejects_late_confirmation() {
        let (tx, rx) = mpsc::channel();
        let confirm = watchdog(Duration::from_millis(10), move || tx.send(()).unwrap());
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(confirm.try_send(()).is_err());
    }
    #[test]
    fn safety_pause_stops_the_session_without_writing_the_profile_or_settings() {
        let dir = std::env::temp_dir().join(format!(
            "neuron-safety-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let (events, _) = async_channel::unbounded();
        let app = crate::background::engine(dir.clone(), events, Default::default(), Default::default());
        let profiles = app.routing.profiles();
        let settings = std::fs::read(dir.join("settings.json")).unwrap();
        assert!(!app.routing.paused());
        let (tx, rx) = mpsc::channel();
        let trial = super::Trial::begin(app.clone(), super::marker(&dir), move || tx.send(()).unwrap());
        drop(trial);
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(app.routing.paused());
        assert!(!app.routing.running());
        assert_eq!(app.routing.profiles(), profiles);
        assert_eq!(std::fs::read(dir.join("settings.json")).unwrap(), settings);
        assert!(!super::marker(&dir).exists());
        assert_eq!(app.routing.snapshot().status, neuron_runtime::routing::Status::Interrupted);
        app.routing.toggle_pause();
        assert!(app.routing.paused());
        let other = app.routing.create_profile("Autre").unwrap();
        app.routing.select(&other);
        assert_eq!(app.routing.snapshot().active.as_deref(), Some(other.as_str()));
        assert!(!neuron_io::config::Config::new(&dir).load_settings().paused);
        app.routing.reload();
        assert_eq!(app.routing.snapshot().status, neuron_runtime::routing::Status::Interrupted);
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn confirmation_cancels_the_timeout() {
        let (tx, rx) = mpsc::channel();
        let confirm = watchdog(Duration::from_secs(2), move || tx.send(()).unwrap());
        confirm.send(()).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)), Err(mpsc::RecvTimeoutError::Disconnected));
    }
}
