//! L'Élément : une chose copiée, avec son App source, ses dates et ses Utilisations.

use std::{
    borrow::Cow,
    path::{Path, PathBuf},
};

use chrono::{DateTime, Local, NaiveDate, NaiveTime};

use crate::{collection::CollectionId, kind::ItemKind};

/// Instant, en millisecondes depuis l'époque Unix (UTC).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(pub i64);

impl Timestamp {
    /// L'instant présent.
    pub fn now() -> Timestamp {
        Timestamp(Local::now().timestamp_millis())
    }

    /// Instant à une date et une heure locales données ; `None` si cette heure n'existe
    /// pas (passage à l'heure d'été).
    pub fn from_local(date: NaiveDate, time: NaiveTime) -> Option<Timestamp> {
        let local = date.and_time(time).and_local_timezone(Local).earliest()?;
        Some(Timestamp(local.timestamp_millis()))
    }

    fn to_local(self) -> DateTime<Local> {
        DateTime::from_timestamp_millis(self.0)
            .unwrap_or_default()
            .with_timezone(&Local)
    }

    /// Jour, dans le fuseau horaire de la machine.
    pub fn local_date(self) -> NaiveDate {
        self.to_local().date_naive()
    }

    /// Heure, dans le fuseau horaire de la machine.
    pub fn local_time(self) -> NaiveTime {
        self.to_local().time()
    }
}

/// L'application au premier plan au moment de la copie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppSource {
    /// Identifiant de bundle (`com.apple.Safari`), s'il est connu.
    pub bundle_id: Option<String>,
    /// Nom affiché (« Safari »).
    pub name: String,
}

/// Identifiant d'un Élément dans l'Historique.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ItemId(pub i64);

/// Fichiers d'une image gardée par pasty, dans le dossier des binaires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageFiles {
    /// L'image telle que copiée.
    pub content: PathBuf,
    /// Taille de l'image copiée, en octets.
    pub byte_size: u64,
    /// Vignette PNG, si l'image a pu être décodée.
    pub thumbnail: Option<PathBuf>,
    /// Dimensions en pixels ; zéro si l'image n'a pas pu être décodée.
    pub width: u32,
    pub height: u32,
    /// Texte lu dans l'image sur la machine (Vision), pour la recherche ; vide tant
    /// qu'elle n'a pas été lue, ou si elle ne contient pas de texte.
    pub recognized_text: String,
}

/// Une chose copiée par l'utilisateur : du texte, une image ou des fichiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: ItemId,
    pub kind: ItemKind,
    /// Le texte copié, ou seulement son début quand l'Historique est lu pour
    /// l'affichage (voir [`Item::is_excerpt`]). Pour des fichiers, leurs chemins, un par
    /// ligne ([`Item::file_paths`]) ; pour une image, son éventuelle adresse.
    pub text: String,
    /// Les fichiers de l'image, pour un Élément de type image.
    pub image: Option<ImageFiles>,
    /// Taille du contenu complet, en octets (UTF-8).
    pub byte_size: u64,
    /// Taille des autres Représentations d'un texte (RTF, HTML…), en octets.
    pub extra_size: u64,
    pub app: Option<AppSource>,
    /// Première copie de ce contenu.
    pub first_copied_at: Timestamp,
    /// Dernière copie : c'est elle qui place l'Élément dans l'Historique.
    pub last_copied_at: Timestamp,
    /// Nombre de fois que ce contenu a été copié.
    pub uses: u32,
    /// Élément sensible : signalé confidentiel par macOS ou l'app source (ADR 0004).
    /// Masqué dans le Panneau, exclu de la recherche, Rétention de 24 h.
    pub sensitive: bool,
    /// Épingle : l'Élément reste en tête du Panneau et échappe à la Rétention.
    pub pinned: bool,
    /// La Collection où l'utilisateur l'a rangé, s'il l'a fait : il échappe alors à la
    /// Rétention.
    pub collection: Option<CollectionId>,
}

impl Item {
    /// Taille du texte et de ses autres Représentations, en octets.
    pub fn total_size(&self) -> u64 {
        self.byte_size.saturating_add(self.extra_size)
    }

    /// Vrai si `text` n'est que le début du contenu.
    pub fn is_excerpt(&self) -> bool {
        (self.text.len() as u64) < self.byte_size
    }

    /// Les fichiers référencés, pour un Élément de type fichier.
    pub fn file_paths(&self) -> Vec<&Path> {
        if self.kind != ItemKind::File {
            return Vec::new();
        }
        self.text.lines().map(Path::new).collect()
    }

