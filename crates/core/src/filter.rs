//! Les Filtres du Panneau : restreindre la liste à un Type d'élément, aux Épingles ou
//! à une Collection.
//! Ils se combinent avec la recherche : le Filtre choisit les candidats, la recherche
//! les classe.

use crate::{Collection, CollectionId, Item, ItemKind};

/// Une restriction de la liste du Panneau.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Filter {
    /// Tout l'Historique.
    #[default]
    All,
    /// Le texte brut ou enrichi et les couleurs, sauf les liens.
    Text,
    /// Les adresses web copiées seules.
    Links,
    Images,
    Files,
    Pinned,
    /// Les Éléments rangés dans une Collection.
    Collection(CollectionId),
}

impl Filter {
    /// Les Filtres fixes, dans l'ordre des pastilles ; les Collections les suivent
    /// ([`chips`]).
    pub const ALL: [Filter; 6] = [
        Filter::All,
        Filter::Text,
        Filter::Links,
        Filter::Images,
        Filter::Files,
        Filter::Pinned,
    ];

    /// Clé stable (libellé dans les catalogues de l'interface). Une Collection
    /// s'affiche sous son nom.
    pub fn key(self) -> &'static str {
        match self {
            Filter::All => "all",
            Filter::Text => "text",
            Filter::Links => "links",
            Filter::Images => "images",
            Filter::Files => "files",
            Filter::Pinned => "pinned",
            Filter::Collection(_) => "collection",
        }
    }

    /// Vrai si `item` passe ce Filtre.
    pub fn matches(self, item: &Item) -> bool {
        match self {
            Filter::All => true,
            Filter::Text => item.kind.is_text() && !is_link(item),
            Filter::Links => is_link(item),
            Filter::Images => item.kind == ItemKind::Image,
            Filter::Files => item.kind == ItemKind::File,
            Filter::Pinned => item.pinned,
            Filter::Collection(id) => item.collection == Some(id),
        }
    }

    /// Le Filtre suivant parmi les pastilles `chips` (⇥), en revenant au premier après
    /// le dernier.
    pub fn next(self, chips: &[Filter]) -> Filter {
        let at = self.position(chips);
        chips
            .get((at + 1) % chips.len().max(1))
            .copied()
            .unwrap_or_default()
    }

    /// Le Filtre précédent parmi les pastilles `chips` (⇧⇥), en revenant au dernier
    /// avant le premier.
    pub fn previous(self, chips: &[Filter]) -> Filter {
        let at = self.position(chips);
        let len = chips.len().max(1);
        chips.get((at + len - 1) % len).copied().unwrap_or_default()
    }

    fn position(self, chips: &[Filter]) -> usize {
        chips.iter().position(|&filter| filter == self).unwrap_or(0)
    }
}

/// Les pastilles du Panneau : les Filtres fixes, puis une par Collection, dans l'ordre
/// de `collections`.
pub fn chips(collections: &[Collection]) -> Vec<Filter> {
    Filter::ALL
        .into_iter()
        .chain(
            collections
                .iter()
                .map(|collection| Filter::Collection(collection.id)),
        )
        .collect()
}

/// Les Éléments de `items` que montre le Panneau sous `filter`, par indice : les
/// Épingles en tête, puis du plus récent au plus ancien (à date égale, le plus récent
/// enregistré d'abord). Pendant une recherche, ce sont les candidats qu'elle classe.
pub fn listed(items: &[Item], filter: Filter) -> Vec<usize> {
    let mut listed: Vec<usize> = (0..items.len())
        .filter(|&at| filter.matches(&items[at]))
        .collect();
    listed.sort_by_key(|&at| {
        let item = &items[at];
        (
            !item.pinned,
            std::cmp::Reverse(item.last_copied_at),
            std::cmp::Reverse(item.id.0),
        )
    });
    listed
}

