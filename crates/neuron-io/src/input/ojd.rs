//! Optional, read-only OpenJoystickDriver 0.8 input for a single Tartarus.
//! OJD owns USB and publishes the gamepad. Never start a second virtual pad.
use super::Forward;
use serde::Deserialize;
use std::{
    io::{BufRead, BufReader, Read},
    os::unix::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

#[derive(Deserialize)]
struct Axes {
    x: i16,
    y: i16,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Frame {
    api_version: String,
    connection: Connection,
    left_stick: Axes,
    right_stick: Axes,
    pressed: Vec<String>,
    hat: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Connection {
    is_connected: bool,
    backend: String,
    transport: String,
}

// Reuse the XInput decoder, including its side selection, calibration and
// release rules. The CLI reports positive Y down, while XInput uses up.
fn report(line: &[u8]) -> Option<[u8; 20]> {
    let frame: Frame = serde_json::from_slice(line).ok()?;
    if frame.api_version != "openjoystickdriver/v1alpha6"
        || !frame.connection.is_connected
        || frame.connection.backend != "RawUSB"
        || frame.connection.transport != "USB"
    {
        return None;
    }
    let mut bytes = [0; 20];
    bytes[1] = 0x14;
    bytes[2] = match frame.hat.as_str() {
        "Neutral" => 0,
        "North" => 1,
        "NorthEast" => 1 | 8,
        "East" => 8,
        "SouthEast" => 2 | 8,
        "South" => 2,
        "SouthWest" => 2 | 4,
        "West" => 4,
        "NorthWest" => 1 | 4,
        _ => return None,
    };
    for (axes, offset, button, mask) in
        [(frame.left_stick, 6, "LeftStickClick", 0x40), (frame.right_stick, 10, "RightStickClick", 0x80)]
    {
        bytes[offset..offset + 2].copy_from_slice(&axes.x.to_le_bytes());
        bytes[offset + 2..offset + 4].copy_from_slice(&axes.y.saturating_neg().to_le_bytes());
        if frame.pressed.iter().any(|b| b == button) {
            bytes[2] |= mask;
        }
    }
    Some(bytes)
}

const BUNDLE: &str = "/Applications/OpenJoystickDriver.app";
const REQUIREMENT: &str =
    r#"=identifier "com.openjoystickdriver" and anchor apple generic and certificate leaf[subject.OU] = "9PQP6CDMQT""#;

pub(super) struct Watch {
    child: Arc<Mutex<Option<Child>>>,
    ready: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    stopped: Arc<AtomicBool>,
}

impl Watch {
    pub(super) fn start(forward: Forward) -> Option<Self> {
        let child = Arc::new(Mutex::new(None));
        let ready = Arc::new(AtomicBool::new(false));
        let stopped = Arc::new(AtomicBool::new(false));
        let mut watch = Self { child: child.clone(), ready: ready.clone(), worker: None, stopped: stopped.clone() };
        watch.worker = Some(
            thread::Builder::new()
                .name("neuron-gamepad".into())
                .spawn(move || {
                    // Validate the installed app off the input/UI threads. The signed
                    // executable selects its CLI by argv[0]. No global symlink needed.
                    if !Command::new("/usr/bin/codesign")
                        .args(["--verify", "-R", REQUIREMENT, BUNDLE])
                        .stderr(Stdio::null())
                        .status()
                        .is_ok_and(|s| s.success())
                    {
                        return;
                    }
                    let stdout = {
                        let mut slot = child.lock().unwrap_or_else(PoisonError::into_inner);
                        if stopped.load(Ordering::Acquire) {
                            return;
                        }
                        let Ok(mut process) = Command::new(format!("{BUNDLE}/Contents/MacOS/OpenJoystickDriver"))
                            .arg0("ojd")
                            .args(["--json", "controller", "watch", "1532:02EB"])
                            .stdin(Stdio::null())
                            .stdout(Stdio::piped())
                            .stderr(Stdio::null())
                            .spawn()
                        else {
                            return;
                        };
                        let stdout = process.stdout.take().unwrap();
                        *slot = Some(process);
                        stdout
                    };
                    let mut reader = BufReader::new(stdout);
                    let mut line = Vec::new();
                    loop {
                        line.clear();
                        if reader.by_ref().take(16384).read_until(b'\n', &mut line).is_err() || !line.ends_with(b"\n") {
                            break;
                        }
                        let Some(bytes) = report(&line) else { break };
                        if stopped.load(Ordering::Acquire) {
                            break;
                        }
                        if !forward.send(Some(&bytes)) {
                            break;
                        }
                        ready.store(true, Ordering::Release);
                    }
                    ready.store(false, Ordering::Release);
                    forward.send(None);
                    stop(&child);
                })
                .ok()?,
        );
        Some(watch)
    }

    pub(super) fn ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }
    pub(super) fn finished(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }
}

fn stop(child: &Mutex<Option<Child>>) {
    if let Some(mut process) = child.lock().unwrap_or_else(PoisonError::into_inner).take() {
        let _ = process.kill();
        let _ = process.wait();
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        stop(&self.child);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Stick, StickMode, StickSide};
    use super::*;
    use neuron_core::{Cardinal, Signal};

    // Minimal projection of a Tartarus watch sample on OJD 0.8.0. Axis
    // values here are signed 16-bit integers, unlike the virtual feed API.
    const SAMPLE: &str = r#"{"apiVersion":"openjoystickdriver/v1alpha6","connection":{"isConnected":true,"backend":"RawUSB","transport":"USB"},"leftStick":{"x":-26622,"y":-5909},"rightStick":{"x":0,"y":0},"hat":"Neutral","pressed":["LeftStickClick"]}"#;

    #[test]
    fn selected_stick_reaches_bindings_and_disconnect_releases_them() {
        let mut stick = Stick::default();
        stick.settings.mode = Some(StickMode::Analog);
        stick.settings.side = Some(StickSide::Right);
        let bytes = report(SAMPLE.as_bytes()).unwrap();
        assert_eq!(&bytes[6..10], &[2, 152, 21, 23]);
        assert!(stick.update(1, &bytes).is_empty());
        stick.settings.side = Some(StickSide::Left);
        let down = stick.update(1, &bytes);
        assert!(down.contains(&(Signal::Stick(Cardinal::Left), true)));
        assert!(stick.click);
        assert!(stick.update(1, &bytes).is_empty());
        assert_eq!(stick.release(), down.into_iter().map(|(s, _)| (s, false)).collect::<Vec<_>>());
        assert!(!stick.click);
        assert!(stick.release().is_empty());
        let right =
            SAMPLE.replace("LeftStickClick", "RightStickClick").replace("\"x\":0,\"y\":0", "\"x\":0,\"y\":-32768");
        stick.settings.side = Some(StickSide::Right);
        assert!(stick.update(1, &report(right.as_bytes()).unwrap()).contains(&(Signal::Stick(Cardinal::Up), true)));
        assert!(stick.click);
    }

    #[test]
    fn rotated_eight_way_sweep_preserves_every_hat_and_ignores_axes() {
        use neuron_core::Direction as D;
        let mut stick = Stick::default();
        stick.settings.mode = Some(StickMode::EightWay);
        // Cable first, clockwise, with the keypad set to Rotated.
        for (hat, direction) in [
            ("West", D::LEFT),
            ("NorthWest", D::UP | D::LEFT),
            ("North", D::UP),
            ("NorthEast", D::UP | D::RIGHT),
            ("East", D::RIGHT),
            ("SouthEast", D::DOWN | D::RIGHT),
            ("South", D::DOWN),
            ("SouthWest", D::DOWN | D::LEFT),
            ("West", D::LEFT),
            ("Neutral", D::NONE),
        ] {
            let frame = SAMPLE.replace("Neutral", hat);
            let bytes = report(frame.as_bytes()).unwrap();
            stick.update(1, &bytes);
            assert_eq!(stick.direction(), direction);
            assert!(stick.update(1, &bytes).is_empty());
        }
        stick.settings.mode = Some(StickMode::Analog);
        assert!(stick.update(1, &report(SAMPLE.replace("Neutral", "North").as_bytes()).unwrap()).is_empty());
    }

    #[test]
    fn reject_invalid_or_disconnected_watch_data() {
        for (a, b) in [
            ("true", "false"),
            ("v1alpha6", "unknown"),
            ("RawUSB", "other"),
            ("-26622", "32768"),
            ("pressed", "missing"),
            ("Neutral", "unknown"),
        ] {
            assert!(report(SAMPLE.replace(a, b).as_bytes()).is_none());
        }
        assert!(report(b"{").is_none());
    }
}
