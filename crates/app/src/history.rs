//! Ce que le Panneau affiche : l'Historique découpé en lignes (en-têtes de jour et
//! Éléments, ou résultats d'une recherche), la sélection au clavier et la révélation
//! des Éléments sensibles.

use chrono::NaiveDate;
use pasty_core::{DayBucket, Item, ItemId, group_by_day};

/// Une ligne de la liste du Panneau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// En-tête des Épingles, au-dessus des jours.
    Pinned,
    /// En-tête d'un groupe de jour.
    Day(DayBucket),
    /// En-tête des résultats d'une recherche, avec leur nombre.
    Results(usize),
    /// Le n-ième Élément affiché (sa place dans la liste, pas dans l'Historique).
    Item(usize),
}

/// Lignes de la liste, et la ligne de chaque Élément (pour faire défiler jusqu'à lui).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rows {
    pub rows: Vec<Row>,
    pub row_of_item: Vec<usize>,
}

impl Rows {
    /// L'Historique sans recherche : `visible` (indices dans `items`, tels que les
    /// range [`pasty_core::listed`]) commence par les Épingles, sous leur propre en-tête,
    /// puis va du plus récent au plus ancien, chaque jour sous son en-tête.
    pub fn by_day(items: &[Item], visible: &[usize], today: NaiveDate) -> Rows {
        let pins = visible
            .iter()
            .take_while(|&&index| items[index].pinned)
            .count();
        let dates: Vec<NaiveDate> = visible[pins..]
            .iter()
            .map(|&index| items[index].last_copied_at.local_date())
            .collect();
        let mut rows = Vec::with_capacity(visible.len() + 8);
        let mut row_of_item = Vec::with_capacity(visible.len());
        if pins > 0 {
            rows.push(Row::Pinned);
            for at in 0..pins {
                row_of_item.push(rows.len());
                rows.push(Row::Item(at));
            }
        }
        for group in group_by_day(&dates, today) {
            rows.push(Row::Day(group.bucket));
            for at in pins + group.start..pins + group.start + group.len {
                row_of_item.push(rows.len());
                rows.push(Row::Item(at));
            }
        }
        Rows { rows, row_of_item }
    }

    /// Les `len` résultats d'une recherche, du meilleur au moins bon : le classement
    /// prime sur les jours, un seul en-tête les annonce. Aucun résultat, aucune ligne.
    pub fn ranked(len: usize) -> Rows {
        if len == 0 {
            return Rows {
                rows: Vec::new(),
                row_of_item: Vec::new(),
            };
        }
        let rows = std::iter::once(Row::Results(len))
            .chain((0..len).map(Row::Item))
            .collect();
        Rows {
            rows,
            row_of_item: (1..=len).collect(),
        }
    }
}

/// Place à sélectionner après ⌘P : celle de l'Élément `index` dans la nouvelle liste
/// `visible`, ou `fallback` (sa place d'avant, donc le voisin) s'il en est sorti, par
/// exemple désépinglé sous le Filtre Épingles.
pub fn place_after(visible: &[usize], index: usize, fallback: usize) -> usize {
    visible
        .iter()
        .position(|&shown| shown == index)
        .unwrap_or(fallback)
}

/// Élément sélectionné parmi `len`, déplacé par ↑/↓ sans sortir de la liste.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    index: Option<usize>,
    len: usize,
}

impl Selection {
    /// Le premier Élément (le plus récent) est sélectionné d'emblée.
    pub fn new(len: usize) -> Selection {
        Selection {
            index: (len > 0).then_some(0),
            len,
        }
    }

    /// Garde la place `index` dans une liste de `len` Éléments, ou la dernière si la
    /// liste a raccourci (après une suppression).
    pub fn at(len: usize, index: usize) -> Selection {
        Selection {
            index: (len > 0).then(|| index.min(len - 1)),
            len,
        }
    }

    pub fn index(self) -> Option<usize> {
        self.index
    }

    pub fn next(&mut self) {
        if let Some(index) = self.index {
            self.index = Some((index + 1).min(self.len - 1));
        }
    }

    pub fn previous(&mut self) {
        if let Some(index) = self.index {
            self.index = Some(index.saturating_sub(1));
        }
    }

    /// Sélectionne `index` s'il existe.
    pub fn select(&mut self, index: usize) {
        if index < self.len {
            self.index = Some(index);
        }
    }
}

/// Quels Éléments sensibles montrer en clair. Un Élément sensible est masqué, sauf
/// pendant qu'on survole sa ligne, qu'on survole l'aperçu où il est affiché, ou qu'on
/// maintient ⌥ alors qu'il est sélectionné. Chaque révélation vise un Élément précis :
/// dès qu'on le quitte (souris sortie, ⌥ relâché, sélection déplacée), il est à
/// nouveau masqué, et l'Élément suivant ne se montre pas à sa place.
///
/// Le survol ne compte qu'après un vrai mouvement de souris : à l'ouverture du
/// Panneau, le pointeur peut déjà reposer sur l'aperçu, et le secret ne doit pas
/// s'afficher sans geste de l'utilisateur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Reveal {
    row: Option<ItemId>,
    preview: Option<ItemId>,
    key: Option<ItemId>,
    moved: bool,
}

