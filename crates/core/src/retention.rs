//! La Rétention : quels Éléments supprimer parce qu'ils sont trop anciens ou que
//! l'Historique dépasse sa taille maximale. Les Éléments sensibles ne vivent que 24 h.
//! Les Épingles et les Collections en sont exemptées.

use crate::{ItemId, Timestamp};

const DAY_MS: i64 = 24 * 60 * 60 * 1_000;

/// Âge maximal d'un Élément sensible, quelle que soit la durée choisie (ADR 0004).
pub const SENSITIVE_MAX_AGE_MS: i64 = DAY_MS;

/// Durée de conservation choisie par l'utilisateur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RetentionPeriod {
    OneDay,
    OneWeek,
    #[default]
    OneMonth,
    Unlimited,
}

impl RetentionPeriod {
    /// Toutes les durées, de la plus courte à la plus longue (pour les Réglages).
    pub const ALL: [RetentionPeriod; 4] = [
        RetentionPeriod::OneDay,
        RetentionPeriod::OneWeek,
        RetentionPeriod::OneMonth,
        RetentionPeriod::Unlimited,
    ];

    /// Âge maximal, en millisecondes ; `None` pour une durée illimitée.
    /// Un mois compte 30 jours.
    pub fn max_age_ms(self) -> Option<i64> {
        match self {
            RetentionPeriod::OneDay => Some(DAY_MS),
            RetentionPeriod::OneWeek => Some(7 * DAY_MS),
            RetentionPeriod::OneMonth => Some(30 * DAY_MS),
            RetentionPeriod::Unlimited => None,
        }
    }

    /// Clé stable, pour enregistrer la préférence.
    pub fn key(self) -> &'static str {
        match self {
            RetentionPeriod::OneDay => "day",
            RetentionPeriod::OneWeek => "week",
            RetentionPeriod::OneMonth => "month",
            RetentionPeriod::Unlimited => "unlimited",
        }
    }

    /// La durée enregistrée sous `key`, si elle est connue.
    pub fn from_key(key: &str) -> Option<RetentionPeriod> {
        RetentionPeriod::ALL
            .into_iter()
            .find(|period| period.key() == key)
    }
}

/// Réglages de la Rétention : durée et taille maximale de l'Historique.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionPolicy {
    pub period: RetentionPeriod,
    /// Taille totale maximale, en octets.
    pub size_cap: u64,
}

impl RetentionPolicy {
    /// Plafond par défaut : 2 Go (base 1 000, comme les tailles affichées).
    pub const DEFAULT_SIZE_CAP: u64 = 2_000_000_000;
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        RetentionPolicy {
            period: RetentionPeriod::default(),
            size_cap: RetentionPolicy::DEFAULT_SIZE_CAP,
        }
    }
}

/// Ce qui met un Élément à l'abri de la Rétention et de « Effacer l'historique ».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Exemption {
    pub pinned: bool,
    pub in_collection: bool,
}

impl Exemption {
    /// Vrai si l'Élément ne doit jamais être supprimé automatiquement.
    pub fn is_exempt(self) -> bool {
        self.pinned || self.in_collection
    }
}

/// Ce que la Rétention doit savoir d'un Élément.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionCandidate {
    pub id: ItemId,
    /// Dernière copie : l'âge d'un Élément se compte depuis elle.
    pub last_copied_at: Timestamp,
    /// Taille totale de l'Élément, binaires compris, en octets.
    pub size: u64,
    pub exemption: Exemption,
    /// Élément sensible : 24 h au plus, même si la durée choisie est plus longue.
    pub sensitive: bool,
}

