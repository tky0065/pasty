//! Choix de la langue de l'interface à partir de la locale du système.

/// Langue de l'interface de pasty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    /// Anglais, langue par défaut.
    #[default]
    En,
    /// Français.
    Fr,
}

/// Déduit la langue de l'interface d'une locale système (`fr-FR`, `fr_CA`, `en-US`…).
///
/// Seule la langue principale compte ; toute langue non prise en charge, ou une
/// locale absente, donne l'anglais.
pub fn resolve_language(locale: Option<&str>) -> Language {
    let primary = locale
        .and_then(|l| l.split(['-', '_']).next())
        .unwrap_or_default();
    if primary.eq_ignore_ascii_case("fr") {
        Language::Fr
    } else {
        Language::En
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn french_locales_resolve_to_french() {
        assert_eq!(resolve_language(Some("fr")), Language::Fr);
        assert_eq!(resolve_language(Some("fr-FR")), Language::Fr);
        assert_eq!(resolve_language(Some("fr_CA")), Language::Fr);
        assert_eq!(resolve_language(Some("FR-be")), Language::Fr);
    }

    #[test]
    fn unsupported_or_missing_locales_fall_back_to_english() {
        assert_eq!(resolve_language(Some("de-DE")), Language::En);
        assert_eq!(resolve_language(Some("en-US")), Language::En);
        assert_eq!(resolve_language(Some("")), Language::En);
        assert_eq!(resolve_language(Some("french")), Language::En);
        assert_eq!(resolve_language(None), Language::En);
    }
}