impl Reveal {
    /// La souris a bougé dans le Panneau. Renvoie vrai la première fois, quand le
    /// survol commence à compter.
    pub fn mouse_moved(&mut self) -> bool {
        !std::mem::replace(&mut self.moved, true)
    }

    /// La souris entre sur la ligne de `id` (`hovered`) ou en sort.
    pub fn hover_row(&mut self, id: ItemId, hovered: bool) {
        hover(&mut self.row, id, hovered);
    }

    /// La souris entre sur l'aperçu, qui montre `id`, ou en sort.
    pub fn hover_preview(&mut self, id: ItemId, hovered: bool) {
        hover(&mut self.preview, id, hovered);
    }

    /// ⌥ est enfoncé (`held`) ou relâché ; `selected` est l'Élément sélectionné.
    pub fn hold_key(&mut self, held: bool, selected: Option<ItemId>) {
        self.key = selected.filter(|_| held);
    }

    /// La sélection passe à `selected` : ce qui était révélé par l'aperçu ou par ⌥
    /// visait l'ancien Élément et ne vaut plus.
    pub fn select(&mut self, selected: Option<ItemId>) {
        if self.preview != selected {
            self.preview = None;
        }
        if self.key != selected {
            self.key = None;
        }
    }

    /// Vrai si la ligne de `item` montre son contenu.
    pub fn row_shows(self, item: &Item) -> bool {
        !item.sensitive || self.hovering(self.row, item) || self.key == Some(item.id)
    }

    /// Vrai si l'aperçu de `item` montre son contenu.
    pub fn preview_shows(self, item: &Item) -> bool {
        self.row_shows(item) || self.hovering(self.preview, item)
    }

    fn hovering(self, slot: Option<ItemId>, item: &Item) -> bool {
        self.moved && slot == Some(item.id)
    }
}

