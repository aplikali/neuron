//! Static API suggestions shared by the module and action editors.
use super::{App, Context, EditorState, Rc, Task, Window};
use gpui_kit::component::input::{CompletionProvider, Rope, RopeExt};
use lsp_types::{CompletionContext, CompletionItem, CompletionResponse, CompletionTextEdit, Range, TextEdit};

pub(super) enum JavaScript {
    Action,
    Module,
}

impl JavaScript {
    pub fn editor(self, w: &mut Window, cx: &mut Context<EditorState>) -> EditorState {
        let mut editor = EditorState::new(w, cx).language("javascript").line_number(true).soft_wrap(true);
        editor.lsp_mut().completion_provider = Some(Rc::new(self));
        editor
    }

    fn suggestions(&self, text: &Rope, offset: usize) -> Vec<CompletionItem> {
        let identifier = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$');
        // Never insert a duplicate suffix in the middle of an existing identifier.
        if text.chars_at(offset).next().is_some_and(identifier) {
            return vec![];
        }
        // All supported paths are shorter than 32 characters. Avoid copying the whole document.
        let len: usize = text
            .chars_at(offset)
            .reversed()
            .take(32)
            .take_while(|&c| identifier(c) || c == '.')
            .map(char::len_utf8)
            .sum();
        let path = text.slice(offset - len..offset).to_string();
        let Some((object, prefix)) = path.rsplit_once('.') else { return vec![] };
        let members: &[(&str, &str)] = match object {
            "neuron" => &[
                ("type", "(texte)"),
                ("press", "(touches)"),
                ("hud", "Affichage"),
                ("profile", "Profil"),
                ("shell", "(commande)"),
            ],
            "neuron.hud" => &[("text", "(message)"), ("list", "(éléments, index)"), ("hide", "()")],
            "neuron.profile" => &[("set", "(identifiant)")],
            "console" => &[("log", "(…valeurs)")],
            "event" if matches!(self, Self::Action) => &[
                ("input", "Entrée"),
                ("device", "Appareil"),
                ("combo", "Raccourci"),
                ("repeat", "Répétition"),
                ("release", "Relâchement"),
                ("capsLock", "Verr. maj."),
            ],
            _ => return vec![],
        };
        let range = Range::new(text.offset_to_position(offset - prefix.len()), text.offset_to_position(offset));
        members
            .iter()
            .filter(|(name, _)| name.starts_with(prefix) && *name != prefix)
            .map(|&(name, detail)| CompletionItem {
                label: name.into(),
                detail: Some(detail.into()),
                filter_text: Some(prefix.into()),
                text_edit: Some(CompletionTextEdit::Edit(TextEdit { range, new_text: name.into() })),
                ..Default::default()
            })
            .collect()
    }
}

impl CompletionProvider for JavaScript {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _: CompletionContext,
        _: &mut Window,
        _: &mut App,
    ) -> Task<gpui_kit::Result<CompletionResponse>> {
        Task::ready(Ok(CompletionResponse::Array(self.suggestions(text, offset))))
    }

    fn is_completion_trigger(&self, _: usize, input: &str, _: &mut App) -> bool {
        input.is_empty() || input.ends_with('.') || input.ends_with(|c: char| c.is_ascii_alphabetic())
    }
}

#[cfg(test)]
mod tests {
    use super::{JavaScript, Rope};

    #[test]
    fn script_completion_matches_only_supported_members() {
        let names = |editor: JavaScript, code: &str| {
            editor.suggestions(&Rope::from(code), code.len()).into_iter().map(|item| item.label).collect::<Vec<_>>()
        };
        use JavaScript::{Action, Module};
        assert_eq!(names(Module, "neuron."), ["type", "press", "hud", "profile", "shell"]);
        assert_eq!(names(Action, "neuron.p"), ["press", "profile"]);
        assert_eq!(names(Module, "neuron.profile."), ["set"]);
        assert_eq!(names(Module, "neuron.hud."), ["text", "list", "hide"]);
        assert_eq!(names(Module, "console.l"), ["log"]);
        assert_eq!(names(Action, "if (event.r"), ["repeat", "release"]);
        assert!(Module.suggestions(&Rope::from("neuron.type"), "neuron.ty".len()).is_empty());
        for code in ["event.", "myneuron.", "x.neuron.", "neuron.layer.", "neuron.type", "console.log("] {
            assert!(names(Module, code).is_empty(), "{code}");
        }
    }
}
