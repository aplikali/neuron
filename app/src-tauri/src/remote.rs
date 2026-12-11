//! Lets other programs on this Mac, such as a Stream Deck, command the devices and Neuron with a
//! request to a local address: `http://127.0.0.1:47811/device/1532:00e8/profile/2`. A Stream Deck's
//! Website action asks in the background ("GET request in background"), without bringing anything
//! to the front: opening a `neuron://` link would bring Neuron there, and the game would lose the
//! focus. The page `/` lists the commands, for the connected devices. See `docs/remote.md`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use neuron_core::{DeviceCommand, DpiStep, LayerMode};
use neuron_io::{DeviceKind, DeviceService, DeviceStatus, is_dygma};
use tauri::{AppHandle, Manager};

use crate::routing::Routing;
use crate::{Request, act};

/// The port Neuron listens on, on this Mac only.
pub const PORT: u16 = 47811;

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
    App(AppCommand),
}

/// What Neuron itself does, as from the menu bar or the popover.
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
    let path = target.split(['?', '#']).next().unwrap_or_default();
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
        ["device", device, command @ ..] => {
            Some(Target::Device { device: device_id(device)?, command: device_command(command)? })
        }
        _ => None,
    }
}

/// A device id as Neuron writes it (`1532:00e8`), from one in either case.
fn device_id(id: &str) -> Option<String> {
    let (vendor, product) = id.split_once(':')?;
    let hex = |part: &str| part.len() == 4 && part.chars().all(|c| c.is_ascii_hexdigit());
    (hex(vendor) && hex(product)).then(|| id.to_ascii_lowercase())
}

/// A device command that does not last while held: a request has no release.
fn device_command(parts: &[&str]) -> Option<DeviceCommand> {
    let number = |n: &str| n.parse::<u8>().ok().filter(|&n| n > 0);
    Some(match *parts {
        ["profile", n] => DeviceCommand::Profile { profile: number(n)? },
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

/// `part` as a path segment: anything but letters, digits and `-._~` escaped.
fn encode(part: &str) -> String {
    (part.bytes())
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => char::from(b).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Whether a browser sent the request without its user asking: for a web page, or any site the user
/// visits could command the devices, or ahead of time, while the user types an address. Browsers
/// say where a request comes from and why; a URL typed in the address bar is the user's. A site
/// whose name leads to this Mac still names itself in `Host`.
fn unasked(headers: &[(String, String)]) -> bool {
    let header = |name: &str| headers.iter().find(|(n, _)| n == name).map(|(_, value)| value.as_str());
    let ours = |host: &str| host == format!("127.0.0.1:{PORT}") || host == format!("localhost:{PORT}");
    header("sec-purpose").is_some()
        || header("purpose").is_some()
        || header("sec-fetch-site").is_some_and(|site| site != "none")
        || header("origin").is_some_and(|origin| origin.strip_prefix("http://").is_none_or(|host| !ours(host)))
        || header("host").is_some_and(|host| !ours(host))
}

/// Listens for requests, unless another program holds the port: Neuron then runs without them.
pub fn start(app: AppHandle) {
    let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, PORT)) {
        Ok(listener) => listener,
        Err(e) => {
            eprintln!("[remote] port {PORT}: {e}");
            return;
        }
    };
    let spawned = thread::Builder::new().name("neuron-remote".into()).spawn(move || {
        // One request at a time, as a key press on a Stream Deck makes one.
        for stream in listener.incoming().flatten() {
            if let Err(e) = serve(&stream, |target| answer(&app, target)) {
                eprintln!("[remote] {e}");
            }
        }
    });
    if let Err(e) = spawned {
        eprintln!("[remote] {e}");
    }
}

/// A request's method, target and headers, with their names in lower case.
struct HttpRequest {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
}

fn read_request(stream: &TcpStream) -> io::Result<HttpRequest> {
    // A program that says nothing does not hold the next ones up for long.
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut reader = BufReader::new(stream.take(8 * 1024));
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut words = line.split_whitespace();
    let (method, target) = (words.next().unwrap_or_default().to_string(), words.next().unwrap_or_default().to_string());
    let mut headers = Vec::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 || line.trim_end().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }
    Ok(HttpRequest { method, target, headers })
}

/// Answers one request, with the status and text `answer` gives for what it asks.
fn serve(stream: &TcpStream, answer: impl FnOnce(Target) -> (u16, String)) -> io::Result<()> {
    let request = read_request(stream)?;
    let (status, body) = if request.method != "GET" {
        (405, "Neuron ne répond qu’aux requêtes GET.".to_string())
    } else if unasked(&request.headers) {
        (403, "Neuron ne prend que les commandes demandées, pas celles d’une page web.".to_string())
    } else {
        match parse(&request.target) {
            None => (404, format!("Neuron ne connaît pas cette adresse. La liste : http://127.0.0.1:{PORT}/")),
            Some(target) => answer(target),
        }
    };
    respond(stream, status, &body)
}

fn answer(app: &AppHandle, target: Target) -> (u16, String) {
    let done = |result: Result<(), (u16, String)>| result.map_or_else(|e| e, |()| (200, "ok".to_string()));
    match target {
        Target::Index => (200, index(app)),
        Target::Device { device, command } => {
            done(app.state::<DeviceService>().run_command(&device, command).map_err(|e| (503, e)))
        }
        Target::App(command) => done(run_on_main_thread(app, command)),
    }
}

fn respond(mut stream: &TcpStream, status: u16, body: &str) -> io::Result<()> {
    let reason = match status {
        200 => "OK",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Service Unavailable",
    };
    let body = format!("{}\n", body.trim_end());
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.flush()
}

/// Carries out one of Neuron's own commands on the main thread, as the menu's are.
fn run_on_main_thread(app: &AppHandle, command: AppCommand) -> Result<(), (u16, String)> {
    let (reply, answer) = mpsc::channel();
    let handle = app.clone();
    (app.run_on_main_thread(move || {
        let _ = reply.send(apply(&handle, command));
    }))
    .map_err(|e| (503, e.to_string()))?;
    answer.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| Err((503, "Neuron n’a pas répondu.".into())))
}