    /// L'Élément après une nouvelle copie d'un contenu identique : il remonte (dernière
    /// copie = `now`), ses Utilisations augmentent, et l'App source devient celle de
    /// cette copie quand elle est connue. Il devient sensible si cette copie l'est, et
    /// ne cesse jamais de l'être.
    pub fn recopied(self, app: Option<AppSource>, sensitive: bool, now: Timestamp) -> Item {
        Item {
            app: app.or(self.app),
            last_copied_at: now,
            uses: self.uses.saturating_add(1),
            sensitive: self.sensitive || sensitive,
            ..self
        }
    }

    /// Le texte que la recherche plein texte peut lire : celui de l'Élément, suivi pour
    /// une image du texte lu dedans. Aucun pour un Élément sensible, qu'on ne doit pas
    /// retrouver en tapant une partie du secret.
    pub fn searchable_text(&self) -> Option<Cow<'_, str>> {
        if self.sensitive {
            return None;
        }
        let recognized = self
            .image
            .as_ref()
            .map_or("", |image| image.recognized_text.as_str());
        Some(match (self.text.is_empty(), recognized.is_empty()) {
            (_, true) => Cow::Borrowed(self.text.as_str()),
            (true, false) => Cow::Borrowed(recognized),
            (false, false) => Cow::Owned(format!("{}\n{recognized}", self.text)),
        })
    }
}

/// Types du presse-papiers par lesquels macOS ou l'app source signalent une copie
/// confidentielle (convention nspasteboard.org) : 1Password, Trousseau, codes à usage
/// unique…
pub const SENSITIVE_MARKERS: [&str; 2] = [CONCEALED_MARKER, "org.nspasteboard.TransientType"];

/// Marqueur d'un contenu confidentiel, que pasty remet en recollant un Élément sensible.
pub const CONCEALED_MARKER: &str = "org.nspasteboard.ConcealedType";

/// Vrai si une copie portant ces types doit devenir un Élément sensible.
pub fn is_sensitive_marker<S: AsRef<str>>(types: &[S]) -> bool {
    types
        .iter()
        .any(|kind| SENSITIVE_MARKERS.contains(&kind.as_ref()))
}

/// Empreinte d'un texte, stable d'une version à l'autre (FNV-1a 64 bits), pour retrouver
/// vite un contenu identique. Deux textes différents peuvent partager une empreinte :
/// la comparaison finale se fait toujours sur le texte.
pub fn fingerprint(text: &str) -> i64 {
    fingerprint_bytes(text.as_bytes())
}

/// Empreinte d'octets quelconques (une image), avec le même algorithme que
/// [`fingerprint`].
pub fn fingerprint_bytes(bytes: &[u8]) -> i64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let hash = bytes.iter().fold(OFFSET, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(PRIME)
    });
    hash as i64
}

