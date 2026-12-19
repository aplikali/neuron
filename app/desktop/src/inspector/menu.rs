//! Mouse and keyboard navigation share the same device-specific action list.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Item {
    Capture,
    Edit(Kind),
    Restore,
}

struct Choice {
    item: Item,
    icon: &'static str,
    title: &'static str,
}

impl Choice {
    fn group(&self) -> u8 {
        match self.item {
            Item::Capture | Item::Edit(Kind::Keys | Kind::Mouse | Kind::Media | Kind::Text) => 0,
            Item::Edit(Kind::Off | Kind::Inherit | Kind::Combine) | Item::Restore => 2,
            _ => 1,
        }
    }

    fn id(&self, native: bool) -> String {
        match self.item {
            Item::Capture => if native { "record-native" } else { "record" }.into(),
            Item::Restore => "restore-control".into(),
            Item::Edit(Kind::Layer) if native => "native-layer-action".into(),
            Item::Edit(_) => format!("{}-{}", if native { "native" } else { "kind" }, self.icon),
        }
    }
}

fn choices(s: &Session, query: &str) -> Vec<Choice> {
    use Item::*;
    use Kind::*;
    let query = navigation::searchable(query.trim());
    let mut list = Vec::new();
    let mut add = |item, icon, title: &'static str, terms: &'static str| {
        if query.is_empty() || {
            let name = navigation::searchable(title);
            query.split_whitespace().all(|word| name.contains(word) || terms.contains(word))
        } {
            list.push(Choice { item, icon, title });
        }
    };
    add(Capture, "circle-dot", "Capturer un raccourci", "enregistrer frappe");
    add(Edit(Keys), "keyboard", "Raccourci clavier", "touche combinaison");
    let mouse = s.unit().reading.as_ref().is_some_and(|r| r.mouse);
    if !s.native || mouse {
        add(Edit(Mouse), "mouse", "Souris", "clic bouton molette defilement scrolling");
    }
    add(Edit(Media), "music-2", "Média", "volume son muet lecture pause musique piste luminosite");
    if !s.native {
        add(Edit(Text), "type", "Saisir du texte", "ecrire");
        add(Edit(Layer), "layers", "Couche Neuron", "layer maintenir basculer");
        add(Edit(Profile), "arrow-left-right", "Changer de profil Neuron", "");
        add(Edit(Device), "cpu", "Commander un appareil", "dpi profil natif macro defy tartarus pave");
        add(Edit(Script), "file-code", "Associer un script", "javascript js");
    } else if s.unit().kind == model::Device::Keyboard {
        add(Edit(Layer), "layers", "Couche du clavier", "layer maintenir basculer");
        add(Edit(Other), "cpu", "Superkeys et macros", "");
    } else {
        let terms = match (mouse, s.active_layer() == 0) {
            (true, true) => "profil dpi maintenir defilement continu lateral molette hypershift",
            (true, false) => "profil dpi maintenir defilement continu lateral molette",
            (false, true) => "profil hypershift",
            (false, false) => "profil",
        };
        add(Edit(Other), "cpu", "Fonction de l’appareil", terms);
    }
    add(Edit(Off), "circle-slash", "Désactiver", "bloquer");
    if !s.native {
        if s.layer > 0 && matches!(s.signal(s.selected), Some(Signal::StickDiagonal(_))) {
            add(Edit(Combine), "combine", "Combiner les deux directions", "diagonale automatique ensemble");
        }
        let title = if s.layer > 0 {
            "Hériter de la couche précédente"
        } else if matches!(s.signal(s.selected), Some(Signal::StickDiagonal(_))) {
            "Combiner les deux directions"
        } else {
            "Rétablir la commande native"
        };
        add(Edit(Inherit), "rotate-ccw", title, "origine effacer reinitialiser");
    } else if s.unit().kind == model::Device::Keyboard {
        add(Edit(Inherit), "rotate-ccw", "Transparent", "heriter");
    }
    if s.native && s.native_change(s.selected).is_some() {
        add(Restore, "rotate-ccw", "Rétablir cette affectation", "annuler origine");
    }
    list
}

impl Studio {
    fn choose_action(&mut self, item: Item, w: &mut Window, cx: &mut Context<Self>) {
        match item {
            Item::Edit(k) => self.open_picker(k, w, cx),
            Item::Capture => {
                self.open_keys(w, cx);
                self.start_recording(w, cx);
            }
            Item::Restore => {
                if let Some(original) = self.session.original(self.session.selected) {
                    self.session.stage(original);
                }
                self.close_inspector(w, cx);
            }
        }
    }

    pub(crate) fn close_inspector(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.key_points = None;
        self.popup = None;
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn action_position(&self, query: &str) -> Option<usize> {
        // Input can change before GPUI delivers its Change event.
        match &self.action_cursor {
            Some((filter, index)) if filter.as_ref() == query => Some(*index),
            _ => (!query.trim().is_empty()).then_some(0),
        }
    }

    pub(crate) fn navigate_actions(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        let query = self.action_search.read(cx).value();
        let list = choices(&self.session, &query);
        let n = list.len();
        if n == 0 {
            return;
        }
        let cursor = self.action_position(&query);
        let next = match key {
            "up" => (cursor.unwrap_or(0) + n - 1) % n,
            "down" => cursor.map_or(0, |i| (i + 1) % n),
            _ => {
                if let Some(choice) = cursor.and_then(|i| list.get(i)) {
                    self.choose_action(choice.item, w, cx);
                }
                return;
            }
        };
        self.action_cursor = Some((query, next));
    }

    pub(super) fn action_menu(
        &self,
        mut pane: Stateful<Div>,
        active: Option<Kind>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let t = self.theme;
        let query = self.action_search.read(cx).value();
        let list = choices(&self.session, &query);
        pane = pane.child(
            Input::new(&self.action_search)
                .prefix(icon("search", 14., t.dim))
                .cleanable(true)
                .aria_label("Rechercher une action"),
        );
        if list.is_empty() {
            return pane.child(text("Aucune action trouvée", 13., t.sub).p(px(12.)));
        }
        let mut group = None;
        for (i, choice) in list.iter().enumerate() {
            if group.is_some_and(|g| g != choice.group()) {
                pane = pane.child(line(t).my(px(3.)));
            }
            group = Some(choice.group());
            let item = choice.item;
            let selected = self.action_position(&query) == Some(i);
            let current = active.is_some_and(|k| item == Item::Edit(k));
            pane = pane.child(
                button(choice.id(self.session.native), choice.title, cx, move |s, w, cx| s.choose_action(item, w, cx))
                    .aria_selected(selected)
                    .h(px(29.))
                    .px(px(9.))
                    .justify_start()
                    .when(selected, |d| d.bg(rgb(t.tint)))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(icon(choice.icon, 15., t.sub))
                    .child(text(choice.title, 13., t.text).truncate())
                    .child(gap())
                    .when(current, |d| d.child(icon("check", 15., t.text)))
                    .when(!current && selected, |d| d.child(text("↵", 14., t.sub))),
            );
        }
        pane
    }
}
