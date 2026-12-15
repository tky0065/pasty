//! Ce que le Panneau affiche : l'Historique découpé en lignes (en-têtes de jour et
//! Éléments) et la sélection au clavier.

use chrono::NaiveDate;
use pasty_core::{DayBucket, Item, group_by_day};

/// Une ligne de la liste du Panneau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// En-tête d'un groupe de jour.
    Day(DayBucket),
    /// L'Élément d'indice donné dans l'Historique.
    Item(usize),
}

/// Lignes de la liste, et la ligne de chaque Élément (pour faire défiler jusqu'à lui).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rows {
    pub rows: Vec<Row>,
    pub row_of_item: Vec<usize>,
}

impl Rows {
    /// `items` va du plus récent au plus ancien ; chaque jour reçoit son en-tête.
    pub fn new(items: &[Item], today: NaiveDate) -> Rows {
        let dates: Vec<NaiveDate> = items
            .iter()
            .map(|item| item.last_copied_at.local_date())
            .collect();
        let mut rows = Vec::with_capacity(items.len() + 8);
        let mut row_of_item = Vec::with_capacity(items.len());
        for group in group_by_day(&dates, today) {
            rows.push(Row::Day(group.bucket));
            for index in group.start..group.start + group.len {
                row_of_item.push(rows.len());
                rows.push(Row::Item(index));
            }
        }
        Rows { rows, row_of_item }
    }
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
            app: None,
            first_copied_at: at,
            last_copied_at: at,
            uses: 1,
        }
    }

    #[test]
    fn each_day_gets_a_header_before_its_items() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        let rows = Rows::new(&[item(14), item(14), item(10)], today);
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
    fn an_empty_history_has_no_rows() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        assert_eq!(Rows::new(&[], today).rows, vec![]);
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
    fn an_empty_selection_ignores_the_arrows() {
        let mut selection = Selection::new(0);
        selection.next();
        selection.previous();
        selection.select(0);
        assert_eq!(selection.index(), None);
    }
}
