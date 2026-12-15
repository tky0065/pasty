//! Le Menu d'actions (⌘K) : les actions possibles sur l'Élément sélectionné, choisies
//! au clavier (↑ ↓ ⏎) ou à la souris. « Ajouter à la collection… » y ouvre le
//! sélecteur de Collection, où l'on choisit une Collection ou en crée une en tapant son
//! nom.

use pasty_core::{Collection, CollectionId, Item, collection_name, find_by_name, matching};

use crate::history::Selection;

/// Une action du Menu d'actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    Paste,
    PastePlain,
    TogglePin,
    /// Ouvre le sélecteur de Collection.
    AddToCollection,
    Delete,
}

impl MenuAction {
    /// Clé du libellé pour `item` ; `paste_allowed` : la permission Accessibilité
    /// permet de coller (sinon on copie seulement).
    pub fn label_key(self, item: &Item, paste_allowed: bool) -> &'static str {
        let pinned = item.pinned;
        match (self, paste_allowed) {
            (MenuAction::Paste, true) => "action.paste",
            (MenuAction::Paste, false) => "action.copy",
            (MenuAction::PastePlain, true) => "action.paste_plain",
            (MenuAction::PastePlain, false) => "action.copy_plain",
            (MenuAction::TogglePin, _) if pinned => "action.unpin",
            (MenuAction::TogglePin, _) => "action.pin",
            (MenuAction::AddToCollection, _) if item.collection.is_some() => {
                "action.move_to_collection"
            }
            (MenuAction::AddToCollection, _) => "action.add_to_collection",
            (MenuAction::Delete, _) => "action.delete",
        }
    }

    /// Raccourci qui fait la même chose hors du menu ; aucun pour une action qui ouvre
    /// un sous-menu (marquée d'un chevron).
    pub fn shortcut(self) -> Option<&'static str> {
        match self {
            MenuAction::Paste => Some("⏎"),
            MenuAction::PastePlain => Some("⇧⏎"),
            MenuAction::TogglePin => Some("⌘P"),
            MenuAction::AddToCollection => None,
            MenuAction::Delete => Some("⌘⌫"),
        }
    }
}

/// Au plus autant de Collections dans le sélecteur ; la frappe filtre les autres.
pub const MAX_PICKER_COLLECTIONS: usize = 6;

/// Une ligne du sélecteur de Collection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerChoice {
    /// Ranger l'Élément dans cette Collection existante.
    Existing(CollectionId),
    /// Créer la Collection de ce nom (déjà nettoyé) et y ranger l'Élément.
    Create(String),
    /// Retirer l'Élément de sa Collection.
    Remove(CollectionId),
}

/// Les lignes du sélecteur quand `typed` est tapé dans son champ, pour un Élément rangé
/// dans `current` : les Collections dont le nom contient `typed`, puis « Créer » si ce
/// nom n'existe pas encore, puis « Retirer » si rien n'est tapé et l'Élément est rangé.
pub fn picker_choices(
    collections: &[Collection],
    current: Option<CollectionId>,
    typed: &str,
) -> Vec<PickerChoice> {
    // La Collection qui porte exactement le nom tapé vient d'abord : la limite de lignes
    // ne doit jamais la cacher derrière des correspondances partielles.
    let exact = find_by_name(collections, typed).map(|collection| collection.id);
    let mut matches = matching(collections, typed);
    matches.sort_by_key(|collection| Some(collection.id) != exact);
    let mut choices: Vec<PickerChoice> = matches
        .into_iter()
        .take(MAX_PICKER_COLLECTIONS)
        .map(|collection| PickerChoice::Existing(collection.id))
        .collect();
    match collection_name(typed) {
        Some(name) => {
            if find_by_name(collections, &name).is_none() {
                choices.push(PickerChoice::Create(name));
            }
        }
        None => choices.extend(current.map(PickerChoice::Remove)),
    }
    choices
}

/// Ligne choisie d'emblée : la Collection qui porte exactement le nom tapé, sinon la
/// première.
fn first_choice(collections: &[Collection], choices: &[PickerChoice], typed: &str) -> usize {
    let exact = collection_name(typed)
        .and_then(|name| find_by_name(collections, &name))
        .map(|collection| collection.id);
    choices
        .iter()
        .position(|choice| Some(choice) == exact.map(PickerChoice::Existing).as_ref())
        .unwrap_or(0)
}

/// Le sélecteur de Collection ouvert dans le Menu d'actions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionPicker {
    current: Option<CollectionId>,
    choices: Vec<PickerChoice>,
    selection: Selection,
}

impl CollectionPicker {
    /// Le sélecteur d'un Élément rangé dans `current`, champ vide.
    pub fn new(collections: &[Collection], current: Option<CollectionId>) -> CollectionPicker {
        let mut picker = CollectionPicker {
            current,
            choices: Vec::new(),
            selection: Selection::new(0),
        };
        picker.type_name(collections, "");
        picker
    }

