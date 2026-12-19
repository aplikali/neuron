//! Search a single inventory snapshot. URLs are plain text, never opened.
use super::*;
use editor::Op;
use gpui_kit::component::input::Input;
use navigation::searchable;

use neuron_runtime::{DeviceStatus, remote::device_urls};
use std::collections::BTreeMap;

type Lines = Arc<[(String, String)]>;

#[derive(Default)]
pub struct Catalog {
    lines: Lines,
    // A cached wheel notification can change availability without a scan.
    // Keep the runtime as the only source of eligibility and URL formatting.
    mouse: Option<Box<(DeviceStatus, BTreeMap<u8, String>)>>,
}

impl Catalog {
    pub fn new(device: &DeviceStatus, names: Option<&BTreeMap<u8, String>>) -> Self {
        Self {
            lines: device_urls(device, names).into(),
            mouse: device.can_edit_mouse().then(|| Box::new((device.clone(), names.cloned().unwrap_or_default()))),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn sync_wheel(&mut self, value: Option<u16>) {
        use neuron_devices::razer::mouse::Setting::Wheel;
        let Some((device, names)) = self.mouse.as_deref_mut() else { return };
        let available = device.can_set_wheel();
        match value {
            Some(mode) => device.mouse_settings.insert(Wheel, mode),
            None => device.mouse_settings.remove(&Wheel),
        };
        if available != device.can_set_wheel() {
            self.lines = device_urls(device, Some(names)).into();
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct List {
    urls: Lines,
    cursor: Option<usize>,
    copied: Option<usize>,
}

impl List {
    pub fn reset(&mut self) {
        self.cursor = None;
        self.copied = None;
    }

    fn results(&self, query: &str) -> (Vec<usize>, usize) {
        let query = searchable(query);
        // Match numbered targets by whole path segments. A device serial,
        // loopback address, timeout or custom name can contain the same digits.
        let mut words = query.split_whitespace().peekable();
        let mut targets = Vec::new();
        let mut terms = Vec::new();
        while let Some(word) = words.next() {
            let kind = match word {
                "profil" | "profile" => "profile",
                "couche" | "layer" => "layer",
                "disposition" | "keymap" => "keymap",
                "palier" | "stage" => "stage",
                "macro" => "macro",
                _ => "",
            };
            if !kind.is_empty()
                && let Some(n) = words.peek().filter(|n| n.bytes().all(|c| c.is_ascii_digit()))
            {
                targets.push(format!("/{kind}/{n}/"));
                words.next();
            } else {
                terms.push(word);
            }
        }
        let mut results = Vec::new();
        let mut i = 0;
        while i < self.urls.len() {
            // The runtime emits the two edges consecutively. Search them as
            // one command while keeping the copy actions independent.
            let paired = self.urls[i].0.strip_suffix("/press").is_some_and(|path| {
                self.urls.get(i + 1).and_then(|(url, _)| url.strip_suffix("/release")) == Some(path)
            });
            let end = i + if paired { 2 } else { 1 };
            let path = format!("{}/", self.urls[i].0);
            if !targets.iter().all(|target| path.contains(target)) {
                i = end;
                continue;
            }
            let mut text = String::new();
            if self.urls[i].0.contains("/layer/") {
                text.push_str("couche ");
            }
            if paired {
                text.push_str("appui relachement ");
            }
            for (url, label) in &self.urls[i..end] {
                text.push_str(&format!("{url} {label} "));
            }
            let text = searchable(&text);
            if terms.iter().all(|&word| {
                if word.bytes().all(|c| c.is_ascii_digit()) {
                    self.urls[i..end].iter().any(|(url, label)| {
                        label.split(|c: char| !c.is_ascii_digit()).any(|n| n == word)
                            || url.split('/').skip(5).any(|n| n == word)
                    })
                } else {
                    text.contains(word)
                }
            }) {
                results.extend(i..end);
            }
            i = end;
        }
        // Keep press before release, but let Return copy the requested edge.
        let cursor = self.cursor.filter(|&pos| pos < results.len()).unwrap_or_else(|| {
            let release = query
                .split_whitespace()
                .any(|w| matches!(w, "relacher" | "relachement" | "release") || w.ends_with("/release"));
            usize::from(release && results.get(1).is_some_and(|&i| self.urls[i].0.ends_with("/release")))
        });
        (results, cursor)
    }
}

impl Studio {
    pub(super) fn open_api_urls(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(reading) = self.session.unit().reading.as_ref() else { return };
        if reading.urls.is_empty() {
            return;
        }
        let list = List { urls: reading.urls.lines.clone(), cursor: None, copied: None };
        self.dialog_scroll = ScrollHandle::new();
        self.open_op(Op::ApiUrls(list), w, cx);
        self.filter.update(cx, |f, cx| {
            f.set_value("", w, cx);
            f.focus(w, cx);
        });
    }

    fn current_catalog(&self, list: &List) -> bool {
        !self.inventory_pending()
            && self
                .session
                .units
                .get(self.session.slot)
                .and_then(|u| u.reading.as_ref())
                .is_some_and(|r| Arc::ptr_eq(&r.urls.lines, &list.urls))
    }

    fn copy_api_url(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(Op::ApiUrls(list)) = &self.modal else { return };
        if !self.current_catalog(list) {
            return;
        }
        let Some(Op::ApiUrls(list)) = &mut self.modal else { return };
        let Some(pos) = list.results(&self.filter.read(cx).value()).0.iter().position(|&n| n == i) else { return };
        cx.write_to_clipboard(ClipboardItem::new_string(list.urls[i].0.clone()));
        list.cursor = Some(pos);
        list.copied = Some(i);
        cx.notify();
    }

    pub(super) fn api_key(&mut self, key: &str, held: bool, cx: &mut Context<Self>) {
        let Some(Op::ApiUrls(list)) = &mut self.modal else { return };
        let (results, cursor) = list.results(&self.filter.read(cx).value());
        let n = results.len();
        if key == "enter" {
            if !held && let Some(&i) = results.get(cursor) {
                self.copy_api_url(i, cx);
            }
        } else if n > 0 {
            let next = (cursor + if key == "up" { n - 1 } else { 1 }) % n;
            list.cursor = Some(next);
            self.dialog_scroll.scroll_to_item(next);
            cx.notify();
        }
    }

    pub(super) fn api_panel(&self, list: &List, cx: &Context<Self>) -> Div {
        let t = self.theme;
        // Keep the focused input mounted so Escape works even after a refresh.
        let search = Input::new(&self.filter).aria_label("Rechercher une commande ou une URL");
        if !self.current_catalog(list) {
            return col().gap(px(12.)).child(search).child(text(
                if self.inventory_pending() {
                    "Actualisation en attente. Ferme cette fenêtre, puis rouvre les URL après la lecture."
                } else {
                    "Les commandes disponibles ont changé. Ferme cette fenêtre et rouvre les URL."
                },
                13.,
                t.sub,
            ));
        }
        let (results, cursor) = list.results(&self.filter.read(cx).value());
        let mut rows =
            col().id("api-results").track_scroll(&self.dialog_scroll).overflow_y_scroll().h(px(330.)).gap(px(3.));
        if results.is_empty() {
            rows = rows.child(text("Aucune commande trouvée", 14., t.dim).py(px(26.)).text_center());
        }
        for (pos, &i) in results.iter().enumerate() {
            let (url, label) = &list.urls[i];
            let edge = match url.rsplit('/').next() {
                Some("press") => Some("Appui"),
                Some("release") => Some("Relâchement"),
                _ => None,
            };
            let copied = list.copied == Some(i);
            let selected = pos == cursor;
            let hint = format!("{label} · {url}");
            rows = rows.child(
                button(("api-copy", i), format!("Copier · {hint}"), cx, move |s, _, cx| s.copy_api_url(i, cx))
                    .aria_selected(selected)
                    .w_full()
                    .h(px(52.))
                    .px(px(10.))
                    .when(selected, |d| d.bg(rgb(t.raised)))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                row()
                                    .gap(px(8.))
                                    .when_some(edge, |d, edge| d.child(bold(edge, 12., t.sub).flex_shrink_0()))
                                    .child(bold(label.clone(), 13., t.text).truncate()),
                            )
                            .child(text(url.clone(), 12., t.sub).truncate()),
                    )
                    .child(if copied { icon("check", 15., t.green) } else { icon("copy", 15., t.sub) })
                    .child(bold(if copied { "Copiée" } else { "Copier" }, 12., if copied { t.green } else { t.sub })),
            );
        }
        col()
            .gap(px(12.))
            .child(
                row()
                    .gap(px(8.))
                    .child(bold(self.session.unit().name.clone(), 14., t.text).truncate())
                    .child(gap())
                    .child(text(format!("{} / {} URL", results.len(), list.urls.len()), 12., t.sub)),
            )
            .child(search)
            .child(rows)
            .child(line(t))
            .child(
                col()
                    .gap(px(4.))
                    .child(row().child(bold("Stream Deck · Site Web", 13., t.text)).child(gap()).child(text(
                        "↑ ↓ Parcourir     ↵ Copier",
                        12.,
                        t.sub,
                    )))
                    .child(text(
                        "Active « Demande GET en arrière-plan ». Ouvrir une URL exécute la commande.",
                        13.,
                        t.sub,
                    )),
            )
    }
}
