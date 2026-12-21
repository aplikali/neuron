//! Named designs live on this Mac. Only the wheel and logo transfer between mouse families.
mod file;
mod presets;
mod transfer;
use super::*;
use transfer::Transfer;

const LIMIT: usize = 32;
const MAX_NAME: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    name: String,
    naga: bool,
    zones: Vec<Light>,
}

impl Model {
    fn shared(&self, naga: bool, visible: usize) -> usize {
        if naga == self.naga { visible.min(self.zones.len()) } else { 2 }
    }

    fn replacement(&self, naga: bool, fields: &[Field], cx: &App) -> Option<Vec<Light>> {
        let n = self.shared(naga, fields.len());
        let zones = fields[..n].iter().map(|f| f.value(cx)).collect::<Option<Vec<_>>>()?;
        (self.zones[..n] != zones).then_some(zones)
    }

    fn duplicate(&self, models: &[Self]) -> Self {
        for i in 2..=LIMIT + 1 {
            let suffix = format!(" ({i})");
            let stem: String = self.name.chars().take(MAX_NAME - suffix.len()).collect();
            let name = format!("{}{suffix}", stem.trim_end());
            if check_name(models, &name).is_ok() {
                return Self { name, ..self.clone() };
            }
        }
        unreachable!("more candidate names than existing models")
    }
}

fn check_name(models: &[Model], name: &str) -> Result<(), &'static str> {
    validate_name(models, name, None)
}

fn validate_name(models: &[Model], name: &str, editing: Option<usize>) -> Result<(), &'static str> {
    if name.is_empty() || name.trim() != name || name.chars().any(char::is_control) || name.chars().count() > MAX_NAME {
        return Err("Choisis un nom de 1 à 40 caractères.");
    }
    let folded = name.to_lowercase();
    if models.iter().enumerate().any(|(i, m)| Some(i) != editing && m.name.to_lowercase() == folded) {
        return Err("Ce nom est déjà utilisé.");
    }
    Ok(())
}

// Names cannot contain control characters, so tab and newline are unambiguous.
// A malformed record blocks the whole edit to avoid rewriting a partial library.
fn encode(models: &[Model]) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for m in models {
        out.push_str(&m.name);
        out.push_str(if m.naga { "\tN" } else { "\tB" });
        for zone in &m.zones {
            write!(out, "\t{}", zone.encode()).unwrap();
        }
        out.push('\n');
    }
    out
}

fn decode(data: &str) -> Option<Vec<Model>> {
    let mut models = Vec::new();
    for line in data.split_terminator('\n') {
        if models.len() >= LIMIT {
            return None;
        }
        let mut fields = line.split('\t');
        let name = fields.next()?;
        check_name(&models, name).ok()?;
        let naga = match fields.next()? {
            "N" => true,
            "B" => false,
            _ => return None,
        };
        let zones: Vec<_> = fields.take(4).map(|s| Light::decode(s.parse().ok()?)).collect::<Option<_>>()?;
        if !(zones.len() == 3 || (naga && zones.len() == 2)) {
            return None;
        }
        models.push(Model { name: name.into(), naga, zones });
    }
    (encode(&models) == data).then_some(models)
}

#[derive(Default)]
pub(crate) struct Library {
    revision: u64,
    panel: Option<Panel>,
}

struct Panel {
    builtins: bool,
    name: Entity<InputState>,
    models: Option<Vec<Model>>,
    confirm: Option<(Action, usize)>,
    rename: Option<Entity<InputState>>,
    transfer: Transfer,
    scroll: ScrollHandle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Browse(bool),
    Preset(usize, presets::Mode),
    UsePreset(usize, presets::Mode),
    Back,
    Save,
    Rename(usize),
    Update(usize),
    Import,
    Accept,
    Export(usize),
    Duplicate(usize),
    Delete(usize),
    Load(usize),
    Cancel,
}

impl Action {
    fn confirms_row(self, index: usize) -> bool {
        match self {
            Self::Delete(i) | Self::Load(i) | Self::Rename(i) | Self::Update(i) => i == index,
            _ => false,
        }
    }
}

