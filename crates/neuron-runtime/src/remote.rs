//! Lets other programs on this Mac, such as a Stream Deck, command the devices and Neuron with a
//! request to a local address: `http://127.0.0.1:47811/device/1532:00e8/profile/2`. A Stream Deck's
//! Website action asks in the background ("GET request in background"), without bringing anything
//! to the front: opening a `neuron://` link would bring Neuron there, and the game would lose the
//! focus. The page `/` lists the commands, for the connected devices. See `docs/remote.md`.

mod tartarus;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use crate::Engine;
use neuron_core::{DeviceCommand, DpiStep, LayerMode};
use neuron_io::{DeviceKind, DeviceStatus, is_dygma};
pub const PORT: u16 = 47811;
fn encode(part: &str) -> String {
    (part.bytes())
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => char::from(b).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}
/// How long a program has to send its request, and to take the answer.
const WAIT: Duration = Duration::from_secs(2);

/// The longest request Neuron reads: a command's takes a few hundred bytes.
const LONGEST: usize = 8 * 1024;

/// How many requests Neuron answers at once: one waiting for a slow device does not hold up a
/// pause. Beyond, a request is turned away.
const AT_ONCE: usize = 4;

/// What a request asks for.
#[derive(Debug, PartialEq, Eq)]
enum Target {
    /// The list of the commands.
    Index,
    /// A command for a device, as a `device` action's.
    Device {
        device: String,
        command: DeviceCommand,
    },
    Hold {
        device: String,
        command: DeviceCommand,
        release: bool,
    },
    App(AppCommand),
}

/// Routing commands also available from the menu bar.
#[derive(Debug, PartialEq, Eq)]
enum AppCommand {
    /// Puts a profile in use.
    Profile(String),
    /// Puts a layer of the active profile in effect.
    Layer(String),
    /// Pauses Neuron (`Some(true)`), resumes it (`Some(false)`), or does the other (`None`).
    Pause(Option<bool>),
}

/// What the request for `target` (`/device/1532:00e8/dpi/up`) asks for; `None` when it names
/// nothing.
fn parse(target: &str) -> Option<Target> {
    let path = target.split(['?', '#']).next().unwrap_or_default().strip_prefix('/')?;
    let parts: Vec<String> = path.split('/').filter(|part| !part.is_empty()).map(decode).collect::<Option<_>>()?;
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    let app = |command| Some(Target::App(command));
    match parts.as_slice() {
        [] => Some(Target::Index),
        ["pause"] => app(AppCommand::Pause(Some(true))),
        ["resume"] => app(AppCommand::Pause(Some(false))),
        ["toggle-pause"] => app(AppCommand::Pause(None)),
        ["profile", id] => app(AppCommand::Profile(id.to_string())),
        ["layer", id] => app(AppCommand::Layer(id.to_string())),
        ["device", device, kind, a, b, edge @ ("press" | "release")] => {
            let device = device_id(device)?;
            let command = match (*kind, *a, *b) {
                ("dpi", "hold", value) if device.starts_with("razer:") => {
                    let dpi = value.parse::<u16>().ok().filter(|n| (100..=30_000).contains(n) && n % 50 == 0)?;
                    DeviceCommand::DpiHold { dpi }
                }
                ("layer", value, "hold") if is_dygma(&device) => {
                    let layer =
                        value.parse::<u8>().ok().filter(|n| (1..=neuron_devices::defy::LAYERS as u8).contains(n))?;
                    DeviceCommand::Layer { layer, mode: LayerMode::Hold }
                }
                _ => return None,
            };
            Some(Target::Hold { device, command, release: *edge == "release" })
        }
        ["device", device, command @ ..] => {
            Some(Target::Device { device: device_id(device)?, command: device_command(command)? })
        }
        _ => None,
    }
}

/// A device id as Neuron writes it, from one in either case: a unit, by its serial number
/// (`razer:PM2414H26300793`), or a device Neuron names by its connection (`1532:00e8`), which the
/// unit on that connection answers.
fn device_id(id: &str) -> Option<String> {
    let (vendor, product) = id.split_once(':')?;
    if vendor.eq_ignore_ascii_case("razer") {
        let serial = !product.is_empty() && product.chars().all(|c| c.is_ascii_alphanumeric());
        return serial.then(|| format!("razer:{}", product.to_ascii_uppercase()));
    }
    let hex = |part: &str| part.len() == 4 && part.chars().all(|c| c.is_ascii_hexdigit());
    (hex(vendor) && hex(product)).then(|| id.to_ascii_lowercase())
}

/// Single-press commands. Holds always require an explicit edge.
fn device_command(parts: &[&str]) -> Option<DeviceCommand> {
    let number = |n: &str| n.parse::<u8>().ok().filter(|&n| n > 0);
    if let Some(action) = tartarus::parse(parts) {
        return Some(DeviceCommand::Tartarus { action });
    }
    Some(match *parts {
        ["profile", n] => DeviceCommand::Profile { profile: number(n)? },
        ["dpi", "stage", n @ ("1" | "2" | "3" | "4" | "5")] => DeviceCommand::DpiStage { stage: number(n)? },
        ["wheel", mode] => DeviceCommand::Wheel {
            mode: match mode {
                "tactile" => neuron_core::WheelMode::Tactile,
                "free-spin" => neuron_core::WheelMode::FreeSpin,
                "toggle" => neuron_core::WheelMode::Toggle,
                _ => return None,
            },
        },
        ["dpi", "up"] => DeviceCommand::Dpi { step: DpiStep::Up },
        ["dpi", "down"] => DeviceCommand::Dpi { step: DpiStep::Down },
        ["dpi", "cycle"] => DeviceCommand::Dpi { step: DpiStep::Cycle },
        ["layer", n] => DeviceCommand::Layer { layer: number(n)?, mode: LayerMode::MoveTo },
        ["layer", n, "toggle"] => DeviceCommand::Layer { layer: number(n)?, mode: LayerMode::Toggle },
        ["macro", n] => DeviceCommand::Macro { number: number(n)? },
        _ => return None,
    })
}