/// Vrai pour un lien que le Filtre « Liens » peut montrer. Un Élément sensible n'est
/// jamais un lien pour les Filtres : il reste parmi le texte, sans rien révéler de son
/// contenu.
pub fn is_link(item: &Item) -> bool {
    item.kind == ItemKind::Link && !item.sensitive
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ImageFiles, ItemId, Timestamp};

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

    fn passing(filter: Filter, items: &[Item]) -> Vec<usize> {
        items
            .iter()
            .enumerate()
            .filter(|(_, item)| filter.matches(item))
            .map(|(at, _)| at)
            .collect()
    }

    fn history() -> Vec<Item> {
        let mut image = item(ItemKind::Image, "https://example.com/chat.png");
        image.image = Some(ImageFiles {
            content: "/tmp/1.bin".into(),
            byte_size: 10,
            thumbnail: None,
            width: 2,
            height: 2,
            recognized_text: "Facture 42 du fournisseur".into(),
        });
        let mut pinned = item(ItemKind::Text, "signature");
        pinned.pinned = true;
        vec![
            item(ItemKind::Text, "Bonjour à tous"),
            item(ItemKind::Link, "https://pasty.app/aide"),
            image,
            item(ItemKind::File, "/Users/x/rapport.pdf"),
            pinned,
            item(ItemKind::RichText, "voir la facture"),
            item(ItemKind::Color, "#ff5733"),
        ]
    }

    #[test]
    fn all_keeps_everything() {
        assert_eq!(passing(Filter::All, &history()), vec![0, 1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn each_type_filter_keeps_its_type() {
        let items = history();
        assert_eq!(passing(Filter::Text, &items), vec![0, 4, 5, 6]);
        assert_eq!(passing(Filter::Links, &items), vec![1]);
        assert_eq!(passing(Filter::Images, &items), vec![2]);
        assert_eq!(passing(Filter::Files, &items), vec![3]);
        assert_eq!(passing(Filter::Pinned, &items), vec![4]);
    }

    #[test]
    fn a_pinned_item_also_passes_its_type_filter() {
        let mut link = item(ItemKind::Link, "http://a.fr");
        link.pinned = true;
        assert!(Filter::Links.matches(&link));
        assert!(Filter::Pinned.matches(&link));
        assert!(!Filter::Text.matches(&link));
    }

    #[test]
    fn a_sensitive_address_is_text_not_a_link() {
        let mut secret = item(ItemKind::Link, "https://reset.example.com/token=abc");
        secret.sensitive = true;
        assert!(!is_link(&secret));
        assert!(!Filter::Links.matches(&secret));
        assert!(Filter::Text.matches(&secret));
    }

    #[test]
    fn only_link_items_are_links() {
        assert!(is_link(&item(ItemKind::Link, "https://a.fr/b?c=d")));
        assert!(!is_link(&item(ItemKind::Text, "https://a.fr")));
        assert!(!is_link(&item(ItemKind::Image, "https://a.fr/i.png")));
    }

    #[test]
    fn pins_come_first_then_the_most_recent() {
        let at = |id: i64, ms: i64, pinned: bool| Item {
            id: ItemId(id),
            last_copied_at: Timestamp(ms),
            pinned,
            ..item(ItemKind::Text, "x")
        };
        // Un Élément désépinglé dans le Panneau reprend sa place parmi les récents.
        let items = [
            at(1, 10, false),
            at(2, 50, false),
            at(3, 5, true),
            at(4, 50, false),
            at(5, 40, true),
        ];
        assert_eq!(listed(&items, Filter::All), vec![4, 2, 3, 1, 0]);
        assert_eq!(listed(&items, Filter::Pinned), vec![4, 2]);
        assert!(listed(&[], Filter::All).is_empty());
    }

    #[test]
    fn a_filter_combines_with_the_search() {
        use crate::{Index, Query};
        let items = history();
        let texts: Vec<String> = items
            .iter()
            .map(|item| item.searchable_text().unwrap_or_default().into_owned())
            .collect();
        let index = Index::new(texts.iter().map(String::as_str));
        let query = Query::new("a");
        let text = query.rank_among(&index, listed(&items, Filter::Text));
        assert!(!text.is_empty());
        assert!(text.iter().all(|&at| Filter::Text.matches(&items[at])));
        assert_eq!(
            query.rank_among(&index, listed(&items, Filter::Links)),
            vec![1]
        );
        assert!(
            query
                .rank_among(&index, listed(&items, Filter::Images))
                .contains(&2)
        );
        assert!(
            Query::new("zzz")
                .rank_among(&index, listed(&items, Filter::All))
                .is_empty()
        );
    }

    #[test]
    fn the_images_filter_finds_the_text_read_in_an_image() {
        use crate::{Index, Query};
        let mut items = history();
        // Une image sensible n'est jamais lue par la recherche, même sous « Images ».
        let mut secret = items[2].clone();
        secret.id = ItemId(9);
        secret.sensitive = true;
        items.push(secret);
        let texts: Vec<String> = items
            .iter()
            .map(|item| item.searchable_text().unwrap_or_default().into_owned())
            .collect();
        let index = Index::new(texts.iter().map(String::as_str));
        let query = Query::new("fournisseur");
        assert_eq!(
            query.rank_among(&index, listed(&items, Filter::Images)),
            vec![2]
        );
        assert!(
            query
                .rank_among(&index, listed(&items, Filter::Text))
                .is_empty()
        );
        // Épinglée, l'image reste trouvée sous « Épingles ».
        items[2].pinned = true;
        assert_eq!(
            query.rank_among(&index, listed(&items, Filter::Pinned)),
            vec![2]
        );
    }

    #[test]
    fn filters_cycle_both_ways() {
        let fixed = chips(&[]);
        assert_eq!(fixed, Filter::ALL);
        let mut filter = Filter::All;
        for expected in &Filter::ALL[1..] {
            filter = filter.next(&fixed);
            assert_eq!(filter, *expected);
        }
        assert_eq!(filter.next(&fixed), Filter::All);
        assert_eq!(Filter::All.previous(&fixed), Filter::Pinned);
        assert_eq!(Filter::Text.previous(&fixed), Filter::All);
    }

    fn collections() -> Vec<Collection> {
        [(4, "Signatures e-mail"), (2, "Adresses")]
            .into_iter()
            .map(|(id, name)| Collection {
                id: CollectionId(id),
                name: name.into(),
            })
            .collect()
    }

    #[test]
    fn collections_follow_the_fixed_filters_and_cycle_with_them() {
        let chips = chips(&collections());
        let signatures = Filter::Collection(CollectionId(4));
        let addresses = Filter::Collection(CollectionId(2));
        assert_eq!(chips.len(), Filter::ALL.len() + 2);
        assert_eq!(&chips[..Filter::ALL.len()], &Filter::ALL);
        assert_eq!(&chips[Filter::ALL.len()..], &[signatures, addresses]);
        assert_eq!(Filter::Pinned.next(&chips), signatures);
        assert_eq!(addresses.next(&chips), Filter::All);
        assert_eq!(Filter::All.previous(&chips), addresses);
        // Une Collection disparue renvoie au début.
        let gone = Filter::Collection(CollectionId(9));
        assert_eq!(gone.next(&chips), Filter::Text);
        assert_eq!(Filter::All.next(&[]), Filter::All);
    }

    #[test]
    fn a_collection_filter_keeps_only_its_items() {
        let mut items = history();
        items[0].collection = Some(CollectionId(4));
        items[3].collection = Some(CollectionId(4));
        items[4].collection = Some(CollectionId(2));
        let signatures = Filter::Collection(CollectionId(4));
        assert_eq!(passing(signatures, &items), vec![0, 3]);
        assert_eq!(
            passing(Filter::Collection(CollectionId(2)), &items),
            vec![4]
        );
        assert!(passing(Filter::Collection(CollectionId(7)), &items).is_empty());
        // Rangé, un Élément garde son Type pour les autres Filtres.
        assert!(Filter::Files.matches(&items[3]));
        // Épinglé et rangé, il passe en tête de sa Collection.
        assert_eq!(listed(&items, Filter::Collection(CollectionId(2))), vec![4]);
        items[3].pinned = true;
        assert_eq!(listed(&items, signatures), vec![3, 0]);
    }

    #[test]
    fn a_sensitive_item_in_a_collection_is_listed_but_never_searched() {
        use crate::{Index, Query};
        let mut items = history();
        items[0].collection = Some(CollectionId(4));
        items[0].sensitive = true;
        let texts: Vec<String> = items
            .iter()
            .map(|item| item.searchable_text().unwrap_or_default().into_owned())
            .collect();
        let index = Index::new(texts.iter().map(String::as_str));
        let signatures = Filter::Collection(CollectionId(4));
        assert_eq!(listed(&items, signatures), vec![0]);
        assert!(
            Query::new("Bonjour")
                .rank_among(&index, listed(&items, signatures))
                .is_empty()
        );
    }

    #[test]
    fn keys_are_distinct() {
        let mut keys: Vec<_> = Filter::ALL.iter().map(|filter| filter.key()).collect();
        keys.dedup();
        assert_eq!(keys.len(), Filter::ALL.len());
    }
}
