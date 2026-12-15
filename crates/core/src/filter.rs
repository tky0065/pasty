//! Les Filtres du Panneau : restreindre la liste à un Type d'élément ou aux Épingles.
//! Ils se combinent avec la recherche : le Filtre choisit les candidats, la recherche
//! les classe.

use crate::{Item, ItemKind, kind::is_web_address};

/// Une restriction de la liste du Panneau. Les Collections (#10) s'y ajouteront.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Filter {
    /// Tout l'Historique.
    #[default]
    All,
    /// Le texte, sauf les liens.
    Text,
    /// Les adresses web copiées seules.
    Links,
    Images,
    Files,
    Pinned,
}

impl Filter {
    /// Les Filtres, dans l'ordre des pastilles.
    pub const ALL: [Filter; 6] = [
        Filter::All,
        Filter::Text,
        Filter::Links,
        Filter::Images,
        Filter::Files,
        Filter::Pinned,
    ];

    /// Clé stable (libellé dans les catalogues de l'interface).
    pub fn key(self) -> &'static str {
        match self {
            Filter::All => "all",
            Filter::Text => "text",
            Filter::Links => "links",
            Filter::Images => "images",
            Filter::Files => "files",
            Filter::Pinned => "pinned",
        }
    }

    /// Vrai si `item` passe ce Filtre.
    pub fn matches(self, item: &Item) -> bool {
        match self {
            Filter::All => true,
            Filter::Text => item.kind == ItemKind::Text && !is_link(item),
            Filter::Links => is_link(item),
            Filter::Images => item.kind == ItemKind::Image,
            Filter::Files => item.kind == ItemKind::File,
            Filter::Pinned => item.pinned,
        }
    }

    /// Le Filtre suivant (⇥), en revenant au premier après le dernier.
    pub fn next(self) -> Filter {
        let at = self.position();
        Filter::ALL[(at + 1) % Filter::ALL.len()]
    }

    /// Le Filtre précédent (⇧⇥), en revenant au dernier avant le premier.
    pub fn previous(self) -> Filter {
        let at = self.position();
        Filter::ALL[(at + Filter::ALL.len() - 1) % Filter::ALL.len()]
    }

    fn position(self) -> usize {
        Filter::ALL
            .iter()
            .position(|&filter| filter == self)
            .unwrap_or(0)
    }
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

/// Vrai pour un texte fait d'une seule adresse web. Un Élément sensible n'est jamais
/// un lien : le Filtre ne doit rien révéler de son contenu.
pub fn is_link(item: &Item) -> bool {
    item.kind == ItemKind::Text
        && item
            .searchable_text()
            .is_some_and(|text| is_web_address(text))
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
        });
        let mut pinned = item(ItemKind::Text, "signature");
        pinned.pinned = true;
        vec![
            item(ItemKind::Text, "Bonjour à tous"),
            item(ItemKind::Text, "  https://pasty.app/aide  "),
            image,
            item(ItemKind::File, "/Users/x/rapport.pdf"),
            pinned,
            item(ItemKind::Text, "voir https://example.com"),
        ]
    }

    #[test]
    fn all_keeps_everything() {
        assert_eq!(passing(Filter::All, &history()), vec![0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn each_type_filter_keeps_its_type() {
        let items = history();
        assert_eq!(passing(Filter::Text, &items), vec![0, 4, 5]);
        assert_eq!(passing(Filter::Links, &items), vec![1]);
        assert_eq!(passing(Filter::Images, &items), vec![2]);
        assert_eq!(passing(Filter::Files, &items), vec![3]);
        assert_eq!(passing(Filter::Pinned, &items), vec![4]);
    }

    #[test]
    fn a_pinned_item_also_passes_its_type_filter() {
        let mut link = item(ItemKind::Text, "http://a.fr");
        link.pinned = true;
        assert!(Filter::Links.matches(&link));
        assert!(Filter::Pinned.matches(&link));
        assert!(!Filter::Text.matches(&link));
    }

    #[test]
    fn a_sensitive_address_is_text_not_a_link() {
        let mut secret = item(ItemKind::Text, "https://reset.example.com/token=abc");
        secret.sensitive = true;
        assert!(!is_link(&secret));
        assert!(!Filter::Links.matches(&secret));
        assert!(Filter::Text.matches(&secret));
    }

    #[test]
    fn only_a_lone_web_address_is_a_link() {
        assert!(is_link(&item(ItemKind::Text, "https://a.fr/b?c=d")));
        assert!(!is_link(&item(ItemKind::Text, "ftp://a.fr")));
        assert!(!is_link(&item(ItemKind::Text, "https://a.fr et b")));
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
        let index = Index::new(
            items
                .iter()
                .map(|item| item.searchable_text().unwrap_or("")),
        );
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
    fn filters_cycle_both_ways() {
        let mut filter = Filter::All;
        for expected in &Filter::ALL[1..] {
            filter = filter.next();
            assert_eq!(filter, *expected);
        }
        assert_eq!(filter.next(), Filter::All);
        assert_eq!(Filter::All.previous(), Filter::Pinned);
        assert_eq!(Filter::Text.previous(), Filter::All);
    }

    #[test]
    fn keys_are_distinct() {
        let mut keys: Vec<_> = Filter::ALL.iter().map(|filter| filter.key()).collect();
        keys.dedup();
        assert_eq!(keys.len(), Filter::ALL.len());
    }
}