/// Les Éléments à supprimer à l'instant `now` : d'abord ceux strictement plus anciens
/// que la durée (24 h au plus pour un Élément sensible), puis, tant que la taille
/// totale dépasse le plafond, les plus anciens des restants. Les Éléments exemptés
/// comptent dans la taille totale mais ne sont jamais supprimés.
pub fn items_to_delete(
    candidates: &[RetentionCandidate],
    policy: RetentionPolicy,
    now: Timestamp,
) -> Vec<ItemId> {
    let max_age = policy.period.max_age_ms();
    let sensitive_max_age = Some(max_age.map_or(SENSITIVE_MAX_AGE_MS, |max_age| {
        max_age.min(SENSITIVE_MAX_AGE_MS)
    }));
    let mut doomed = Vec::new();
    let mut kept: Vec<&RetentionCandidate> = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let max_age = if candidate.sensitive {
            sensitive_max_age
        } else {
            max_age
        };
        let too_old = max_age
            .is_some_and(|max_age| candidate.last_copied_at.0 < now.0.saturating_sub(max_age));
        if too_old && !candidate.exemption.is_exempt() {
            doomed.push(candidate.id);
        } else {
            kept.push(candidate);
        }
    }

    let mut total: u64 = kept.iter().map(|candidate| candidate.size).sum();
    if total > policy.size_cap {
        kept.retain(|candidate| !candidate.exemption.is_exempt());
        kept.sort_by_key(|candidate| (candidate.last_copied_at, candidate.id.0));
        for candidate in kept {
            if total <= policy.size_cap {
                break;
            }
            total -= candidate.size;
            doomed.push(candidate.id);
        }
    }
    doomed
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Timestamp = Timestamp(1_000 * DAY_MS);
    const PINNED: Exemption = Exemption {
        pinned: true,
        in_collection: false,
    };
    const IN_COLLECTION: Exemption = Exemption {
        pinned: false,
        in_collection: true,
    };

    fn candidate(id: i64, days_ago: i64, size: u64, exemption: Exemption) -> RetentionCandidate {
        RetentionCandidate {
            id: ItemId(id),
            last_copied_at: Timestamp(NOW.0 - days_ago * DAY_MS),
            size,
            exemption,
            sensitive: false,
        }
    }

    fn sensitive(id: i64, hours_ago: i64, exemption: Exemption) -> RetentionCandidate {
        RetentionCandidate {
            id: ItemId(id),
            last_copied_at: Timestamp(NOW.0 - hours_ago * DAY_MS / 24),
            size: 10,
            exemption,
            sensitive: true,
        }
    }

    fn policy(period: RetentionPeriod, size_cap: u64) -> RetentionPolicy {
        RetentionPolicy { period, size_cap }
    }

    fn ids(ids: &[i64]) -> Vec<ItemId> {
        ids.iter().copied().map(ItemId).collect()
    }

    #[test]
    fn defaults_are_one_month_and_two_gigabytes() {
        assert_eq!(
            RetentionPolicy::default(),
            policy(RetentionPeriod::OneMonth, 2_000_000_000)
        );
    }

    #[test]
    fn periods_have_their_length() {
        assert_eq!(RetentionPeriod::OneDay.max_age_ms(), Some(DAY_MS));
        assert_eq!(RetentionPeriod::OneWeek.max_age_ms(), Some(7 * DAY_MS));
        assert_eq!(RetentionPeriod::OneMonth.max_age_ms(), Some(30 * DAY_MS));
        assert_eq!(RetentionPeriod::Unlimited.max_age_ms(), None);
    }

    #[test]
    fn period_keys_round_trip() {
        for period in RetentionPeriod::ALL {
            assert_eq!(RetentionPeriod::from_key(period.key()), Some(period));
        }
        assert_eq!(RetentionPeriod::from_key("year"), None);
    }

    #[test]
    fn exemption_covers_pins_and_collections() {
        assert!(!Exemption::default().is_exempt());
        assert!(PINNED.is_exempt());
        assert!(IN_COLLECTION.is_exempt());
    }

    #[test]
    fn an_item_older_than_a_month_is_deleted_but_a_pinned_one_stays() {
        // Scénario 8.
        let items = [
            candidate(1, 31, 10, Exemption::default()),
            candidate(2, 180, 10, PINNED),
            candidate(3, 180, 10, IN_COLLECTION),
            candidate(4, 2, 10, Exemption::default()),
        ];
        let doomed = items_to_delete(&items, RetentionPolicy::default(), NOW);
        assert_eq!(doomed, ids(&[1]));
    }

    #[test]
    fn a_sensitive_item_older_than_a_day_is_deleted_unless_pinned() {
        // Scénario 4.
        let items = [
            sensitive(1, 25, Exemption::default()),
            sensitive(2, 25, PINNED),
            sensitive(3, 25, IN_COLLECTION),
            sensitive(4, 23, Exemption::default()),
            candidate(5, 2, 10, Exemption::default()),
        ];
        for period in RetentionPeriod::ALL {
            let doomed = items_to_delete(&items, policy(period, u64::MAX), NOW);
            let expected: &[i64] = if period == RetentionPeriod::OneDay {
                &[1, 5]
            } else {
                &[1]
            };
            assert_eq!(doomed, ids(expected), "{period:?}");
        }
    }

    #[test]
    fn a_sensitive_item_exactly_a_day_old_is_kept() {
        let at_limit = sensitive(1, 24, Exemption::default());
        let just_over = RetentionCandidate {
            id: ItemId(2),
            last_copied_at: Timestamp(at_limit.last_copied_at.0 - 1),
            ..at_limit
        };
        let doomed = items_to_delete(&[at_limit, just_over], RetentionPolicy::default(), NOW);
        assert_eq!(doomed, ids(&[2]));
    }

    #[test]
    fn an_item_exactly_at_the_limit_is_kept() {
        let at_limit = candidate(1, 1, 10, Exemption::default());
        let just_over = RetentionCandidate {
            id: ItemId(2),
            last_copied_at: Timestamp(at_limit.last_copied_at.0 - 1),
            ..at_limit
        };
        let doomed = items_to_delete(
            &[at_limit, just_over],
            policy(RetentionPeriod::OneDay, u64::MAX),
            NOW,
        );
        assert_eq!(doomed, ids(&[2]));
    }

    #[test]
    fn each_period_deletes_what_is_older() {
        let items = [
            candidate(1, 0, 1, Exemption::default()),
            candidate(2, 3, 1, Exemption::default()),
            candidate(3, 10, 1, Exemption::default()),
            candidate(4, 400, 1, Exemption::default()),
        ];
        let doomed = |period| items_to_delete(&items, policy(period, u64::MAX), NOW);
        assert_eq!(doomed(RetentionPeriod::OneDay), ids(&[2, 3, 4]));
        assert_eq!(doomed(RetentionPeriod::OneWeek), ids(&[3, 4]));
        assert_eq!(doomed(RetentionPeriod::OneMonth), ids(&[4]));
        assert_eq!(doomed(RetentionPeriod::Unlimited), ids(&[]));
    }

    #[test]
    fn over_the_cap_the_oldest_go_until_it_fits() {
        let items = [
            candidate(1, 0, 40, Exemption::default()),
            candidate(2, 1, 40, Exemption::default()),
            candidate(3, 2, 40, Exemption::default()),
            candidate(4, 3, 40, Exemption::default()),
        ];
        let doomed = items_to_delete(&items, policy(RetentionPeriod::Unlimited, 100), NOW);
        assert_eq!(doomed, ids(&[4, 3]));
    }

    #[test]
    fn under_or_at_the_cap_nothing_goes() {
        let items = [
            candidate(1, 0, 50, Exemption::default()),
            candidate(2, 1, 50, Exemption::default()),
        ];
        let doomed = items_to_delete(&items, policy(RetentionPeriod::Unlimited, 100), NOW);
        assert!(doomed.is_empty());
    }

    #[test]
    fn exempt_items_count_toward_the_cap_but_are_never_deleted() {
        let items = [
            candidate(1, 0, 30, Exemption::default()),
            candidate(2, 5, 60, PINNED),
            candidate(3, 4, 30, Exemption::default()),
            candidate(4, 9, 60, IN_COLLECTION),
        ];
        // 180 octets pour un plafond de 100 : les deux non exemptés partent, et le
        // total (120) reste au-dessus, faute d'autre candidat.
        let doomed = items_to_delete(&items, policy(RetentionPeriod::Unlimited, 100), NOW);
        assert_eq!(doomed, ids(&[3, 1]));
    }

    #[test]
    fn the_cap_applies_after_the_age_limit() {
        let items = [
            candidate(1, 0, 60, Exemption::default()),
            candidate(2, 1, 60, Exemption::default()),
            candidate(3, 40, 500, Exemption::default()),
        ];
        // L'Élément trop vieux part par l'âge ; il reste 120 octets pour 100 : le plus
        // ancien des restants part aussi.
        let doomed = items_to_delete(&items, policy(RetentionPeriod::OneMonth, 100), NOW);
        assert_eq!(doomed, ids(&[3, 2]));
    }
}