/// A path segment with its `%XX` escapes decoded; `None` when they do not make UTF-8 text.
fn decode(part: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(part.len());
    let mut i = 0;
    while i < part.len() {
        if part.as_bytes()[i] == b'%' {
            bytes.push(u8::from_str_radix(part.get(i + 1..i + 3)?, 16).ok()?);
            i += 3;
        } else {
            bytes.push(part.as_bytes()[i]);
            i += 1;
        }
    }
    String::from_utf8(bytes).ok()
}

/// Whether Neuron takes a request with these headers, or the status that refuses it. A browser can
/// send one without its user asking: for a web page, or any site the user visits could command the
/// devices, or ahead of time, while the user types an address. Browsers say where a request comes
/// from and why; a URL typed in the address bar is the user's. A site whose name leads to this Mac
/// still names itself in `Host`, which every request names once.
fn admitted(headers: &[(String, String)]) -> Result<(), u16> {
    // A header said twice says nothing for sure.
    let one = |name: &str| {
        let mut values = headers.iter().filter(|(n, _)| n == name).map(|(_, value)| value.as_str());
        match (values.next(), values.next()) {
            (value, None) => Ok(value),
            _ => Err(400_u16),
        }
    };
    let ours =
        |host: &str| ["127.0.0.1", "localhost"].iter().any(|ours| host.eq_ignore_ascii_case(&format!("{ours}:{PORT}")));
    let host = one("host")?.ok_or(400_u16)?;
    let origin = one("origin")?.map(str::to_ascii_lowercase);
    let unasked = !ours(host)
        || one("sec-purpose")?.is_some()
        || one("purpose")?.is_some()
        || one("sec-fetch-site")?.is_some_and(|site| !site.eq_ignore_ascii_case("none"))
        || origin.is_some_and(|origin| origin.strip_prefix("http://").is_none_or(|host| !ours(host)));
    if unasked { Err(403) } else { Ok(()) }
}

/// Reserve the port before installing the input service. The previous app uses it too.
pub fn reserve() -> io::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, PORT))
}
type Dispatch = fn(Box<dyn FnOnce() + Send>);

pub fn start(app: Arc<Engine>, listener: TcpListener, dispatch: Dispatch) {
    let spawned = thread::Builder::new().name("neuron-remote".into()).spawn(move || {
        let busy = Arc::new(AtomicUsize::new(0));
        for stream in listener.incoming().flatten() {
            let Some(slot) = Busy::take(&busy) else { continue };
            let app = app.clone();
            let spawned = thread::Builder::new().name("neuron-remote-request".into()).spawn(move || {
                let _slot = slot;
                if let Err(e) = serve(&stream, |target| answer(&app, target, dispatch)) {
                    eprintln!("[remote] {e}");
                }
            });
            if let Err(e) = spawned {
                eprintln!("[remote] {e}");
            }
        }
    });
    if let Err(e) = spawned {
        eprintln!("[remote] {e}");
    }
}

/// One of the `AT_ONCE` requests answered at once, given back when dropped.
struct Busy(Arc<AtomicUsize>);