impl Panel {
    fn can_browse(&self, visible: usize) -> bool {
        matches!(self.transfer, Transfer::Idle | Transfer::Message(_))
            && (self.confirm.is_none() || matches!(self.confirm, Some((Action::Preset(..), n)) if n != visible))
    }
}

impl Library {
    pub(crate) fn cancel_edit(&mut self) -> bool {
        let Some(panel) = &mut self.panel else { return false };
        if panel.confirm.take().is_none() && !matches!(panel.transfer, Transfer::Review(..)) {
            return false;
        }
        panel.rename = None;
        panel.transfer = Transfer::Idle;
        self.revision += 1;
        true
    }

    pub(crate) fn is_open(&self) -> bool {
        self.panel.is_some()
    }

    pub(crate) fn close(&mut self) {
        self.panel = None;
        self.revision += 1;
    }
}

impl Studio {
    pub(crate) fn open_lighting_library(&mut self, builtins: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Op::LightingPreview(target, _)) = &self.modal else { return };
        if self.brightness_target().as_ref() != Some(target) || self.lighting.1.is_open() {
            return;
        }
        let name =
            cx.new(|cx| InputState::new(w, cx).placeholder("Nom du nouveau modèle").validate(|s, _| s.len() <= 256));
        cx.subscribe(&name, |studio, field, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(panel) = &mut studio.lighting.1.panel
                && panel.name == field
                && matches!(panel.transfer, Transfer::Message(_))
            {
                panel.transfer = Transfer::Idle;
            }
            cx.notify();
        })
        .detach();
        let models = self.preferences.lighting_models().as_deref().and_then(decode);
        self.lighting.1.panel = Some(Panel {
            builtins,
            name,
            models,
            confirm: None,
            rename: None,
            transfer: Transfer::Idle,
            scroll: ScrollHandle::new(),
        });
        self.lighting.1.revision += 1;
        w.focus(&self.focus, cx);
        cx.notify();
    }

    pub(crate) fn focused_model_name(&self, w: &Window, cx: &App) -> Option<&Entity<InputState>> {
        let panel = self.lighting.1.panel.as_ref()?;
        // The new model field stays visible while renaming an existing model.
        let extra = match &panel.transfer {
            Transfer::Review(_, field) => Some(field),
            _ => panel.rename.as_ref(),
        };
        std::iter::once(&panel.name).chain(extra).find(|field| field.focus_handle(cx).is_focused(w))
    }

    pub(crate) fn confirm_model_name(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(Op::LightingPreview(target, _)) = self.modal.as_ref() else { return false };
        let Some(panel) = &self.lighting.1.panel else { return false };
        let (action, visible, field) = match (&panel.transfer, panel.confirm, &panel.rename) {
            (Transfer::Review(_, field), _, _) => (Action::Accept, self.zone_count(), field),
            (_, Some((action @ Action::Rename(_), visible)), Some(field)) => (action, visible, field),
            _ => return false,
        };
        if !field.focus_handle(cx).is_focused(w) || field.read(cx).is_composing() {
            return false;
        }
        self.library_action(&target.clone(), visible, self.lighting.1.revision, action, w, cx);
        cx.notify();
        true
    }

    fn library_action(
        &mut self,
        target: &LightingTarget,
        visible: usize,
        revision: u64,
        action: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(&self.modal, Some(Op::LightingPreview(t, _)) if t == target)
            || self.brightness_target().as_ref() != Some(target)
            || self.zone_count() != visible
            || !self.lighting.1.is_open()
            || self.lighting.1.revision != revision
        {
            return;
        }
        self.lighting.1.revision += 1;
        if action == Action::Back {
            self.lighting.1.close();
            w.focus(&self.focus, cx);
            return;
        }
        let Some(panel) = &mut self.lighting.1.panel else { return };
        if action == Action::Cancel {
            panel.transfer = Transfer::Idle;
            panel.confirm = None;
            panel.rename = None;
            w.focus(&self.focus, cx);
            return;
        }
        if let Action::Browse(builtins) = action {
            if panel.can_browse(visible) {
                panel.confirm = None;
                panel.builtins = builtins;
                w.focus(&self.focus, cx);
            }
            return;
        }
        if panel.builtins {
            match action {
                Action::Preset(..) => panel.confirm = Some((action, visible)),
                Action::UsePreset(i, mode) if panel.confirm == Some((Action::Preset(i, mode), visible)) => {
                    let Some(design) = self.lighting.0.get_mut(&key(target)) else { return };
                    presets::apply(i, mode, &mut design.fields[..visible], w, cx);
                    self.lighting.1.close();
                    w.focus(&self.focus, cx);
                }
                _ => {}
            }
            return;
        }
        let Some(models) = &panel.models else { return };
        if matches!(action, Action::Import | Action::Export(_)) {
            let model = match action {
                Action::Export(i) => {
                    let Some(model) = models.get(i) else { return };
                    Some(model.clone())
                }
                Action::Import if models.len() < LIMIT => None,
                _ => return,
            };
            panel.confirm = None;
            panel.rename = None;
            panel.transfer = Transfer::Waiting;
            self.choose_model_file(target.clone(), model, w, cx);
            return;
        }
        let Some(design) = self.lighting.0.get_mut(&key(target)) else { return };
        let naga = target.active.is_none();
        let fields = &mut design.fields[..visible];
        let mut next = models.clone();
        match action {
            Action::Accept if models.len() < LIMIT => {
                let Transfer::Review(model, field) = &panel.transfer else { return };
                let name = field.read(cx).value().trim().to_owned();
                if check_name(models, &name).is_err() {
                    return;
                }
                next.insert(0, Model { name, ..model.clone() });
            }
            Action::Save if models.len() < LIMIT => {
                let name = panel.name.read(cx).value().trim().to_owned();
                if check_name(models, &name).is_err() {
                    return;
                }
                let Some(zones) = fields.iter().map(|f| f.value(cx)).collect::<Option<_>>() else { return };
                next.insert(0, Model { name, naga, zones });
            }
            Action::Rename(i) if i < models.len() => {
                if panel.confirm != Some((action, visible)) {
                    let field = cx.new(|cx| {
                        InputState::new(w, cx).default_value(models[i].name.clone()).validate(|s, _| s.len() <= 256)
                    });
                    cx.subscribe(&field, |_, _, _: &InputEvent, cx| cx.notify()).detach();
                    field.update(cx, |f, cx| {
                        f.focus(w, cx);
                        f.select_all(w, cx);
                    });
                    panel.rename = Some(field);
                    panel.confirm = Some((action, visible));
                    return;
                }
                let Some(field) = &panel.rename else { return };
                let name = field.read(cx).value().trim().to_owned();
                if name == models[i].name || validate_name(models, &name, Some(i)).is_err() {
                    return;
                }
                next[i].name = name;
            }
            Action::Update(i) if i < models.len() => {
                let Some(zones) = models[i].replacement(naga, fields, cx) else { return };
                if panel.confirm != Some((action, visible)) {
                    panel.confirm = Some((action, visible));
                    return;
                }
                next[i].zones[..zones.len()].copy_from_slice(&zones);
            }
            Action::Duplicate(i) if models.len() < LIMIT => {
                let Some(model) = models.get(i) else { return };
                next.insert(0, model.duplicate(models));
            }
            Action::Delete(i) if i < models.len() => {
                if panel.confirm != Some((action, visible)) {
                    panel.confirm = Some((action, visible));
                    return;
                }
                next.remove(i);
            }
            Action::Load(i) => {
                let Some(model) = models.get(i) else { return };
                let n = model.shared(naga, visible);
                let changed = fields[..n].iter().zip(&model.zones).any(|(field, &incoming)| {
                    let current = field.value(cx);
                    current != Some(incoming) && current != Some(field.saved.unwrap_or(Field::sample()))
                });
                if changed && panel.confirm != Some((action, visible)) {
                    panel.confirm = Some((action, visible));
                    return;
                }
                for (field, &value) in fields[..n].iter_mut().zip(&model.zones) {
                    field.set(value, w, cx);
                }
                self.lighting.1.close();
                w.focus(&self.focus, cx);
                return;
            }
            _ => return,
        }
        panel.confirm = None;
        panel.rename = None;
        if !self.preferences.save_lighting_models(&encode(models), encode(&next)) {
            panel.models = None;
            return;
        }
        panel.transfer = Transfer::Idle;
        panel.models = Some(next);
        if matches!(action, Action::Save | Action::Accept | Action::Duplicate(_)) {
            panel.scroll.set_offset(Default::default());
        }
        if action == Action::Save {
            panel.name.update(cx, |f, cx| f.set_value("", w, cx));
        }
        w.focus(&self.focus, cx);
    }

    pub(crate) fn lighting_library(&self, target: &LightingTarget, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let Some(panel) = &self.lighting.1.panel else { return div() };
        let visible = self.zone_count();
        let naga = target.active.is_none();
        let revision = self.lighting.1.revision;
        let act = |action| {
            let target = target.clone();
            move |s: &mut Studio, event: &ClickEvent, w: &mut Window, cx: &mut Context<Studio>| {
                if event.click_count() == 1 {
                    s.library_action(&target, visible, revision, action, w, cx);
                }
            }
        };
        let scope = if self.live.is_none() { "Simulation · Cette session" } else { "Sur ce Mac" };
        let browsing = panel.can_browse(visible);
        let mut tabs = segments(t);
        for (builtins, label, id) in
            [(false, "Mes modèles", "lighting-saved"), (true, "Prédéfinis", "lighting-builtins")]
        {
            let selected = panel.builtins == builtins;
            tabs = tabs.child(
                segment_with_click(t, selected, browsing, id, label, cx, act(Action::Browse(builtins)))
                    .px(px(10.))
                    .child(bold(label, 13., t.segment_ink(selected))),
            );
        }
        let mut page = col().gap(px(12.)).child(
            row()
                .gap(px(12.))
                .child(
                    button_with_click("light-library-back", "Retour à l’éditeur", cx, act(Action::Back))
                        .px(px(10.))
                        .h(px(32.))
                        .bg(rgb(t.raised))
                        .hover(move |d| d.bg(rgb(t.hover)))
                        .child(icon("chevron-left", 14., t.sub))
                        .child(bold("Retour", 13., t.text)),
                )
                .child(tabs)
                .child(gap())
                .child(text(scope, 12., t.sub))
                .when(!panel.builtins && browsing && panel.models.as_ref().is_some_and(|m| m.len() < LIMIT), |d| {
                    let label = if self.live.is_none() { "Simuler l’import" } else { "Importer un JSON…" };
                    d.child(
                        button_with_click("light-library-import", label, cx, act(Action::Import))
                            .gap(px(8.))
                            .h(px(32.))
                            .px(px(10.))
                            .bg(rgb(t.raised))
                            .hover(move |d| d.bg(rgb(t.hover)))
                            .child(icon("upload", 14., t.sub))
                            .child(bold(label, 13., t.text)),
                    )
                }),
        );
        if panel.builtins {
            return self.lighting_presets(page, target, cx, act);
        }
        let Some(models) = &panel.models else {
            let error = "Bibliothèque modifiée ou illisible. Rouvre les modèles pour réessayer.";
            return page.child(text(error, 13., t.sub).id("light-library-error").test_support().aria_label(error));
        };
        match &panel.transfer {
            Transfer::Waiting => return page.child(text("Échange du fichier en cours…", 13., t.sub)),
            Transfer::Review(model, field) => {
                let name = field.read(cx).value();
                let error = check_name(models, name.trim()).err();
                let family = if model.naga { "Naga" } else { "Basilisk" };
                let preview = col()
                    .gap(px(10.))
                    .child(bold(format!("Importer un modèle · {family}"), 15., t.text))
                    .child(name_input("light-import-name", field, "Nom du modèle importé"));
                let preview = presets::details(preview, &model.zones, model.naga, t);
                return page
                    .child(preview)
                    .child(text(
                        error.unwrap_or("Ajouter ce modèle conserve l’aperçu et les modèles existants."),
                        13.,
                        t.sub,
                    ))
                    .child(line(t))
                    .child(
                        row()
                            .gap(px(12.))
                            .child(gap())
                            .child(
                                button_with_click("light-import-cancel", "Annuler", cx, act(Action::Cancel))
                                    .h(px(34.))
                                    .px(px(12.))
                                    .child(bold("Annuler", 13., t.sub)),
                            )
                            .child(
                                button_with_click(
                                    "light-import-accept",
                                    "Ajouter aux modèles",
                                    cx,
                                    act(Action::Accept),
                                )
                                .h(px(34.))
                                .px(px(12.))
                                .bg(rgb(t.text))
                                .when(error.is_some(), |d| d.opacity(0.42).cursor_default())
                                .child(bold("Ajouter aux modèles", 13., t.bg)),
                            ),
                    );
            }
            _ => {}
        }
        let Some(design) = self.lighting.0.get(&key(target)) else { return page };
        let name = panel.name.read(cx).value();
        let problem = if models.len() >= LIMIT {
            Some("Limite de 32 modèles atteinte. Supprime un modèle pour en ajouter un autre.")
        } else if design.fields[..visible].iter().any(|f| f.value(cx).is_none()) {
            Some("Corrige les couleurs dans l’aperçu avant d’enregistrer un modèle.")
        } else if name.is_empty() {
            None
        } else {
            check_name(models, name.trim()).err()
        };
        let enabled = problem.is_none() && !name.trim().is_empty();
        let form = row()
            .gap(px(10.))
            .child(name_input("light-library-name", &panel.name, "Nom du nouveau modèle").flex_1().min_w_0())
            .child(
                button_with_click("light-library-save", "Enregistrer l’aperçu sous ce nom", cx, act(Action::Save))
                    .px(px(12.))
                    .h(px(34.))
                    .bg(rgb(t.text))
                    .when(!enabled, |d| d.opacity(0.42).cursor_default())
                    .child(bold("Enregistrer l’aperçu", 13., t.bg)),
            );
        page = page.child(form);
        if let Transfer::Message(message) = panel.transfer {
            page = page.child(text(message, 12., t.sub));
        } else if problem.is_none() {
            page =
                page.child(text("Charger un modèle modifie uniquement le brouillon des zones indiquées.", 12., t.sub));
        }
        if let Some(problem) = problem {
            page = page.child(text(problem, 12., t.sub));
        }
        page = page.child(line(t));
        if models.is_empty() {
            return page.child(
                col()
                    .h(px(232.))
                    .items_center()
                    .justify_center()
                    .gap(px(6.))
                    .child(bold("Aucun modèle enregistré", 14., t.text))
                    .child(text("Donne un nom à l’aperçu pour le réutiliser sur tes souris.", 13., t.sub)),
            );
        }
        let mut list =
            col().id("light-library-models").h(px(232.)).overflow_y_scroll().track_scroll(&panel.scroll).gap(px(6.));
        for (i, model) in models.iter().enumerate() {
            let family = if model.naga { "Naga" } else { "Basilisk" };
            let n = model.shared(naga, visible);
            let zones = match (n, naga) {
                (3, true) => "Molette, logo et plaque 12",
                (3, false) => "Molette, logo et contour du socle",
                _ => "Molette et logo",
            };
            let mut item = row().gap(px(8.)).h(px(52.)).px(px(10.)).rounded(px(8.)).flex_shrink_0().bg(rgb(t.raised));
            let replacement = model.replacement(naga, &design.fields[..visible], cx);
            if let Some((pending, _)) = panel.confirm.filter(|(a, count)| *count == visible && a.confirms_row(i)) {
                let mut enabled = true;
                let label;
                if let (Action::Rename(_), Some(field)) = (pending, &panel.rename) {
                    let value = field.read(cx).value();
                    let name = value.trim();
                    let error = validate_name(models, name, Some(i)).err();
                    enabled = error.is_none() && name != model.name;
                    item = item.h(px(78.)).child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .child(name_input("light-rename-field", field, "Nouveau nom du modèle"))
                            .child(text(error.unwrap_or("Le contenu du modèle reste inchangé."), 12., t.sub)),
                    );
                    label = "Renommer";
                } else {
                    let (message, button) = match pending {
                        Action::Delete(_) => ("Supprimer ce modèle ?".to_owned(), "Supprimer"),
                        Action::Update(_) => (format!("Remplacer par l’aperçu · {zones}"), "Mettre à jour"),
                        _ => ("Remplacer les modifications du brouillon ?".to_owned(), "Remplacer"),
                    };
                    label = button;
                    item = item.child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(bold(model.name.clone(), 13., t.text).truncate())
                            .child(text(message, 12., t.sub)),
                    );
                    if let Action::Update(_) = pending {
                        enabled = replacement.is_some();
                        for light in replacement.as_deref().unwrap_or_default() {
                            item = item.child(zone_dot(Some(*light), 13., t));
                        }
                    }
                }
                item = item
                    .child(
                        button_with_click("light-library-cancel", "Annuler", cx, act(Action::Cancel))
                            .h(px(32.))
                            .px(px(10.))
                            .child(bold("Annuler", 13., t.sub)),
                    )
                    .child(
                        button_with_click("light-library-confirm", label, cx, act(pending))
                            .h(px(32.))
                            .px(px(10.))
                            .bg(rgb(t.text))
                            .when(!enabled, |d| d.opacity(0.42).cursor_default())
                            .child(bold(label, 13., t.bg)),
                    );
            } else {
                item = item.child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(bold(model.name.clone(), 13., t.text).truncate())
                        .child(text(format!("{family} · {zones}"), 12., t.sub).truncate()),
                );
                for light in &model.zones[..n] {
                    item = item.child(zone_dot(Some(*light), 13., t));
                }
                item = item.child(
                    button_with_click(
                        ("light-library-load", i),
                        format!("Charger · {}", model.name),
                        cx,
                        act(Action::Load(i)),
                    )
                    .h(px(32.))
                    .px(px(10.))
                    .bg(rgb(t.panel))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(bold("Charger", 13., t.text)),
                );
                item = item.child(
                    button_with_click(
                        ("light-library-rename", i),
                        format!("Renommer · {}", model.name),
                        cx,
                        act(Action::Rename(i)),
                    )
                    .size(px(32.))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .tooltip(move |w, cx| Tooltip::new("Renommer").build(w, cx))
                    .child(icon("pen-line", 15., t.sub)),
                );
                if replacement.is_some() {
                    item = item.child(
                        button_with_click(
                            ("light-library-update", i),
                            format!("Mettre à jour depuis l’aperçu · {}", model.name),
                            cx,
                            act(Action::Update(i)),
                        )
                        .size(px(32.))
                        .hover(move |d| d.bg(rgb(t.hover)))
                        .tooltip(move |w, cx| Tooltip::new("Mettre à jour depuis l’aperçu").build(w, cx))
                        .child(icon("refresh-cw", 15., t.sub)),
                    );
                }
                let label = if self.live.is_none() { "Simuler l’export" } else { "Exporter en JSON…" };
                item = item.child(
                    button_with_click(
                        ("light-library-export", i),
                        format!("{label} · {}", model.name),
                        cx,
                        act(Action::Export(i)),
                    )
                    .size(px(32.))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .tooltip(move |w, cx| Tooltip::new(label).build(w, cx))
                    .child(icon("download", 15., t.sub)),
                );
                if models.len() < LIMIT {
                    item = item.child(
                        button_with_click(
                            ("light-library-duplicate", i),
                            format!("Dupliquer · {}", model.name),
                            cx,
                            act(Action::Duplicate(i)),
                        )
                        .size(px(32.))
                        .hover(move |d| d.bg(rgb(t.hover)))
                        .tooltip(move |w, cx| Tooltip::new("Dupliquer").build(w, cx))
                        .child(icon("copy", 15., t.sub)),
                    );
                }
                item = item.child(
                    button_with_click(
                        ("light-library-delete", i),
                        format!("Supprimer · {}", model.name),
                        cx,
                        act(Action::Delete(i)),
                    )
                    .size(px(32.))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .tooltip(move |w, cx| Tooltip::new("Supprimer").build(w, cx))
                    .child(icon("trash", 15., t.sub)),
                );
            }
            list = list.child(item);
        }
        page.child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::{Field, LIMIT, Light, MAX_NAME, Model, Motion, check_name, decode, encode};
    use crate::preferences::Preferences;
    use gpui_kit::{AppContext, EntityInputHandler, TestAppContext, test::TestWindowExt};
    use objc2::AnyThread;
    use objc2_foundation::{NSString, NSUserDefaults};

    fn check_composition(cx: &mut TestAppContext, dialog: &'static str, key: &str) {
        let (window, view) = crate::interactions::mount(cx, 980., 620.);
        cx.update_window(window, |_, w, cx| {
            w.click("device-settings", cx);
            w.click("mouse-lighting", cx);
            assert!(w.find("light-save").visible());
            w.click("light-library", cx);
            w.click("light-library-name", cx);
            w.input("Aube", cx);
            w.click("light-library-save", cx);
            let before = view.read(cx).preferences.lighting_models().unwrap();
            match dialog {
                "light-rename-field" => w.click(("light-library-rename", 0usize), cx),
                "light-import-name" => w.click("light-library-import", cx),
                "light-library-name" => w.click("light-library-name", cx),
                _ => unreachable!(),
            }
            if dialog == "light-rename-field" {
                w.click("light-library-name", cx);
                w.press("shift-escape", cx);
                assert!(w.find(dialog).visible());
                w.click(dialog, cx);
            }
            let field = view.read(cx).focused_model_name(w, cx).unwrap().clone();
            field.update(cx, |f, cx| f.replace_and_mark_text_in_range(None, "é", None, w, cx));
            assert!(field.read(cx).is_composing());
            w.press("shift-escape", cx);
            assert!(w.try_find(dialog).is_some());
            assert!(field.read(cx).is_composing());
            w.press(key, cx);
            assert_eq!(view.read(cx).preferences.lighting_models().unwrap(), before);
            assert!(w.try_find(dialog).is_some());
            if key == "enter" {
                field.update(cx, |f, cx| f.unmark_text(w, cx));
                w.press("cmd-a", cx);
                w.input("Été", cx);
                w.press("enter", cx);
                assert_eq!(w.find(("light-library-load", 0usize)).label(), Some("Charger · Été"));
            } else {
                assert!(!field.read(cx).is_composing());
                w.press("escape", cx);
                assert!(w.try_find(dialog).is_none());
                assert_eq!(w.try_find("light-library-back").is_some(), dialog != "light-library-name");
                assert_eq!(view.read(cx).preferences.lighting_models().unwrap(), before);
            }
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn lighting_library_composition_does_not_confirm_a_rename(cx: &mut TestAppContext) {
        check_composition(cx, "light-rename-field", "enter");
    }

    #[gpui_kit::test]
    fn lighting_library_composition_does_not_import_a_model(cx: &mut TestAppContext) {
        check_composition(cx, "light-import-name", "enter");
    }

    #[gpui_kit::test]
    fn lighting_library_composition_does_not_dismiss_the_name_field(cx: &mut TestAppContext) {
        check_composition(cx, "light-library-name", "escape");
    }

    #[gpui_kit::test]
    fn lighting_library_composition_does_not_cancel_a_rename(cx: &mut TestAppContext) {
        check_composition(cx, "light-rename-field", "escape");
    }

    #[gpui_kit::test]
    fn lighting_library_composition_does_not_cancel_an_import(cx: &mut TestAppContext) {
        check_composition(cx, "light-import-name", "escape");
    }

    pub(super) fn sample() -> Model {
        Model {
            name: "Crépuscule ✨".into(),
            naga: true,
            zones: vec![
                Field::sample(),
                Light { motion: Motion::Breathing, color: 0x123456, level: 23, ..Field::sample() },
                Light { motion: Motion::Spectrum, enabled: false, ..Field::sample() },
            ],
        }
    }

    #[test]
    fn lighting_library_round_trips_only_in_the_injected_domain() {
        let suite = NSString::from_str(&format!("com.aplikali.neuron.test.models.{}", std::process::id()));
        let load = || NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&suite)).unwrap();
        struct Cleanup<'a>(&'a NSUserDefaults, &'a NSString);
        impl Drop for Cleanup<'_> {
            fn drop(&mut self) {
                self.0.removePersistentDomainForName(self.1);
            }
        }
        let defaults = load();
        let _cleanup = Cleanup(&defaults, &suite);
        defaults.removePersistentDomainForName(&suite);
        let mut prefs = Preferences::load(load());
        let mut demo = Preferences::default();
        let encoded = encode(&[sample()]);
        assert!(demo.save_lighting_models("", encoded.clone()));
        assert_eq!(prefs.lighting_models().as_deref(), Some(""));
        assert!(prefs.save_lighting_models("", encoded.clone()));
        let mut fresh = Preferences::load(load());
        let restored = fresh.lighting_models().unwrap();
        assert_eq!(decode(&restored).unwrap(), [sample()]);
        assert!(!prefs.save_lighting_models("", String::new()));
        assert!(fresh.save_lighting_models(&restored, String::new()));
        assert_eq!(Preferences::load(load()).lighting_models().as_deref(), Some(""));
        assert_eq!(demo.lighting_models(), Some(encoded));
        defaults.setInteger_forKey(0, &NSString::from_str("LightingModels.v1"));
        assert_eq!(fresh.lighting_models(), None);
        assert!(!fresh.save_lighting_models("", encode(&[sample()])));
    }

    #[test]
    fn lighting_library_validates_names_and_the_entire_record_set() {
        let mut model = sample();
        for name in ["", "  ", " modèle", "a\tb", "a\nb", "CRÉPUSCULE ✨", &"a".repeat(MAX_NAME + 1)] {
            assert!(check_name(std::slice::from_ref(&model), name).is_err());
        }
        let one = encode(std::slice::from_ref(&model));
        assert!(decode(&one.repeat(2)).is_none());
        assert!(decode(&(one.clone() + "malformed")).is_none());
        assert!(decode(&one.replace("\tN", "\tX")).is_none());
        assert!(decode(&one.replace(&Field::sample().encode().to_string(), "0")).is_none());
        model.name = "🌘".repeat(MAX_NAME);
        let mut all = vec![model.clone()];
        for _ in 1..LIMIT {
            all.push(model.duplicate(&all));
        }
        assert!(super::validate_name(&all, "Matin", Some(0)).is_ok());
        assert!(super::validate_name(&all, &all[1].name, Some(0)).is_err());
        let encoded = encode(&all);
        assert!(encoded.len() <= 8192);
        assert_eq!(decode(&encoded).unwrap(), all);
        assert!(decode(&(encoded + &one)).is_none());
    }

    #[test]
    fn lighting_library_shares_only_the_intersection_of_compatible_zones() {
        let mut model = sample();
        assert_eq!(model.shared(true, 3), 3);
        assert_eq!(model.shared(true, 2), 2);
        assert_eq!(model.shared(false, 3), 2);
        model.naga = false;
        assert_eq!(model.shared(false, 3), 3);
        assert_eq!(model.shared(true, 3), 2);
        model.zones.pop();
        assert!(decode(&encode(std::slice::from_ref(&model))).is_none());
        model.naga = true;
        assert_eq!(model.shared(true, 3), 2);
        assert_eq!(decode(&encode(std::slice::from_ref(&model))).unwrap(), [model]);
    }
}
