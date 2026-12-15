//! Mise en forme des dates, des tailles, des images et des fichiers dans la langue de
//! l'interface.

use std::path::Path;

use chrono::{Datelike, NaiveDate, NaiveTime, Timelike};
use pasty_core::{DayBucket, SizeUnit, Timestamp, day_bucket, human_size};

use crate::i18n::Catalog;

/// En-tête d'un groupe de jour : « Aujourd'hui », « Hier », « Lundi 7 décembre »
/// (avec l'année si ce n'est pas l'année en cours).
pub fn day_header(bucket: DayBucket, today: NaiveDate, catalog: &Catalog) -> String {
    match bucket {
        DayBucket::Today => catalog.t("day.today").to_owned(),
        DayBucket::Yesterday => catalog.t("day.yesterday").to_owned(),
        DayBucket::Earlier(date) => {
            let key = if date.year() == today.year() {
                "date.day_header"
            } else {
                "date.day_header_year"
            };
            capitalize(&fill(catalog.t(key), &date_parts(date, catalog)))
        }
    }
}

/// Moment d'une copie : « Aujourd'hui à 14:32 », « 7 décembre 2026 à 14:32 ».
pub fn copied_at(at: Timestamp, today: NaiveDate, catalog: &Catalog) -> String {
    let date = at.local_date();
    let day = match day_bucket(date, today) {
        DayBucket::Today => catalog.t("day.today").to_owned(),
        DayBucket::Yesterday => catalog.t("day.yesterday").to_owned(),
        DayBucket::Earlier(date) => fill(catalog.t("date.full"), &date_parts(date, catalog)),
    };
    fill(
        catalog.t("date.at"),
        &[("date", day), ("time", time(at.local_time(), catalog))],
    )
}

/// Heure de la journée, sur 12 ou 24 heures selon la langue.
pub fn time(time: NaiveTime, catalog: &Catalog) -> String {
    if catalog.t("time.clock") == "12h" {
        let (pm, hour) = time.hour12();
        let suffix = if pm { "PM" } else { "AM" };
        format!("{hour}:{:02} {suffix}", time.minute())
    } else {
        format!("{:02}:{:02}", time.hour(), time.minute())
    }
}

/// Taille lisible : « 42 octets », « 1,2 Ko », « 1.2 KB ».
pub fn size(bytes: u64, catalog: &Catalog) -> String {
    let (value, unit) = human_size(bytes);
    let key = match unit {
        SizeUnit::Bytes if bytes == 1 => "size.byte",
        SizeUnit::Bytes => "size.bytes",
        SizeUnit::Kilobytes => "size.kb",
        SizeUnit::Megabytes => "size.mb",
        SizeUnit::Gigabytes => "size.gb",
    };
    let number = if value.fract() == 0. {
        format!("{value:.0}")
    } else {
        format!("{value:.1}").replace('.', catalog.t("number.decimal"))
    };
    fill(catalog.t(key), &[("n", number)])
}

/// Nombre de résultats d'une recherche : « 1 résultat », « 12 résultats ».
pub fn results(count: usize, catalog: &Catalog) -> String {
    let key = if count == 1 {
        "search.result"
    } else {
        "search.results"
    };
    fill(catalog.t(key), &[("n", count.to_string())])
}

/// Libellé d'une image : « Image 1280 × 720 », ou « Image » si ses dimensions sont
/// inconnues.
pub fn image_label(width: u32, height: u32, catalog: &Catalog) -> String {
    if width == 0 || height == 0 {
        return catalog.t("panel.image").to_owned();
    }
    fill(
        catalog.t("panel.image_size"),
        &[("width", width.to_string()), ("height", height.to_string())],
    )
}

/// Dimensions seules : « 1280 × 720 ».
pub fn dimensions(width: u32, height: u32) -> String {
    format!("{width} × {height}")
}

/// Nom affiché d'un fichier : son dernier composant, ou le chemin entier (« / »).
pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
        .into_owned()
}

/// Libellé de fichiers copiés : « rapport.pdf », « rapport.pdf et 2 autres ».
pub fn files_label(paths: &[&Path], catalog: &Catalog) -> String {
    let Some(first) = paths.first() else {
        return String::new();
    };
    let name = file_name(first);
    match paths.len() - 1 {
        0 => name,
        1 => fill(catalog.t("panel.files_one_more"), &[("name", name)]),
        more => fill(
            catalog.t("panel.files_more"),
            &[("name", name), ("n", more.to_string())],
        ),
    }
}

/// Fin d'une liste de fichiers coupée : « et 3 autres ».
pub fn more_files(hidden: usize, catalog: &Catalog) -> String {
    let key = if hidden == 1 {
        "panel.more_files_one"
    } else {
        "panel.more_files"
    };
    fill(catalog.t(key), &[("n", hidden.to_string())])
}

