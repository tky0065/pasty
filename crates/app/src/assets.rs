//! Icônes dessinées du Panneau, intégrées au binaire.

use std::borrow::Cow;

use gpui::{AssetSource, SharedString};

/// Icône des liens.
pub const LINK_ICON: &str = "icons/link.svg";
/// Icône du texte enrichi.
pub const RICH_TEXT_ICON: &str = "icons/rich-text.svg";
/// Punaise d'un Élément épinglé.
pub const PIN_ICON: &str = "icons/pin.svg";
/// Chevron d'une action qui ouvre un sous-menu (« Ajouter à la collection… »).
pub const CHEVRON_ICON: &str = "icons/chevron.svg";
/// Coche de la Collection où l'Élément est rangé.
pub const CHECK_ICON: &str = "icons/check.svg";
/// Création d'une Collection.
pub const PLUS_ICON: &str = "icons/plus.svg";

const ICONS: [(&str, &[u8]); 6] = [
    (LINK_ICON, include_bytes!("../assets/icons/link.svg")),
    (
        RICH_TEXT_ICON,
        include_bytes!("../assets/icons/rich-text.svg"),
    ),
    (PIN_ICON, include_bytes!("../assets/icons/pin.svg")),
    (CHEVRON_ICON, include_bytes!("../assets/icons/chevron.svg")),
    (CHECK_ICON, include_bytes!("../assets/icons/check.svg")),
    (PLUS_ICON, include_bytes!("../assets/icons/plus.svg")),
];

/// Source des icônes pour GPUI.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| SharedString::from(*name))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_an_svg() {
        for (name, _) in ICONS {
            let bytes = Assets.load(name).unwrap().unwrap();
            assert!(bytes.starts_with(b"<svg"), "{name}");
        }
        assert!(Assets.load("icons/absente.svg").unwrap().is_none());
        assert_eq!(Assets.list("icons/").unwrap().len(), ICONS.len());
    }
}
