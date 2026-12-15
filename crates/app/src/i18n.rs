//! Catalogue des chaînes de l'interface, en anglais et en français.

use std::collections::BTreeMap;

use pasty_core::Language;

const EN: &str = include_str!("../locales/en.toml");
const FR: &str = include_str!("../locales/fr.toml");

/// Chaînes traduites dans une langue, avec repli sur l'anglais.
pub struct Catalog {
    strings: BTreeMap<String, String>,
    fallback: BTreeMap<String, String>,
}

impl Catalog {
    /// Charge le catalogue de `language`. Les fichiers sont embarqués dans le binaire :
    /// une erreur de syntaxe est un bug, détecté par les tests.
    pub fn load(language: Language) -> Catalog {
        let source = match language {
            Language::En => EN,
            Language::Fr => FR,
        };
        Catalog {
            strings: parse(source),
            fallback: parse(EN),
        }
    }

    /// Traduit `key` ; sinon l'anglais ; sinon la clé elle-même.
    pub fn t<'a>(&'a self, key: &'a str) -> &'a str {
        self.strings
            .get(key)
            .or_else(|| self.fallback.get(key))
            .map_or(key, String::as_str)
    }

    /// Clés définies, triées.
    #[cfg(test)]
    pub fn keys(&self) -> Vec<&str> {
        self.strings.keys().map(String::as_str).collect()
    }
}

fn parse(source: &str) -> BTreeMap<String, String> {
    toml::from_str(source).expect("catalogue de traductions invalide")
}

#[cfg(test)]
mod tests {
    use super::*;
    use pasty_core::Language;

    #[test]
    fn catalogs_define_the_same_keys() {
        let en = Catalog::load(Language::En);
        let fr = Catalog::load(Language::Fr);
        assert_eq!(en.keys(), fr.keys());
        assert!(!en.keys().is_empty());
    }

    #[test]
    fn french_catalog_translates() {
        let fr = Catalog::load(Language::Fr);
        assert_eq!(fr.t("menu.quit"), "Quitter pasty");
        assert_eq!(fr.t("menu.resume"), "Reprendre la capture");
        assert_eq!(fr.t("clear.title"), "Effacer l'historique\u{a0}?");
    }

    #[test]
    fn english_catalog_translates() {
        let en = Catalog::load(Language::En);
        assert_eq!(en.t("menu.open"), "Open pasty");
        assert_eq!(en.t("menu.pause"), "Pause Capture");
        assert_eq!(en.t("clear.cancel"), "Cancel");
    }

    #[test]
    fn unknown_key_is_returned_as_is() {
        assert_eq!(
            Catalog::load(Language::Fr).t("nope.missing"),
            "nope.missing"
        );
    }
}
