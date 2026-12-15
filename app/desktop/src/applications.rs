//! A saved Neuron profile can follow the frontmost app. Only the live menu observes focus.
use super::*;
use background::Event;
use neuron_io::config::AppProfile;
use objc2::{
    rc::Retained,
    runtime::{NSObjectProtocol, ProtocolObject},
};
use objc2_app_kit::{NSApplicationActivationPolicy, NSWorkspace, NSWorkspaceDidActivateApplicationNotification};
use std::collections::BTreeMap;

pub(super) struct Observer(Retained<ProtocolObject<dyn NSObjectProtocol>>);

impl Observer {
    pub fn new(tx: async_channel::Sender<Event>) -> Self {
        // Read the current app on GPUI's main thread, including after a burst of switches.
        let block = block2::RcBlock::new(move |_: std::ptr::NonNull<objc2_foundation::NSNotification>| {
            let _ = tx.try_send(Event::Frontmost);
        });
        // SAFETY: the center copies the block, which only owns a thread-safe sender.
        let token = unsafe {
            NSWorkspace::sharedWorkspace().notificationCenter().addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceDidActivateApplicationNotification),
                None,
                None,
                &block,
            )
        };
        Self(token)
    }

    pub fn update(&self, routing: &neuron_runtime::routing::Routing) -> bool {
        let Some(app) = NSWorkspace::sharedWorkspace().frontmostApplication() else { return false };
        // A transient panel should not end a drag or drop a layer. Neuron is
        // itself an accessory, but its editor should use the manual profile.
        if app == objc2_app_kit::NSRunningApplication::currentApplication() {
            return routing.set_frontmost(None);
        }
        if app.activationPolicy() != NSApplicationActivationPolicy::Regular {
            return false;
        }
        routing.set_frontmost(app.bundleIdentifier().map(|id| id.to_string()))
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        // SAFETY: this token was returned by this notification center and is still retained.
        unsafe { NSWorkspace::sharedWorkspace().notificationCenter().removeObserver((*self.0).as_ref()) };
    }
}

fn running() -> BTreeMap<String, String> {
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| app.activationPolicy() == NSApplicationActivationPolicy::Regular)
        .filter_map(|app| Some((app.bundleIdentifier()?.to_string(), app.localizedName()?.to_string())))
        .collect()
}

type Links = BTreeMap<String, AppProfile>;

#[derive(Clone, PartialEq, Eq)]
struct Entry {
    bundle: String,
    name: String,
    open: bool,
    selected: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Draft {
    profile: String,
    original: Links,
    apps: Vec<Entry>,
    cursor: Option<usize>,
    error: Option<String>,
}

impl Draft {
    pub(super) fn new(profile: String, original: Links, open: BTreeMap<String, String>) -> Self {
        let mut apps = BTreeMap::new();
        for (bundle, link) in &original {
            apps.insert(bundle.clone(), (link.name.clone(), false));
        }
        for (bundle, name) in open {
            apps.insert(bundle, (name, true));
        }
        let mut apps: Vec<_> = apps
            .into_iter()
            .map(|(bundle, (name, open))| {
                let selected = original.get(&bundle).is_some_and(|link| link.profile == profile);
                Entry { bundle, name, open, selected }
            })
            .collect();
        apps.sort_by_cached_key(|app| (!app.selected, navigation::searchable(&app.name)));
        Self { profile, original, apps, cursor: None, error: None }
    }

    fn changed(&self, app: &Entry) -> bool {
        app.selected != self.original.get(&app.bundle).is_some_and(|link| link.profile == self.profile)
    }

    pub fn dirty(&self) -> bool {
        self.apps.iter().any(|app| self.changed(app))
    }

    fn links(&self) -> Links {
        let mut links = self.original.clone();
        for app in self.apps.iter().filter(|app| self.changed(app)) {
            if app.selected {
                links.insert(app.bundle.clone(), AppProfile { name: app.name.clone(), profile: self.profile.clone() });
            } else {
                links.remove(&app.bundle);
            }
        }
        links
    }

    fn toggle(&mut self, i: usize) {
        self.apps[i].selected = !self.apps[i].selected;
        self.cursor = Some(i);
        self.error = None;
    }