fn hover(slot: &mut Option<ItemId>, id: ItemId, hovered: bool) {
    if hovered {
        *slot = Some(id);
    } else if *slot == Some(id) {
        *slot = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveTime;
    use pasty_core::{ItemId, ItemKind, Timestamp};

    fn item(day: u32) -> Item {
        let date = NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        let at = Timestamp::from_local(date, NaiveTime::from_hms_opt(12, 0, 0).unwrap()).unwrap();
        Item {
            id: ItemId(day.into()),
            kind: ItemKind::Text,
            text: format!("t{day}"),
            image: None,
            byte_size: 3,
            extra_size: 0,
            collection: None,
            app: None,
            first_copied_at: at,
            last_copied_at: at,
            uses: 1,
            sensitive: false,
            pinned: false,
        }
    }

    fn secret(id: i64) -> Item {
        Item {
            id: ItemId(id),
            sensitive: true,
            ..item(14)
        }
    }

    #[test]
    fn ordinary_items_always_show() {
        let reveal = Reveal::default();
        assert!(reveal.row_shows(&item(14)));
        assert!(reveal.preview_shows(&item(14)));
    }

    #[test]
    fn hover_counts_only_after_the_mouse_moves() {
        // Pointeur déjà sur l'aperçu et la première ligne à l'ouverture du Panneau.
        let a = secret(1);
        let mut reveal = Reveal::default();
        reveal.hover_row(a.id, true);
        reveal.hover_preview(a.id, true);
        assert!(!reveal.row_shows(&a));
        assert!(!reveal.preview_shows(&a));
        assert!(reveal.mouse_moved());
        assert!(!reveal.mouse_moved());
        assert!(reveal.row_shows(&a));
        assert!(reveal.preview_shows(&a));
    }

    #[test]
    fn a_sensitive_item_shows_only_while_hovered() {
        let (a, b) = (secret(1), secret(2));
        let mut reveal = Reveal::default();
        reveal.mouse_moved();
        assert!(!reveal.row_shows(&a));
        assert!(!reveal.preview_shows(&a));
        reveal.hover_row(a.id, true);
        assert!(reveal.row_shows(&a));
        assert!(reveal.preview_shows(&a));
        assert!(!reveal.row_shows(&b));
        // Passer de a à b : l'entrée sur b peut arriver avant la sortie de a.
        reveal.hover_row(b.id, true);
        reveal.hover_row(a.id, false);
        assert!(!reveal.row_shows(&a));
        assert!(reveal.row_shows(&b));
        reveal.hover_row(b.id, false);
        assert!(!reveal.row_shows(&b));
    }

    #[test]
    fn hovering_the_preview_shows_only_the_preview_of_that_item() {
        let (a, b) = (secret(1), secret(2));
        let mut reveal = Reveal::default();
        reveal.mouse_moved();
        reveal.hover_preview(a.id, true);
        assert!(reveal.preview_shows(&a));
        assert!(!reveal.row_shows(&a));
        // ↓ pendant que la souris reste sur l'aperçu : b reste masqué.
        reveal.select(Some(b.id));
        assert!(!reveal.preview_shows(&b));
        assert!(!reveal.preview_shows(&a));
        reveal.hover_preview(b.id, true);
        reveal.hover_preview(b.id, false);
        assert!(!reveal.preview_shows(&b));
    }

    #[test]
    fn holding_option_shows_the_selected_item_until_released_or_left() {
        let (a, b) = (secret(1), secret(2));
        let mut reveal = Reveal::default();
        reveal.hold_key(true, Some(a.id));
        assert!(reveal.row_shows(&a));
        assert!(reveal.preview_shows(&a));
        assert!(!reveal.row_shows(&b));
        reveal.hold_key(false, Some(a.id));
        assert!(!reveal.preview_shows(&a));
        reveal.hold_key(true, Some(a.id));
        reveal.select(Some(b.id));
        assert!(!reveal.preview_shows(&a));
        assert!(!reveal.preview_shows(&b));
        reveal.select(Some(b.id));
        reveal.hold_key(true, None);
        assert!(!reveal.preview_shows(&b));
    }

    #[test]
    fn each_day_gets_a_header_before_its_items() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        let rows = Rows::by_day(&[item(14), item(14), item(10)], &[0, 1, 2], today);
        let earlier = DayBucket::Earlier(NaiveDate::from_ymd_opt(2026, 12, 10).unwrap());
        assert_eq!(
            rows.rows,
            vec![
                Row::Day(DayBucket::Today),
                Row::Item(0),
                Row::Item(1),
                Row::Day(earlier),
                Row::Item(2),
            ]
        );
        assert_eq!(rows.row_of_item, vec![1, 2, 4]);
    }

    #[test]
    fn pins_get_their_own_header_above_the_days() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        let pinned = Item {
            pinned: true,
            ..item(1)
        };
        let items = [item(14), pinned, item(13)];
        let visible = pasty_core::listed(&items, pasty_core::Filter::All);
        assert_eq!(visible, vec![1, 0, 2]);
        let rows = Rows::by_day(&items, &visible, today);
        assert_eq!(
            rows.rows,
            vec![
                Row::Pinned,
                Row::Item(0),
                Row::Day(DayBucket::Today),
                Row::Item(1),
                Row::Day(DayBucket::Yesterday),
                Row::Item(2),
            ]
        );
        assert_eq!(rows.row_of_item, vec![1, 3, 5]);
        // Filtre sans Épingle : pas d'en-tête des Épingles.
        let rows = Rows::by_day(&items, &[0], today);
        assert_eq!(rows.rows, vec![Row::Day(DayBucket::Today), Row::Item(0)]);
    }

    #[test]
    fn the_selection_follows_a_pinned_item_or_falls_to_its_neighbour() {
        use pasty_core::{Filter, listed};
        let mut items = vec![item(14), item(13), item(12)];
        // ⌘P sur le troisième : il passe en tête, la sélection le suit.
        items[2].pinned = true;
        let all = listed(&items, Filter::All);
        assert_eq!(place_after(&all, 2, 2), 0);
        // Sous le Filtre Épingles, le désépingler le fait sortir : la sélection reste à
        // sa place, sur le voisin (ou est bornée par `Selection::at`).
        items[0].pinned = true;
        items[2].pinned = false;
        let pins = listed(&items, Filter::Pinned);
        assert_eq!(pins, vec![0]);
        assert_eq!(place_after(&pins, 2, 1), 1);
        assert_eq!(Selection::at(pins.len(), 1).index(), Some(0));
    }

    #[test]
    fn an_empty_history_has_no_rows() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        assert_eq!(Rows::by_day(&[], &[], today).rows, vec![]);
    }

    #[test]
    fn search_results_get_one_header_and_keep_their_rank() {
        let rows = Rows::ranked(2);
        assert_eq!(rows.rows, vec![Row::Results(2), Row::Item(0), Row::Item(1)]);
        assert_eq!(rows.row_of_item, vec![1, 2]);
        assert_eq!(Rows::ranked(0).rows, vec![]);
    }

    #[test]
    fn selection_starts_on_the_newest_and_stays_in_bounds() {
        let mut selection = Selection::new(3);
        assert_eq!(selection.index(), Some(0));
        selection.previous();
        assert_eq!(selection.index(), Some(0));
        selection.next();
        selection.next();
        selection.next();
        assert_eq!(selection.index(), Some(2));
        selection.previous();
        assert_eq!(selection.index(), Some(1));
        selection.select(7);
        assert_eq!(selection.index(), Some(1));
        selection.select(0);
        assert_eq!(selection.index(), Some(0));
    }

    #[test]
    fn a_kept_selection_stays_in_bounds() {
        assert_eq!(Selection::at(3, 1).index(), Some(1));
        assert_eq!(Selection::at(2, 2).index(), Some(1));
        assert_eq!(Selection::at(0, 0).index(), None);
    }

    #[test]
    fn an_empty_selection_ignores_the_arrows() {
        let mut selection = Selection::new(0);
        selection.next();
        selection.previous();
        selection.select(0);
        assert_eq!(selection.index(), None);
    }
}
