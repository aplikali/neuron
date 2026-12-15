//! Offline routing workloads. See README.md for the release command and measurement boundaries.
use super::{Router, Verdict};
use neuron_core::{Action, Cardinal, DeviceId, Key, Layer, LayerMode, Output, Profile, ScriptRunner};
use neuron_script::{Host, Scripts};
use std::hint::black_box;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

#[test]
fn routing_workloads() {
    exercise(0);
}

#[test]
#[ignore = "opt-in release measurement"]
fn offline_latency() {
    exercise(10_000);
}

fn measure<T: PartialEq + std::fmt::Debug>(samples: usize, name: &str, expected: T, mut run: impl FnMut() -> T) {
    // CI runs one correctness check per workload without timing anything.
    assert_eq!(run(), expected, "{name}");
    if samples == 0 {
        return;
    }
    for _ in 0..500 {
        assert_eq!(run(), expected, "{name}");
    }
    let mut times = Vec::with_capacity(samples);
    for _ in 0..samples {
        let start = Instant::now();
        let actual = black_box(run());
        times.push(start.elapsed());
        assert_eq!(actual, expected, "{name}");
    }
    times.sort_unstable();
    let micros = |p: usize| times[(p * samples).div_ceil(100) - 1].as_secs_f64() * 1e6;
    println!(
        "{name:32} n={samples}  p50={:.3}  p95={:.3}  p99={:.3}  max={:.3} µs",
        micros(50),
        micros(95),
        micros(99),
        micros(100)
    );
}

fn exercise(samples: usize) {
    let keyboard = DeviceId::from("35ef:0012");
    let mouse = DeviceId::from("1532:00ab");
    let profile = Profile {
        name: "Offline".into(),
        layers: vec![
            Layer::new("base", "Base")
                .bind(&keyboard.0, "key:w", Action::keys(&[Key::UP]))
                .bind(&mouse.0, "button:5", Action::keys(&[Key::SPACE]))
                .bind(&mouse.0, "wheel:up", Action::keys(&[Key::E]))
                .bind(&mouse.0, "key:f19", Action::layer(LayerMode::Hold, "nav"))
                .bind(&mouse.0, "key:f17", Action::Script { code: "neuron.type('ok')".into() }),
            Layer::new("nav", "Navigation").bind(&keyboard.0, "key:w", Action::keys(&[Key::LEFT])),
        ],
    };
    let mut router = Router::new(profile, neuron_devices::models::builtin());
    let down = |key| Verdict::Replace(vec![(Output::KeyDown(key), 0)]);
    let up = |key| Verdict::Replace(vec![(Output::KeyUp(key), 0)]);
    let consumed = || Verdict::Replace(vec![]);
    let pass = Verdict::Pass { flags: 0 };

    measure(samples, "Keyboard pass (down/up)", [pass.clone(), pass], || {
        [true, false].map(|pressed| router.key(Some(&keyboard), Key::A, pressed, false, 0).0)
    });
    measure(samples, "Keyboard remap (down/up)", [down(Key::UP), up(Key::UP)], || {
        [true, false].map(|pressed| router.key(Some(&keyboard), Key::W, pressed, false, 0).0)
    });
    measure(samples, "Mouse remap (down/up)", [down(Key::SPACE), up(Key::SPACE)], || {
        [true, false].map(|pressed| router.button(Some(&mouse), 5, pressed, 0).0)
    });
    let notch = Verdict::Replace(vec![(Output::KeyDown(Key::E), 0), (Output::KeyUp(Key::E), 0)]);
    measure(samples, "Wheel remap (one notch)", notch, || router.wheel(Some(&mouse), Cardinal::Up, 0).0);
    measure(
        samples,
        "Cross-device hold (four events)",
        [consumed(), down(Key::LEFT), up(Key::LEFT), consumed()],
        || {
            [
                router.key(Some(&mouse), Key::F19, true, false, 0).0,
                router.key(Some(&keyboard), Key::W, true, false, 0).0,
                router.key(Some(&keyboard), Key::W, false, false, 0).0,
                router.key(Some(&mouse), Key::F19, false, false, 0).0,
            ]
        },
    );
    assert_eq!(router.current_layer(), Some(("base".into(), false)));

    let dir = tempfile::tempdir().unwrap();
    // Let QuickJS initialize before the first call starts its 100 ms reply window.
    let (ready, loaded) = mpsc::channel();
    let scripts = Scripts::start(dir.path().to_owned(), Arc::new(Offline { ready }));
    loaded.recv_timeout(Duration::from_secs(5)).expect("QuickJS worker did not initialize");
    let typed = vec![(Output::Text("ok".into()), 0)];
    measure(samples, "QuickJS remap (down/up)", (typed, consumed()), || {
        let (Verdict::Replace(mut outputs), _) = router.key(Some(&mouse), Key::F17, true, false, 0) else {
            panic!("expected script binding");
        };
        let Some((Output::Script(call), _)) = outputs.pop() else { panic!("expected script call") };
        assert!(outputs.is_empty());
        let reply = router.script_outputs(scripts.run(call));
        (reply, router.key(Some(&mouse), Key::F17, false, false, 0).0)
    });
    assert!(!router.holds(&mouse) && !router.holds(&keyboard));
}

struct Offline {
    ready: mpsc::Sender<()>,
}

impl Host for Offline {
    fn loaded(&self, failed: Vec<(String, String)>) {
        assert!(failed.is_empty());
        self.ready.send(()).unwrap();
    }
    // A late reply already fails the synchronous output check. Never post it to the OS.
    fn post(&self, _: Vec<Output>) {}
    fn error(&self, message: String) {
        panic!("{message}");
    }
    fn hud_list(&self, _: Vec<String>, _: usize) {}
    fn hud_text(&self, _: String) {}
    fn hud_hide(&self) {}
    fn log(&self, _: String) {}
}
