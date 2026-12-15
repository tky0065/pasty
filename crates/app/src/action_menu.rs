//! Le Menu d'actions (⌘K) : les actions possibles sur l'Élément sélectionné, choisies
//! au clavier (↑ ↓ ⏎) ou à la souris.

use pasty_core::Item;

use crate::history::Selection;

/// Une action du Menu d'actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    Paste,
    PastePlain,
    TogglePin,
    Delete,
}

impl MenuAction {
    /// Clé du libellé ; `pinned` : l'Élément est épinglé ; `paste_allowed` : la
    /// permission Accessibilité permet de coller (sinon on copie seulement).
    pub fn label_key(self, pinned: bool, paste_allowed: bool) -> &'static str {
        match (self, paste_allowed) {
            (MenuAction::Paste, true) => "action.paste",
            (MenuAction::Paste, false) => "action.copy",
            (MenuAction::PastePlain, true) => "action.paste_plain",
            (MenuAction::PastePlain, false) => "action.copy_plain",
            (MenuAction::TogglePin, _) if pinned => "action.unpin",
            (MenuAction::TogglePin, _) => "action.pin",
            (MenuAction::Delete, _) => "action.delete",
        }
    }

    /// Raccourci qui fait la même chose hors du menu.
    pub fn shortcut(self) -> &'static str {
        match self {
            MenuAction::Paste => "⏎",
            MenuAction::PastePlain => "⇧⏎",
            MenuAction::TogglePin => "⌘P",
            MenuAction::Delete => "⌘⌫",
        }
    }
}

/// Vrai si « Coller sans mise en forme » a un sens : l'Élément est fait de texte (brut,
/// enrichi, lien, couleur). Une image ou des fichiers se collent tels quels.
pub fn has_plain_text(item: &Item) -> bool {
    item.kind.is_text()
}

/// Les actions possibles sur `item`, dans l'ordre du menu.
pub fn actions_for(item: &Item) -> Vec<MenuAction> {
    let mut actions = vec![MenuAction::Paste];
    if has_plain_text(item) {
        actions.push(MenuAction::PastePlain);
    }
    actions.extend([MenuAction::TogglePin, MenuAction::Delete]);
    actions
}

/// Le Menu d'actions ouvert sur un Élément : ses actions et celle que ⏎ exécutera.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionMenu {
    actions: Vec<MenuAction>,
    selection: Selection,
}

impl ActionMenu {
    /// Le menu de `item`, la première action (Coller) choisie d'emblée.
    pub fn new(item: &Item) -> ActionMenu {
        let actions = actions_for(item);
        ActionMenu {
            selection: Selection::new(actions.len()),
            actions,
        }
    }

    pub fn actions(&self) -> &[MenuAction] {
        &self.actions
    }

    /// Place de l'action choisie.
    pub fn selected_index(&self) -> Option<usize> {
        self.selection.index()
    }

    /// L'action que ⏎ exécutera.
    pub fn selected(&self) -> Option<MenuAction> {
        self.selection
            .index()
            .and_then(|at| self.actions.get(at).copied())
    }

    pub fn next(&mut self) {
        self.selection.next();
    }

    pub fn previous(&mut self) {
        self.selection.previous();
    }

    /// Choisit l'action à la place `at` (survol).
    pub fn select(&mut self, at: usize) {
        self.selection.select(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Catalog;
    use pasty_core::{ItemId, ItemKind, Timestamp};

    fn item(kind: ItemKind, text: &str) -> Item {
        Item {
            id: ItemId(1),
            kind,
            text: text.into(),
            image: None,
            byte_size: text.len() as u64,
            app: None,
            first_copied_at: Timestamp(0),
            last_copied_at: Timestamp(0),
            uses: 1,
            sensitive: false,
            pinned: false,
            extra_size: 0,
        }
    }

    #[test]
    fn text_items_offer_every_action() {
        use MenuAction::*;
        let all = vec![Paste, PastePlain, TogglePin, Delete];
        for kind in [
            ItemKind::Text,
            ItemKind::RichText,
            ItemKind::Link,
            ItemKind::Color,
        ] {
            assert_eq!(actions_for(&item(kind, "a")), all, "{kind:?}");
        }
    }

    #[test]
    fn images_and_files_are_pasted_as_they_are() {
        use MenuAction::*;
        for kind in [ItemKind::Image, ItemKind::File] {
            assert_eq!(
                actions_for(&item(kind, "/a.pdf")),
                vec![Paste, TogglePin, Delete],
                "{kind:?}"
            );
        }
    }

    #[test]
    fn the_menu_starts_on_paste_and_stays_in_bounds() {
        let mut menu = ActionMenu::new(&item(ItemKind::Text, "a"));
        assert_eq!(menu.selected(), Some(MenuAction::Paste));
        menu.previous();
        assert_eq!(menu.selected(), Some(MenuAction::Paste));
        for _ in 0..10 {
            menu.next();
        }
        assert_eq!(menu.selected(), Some(MenuAction::Delete));
        menu.select(2);
        assert_eq!(menu.selected(), Some(MenuAction::TogglePin));
        menu.select(9);
        assert_eq!(menu.selected_index(), Some(2));
    }

    #[test]
    fn labels_follow_the_pin_and_the_permission() {
        let catalog = Catalog::load(pasty_core::Language::Fr);
        let label = |action: MenuAction, pinned, allowed| {
            catalog.t(action.label_key(pinned, allowed)).to_owned()
        };
        assert_eq!(label(MenuAction::Paste, false, true), "Coller");
        assert_eq!(label(MenuAction::Paste, false, false), "Copier");
        assert_eq!(
            label(MenuAction::PastePlain, false, true),
            "Coller sans mise en forme"
        );
        assert_eq!(label(MenuAction::TogglePin, false, true), "Épingler");
        assert_eq!(label(MenuAction::TogglePin, true, true), "Désépingler");
        assert_eq!(label(MenuAction::Delete, true, false), "Supprimer");
    }
}