    /// Recalcule les lignes pour le nom tapé ; la sélection revient à la meilleure.
    pub fn type_name(&mut self, collections: &[Collection], typed: &str) {
        self.choices = picker_choices(collections, self.current, typed);
        self.selection = Selection::at(
            self.choices.len(),
            first_choice(collections, &self.choices, typed),
        );
    }

    pub fn choices(&self) -> &[PickerChoice] {
        &self.choices
    }

    /// La Collection où l'Élément est rangé.
    pub fn current(&self) -> Option<CollectionId> {
        self.current
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selection.index()
    }

    /// La ligne que ⏎ exécutera.
    pub fn selected(&self) -> Option<&PickerChoice> {
        self.selection.index().and_then(|at| self.choices.get(at))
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
    actions.extend([
        MenuAction::TogglePin,
        MenuAction::AddToCollection,
        MenuAction::Delete,
    ]);
    actions
}

/// Le Menu d'actions ouvert sur un Élément : ses actions et celle que ⏎ exécutera.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionMenu {
    actions: Vec<MenuAction>,
    selection: Selection,
    /// Sélecteur de Collection ouvert à la place des actions.
    picker: Option<CollectionPicker>,
}

impl ActionMenu {
    /// Le menu de `item`, la première action (Coller) choisie d'emblée.
    pub fn new(item: &Item) -> ActionMenu {
        let actions = actions_for(item);
        ActionMenu {
            selection: Selection::new(actions.len()),
            actions,
            picker: None,
        }
    }

    /// Remplace les actions par le sélecteur de Collection d'un Élément rangé dans
    /// `current`.
    pub fn open_picker(&mut self, collections: &[Collection], current: Option<CollectionId>) {
        self.picker = Some(CollectionPicker::new(collections, current));
    }

    /// Revient du sélecteur aux actions, sur « Ajouter à la collection… ». Renvoie
    /// `false` si le sélecteur n'était pas ouvert.
    pub fn close_picker(&mut self) -> bool {
        if self.picker.take().is_none() {
            return false;
        }
        if let Some(at) = self
            .actions
            .iter()
            .position(|&action| action == MenuAction::AddToCollection)
        {
            self.selection.select(at);
        }
        true
    }

    pub fn picker(&self) -> Option<&CollectionPicker> {
        self.picker.as_ref()
    }

    pub fn picker_mut(&mut self) -> Option<&mut CollectionPicker> {
        self.picker.as_mut()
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

    /// ↓ : l'action, ou la ligne du sélecteur, suivante.
    pub fn next(&mut self) {
        match self.picker.as_mut() {
            Some(picker) => picker.selection.next(),
            None => self.selection.next(),
        }
    }

    /// ↑ : l'action, ou la ligne du sélecteur, précédente.
    pub fn previous(&mut self) {
        match self.picker.as_mut() {
            Some(picker) => picker.selection.previous(),
            None => self.selection.previous(),
        }
    }

    /// Choisit l'action, ou la ligne du sélecteur, à la place `at` (survol).
    pub fn select(&mut self, at: usize) {
        match self.picker.as_mut() {
            Some(picker) => picker.selection.select(at),
            None => self.selection.select(at),
        }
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
            collection: None,
        }
    }

    #[test]
    fn text_items_offer_every_action() {
        use MenuAction::*;
        let all = vec![Paste, PastePlain, TogglePin, AddToCollection, Delete];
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
                vec![Paste, TogglePin, AddToCollection, Delete],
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
        menu.select(3);
        assert_eq!(menu.selected(), Some(MenuAction::AddToCollection));
    }