/// Texte d'un Élément de type fichier : les chemins, un par ligne.
pub fn join_paths(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|path| path.to_string_lossy())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Vrai si ce texte mérite une Capture : un presse-papiers vidé n'est pas un Élément.
pub fn is_capturable(text: &str) -> bool {
    !text.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(uses: u32) -> Item {
        Item {
            id: ItemId(1),
            kind: ItemKind::Text,
            text: "bonjour".into(),
            image: None,
            byte_size: 7,
            extra_size: 0,
            collection: None,
            app: Some(AppSource {
                bundle_id: Some("com.apple.Safari".into()),
                name: "Safari".into(),
            }),
            first_copied_at: Timestamp(1_000),
            last_copied_at: Timestamp(2_000),
            uses,
            sensitive: false,
            pinned: false,
        }
    }

    #[test]
    fn fingerprint_is_stable_and_tells_texts_apart() {
        // Valeur de référence FNV-1a 64 de « a ».
        assert_eq!(fingerprint("a") as u64, 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fingerprint("bonjour"), fingerprint("bonjour"));
        assert_ne!(fingerprint("bonjour"), fingerprint("Bonjour"));
        assert_ne!(fingerprint("bonjour"), fingerprint("bonjour "));
    }

    #[test]
    fn byte_fingerprints_match_text_fingerprints() {
        assert_eq!(fingerprint_bytes(b"bonjour"), fingerprint("bonjour"));
        assert_ne!(fingerprint_bytes(&[0, 1]), fingerprint_bytes(&[1, 0]));
    }

    #[test]
    fn file_items_list_their_paths_one_per_line() {
        let paths = [
            PathBuf::from("/tmp/a b.pdf"),
            PathBuf::from("/Users/x/vidéo.mov"),
        ];
        let mut it = item(1);
        it.text = join_paths(&paths);
        assert!(it.file_paths().is_empty());
        it.kind = ItemKind::File;
        assert_eq!(
            it.file_paths(),
            vec![paths[0].as_path(), paths[1].as_path()]
        );
    }

    #[test]
    fn recopying_moves_the_item_up_and_counts_a_use() {
        let notes = AppSource {
            bundle_id: Some("com.apple.Notes".into()),
            name: "Notes".into(),
        };
        let again = item(1).recopied(Some(notes.clone()), false, Timestamp(9_000));
        assert_eq!(again.uses, 2);
        assert_eq!(again.last_copied_at, Timestamp(9_000));
        assert_eq!(again.first_copied_at, Timestamp(1_000));
        assert_eq!(again.app, Some(notes));
        assert_eq!(again.id, ItemId(1));
    }

    #[test]
    fn recopying_from_an_unknown_app_keeps_the_known_app_source() {
        let again = item(1).recopied(None, false, Timestamp(9_000));
        assert_eq!(again.app.unwrap().name, "Safari");
    }

    #[test]
    fn uses_never_overflow() {
        assert_eq!(
            item(u32::MAX).recopied(None, false, Timestamp(3)).uses,
            u32::MAX
        );
    }

    #[test]
    fn concealed_or_transient_copies_are_sensitive() {
        assert!(is_sensitive_marker(&[
            "public.utf8-plain-text",
            "org.nspasteboard.ConcealedType",
        ]));
        assert!(is_sensitive_marker(&["org.nspasteboard.TransientType"]));
        assert!(!is_sensitive_marker(&[
            "public.utf8-plain-text",
            "org.nspasteboard.AutoGeneratedType",
        ]));
        assert!(!is_sensitive_marker::<&str>(&[]));
    }

    #[test]
    fn a_recopy_makes_an_item_sensitive_and_it_stays_so() {
        let sensitive = item(1).recopied(None, true, Timestamp(9_000));
        assert!(sensitive.sensitive);
        assert!(sensitive.recopied(None, false, Timestamp(9_500)).sensitive);
        assert!(!item(1).recopied(None, false, Timestamp(9_000)).sensitive);
    }

    #[test]
    fn sensitive_items_are_not_searchable() {
        let mut it = item(1);
        assert_eq!(it.searchable_text().as_deref(), Some("bonjour"));
        it.sensitive = true;
        assert_eq!(it.searchable_text(), None);
    }

    fn image(text: &str, recognized: &str) -> Item {
        let mut it = item(1);
        it.kind = ItemKind::Image;
        it.text = text.into();
        it.image = Some(ImageFiles {
            content: PathBuf::from("/tmp/1.bin"),
            byte_size: 10,
            thumbnail: None,
            width: 0,
            height: 0,
            recognized_text: recognized.into(),
        });
        it
    }

    #[test]
    fn the_text_read_in_an_image_is_searchable() {
        assert_eq!(
            image("", "Facture n° 118").searchable_text().as_deref(),
            Some("Facture n° 118")
        );
        assert_eq!(
            image("https://exemple.fr/f.png", "Facture")
                .searchable_text()
                .as_deref(),
            Some("https://exemple.fr/f.png\nFacture")
        );
        assert_eq!(
            image("https://exemple.fr/f.png", "")
                .searchable_text()
                .as_deref(),
            Some("https://exemple.fr/f.png")
        );
    }

    #[test]
    fn the_text_read_in_a_sensitive_image_is_never_searchable() {
        let mut it = image("", "Code 123456");
        it.sensitive = true;
        assert_eq!(it.searchable_text(), None);
    }

    #[test]
    fn empty_text_is_not_captured_but_whitespace_is() {
        assert!(!is_capturable(""));
        assert!(is_capturable(" "));
        assert!(is_capturable("x"));
    }

    #[test]
    fn an_item_shorter_than_its_size_is_an_excerpt() {
        let mut it = item(1);
        assert!(!it.is_excerpt());
        it.byte_size = 1_000;
        assert!(it.is_excerpt());
    }

    #[test]
    fn local_date_and_time_round_trip() {
        let date = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        let time = NaiveTime::from_hms_opt(23, 59, 0).unwrap();
        let ts = Timestamp::from_local(date, time).unwrap();
        assert_eq!(ts.local_date(), date);
        assert_eq!(ts.local_time(), time);
    }
}