    pub fn hint(&self) -> &str {
        self.error.as_deref().unwrap_or("Sans application liée au premier plan, Neuron reprend le profil manuel.")
    }
}

impl Studio {
    pub(super) fn open_applications(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = &self.live else { return };
        let Some(reader) = &live.reader else { return };
        let id = live.docs.id(self.session.profile).to_owned();
        if !self.session.saved_profiles.contains_key(&id) {
            return;
        }
        let open = if cfg!(test) { BTreeMap::new() } else { running() };
        let draft = Draft::new(id, reader.engine.routing.applications(), open);
        self.application_scroll = ScrollHandle::new();
        self.open_op(editor::Op::Applications(draft), w, cx);
    }

    pub(super) fn application_key(&mut self, key: &str, held: bool, cx: &mut Context<Self>) {
        let Some(editor::Op::Applications(draft)) = &mut self.modal else { return };
        let count = draft.apps.len();
        if count == 0 {
            return;
        }
        if key == "space" {
            if !held {
                draft.toggle(draft.cursor.unwrap_or(0));
            }
        } else {
            let i = if key == "down" {
                draft.cursor.map_or(0, |i| (i + 1) % count)
            } else {
                (draft.cursor.unwrap_or(0) + count - 1) % count
            };
            draft.cursor = Some(i);
            self.application_scroll.scroll_to_item(i);
        }
        cx.notify();
    }

    pub(super) fn save_applications(&mut self, draft: Draft, cx: &mut Context<Self>) {
        let Some(live) = &mut self.live else { return };
        let Some(reader) = live.reader.clone() else { return };
        if !draft.dirty() || live.docs.id(self.session.profile) != draft.profile {
            return;
        }
        live.pending = Some("Enregistrement des applications…");
        live.docs.epoch += 1;
        let task = cx.background_spawn(async move {
            let result = reader.engine.routing.save_applications(&draft.original, draft.links());
            (draft, result)
        });
        cx.spawn(async move |view, cx| {
            let (mut draft, result) = task.await;
            let _ = view.update(cx, |studio, cx| {
                let Some(live) = &mut studio.live else { return };
                live.pending = None;
                if let Err(e) = result {
                    draft.error = Some(e);
                    studio.modal = Some(editor::Op::Applications(draft));
                } else {
                    if let Some(tx) = &studio.menu {
                        let _ = tx.try_send(Event::Applications);
                    }
                    studio.refresh_after_preference(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn applications_panel(&self, draft: &Draft, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let name = self.session.saved_profiles.get(&draft.profile).map_or("Profil indisponible", String::as_str);
        let mut list = col()
            .id("application-list")
            .track_scroll(&self.application_scroll)
            .max_h(px(292.))
            .overflow_y_scroll()
            .gap(px(3.));
        if draft.apps.is_empty() {
            list = list.child(text("Ouvre une application, puis reviens dans cette liste.", 13., t.sub).py(px(14.)));
        }
        for (i, app) in draft.apps.iter().enumerate() {
            let other = draft.original.get(&app.bundle).filter(|link| link.profile != draft.profile);
            let detail = if let Some(link) = other {
                let profile =
                    self.session.saved_profiles.get(&link.profile).map_or("Profil indisponible", String::as_str);
                if app.selected { format!("Remplace « {profile} »") } else { profile.to_string() }
            } else if !app.open {
                "Fermée".into()
            } else {
                String::new()
            };
            let on = app.selected;
            let item = button(("application", i), app.name.clone(), cx, move |studio, _, _| {
                if let Some(editor::Op::Applications(draft)) = &mut studio.modal {
                    draft.toggle(i);
                }
            })
            .aria_selected(on)
            .justify_start()
            .px(px(11.))
            .gap(px(10.))
            .h(px(38.))
            .border_1()
            .border_color(rgb(if draft.cursor == Some(i) { t.dim } else { t.panel }))
            .when(on, |d| d.bg(rgb(t.tint)))
            .hover(move |d| d.bg(rgb(t.hover)))
            .child(
                row()
                    .size(px(16.))
                    .flex_shrink_0()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(rgb(if on { t.text } else { t.dim }))
                    .justify_center()
                    .when(on, |d| d.bg(rgb(t.text)).child(icon("check", 13., t.bg))),
            )
            .child(bold(app.name.clone(), 13., t.text).flex_1().min_w_0().truncate())
            .when(!detail.is_empty(), |d| d.child(text(detail, 12., t.sub).max_w(px(210.)).truncate()));
            list = list.child(item);
        }
        col()
            .gap(px(10.))
            .child(text(format!("Activer « {name} » dans les applications cochées."), 13., t.sub).truncate())
            .child(line(t))
            .child(list)
            .child(line(t))
    }
}