    #[test]
    fn labels_follow_the_pin_and_the_permission() {
        let catalog = Catalog::load(pasty_core::Language::Fr);
        let label = |action: MenuAction, pinned, allowed| {
            let item = Item {
                pinned,
                ..item(ItemKind::Text, "a")
            };
            catalog.t(action.label_key(&item, allowed)).to_owned()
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
        assert_eq!(
            label(MenuAction::AddToCollection, false, true),
            "Ajouter à la collection…"
        );
        let filed = Item {
            collection: Some(CollectionId(1)),
            ..item(ItemKind::Text, "a")
        };
        assert_eq!(
            catalog.t(MenuAction::AddToCollection.label_key(&filed, true)),
            "Ranger dans une autre collection…"
        );
    }

    #[test]
    fn only_the_collection_action_opens_a_submenu() {
        for action in actions_for(&item(ItemKind::Text, "a")) {
            assert_eq!(
                action.shortcut().is_none(),
                action == MenuAction::AddToCollection,
                "{action:?}"
            );
        }
    }

    fn collections() -> Vec<Collection> {
        [
            (1, "Signatures e-mail"),
            (2, "Adresses"),
            (3, "Mails clients"),
        ]
        .into_iter()
        .map(|(id, name)| Collection {
            id: CollectionId(id),
            name: name.into(),
        })
        .collect()
    }

    #[test]
    fn the_picker_lists_collections_then_offers_to_create_the_typed_name() {
        use PickerChoice::*;
        let all = collections();
        let id = CollectionId;
        assert_eq!(
            picker_choices(&all, None, ""),
            vec![Existing(id(1)), Existing(id(2)), Existing(id(3))]
        );
        assert_eq!(
            picker_choices(&all, None, "mail"),
            vec![Existing(id(1)), Existing(id(3)), Create("mail".into())]
        );
        // Scénario 9 : un nom nouveau ne propose que sa création.
        assert_eq!(
            picker_choices(&[], None, "  Signatures e-mail "),
            vec![Create("Signatures e-mail".into())]
        );
        // Un nom qui existe déjà, à la casse près, ne se crée pas deux fois.
        assert_eq!(
            picker_choices(&all, None, "ADRESSES"),
            vec![Existing(id(2))]
        );
        assert!(picker_choices(&[], None, " ").is_empty());
    }

    #[test]
    fn a_filed_item_can_leave_its_collection() {
        use PickerChoice::*;
        let all = collections();
        let current = Some(CollectionId(2));
        assert_eq!(
            picker_choices(&all, current, "").last(),
            Some(&Remove(CollectionId(2)))
        );
        // En tapant un nom, on range : « Retirer » s'efface.
        assert!(
            !picker_choices(&all, current, "a")
                .iter()
                .any(|choice| matches!(choice, Remove(_)))
        );
    }

    #[test]
    fn the_picker_shows_a_bounded_number_of_collections() {
        let many: Vec<Collection> = (1..=10)
            .map(|id| Collection {
                id: CollectionId(id),
                name: format!("Collection {id}"),
            })
            .collect();
        assert_eq!(
            picker_choices(&many, None, "").len(),
            MAX_PICKER_COLLECTIONS
        );
        assert_eq!(
            picker_choices(&many, None, "Collection 10"),
            vec![PickerChoice::Existing(CollectionId(10))]
        );
    }

    #[test]
    fn the_exact_name_is_never_hidden_by_the_row_limit() {
        // « Mail 1 » à « Mail 6 », puis « Mail » : taper « Mail » doit choisir « Mail ».
        let mut all: Vec<Collection> = (1..=6)
            .map(|id| Collection {
                id: CollectionId(id),
                name: format!("Mail {id}"),
            })
            .collect();
        all.push(Collection {
            id: CollectionId(7),
            name: "Mail".into(),
        });
        let choices = picker_choices(&all, None, "mail");
        assert_eq!(choices.len(), MAX_PICKER_COLLECTIONS);
        assert_eq!(choices[0], PickerChoice::Existing(CollectionId(7)));
        assert!(!choices.iter().any(|c| matches!(c, PickerChoice::Create(_))));
        let mut picker = CollectionPicker::new(&all, None);
        picker.type_name(&all, "mail");
        assert_eq!(
            picker.selected(),
            Some(&PickerChoice::Existing(CollectionId(7)))
        );
    }

    #[test]
    fn the_picker_starts_on_the_exact_name() {
        let all = collections();
        let mut picker = CollectionPicker::new(&all, None);
        assert_eq!(
            picker.selected(),
            Some(&PickerChoice::Existing(CollectionId(1)))
        );
        picker.type_name(&all, "mails clients");
        assert_eq!(
            picker.selected(),
            Some(&PickerChoice::Existing(CollectionId(3)))
        );
        picker.type_name(&all, "Nouvelle");
        assert_eq!(
            picker.selected(),
            Some(&PickerChoice::Create("Nouvelle".into()))
        );
        picker.type_name(&all, " ");
        assert_eq!(picker.selected_index(), Some(0));
        let mut empty = CollectionPicker::new(&[], None);
        assert_eq!(empty.selected(), None);
        empty.type_name(&[], "x");
        assert_eq!(empty.selected_index(), Some(0));
    }

    #[test]
    fn the_menu_steers_the_picker_while_it_is_open() {
        let all = collections();
        let mut menu = ActionMenu::new(&item(ItemKind::Text, "a"));
        assert!(!menu.close_picker());
        menu.open_picker(&all, Some(CollectionId(2)));
        menu.next();
        menu.next();
        assert_eq!(
            menu.picker().unwrap().selected(),
            Some(&PickerChoice::Existing(CollectionId(3)))
        );
        menu.select(3);
        assert_eq!(
            menu.picker().unwrap().selected(),
            Some(&PickerChoice::Remove(CollectionId(2)))
        );
        // Les actions n'ont pas bougé pendant ce temps.
        assert_eq!(menu.selected(), Some(MenuAction::Paste));
        // Échap revient aux actions, sur celle qui a ouvert le sélecteur.
        assert!(menu.close_picker());
        assert!(menu.picker().is_none());
        assert_eq!(menu.selected(), Some(MenuAction::AddToCollection));
    }
}