impl Busy {
    fn take(busy: &Arc<AtomicUsize>) -> Option<Busy> {
        let taken = busy.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| (n < AT_ONCE).then_some(n + 1));
        taken.ok().map(|_| Busy(Arc::clone(busy)))
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A request's method, target and headers, with their names in lower case.
struct HttpRequest {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
}

/// Reads a request up to the empty line that ends its headers, within `WAIT`; else the status that
/// says why not. Its body, if any, is left unread.
fn read_head(mut stream: &TcpStream) -> Result<Vec<u8>, u16> {
    let deadline = Instant::now() + WAIT;
    let mut head = Vec::new();
    let mut chunk = [0; 1024];
    loop {
        match head_end(&head) {
            Some(end) if end <= LONGEST => {
                head.truncate(end);
                return Ok(head);
            }
            Some(_) => return Err(431),
            None if head.len() > LONGEST => return Err(431),
            None => {}
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || stream.set_read_timeout(Some(left)).is_err() {
            return Err(408);
        }
        match stream.read(&mut chunk) {
            // The program stopped before the end of its headers.
            Ok(0) => return Err(400),
            Ok(n) => head.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Err(408),
            Err(_) => return Err(400),
        }
    }
}

/// Where the headers end in `bytes`: after the first empty line below the request line.
fn head_end(bytes: &[u8]) -> Option<usize> {
    let mut start = 0;
    for (i, _) in bytes.iter().enumerate().filter(|&(_, &b)| b == b'\n') {
        if start > 0 && matches!(&bytes[start..i], b"" | b"\r") {
            return Some(i + 1);
        }
        start = i + 1;
    }
    None
}

/// The request `head` makes, or `None` when it is no HTTP/1 request for a path.
fn parse_head(head: &[u8]) -> Option<HttpRequest> {
    let mut lines = std::str::from_utf8(head).ok()?.lines();
    let mut words = lines.next()?.split(' ');
    let (method, target, version) = (words.next()?, words.next()?, words.next()?);
    if words.next().is_some() || method.is_empty() || !target.starts_with('/') {
        return None;
    }
    if !matches!(version, "HTTP/1.0" | "HTTP/1.1") {
        return None;
    }
    let mut headers = Vec::new();
    for line in lines.take_while(|line| !line.is_empty()) {
        let (name, value) = line.split_once(':')?;
        // A header folded onto the next line starts with a space.
        if name.is_empty() || name.contains(|c: char| c.is_ascii_whitespace()) {
            return None;
        }
        headers.push((name.to_ascii_lowercase(), value.trim().to_string()));
    }
    Some(HttpRequest { method: method.to_string(), target: target.to_string(), headers })
}

/// Answers one request, with the status and text `answer` gives for what it asks.
fn serve(stream: &TcpStream, answer: impl FnOnce(Target) -> (u16, String)) -> io::Result<()> {
    stream.set_write_timeout(Some(WAIT))?;
    let request = read_head(stream).and_then(|head| parse_head(&head).ok_or(400));
    let head_only = request.as_ref().is_ok_and(|request| request.method == "HEAD");
    let refused = |status| (status, refusal(status).to_string());
    let (status, body) = match request {
        Err(status) => refused(status),
        Ok(request) if request.method != "GET" => refused(405),
        Ok(request) => match admitted(&request.headers) {
            Err(status) => refused(status),
            Ok(()) => match parse(&request.target) {
                None => (404, format!("Neuron ne connaît pas cette adresse. La liste : http://127.0.0.1:{PORT}/")),
                Some(target) => answer(target),
            },
        },
    };
    respond(stream, status, &body, head_only)
}

/// Why Neuron refuses a request, with `status`.
fn refusal(status: u16) -> &'static str {
    match status {
        403 => "Neuron ne prend que les commandes demandées, pas celles d’une page web.",
        405 => "Neuron ne répond qu’aux requêtes GET.",
        408 => "Neuron n’a pas reçu la requête à temps.",
        431 => "La requête est trop longue pour Neuron.",
        _ => "Neuron ne comprend pas cette requête.",
    }
}

fn answer(app: &Arc<Engine>, target: Target, dispatch: Dispatch) -> (u16, String) {
    let done = |result: Result<(), (u16, String)>| result.map_or_else(|e| e, |()| (200, "ok".to_string()));
    match target {
        Target::Index => (200, index(app)),
        Target::Hold { device, command, release } => {
            done(app.devices.remote_hold(&device, command, release).map_err(|e| (503, e)))
        }
        Target::Device { device, command: DeviceCommand::Tartarus { action } } => {
            done(app.routing.remote_tartarus(device, action).map_err(|e| (503, e)))
        }
        Target::Device { device, command } => done(app.devices.run_command(&device, command).map_err(|e| (503, e))),
        Target::App(command) => {
            run_on_main_thread(app, command, dispatch).map_or_else(|e| e, |body| (200, body.into()))
        }
    }
}

/// Writes the answer, without its text for a `HEAD` request.
fn respond(mut stream: &TcpStream, status: u16, body: &str, head_only: bool) -> io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        431 => "Request Header Fields Too Large",
        _ => "Service Unavailable",
    };
    let allow = if status == 405 { "Allow: GET\r\n" } else { "" };
    let body = format!("{}\n", body.trim_end());
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\n{allow}Content-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    if !head_only {
        stream.write_all(body.as_bytes())?;
    }
    stream.flush()
}

/// Carries out one of Neuron's own commands on the main thread, as the menu's are. A command the
/// main thread has not taken within 5 s is given up, so that a request sent again does not carry it
/// out twice: either the main thread takes it, or the request gives it up, never both.
fn run_on_main_thread(
    app: &Arc<Engine>,
    command: AppCommand,
    dispatch: Dispatch,
) -> Result<&'static str, (u16, String)> {
    let (reply, answer) = mpsc::channel();
    let claimed = Arc::new(AtomicBool::new(false));
    let (handle, taken) = (app.clone(), Arc::clone(&claimed));
    dispatch(Box::new(move || {
        if !taken.swap(true, Ordering::SeqCst) {
            let _ = reply.send(apply(&handle, command));
        }
    }));
    let unanswered = || Err((503, "Neuron n’a pas répondu.".to_string()));
    match answer.recv_timeout(Duration::from_secs(5)) {
        Ok(result) => result,
        Err(_) if !claimed.swap(true, Ordering::SeqCst) => {
            Err((503, "Neuron n’a pas répondu à temps : la commande n’a pas été faite.".into()))
        }
        // Taken just now: it is being carried out.
        Err(_) => answer.recv().unwrap_or_else(|_| unanswered()),
    }
}