fn date_parts(date: NaiveDate, catalog: &Catalog) -> [(&'static str, String); 4] {
    let weekday = date.weekday().number_from_monday();
    [
        (
            "weekday",
            catalog.t(&format!("weekday.{weekday}")).to_owned(),
        ),
        (
            "month",
            catalog.t(&format!("month.{}", date.month())).to_owned(),
        ),
        ("day", date.day().to_string()),
        ("year", date.year().to_string()),
    ]
}

/// Le libellé `key` où `{name}` devient le nom d'une Collection (« Créer « … » »).
pub fn with_collection_name(key: &str, name: &str, catalog: &Catalog) -> String {
    fill(catalog.t(key), &[("name", name.to_owned())])
}

/// Le libellé `key` où chaque `{nom}` devient sa valeur.
pub fn filled(key: &str, values: &[(&str, String)], catalog: &Catalog) -> String {
    fill(catalog.t(key), values)
}

/// Remplace chaque `{nom}` du modèle par sa valeur.
fn fill(template: &str, values: &[(&str, String)]) -> String {
    values
        .iter()
        .fold(template.to_owned(), |text, (name, value)| {
            text.replace(&format!("{{{name}}}"), value)
        })
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pasty_core::Language;

    fn fr() -> Catalog {
        Catalog::load(Language::Fr)
    }

    fn en() -> Catalog {
        Catalog::load(Language::En)
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn images_are_labelled_with_their_dimensions_when_known() {
        assert_eq!(image_label(1_280, 720, &fr()), "Image 1280 × 720");
        assert_eq!(image_label(0, 0, &en()), "Image");
        assert_eq!(dimensions(16, 9), "16 × 9");
    }

    #[test]
    fn files_are_labelled_by_the_first_name_and_a_count() {
        let a = Path::new("/Users/x/rapport.pdf");
        let b = Path::new("/Users/x/notes.txt");
        let c = Path::new("/");
        assert_eq!(files_label(&[a], &fr()), "rapport.pdf");
        assert_eq!(files_label(&[a, b], &fr()), "rapport.pdf et 1 autre");
        assert_eq!(files_label(&[a, b, c], &fr()), "rapport.pdf et 2 autres");
        assert_eq!(files_label(&[a, b, c], &en()), "rapport.pdf and 2 more");
        assert_eq!(files_label(&[], &en()), "");
        assert_eq!(file_name(c), "/");
        assert_eq!(more_files(1, &fr()), "et 1 autre");
        assert_eq!(more_files(3, &en()), "and 3 more");
    }

    #[test]
    fn day_headers_name_today_yesterday_then_the_date() {
        let today = d(2026, 12, 14);
        assert_eq!(day_header(DayBucket::Today, today, &fr()), "Aujourd'hui");
        assert_eq!(day_header(DayBucket::Yesterday, today, &fr()), "Hier");
        assert_eq!(day_header(DayBucket::Yesterday, today, &en()), "Yesterday");
        let monday = DayBucket::Earlier(d(2026, 12, 7));
        assert_eq!(day_header(monday, today, &fr()), "Lundi 7 décembre");
        assert_eq!(day_header(monday, today, &en()), "Monday, December 7");
    }

    #[test]
    fn day_headers_of_another_year_show_the_year() {
        let today = d(2027, 1, 5);
        let earlier = DayBucket::Earlier(d(2026, 12, 7));
        assert_eq!(day_header(earlier, today, &fr()), "Lundi 7 décembre 2026");
        assert_eq!(
            day_header(earlier, today, &en()),
            "Monday, December 7, 2026"
        );
    }

    #[test]
    fn copy_moments_read_naturally() {
        let today = d(2026, 12, 14);
        let at = |day, h, m| {
            Timestamp::from_local(d(2026, 12, day), NaiveTime::from_hms_opt(h, m, 0).unwrap())
                .unwrap()
        };
        assert_eq!(
            copied_at(at(14, 14, 32), today, &fr()),
            "Aujourd'hui à 14:32"
        );
        assert_eq!(copied_at(at(14, 14, 32), today, &en()), "Today at 2:32 PM");
        assert_eq!(copied_at(at(13, 9, 5), today, &fr()), "Hier à 09:05");
        assert_eq!(
            copied_at(at(7, 0, 15), today, &en()),
            "December 7, 2026 at 12:15 AM"
        );
        assert_eq!(
            copied_at(at(7, 0, 15), today, &fr()),
            "7 décembre 2026 à 00:15"
        );
    }

    #[test]
    fn result_counts_agree_with_their_number() {
        let fr = Catalog::load(pasty_core::Language::Fr);
        assert_eq!(results(1, &fr), "1 résultat");
        assert_eq!(results(12, &fr), "12 résultats");
        let en = Catalog::load(pasty_core::Language::En);
        assert_eq!(results(1, &en), "1 result");
        assert_eq!(results(3, &en), "3 results");
    }

    #[test]
    fn sizes_use_the_language_units_and_decimal_mark() {
        assert_eq!(size(1, &fr()), "1 octet");
        assert_eq!(size(42, &fr()), "42 octets");
        assert_eq!(size(42, &en()), "42 bytes");
        assert_eq!(size(1_200, &fr()), "1,2 Ko");
        assert_eq!(size(1_200, &en()), "1.2 KB");
        assert_eq!(size(3_000_000, &fr()), "3 Mo");
    }
}