fn apply(app: &AppHandle, command: AppCommand) -> Result<(), (u16, String)> {
    let routing = app.state::<Routing>();
    let request = match command {
        AppCommand::Profile(id) if !routing.has_profile(&id) => {
            return Err((404, format!("Neuron n’a pas de profil « {id} ».")));
        }
        AppCommand::Profile(id) => Request::Select(id),
        AppCommand::Layer(_) if !routing.running() => {
            return Err((503, "Neuron est en pause, ou attend l’accès Accessibilité.".into()));
        }
        AppCommand::Layer(id) if !routing.has_layer(&id) => {
            return Err((404, format!("Le profil actif n’a pas de layer « {id} ».")));
        }
        AppCommand::Layer(id) => Request::PickLayer(id),
        AppCommand::Pause(Some(paused)) if paused == routing.paused() => return Ok(()),
        AppCommand::Pause(_) => Request::TogglePause,
    };
    act(app, request);
    Ok(())
}

/// The commands, as addresses to copy: Neuron's, then those of each connected device that takes
/// some.
fn index(app: &AppHandle) -> String {
    let base = format!("http://127.0.0.1:{PORT}");
    let routing = app.state::<Routing>();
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
    for device in app.state::<DeviceService>().scan(None) {
        let lines = device_lines(&base, &device, names.get(&device.id));
        if !lines.is_empty() {
            sections.push((device.name.clone(), lines));
        }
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

/// The commands `device` takes: a Razer mouse its DPI stages and its profiles, a Razer keypad its
/// profiles, a Dygma keyboard its layers and its macros. `names` names its profiles or layers.
fn device_lines(base: &str, device: &DeviceStatus, names: Option<&BTreeMap<u8, String>>) -> Vec<(String, String)> {
    let url = |command: &str| format!("{base}/device/{}/{command}", device.id);
    let named = |what: &str, n: u8| match names.and_then(|names| names.get(&n)) {
        Some(name) => format!("{what} {n} · {name}"),
        None => format!("{what} {n}"),
    };
    let mut lines = Vec::new();
    if is_dygma(&device.id) {
        let layers = device.onboard.as_ref().map_or(10, |onboard| onboard.slots);
        for n in 1..=layers {
            lines.push((url(&format!("layer/{n}")), named("Layer", n)));
        }
        lines.push((url("layer/2/toggle"), "Active ou désactive le layer 2 (de même pour les autres)".into()));
        lines.push((url("macro/1"), "Joue la macro 1 (de même pour les autres)".into()));
        return lines;
    }
    if device.vendor_id != neuron_devices::razer::VENDOR_ID {
        return lines;
    }
    let mouse = device.kind == Some(DeviceKind::Mouse);
    if mouse {
        lines.push((url("dpi/up"), "Palier DPI suivant".into()));
        lines.push((url("dpi/down"), "Palier DPI précédent".into()));
        lines.push((url("dpi/cycle"), "Palier DPI suivant, puis le premier après le dernier".into()));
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
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(device: &str, command: DeviceCommand) -> Option<Target> {
        Some(Target::Device { device: device.into(), command })
    }

    #[test]
    fn addresses_name_neuron_s_commands_and_the_devices() {
        assert_eq!(parse("/"), Some(Target::Index));
        assert_eq!(parse("/pause/"), Some(Target::App(AppCommand::Pause(Some(true)))));
        assert_eq!(parse("/resume?from=deck"), Some(Target::App(AppCommand::Pause(Some(false)))));
        assert_eq!(parse("/toggle-pause"), Some(Target::App(AppCommand::Pause(None))));
        assert_eq!(parse("/profile/jeux%20vid%C3%A9o"), Some(Target::App(AppCommand::Profile("jeux vidéo".into()))));
        assert_eq!(parse("/layer/base"), Some(Target::App(AppCommand::Layer("base".into()))));
        assert_eq!(parse("/device/1532:00E8/profile/2"), device("1532:00e8", DeviceCommand::Profile { profile: 2 }));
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
    fn anything_else_names_nothing() {
        for target in [
            "/pause/now",
            "/profile",
            "/device/1532:00e8",
            "/device/1532-00e8/dpi/up",
            "/device/1532:00e8/dpi/left",
            "/device/1532:00e8/profile/0",
            "/device/1532:00e8/profile/256",
            // Held while the input is: a request has no release.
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
        let server = thread::spawn(move || {
            for _ in 0..3 {
                let (stream, _) = listener.accept().unwrap();
                serve(&stream, |target| (200, format!("{target:?}"))).unwrap();
            }
        });
        let ask = |request: &str| {
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            stream.write_all(request.as_bytes()).unwrap();
            let mut reply = String::new();
            stream.read_to_string(&mut reply).unwrap();
            reply
        };
        let reply = ask("GET /device/1532:00e8/dpi/up HTTP/1.1\r\nHost: 127.0.0.1:47811\r\n\r\n");
        assert!(reply.starts_with("HTTP/1.1 200 OK\r\n"), "{reply}");
        assert!(reply.ends_with("\r\n\r\nDevice { device: \"1532:00e8\", command: Dpi { step: Up } }\n"), "{reply}");
        let reply = ask("GET /pause HTTP/1.1\r\nHost: 127.0.0.1:47811\r\nSec-Fetch-Site: cross-site\r\n\r\n");
        assert!(reply.starts_with("HTTP/1.1 403 Forbidden\r\n"), "{reply}");
        let reply = ask("GET /nowhere HTTP/1.1\r\nHost: 127.0.0.1:47811\r\n\r\n");
        let body = "Neuron ne connaît pas cette adresse. La liste : http://127.0.0.1:47811/\n";
        assert!(reply.contains(&format!("Content-Length: {}\r\n", body.len())), "{reply}");
        server.join().unwrap();
    }

    #[test]
    fn browsers_send_commands_only_when_asked() {
        let headers = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect()
        };
        // A Stream Deck, curl, Shortcuts.
        assert!(!unasked(&headers(&[("host", "127.0.0.1:47811")])));
        assert!(!unasked(&headers(&[("host", "localhost:47811"), ("user-agent", "curl/8.7.1")])));
        // The address typed in a browser.
        assert!(!unasked(&headers(&[("host", "127.0.0.1:47811"), ("sec-fetch-site", "none")])));
        // A page's request, an image's included.
        assert!(unasked(&headers(&[("host", "127.0.0.1:47811"), ("sec-fetch-site", "cross-site")])));
        assert!(unasked(&headers(&[("host", "127.0.0.1:47811"), ("origin", "https://example.com")])));
        assert!(unasked(&headers(&[("host", "127.0.0.1:47811"), ("origin", "null")])));
        // An address the browser loads while the user types it.
        assert!(unasked(&headers(&[("host", "127.0.0.1:47811"), ("sec-purpose", "prefetch;prerender")])));
        assert!(unasked(&headers(&[("host", "127.0.0.1:47811"), ("purpose", "prefetch")])));
        // A site whose name leads to this Mac.
        assert!(unasked(&headers(&[("host", "rebind.example.com:47811")])));
    }
}