fn apply(app: &Arc<Engine>, command: AppCommand) -> Result<&'static str, (u16, String)> {
    let routing = &app.routing;
    match command {
        AppCommand::Profile(id) if !routing.has_profile(&id) => {
            return Err((404, format!("Neuron n’a pas de profil « {id} ».")));
        }
        AppCommand::Profile(id) => {
            if !routing.select(&id) && routing.snapshot().active.as_deref() != Some(&id) {
                return Err((503, "Impossible d’activer le profil.".into()));
            }
        }
        AppCommand::Layer(_) if !routing.running() => {
            return Err((503, "Neuron est en pause, ou attend l’accès Accessibilité.".into()));
        }
        AppCommand::Layer(id) if !routing.has_layer(&id) => {
            return Err((404, format!("Le profil actif n’a pas de layer « {id} ».")));
        }
        AppCommand::Layer(id) => routing.pick_layer(&id),
        AppCommand::Pause(requested) => {
            let pause = requested.unwrap_or_else(|| !routing.paused());
            if pause != routing.paused() {
                routing.toggle_pause();
                app.notify();
            }
            if !pause && !routing.running() {
                return Err((503, "Reprise impossible. Vérifie les accès et reprends le routage dans Neuron.".into()));
            }
            return Ok("ok");
        }
    };
    app.notify();
    Ok("ok")
}

/// The commands, as addresses to copy: Neuron's, then those of each connected device that takes
/// some.
fn base_url() -> String {
    format!("http://127.0.0.1:{PORT}")
}

/// Render the device section from an existing inventory, without scanning,
/// starting the server or dispatching a request. Port-local ids cannot be
/// addressed by the API and must never be shortened to a model id.
pub fn device_urls(device: &DeviceStatus, names: Option<&BTreeMap<u8, String>>) -> Vec<(String, String)> {
    if device_id(&device.id).is_none() {
        return Vec::new();
    }
    device_lines(&base_url(), device, names)
}

fn index(app: &Arc<Engine>) -> String {
    let base = base_url();
    let routing = &app.routing;
    let snapshot = routing.snapshot();
    let names = routing.layer_names();
    let mut sections: Vec<(String, Vec<(String, String)>)> = vec![(
        "Neuron".into(),
        vec![
            (format!("{base}/pause"), "Mettre en pause".into()),
            (format!("{base}/resume"), "Reprendre".into()),
            (format!("{base}/toggle-pause"), "Mettre en pause ou reprendre".into()),
        ],
    )];
    let profiles =
        (snapshot.profiles.iter()).map(|(id, name)| (format!("{base}/profile/{}", encode(id)), name.clone())).collect();
    sections.push(("Profils".into(), profiles));
    if let Some(name) = snapshot.active_name() {
        let layers = (snapshot.layers.iter())
            .map(|layer| (format!("{base}/layer/{}", encode(&layer.id)), layer.name.clone()))
            .collect();
        sections.push((format!("Layers de {name}"), layers));
    }
    // Read as the app reads them: a unit met somewhere new is one for routing too.
    let read_from = Instant::now();
    let devices = app.devices.scan(None);
    app.learn(&devices, read_from);
    // Each by the name the user gave it, else its model's; two of one name, as two identical mice,
    // with the end of their serial number, as the app shows them.
    let given = routing.device_names();
    for (device, title) in devices.iter().zip(crate::device_titles(&devices, &given)) {
        let lines = device_lines(&base, device, names.get(&device.id));
        if lines.is_empty() {
            continue;
        }
        sections.push((title, lines));
    }
    let width = sections.iter().flat_map(|(_, lines)| lines).map(|(url, _)| url.chars().count()).max().unwrap_or(0);
    let mut page = String::from(
        "Neuron : les adresses de ses commandes, sur ce Mac.\n\
         Chacune agit dès qu’elle est ouverte. Dans Stream Deck : action Site Web, « Demande GET en arrière-plan ».\n",
    );
    for (title, lines) in sections {
        let _ = write!(page, "\n{title}\n");
        for (url, label) in lines {
            let _ = writeln!(page, "  {url:<width$}  {label}");
        }
    }
    page
}

