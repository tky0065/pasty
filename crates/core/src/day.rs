//! Regroupement de l'Historique par jour : Aujourd'hui, Hier, puis une date.

use chrono::{Days, NaiveDate};

/// Jour sous lequel un Élément est rangé dans le Panneau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayBucket {
    Today,
    Yesterday,
    Earlier(NaiveDate),
}

/// Range un jour par rapport à aujourd'hui. Un jour futur (horloge déréglée) compte
/// comme aujourd'hui.
pub fn day_bucket(date: NaiveDate, today: NaiveDate) -> DayBucket {
    if date >= today {
        DayBucket::Today
    } else if today.checked_sub_days(Days::new(1)) == Some(date) {
        DayBucket::Yesterday
    } else {
        DayBucket::Earlier(date)
    }
}

/// Une suite d'Éléments consécutifs du même jour : `dates[start..start + len]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayGroup {
    pub bucket: DayBucket,
    pub start: usize,
    pub len: usize,
}

/// Découpe des dates déjà triées (du plus récent au plus ancien) en groupes par jour.
pub fn group_by_day(dates: &[NaiveDate], today: NaiveDate) -> Vec<DayGroup> {
    let mut groups: Vec<DayGroup> = Vec::new();
    for (index, &date) in dates.iter().enumerate() {
        let bucket = day_bucket(date, today);
        match groups.last_mut() {
            Some(group) if group.bucket == bucket => group.len += 1,
            _ => groups.push(DayGroup {
                bucket,
                start: index,
                len: 1,
            }),
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }

    #[test]
    fn buckets_are_today_yesterday_then_the_date() {
        assert_eq!(day_bucket(d(14), d(14)), DayBucket::Today);
        assert_eq!(day_bucket(d(13), d(14)), DayBucket::Yesterday);
        assert_eq!(day_bucket(d(12), d(14)), DayBucket::Earlier(d(12)));
        assert_eq!(day_bucket(d(15), d(14)), DayBucket::Today);
    }

    #[test]
    fn yesterday_crosses_month_and_year_boundaries() {
        let new_year = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        let eve = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        assert_eq!(day_bucket(eve, new_year), DayBucket::Yesterday);
    }

    #[test]
    fn consecutive_items_of_the_same_day_share_a_group() {
        let groups = group_by_day(&[d(14), d(14), d(13), d(10), d(10), d(9)], d(14));
        assert_eq!(
            groups,
            vec![
                DayGroup {
                    bucket: DayBucket::Today,
                    start: 0,
                    len: 2
                },
                DayGroup {
                    bucket: DayBucket::Yesterday,
                    start: 2,
                    len: 1
                },
                DayGroup {
                    bucket: DayBucket::Earlier(d(10)),
                    start: 3,
                    len: 2
                },
                DayGroup {
                    bucket: DayBucket::Earlier(d(9)),
                    start: 5,
                    len: 1
                },
            ]
        );
    }

    #[test]
    fn empty_history_has_no_group() {
        assert!(group_by_day(&[], d(14)).is_empty());
    }

    #[test]
    fn copies_one_minute_apart_across_midnight_land_in_two_groups() {
        use crate::Timestamp;
        use chrono::NaiveTime;
        let late =
            Timestamp::from_local(d(13), NaiveTime::from_hms_opt(23, 59, 0).unwrap()).unwrap();
        let early =
            Timestamp::from_local(d(14), NaiveTime::from_hms_opt(0, 1, 0).unwrap()).unwrap();
        let groups = group_by_day(&[early.local_date(), late.local_date()], d(14));
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[1].bucket, DayBucket::Yesterday);
    }
}
