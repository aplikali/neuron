//! Copy only actions the native editor understands. Rebuild the entire patch
//! from the compared slots before taking a single undo checkpoint.
use super::*;
use mouse_comparison::Saved;
use neuron_runtime::ButtonActions;

pub(crate) fn action_at(buttons: &[ButtonActions], at: Location) -> Result<&R, &'static str> {
    let mut matches = buttons.iter().filter(|b| usize::from(b.button) == at.1);
    let b = matches.next().ok_or("Non lu")?;
    if matches.next().is_some() {
        return Err("Ambigu");
    }
    match at.0 {
        0 => Ok(&b.normal),
        1 => Ok(&b.hypershift),
        _ => Err("Couche inconnue"),
    }
}

fn supported(action: &R, layer: usize) -> bool {
    let known = match action {
        R::MouseButton { button } => matches!(button, 1..=5 | 9 | 10 | 0x68 | 0x69),
        R::Key { key, .. } => key.name().is_some(),
        R::Dpi { step } => matches!(step, 1 | 2 | 6),
        R::Profile { step } => matches!(step, 3 | 4),
        R::SideScroll { direction, .. } => matches!(direction, 0x68 | 0x69),
        R::Hypershift => layer == 0,
        R::Unknown { .. } => false,
        R::Disabled | R::Media { .. } | R::DpiClutch { .. } | R::ScrollMode => true,
    };
    known && action.check().is_ok() && action.as_held() == *action
}

fn protected(at: Location, was: &R) -> bool {
    at == (0, 1) || matches!(was, R::MouseButton { button: 1 } | R::Hypershift)
}

impl Session {
    fn mouse_patch(&self, pair: &[Saved; 2], at: Location) -> Result<Patch, &'static str> {
        let stale = "Actualise le profil affiché avant de copier.";
        let p = self.native_profiles().ok_or(stale)?;
        if !self.native
            || !self.device_ready()
            || !self.unit().kind.is_mouse()
            || p.shown().state != razer::Load::Ready
            || pair[0].dpi.profile() != p.shown().number
            || !p.buttons.values().any(|&id| usize::from(id) == at.1)
        {
            return Err(stale);
        }
        let was = action_at(&pair[0].buttons, at)?;
        let now = action_at(&pair[1].buttons, at)?;
        if action_at(&p.shown().mappings, at)? != was {
            return Err(stale);
        }
        if self.draft().is_some_and(|d| d.current.contains_key(&at)) {
            return Err("Déjà modifié dans le brouillon.");
        }
        if protected(at, was) {
            return Err("Modifie le clic gauche ou l’accès Hypershift directement dans l’éditeur.");
        }
        if was == now || !supported(was, at.0) || !supported(now, at.0) {
            return Err("Cette affectation ne peut pas être copiée.");
        }
        Ok(Patch { was: Value::Button(was.clone()), now: Value::Button(now.clone()) })
    }

    pub(crate) fn can_copy_mouse_button(&self, pair: &[Saved; 2], at: Location) -> Result<(), &'static str> {
        self.mouse_patch(pair, at).map(drop)
    }

    pub(crate) fn stage_mouse_buttons(&mut self, pair: &[Saved; 2], selected: &BTreeSet<Location>) -> bool {
        let Some(target) = self.target() else { return false };
        if selected.is_empty() || self.native_conflicts() {
            return false;
        }
        let mut changes = Changes::new();
        for &at in selected {
            let Ok(patch) = self.mouse_patch(pair, at) else { return false };
            changes.insert(at, patch);
        }
        self.units[self.slot].reading.as_mut().unwrap().razer.as_mut().unwrap().explicit = true;
        let draft = self.drafts.entry(target).or_default();
        draft.checkpoint();
        draft.current.extend(changes);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{R, protected, supported};

    #[test]
    fn mouse_comparison_restricts_copy_to_native_actions() {
        assert!(protected((0, 1), &R::Disabled));
        assert!(protected((0, 4), &R::MouseButton { button: 1 }));
        assert!(protected((0, 57), &R::Hypershift));
        assert!(supported(&R::Hypershift, 0));
        assert!(!supported(&R::Hypershift, 1));
        assert!(!supported(&R::Key { modifiers: 0, key: neuron_core::Key(0xffff) }, 0));
        assert!(!supported(&R::MouseButton { button: 6 }, 0));
        assert!(!supported(&R::Dpi { step: 3 }, 0));
    }
}