/// Copyable URLs for this device, with the user's names for profiles and layers.
fn device_lines(base: &str, device: &DeviceStatus, names: Option<&BTreeMap<u8, String>>) -> Vec<(String, String)> {
    let url = |command: &str| format!("{base}/device/{}/{command}", device.id);
    let named = |what: &str, n: u8| match names.and_then(|names| names.get(&n)) {
        Some(name) => format!("{what} {n} · {name}"),
        None => format!("{what} {n}"),
    };
    let mut lines = Vec::new();
    if is_dygma(&device.connection) {
        // Known only while the keyboard uses its own layers alone, whose numbers are Bazecor's.
        if let Some(onboard) = &device.onboard {
            for n in 1..=onboard.slots {
                let label = named("Layer", n);
                lines.push((url(&format!("layer/{n}")), label.clone()));
                lines.push((url(&format!("layer/{n}/toggle")), format!("Basculer · {label}")));
                if neuron_io::service::supports_remote_hold(
                    device,
                    DeviceCommand::Layer { layer: n, mode: LayerMode::Hold },
                ) {
                    lines.push((
                        url(&format!("layer/{n}/hold/press")),
                        format!("Maintenir · {label} (relâchement après 30 s)"),
                    ));
                    lines.push((url(&format!("layer/{n}/hold/release")), format!("Relâcher · {label}")));
                }
            }
        }
        lines.push((url("macro/1"), "Joue la macro 1 (de même pour les autres)".into()));
        return lines;
    }
    let bluetooth = device.vendor_id == neuron_devices::razer::BLUETOOTH_VENDOR_ID;
    if device.vendor_id != neuron_devices::razer::VENDOR_ID && !bluetooth {
        return lines;
    }
    let mouse = device.kind == Some(DeviceKind::Mouse);
    if mouse && !bluetooth {
        lines.push((url("dpi/up"), "Palier DPI suivant".into()));
        lines.push((url("dpi/down"), "Palier DPI précédent".into()));
        lines.push((url("dpi/cycle"), "Palier DPI suivant, puis le premier après le dernier".into()));
        if device.can_set_wheel() {
            for (slug, label) in [("tactile", "Mode cranté"), ("free-spin", "Roue libre"), ("toggle", "Basculer")] {
                lines.push((url(&format!("wheel/{slug}")), format!("Molette · {label}")));
            }
        }
        if device.can_select_dpi_stage() {
            for (i, (x, y)) in device.dpi_stages.iter().zip(&device.live_stage_y).enumerate() {
                let stage = i + 1;
                let axes = if x == y { x.to_string() } else { format!("{x} × {y}") };
                lines.push((url(&format!("dpi/stage/{stage}")), format!("Palier {stage} · {axes} DPI")));
            }
        }
        if neuron_io::service::supports_remote_hold(device, DeviceCommand::DpiHold { dpi: 400 }) {
            lines.push((
                url("dpi/hold/400/press"),
                "Maintenir 400 DPI (relâchement après 30 s) · de 100 à 30 000 par 50".into(),
            ));
            lines.push((url("dpi/hold/400/release"), "Relâcher les 400 DPI · même valeur qu’à l’appui".into()));
        }
    }
    // A mouse asleep does not say which profiles it holds: up to five.
    let profiles = match &device.onboard {
        Some(onboard) => onboard.profiles.clone(),
        None if mouse => (1..=5).collect(),
        None => Vec::new(),
    };
    for n in profiles {
        lines.push((url(&format!("profile/{n}")), named("Profil", n)));
    }
    tartarus::lines(device, |path, label| lines.push((url(path), label)));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(device: &str, command: DeviceCommand) -> Option<Target> {
        Some(Target::Device { device: device.into(), command })
    }

    #[test]
    fn remote_resume_cannot_clear_a_safety_stop() {
        use neuron_core::Output;
        use neuron_script::{Host, Scripts};
        struct Silent;
        impl Host for Silent {
            fn post(&self, _: Vec<Output>) {}
            fn hud_list(&self, _: Vec<String>, _: usize) {}
            fn hud_text(&self, _: String) {}
            fn hud_hide(&self) {}
            fn log(&self, _: String) {}
            fn error(&self, _: String) {}
        }
        let dir = std::env::temp_dir().join(format!("neuron-remote-safety-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let scripts = Arc::new(Scripts::start(dir.join("scripts"), Arc::new(Silent)));
        let app = Engine::new(dir.clone(), scripts, |_| {});
        app.routing.safety_pause();
        assert_eq!(apply(&app, AppCommand::Pause(Some(true))), Ok("ok"));
        for request in [Some(false), None] {
            assert_eq!(apply(&app, AppCommand::Pause(request)).unwrap_err().0, 503);
            assert_eq!(app.routing.snapshot().status, crate::routing::Status::Interrupted);
        }
        // A missing pad is an error even for local commands. Nothing resumes routing.
        let unavailable = parse("/device/razer:TESTPAD/local/route/cycle").unwrap();
        assert_eq!(answer(&app, unavailable, |_| panic!()).0, 503);
        assert_eq!(app.routing.snapshot().status, crate::routing::Status::Interrupted);
        // No receiver is available to run this command. HTTP must return immediately.
        let (busy, rx) = mpsc::sync_channel(0);
        app.routing.set_tartarus_handler(busy);
        let target = parse("/device/razer:TESTPAD/profile/next").unwrap();
        assert_eq!(answer(&app, target, |_| panic!()).0, 503);
        assert!(rx.try_recv().is_err());
        // A simulated worker accepts the request, then refuses the actual edit.
        // Merely sending it to the worker cannot produce a successful HTTP response.
        let (worker, rx) = mpsc::sync_channel(1);
        app.routing.set_tartarus_handler(worker);
        let responder = thread::spawn(move || {
            for result in [Err("Disposition modifiée".to_string()), Ok(())] {
                let job = rx.recv().unwrap();
                assert_eq!(job.id, "razer:TESTPAD");
                assert_eq!(job.action, neuron_core::TartarusAction::NextKeymap);
                job.reply.unwrap().send(result).unwrap();
            }
        });
        let next = || answer(&app, parse("/device/razer:TESTPAD/keymap/next").unwrap(), |_| panic!());
        assert_eq!(next(), (503, "Disposition modifiée".into()));
        assert_eq!(next(), (200, "ok".into()));
        responder.join().unwrap();
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn addresses_name_neuron_s_commands_and_the_devices() {
        assert_eq!(parse("/"), Some(Target::Index));
        assert_eq!(parse("/pause/"), Some(Target::App(AppCommand::Pause(Some(true)))));
        assert_eq!(parse("/resume?from=deck"), Some(Target::App(AppCommand::Pause(Some(false)))));
        assert_eq!(parse("/toggle-pause"), Some(Target::App(AppCommand::Pause(None))));
        assert_eq!(parse("/studio/saved/office"), None);
        assert_eq!(parse("/profile/jeux%20vid%C3%A9o"), Some(Target::App(AppCommand::Profile("jeux vidéo".into()))));
        assert_eq!(parse("/layer/base"), Some(Target::App(AppCommand::Layer("base".into()))));
        assert_eq!(parse("/device/1532:00E8/profile/2"), device("1532:00e8", DeviceCommand::Profile { profile: 2 }));
        assert_eq!(
            parse("/device/razer:pm2414h26300793/profile/2"),
            device("razer:PM2414H26300793", DeviceCommand::Profile { profile: 2 })
        );
        assert_eq!(
            parse("/device/1532:00e8/dpi/cycle"),
            device("1532:00e8", DeviceCommand::Dpi { step: DpiStep::Cycle })
        );
        let layer = |layer, mode| DeviceCommand::Layer { layer, mode };
        assert_eq!(parse("/device/35ef:0012/layer/3"), device("35ef:0012", layer(3, LayerMode::MoveTo)));
        assert_eq!(parse("/device/35ef:0012/layer/3/toggle"), device("35ef:0012", layer(3, LayerMode::Toggle)));
        assert_eq!(parse("/device/35ef:0012/macro/1"), device("35ef:0012", DeviceCommand::Macro { number: 1 }));
    }

    #[test]
    fn held_commands_require_a_matching_device_range_and_explicit_edge() {
        let mouse = "razer:TESTMOUSE";
        let keyboard = "35ef:0012";
        for (edge, release) in [("press", false), ("release", true)] {
            for dpi in [100, 400, 2450, 30_000] {
                assert_eq!(
                    parse(&format!("/device/{mouse}/dpi/hold/{dpi}/{edge}")),
                    Some(Target::Hold { device: mouse.into(), command: DeviceCommand::DpiHold { dpi }, release })
                );
            }
            for layer in [1, 10] {
                assert_eq!(
                    parse(&format!("/device/{keyboard}/layer/{layer}/hold/{edge}")),
                    Some(Target::Hold {
                        device: keyboard.into(),
                        command: DeviceCommand::Layer { layer, mode: LayerMode::Hold },
                        release
                    })
                );
            }
        }
        for path in [
            "35ef:0012/layer/0/hold/press",
            "35ef:0012/layer/11/hold/release",
            "35ef:0012/layer/2/hold/up",
            "35ef:0012/dpi/hold/400/press",
            "1532:00e8/dpi/hold/400/press",
            "razer:TEST/layer/2/hold/press",
            "razer:TEST/dpi/hold/400",
            "razer:TEST/dpi/hold/50/press",
            "razer:TEST/dpi/hold/405/press",
            "razer:TEST/dpi/hold/30050/press",
            "razer:TEST/dpi/hold/65536/press",
        ] {
            assert_eq!(parse(&format!("/device/{path}")), None, "{path}");
        }
    }

    #[test]
    fn device_urls_keep_catalog_names_and_never_redirect_port_local_targets() {
        let mut mouse = DeviceStatus {
            id: "razer:TEST".into(),
            vendor_id: 0x1532,
            connection: "1532:00ab".into(),
            kind: Some(DeviceKind::Mouse),
            ..Default::default()
        };
        let names = [(2, "Travail".to_string())].into();
        let urls = device_urls(&mouse, Some(&names));
        assert_eq!(urls, device_lines(&base_url(), &mouse, Some(&names)));
        assert!(urls.contains(&(format!("{}/device/razer:TEST/profile/2", base_url()), "Profil 2 · Travail".into())));
        assert!(!urls.iter().any(|(url, _)| url.contains("/hold/")));
        mouse.id = "1532:00ab@0000002a".into();
        assert!(device_urls(&mouse, None).is_empty());
    }

    #[test]
    fn mouse_settings_wheel_urls_are_only_advertised_for_writable_modes() {
        use neuron_core::WheelMode::*;
        use neuron_devices::razer::mouse::Setting::Wheel;
        let mut d = DeviceStatus {
            id: "razer:MOUSE".into(),
            serial: Some("MOUSE".into()),
            location: Some(50),
            vendor_id: 0x1532,
            connection: "1532:00ab".into(),
            kind: Some(DeviceKind::Mouse),
            ..Default::default()
        };
        let paths = |d: &DeviceStatus| {
            device_lines("", d, None).into_iter().filter(|(p, _)| p.contains("/wheel/")).collect::<Vec<_>>()
        };
        assert!(paths(&d).is_empty());
        d.mouse_settings.insert(Wheel, 0);
        let lines = paths(&d);
        assert_eq!(lines.len(), 3);
        for ((path, _), mode) in lines.iter().zip([Tactile, FreeSpin, Toggle]) {
            assert_eq!(parse(path), device(&d.id, DeviceCommand::Wheel { mode }));
        }
        assert_eq!(parse("/device/razer:MOUSE/wheel/unknown"), None);
        assert_eq!(parse("/device/razer:MOUSE/wheel/precision"), None);
        d.connection = "1532:00e8".into();
        d.mouse_settings.insert(Wheel, 2);
        assert!(paths(&d).is_empty());
        d.mouse_settings.insert(Wheel, 1);
        assert_eq!(paths(&d), lines);
        d.bluetooth = true;
        assert!(paths(&d).is_empty());
        d.bluetooth = false;
        d.serial = None;
        assert!(paths(&d).is_empty());
    }

    #[test]
    fn dpi_stage_urls_target_only_available_live_stages() {
        let mut mouse = DeviceStatus {
            id: "razer:MOUSE".into(),
            serial: Some("MOUSE".into()),
            location: Some(12),
            vendor_id: 0x1532,
            connection: "1532:00e8".into(),
            kind: Some(DeviceKind::Mouse),
            dpi_stage: Some(1),
            dpi_stages: vec![400, 800],
            live_stage_y: vec![400, 950],
            ..Default::default()
        };
        let stages = |d: &DeviceStatus| {
            device_lines("", d, None).into_iter().filter(|(path, _)| path.contains("/dpi/stage/")).collect::<Vec<_>>()
        };
        let lines = stages(&mouse);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1].1, "Palier 2 · 800 × 950 DPI");
        for (i, (path, _)) in lines.iter().enumerate() {
            assert_eq!(parse(path), device(&mouse.id, DeviceCommand::DpiStage { stage: i as u8 + 1 }));
        }
        for suffix in ["0", "6", "-1", "1/press", "2/release", "256", "+2", "01"] {
            assert_eq!(parse(&format!("/device/razer:MOUSE/dpi/stage/{suffix}")), None);
        }
        mouse.bluetooth = true;
        assert!(stages(&mouse).is_empty());
        mouse.bluetooth = false;
        mouse.location = None;
        assert!(stages(&mouse).is_empty());
        mouse.location = Some(12);
        mouse.live_stage_y.clear();
        assert!(stages(&mouse).is_empty());
    }

    #[test]
    fn only_available_devices_advertise_pairs_of_hold_urls() {
        let pairs = |d: &DeviceStatus| {
            device_lines("", d, None)
                .into_iter()
                .filter(|(path, _)| path.contains("/hold/"))
                .map(|(path, _)| {
                    let Some(Target::Hold { device, command, release }) = parse(&path) else { panic!("{path}") };
                    assert_eq!(device, d.id);
                    assert!(command.held());
                    (command, release)
                })
                .collect::<Vec<_>>()
        };
        let mut mouse = DeviceStatus {
            id: "razer:MOUSE".into(),
            serial: Some("MOUSE".into()),
            location: Some(12),
            vendor_id: 0x1532,
            connection: "1532:00e8".into(),
            kind: Some(DeviceKind::Mouse),
            ..Default::default()
        };
        let dpi = DeviceCommand::DpiHold { dpi: 400 };
        assert_eq!(pairs(&mouse), [(dpi, false), (dpi, true)]);
        mouse.asleep = true;
        assert!(pairs(&mouse).is_empty());
        mouse.asleep = false;
        mouse.bluetooth = true;
        assert!(pairs(&mouse).is_empty());
        mouse.bluetooth = false;
        mouse.serial = None;
        assert!(pairs(&mouse).is_empty());
        let mut keyboard = DeviceStatus {
            id: "35ef:0012".into(),
            connection: "35ef:0012".into(),
            onboard: Some(crate::OnboardStatus {
                active: 1,
                profiles: (1..=10).collect(),
                slots: 10,
                items: vec![],
                buttons: vec![],
            }),
            ..Default::default()
        };
        let all = pairs(&keyboard);
        assert_eq!(all.len(), 20);
        for (i, pair) in all.as_chunks::<2>().0.iter().enumerate() {
            let hold = DeviceCommand::Layer { layer: i as u8 + 1, mode: LayerMode::Hold };
            assert_eq!(*pair, [(hold, false), (hold, true)]);
        }
        keyboard.onboard = None;
        assert!(pairs(&keyboard).is_empty());
    }

    #[test]
    fn anything_else_names_nothing() {
        for target in [
            "/pause/now",
            "/profile",
            "/device/1532:00e8",
            "/device/1532-00e8/dpi/up",
            "/device/razer:/dpi/up",
            "/device/razer:PM24-14/dpi/up",
            "/device/1532:00e8/dpi/left",
            "/device/1532:00e8/profile/0",
            "/device/1532:00e8/profile/256",
            // A hold needs a press or release suffix.
            "/device/35ef:0012/layer/2/hold",
            "/profile/%FF",
            "/profile/%4",
        ] {
            assert_eq!(parse(target), None, "{target}");
        }
    }

    #[test]
    fn ids_are_written_back_as_addresses() {
        assert_eq!(encode("jeux vidéo"), "jeux%20vid%C3%A9o");
        assert_eq!(decode(&encode("a/b?c")).as_deref(), Some("a/b?c"));
    }

    #[test]
    fn a_request_gets_its_answer() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = 8;
        let server = thread::spawn(move || {
            for _ in 0..asked {
                let (stream, _) = listener.accept().unwrap();
                serve(&stream, |target| (200, format!("{target:?}"))).unwrap();
            }
        });
        let ask = |request: &[u8]| {
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            stream.write_all(request).unwrap();
            // The program says no more.
            stream.shutdown(std::net::Shutdown::Write).unwrap();
            let mut reply = String::new();
            stream.read_to_string(&mut reply).unwrap();
            reply
        };
        let reply = ask(b"GET /device/1532:00e8/dpi/up HTTP/1.1\r\nHost: 127.0.0.1:47811\r\n\r\n");
        assert!(reply.starts_with("HTTP/1.1 200 OK\r\n"), "{reply}");
        assert!(reply.ends_with("\r\n\r\nDevice { device: \"1532:00e8\", command: Dpi { step: Up } }\n"), "{reply}");
        let reply = ask(b"GET /device/razer:TESTPAD/profile/1/keymap/2/stick/side/toggle HTTP/1.1\r\nHost: 127.0.0.1:47811\r\nSec-Fetch-Site: cross-site\r\n\r\n");
        assert!(reply.starts_with("HTTP/1.1 403 Forbidden"), "{reply}");
        let reply = ask(
            b"GET /device/razer:TESTPAD/profile/1/keymap/2/stick/side/toggle HTTP/1.1\r\nHost: 127.0.0.1:47811\r\n\r\n",
        );
        assert!(reply.starts_with("HTTP/1.1 200 OK") && reply.contains("ToggleSide"), "{reply}");
        let reply = ask(b"GET /pause HTTP/1.1\r\nHost: 127.0.0.1:47811\r\nSec-Fetch-Site: cross-site\r\n\r\n");
        assert!(reply.starts_with("HTTP/1.1 403 Forbidden\r\n"), "{reply}");
        let reply = ask(b"GET /nowhere HTTP/1.1\r\nHost: 127.0.0.1:47811\r\n\r\n");
        let body = "Neuron ne connaît pas cette adresse. La liste : http://127.0.0.1:47811/\n";
        assert!(reply.contains(&format!("Content-Length: {}\r\n", body.len())), "{reply}");
        assert!(reply.ends_with(body), "{reply}");
        // A header that would refuse the request may come after the end: none runs before it.
        let reply = ask(b"GET /pause HTTP/1.1\r\nHost: 127.0.0.1:47811\r\n");
        assert!(reply.starts_with("HTTP/1.1 400 Bad Request\r\n"), "{reply}");
        let mut long = b"GET /pause HTTP/1.1\r\nHost: 127.0.0.1:47811\r\nX: ".to_vec();
        long.resize(LONGEST + 1, b'x');
        let reply = ask(&long);
        assert!(reply.starts_with("HTTP/1.1 431 Request Header Fields Too Large\r\n"), "{reply}");
        let reply = ask(b"HEAD / HTTP/1.1\r\nHost: 127.0.0.1:47811\r\n\r\n");
        assert!(reply.starts_with("HTTP/1.1 405 Method Not Allowed\r\nAllow: GET\r\n"), "{reply}");
        assert!(reply.ends_with("\r\n\r\n"), "no text for HEAD: {reply}");
        server.join().unwrap();
    }

    #[test]
    fn requests_are_read_to_the_end_of_their_headers() {
        let request = |head: &str| parse_head(head.as_bytes()).map(|r| (r.method, r.target, r.headers));
        let (method, target, headers) = request("GET /pause HTTP/1.0\r\nHOST:  localhost:47811 \r\n\r\n").unwrap();
        assert_eq!((method.as_str(), target.as_str()), ("GET", "/pause"));
        assert_eq!(headers, [("host".to_string(), "localhost:47811".to_string())]);
        for head in [
            "GET /pause\r\n\r\n",
            "GET /pause HTTP/2\r\n\r\n",
            "GET  /pause HTTP/1.1\r\n\r\n",
            "GET http://127.0.0.1:47811/pause HTTP/1.1\r\n\r\n",
            "GET /pause HTTP/1.1\r\nHost : 127.0.0.1:47811\r\n\r\n",
            "GET /pause HTTP/1.1\r\nHost: 127.0.0.1:47811\r\n  folded\r\n\r\n",
            "GET /pause HTTP/1.1\r\n   \r\n\r\n",
        ] {
            assert!(request(head).is_none(), "{head:?}");
        }
        assert_eq!(head_end(b"GET / HTTP/1.1\r\nHost: a\r\n\r\nbody"), Some(27));
        assert_eq!(head_end(b"GET / HTTP/1.1\nHost: a\n\n"), Some(24));
        assert_eq!(head_end(b"GET / HTTP/1.1\r\nHost: a\r\n   \r\n"), None);
    }

    #[test]
    fn browsers_send_commands_only_when_asked() {
        let admitted = |pairs: &[(&str, &str)]| {
            admitted(&pairs.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect::<Vec<_>>())
        };
        let host = ("host", "127.0.0.1:47811");
        // A Stream Deck, curl, Shortcuts.
        assert_eq!(admitted(&[host]), Ok(()));
        assert_eq!(admitted(&[("host", "LocalHost:47811"), ("user-agent", "curl/8.7.1")]), Ok(()));
        // The address typed in a browser.
        assert_eq!(admitted(&[host, ("sec-fetch-site", "none")]), Ok(()));
        assert_eq!(admitted(&[host, ("origin", "http://127.0.0.1:47811")]), Ok(()));
        // A page's request, an image's included.
        assert_eq!(admitted(&[host, ("sec-fetch-site", "cross-site")]), Err(403));
        assert_eq!(admitted(&[host, ("origin", "https://example.com")]), Err(403));
        assert_eq!(admitted(&[host, ("origin", "null")]), Err(403));
        // An address the browser loads while the user types it.
        assert_eq!(admitted(&[host, ("sec-purpose", "prefetch;prerender")]), Err(403));
        assert_eq!(admitted(&[host, ("purpose", "prefetch")]), Err(403));
        // A site whose name leads to this Mac.
        assert_eq!(admitted(&[("host", "rebind.example.com:47811")]), Err(403));
        assert_eq!(admitted(&[("host", "127.0.0.1")]), Err(403));
        // Headers that say nothing for sure.
        assert_eq!(admitted(&[]), Err(400));
        assert_eq!(admitted(&[host, ("host", "rebind.example.com:47811")]), Err(400));
        assert_eq!(
            admitted(&[host, ("origin", "http://127.0.0.1:47811"), ("origin", "https://example.com")]),
            Err(400)
        );
    }
}
