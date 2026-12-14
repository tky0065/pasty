//! Couleurs du Panneau, en clair et en sombre (voir `DESIGN.md`).
//!
//! Un cahier ligné : fond papier froid (graphite bleuté en sombre), filets d'un point, et
//! une seule couleur franche, le surligneur jaune, réservée à l'Élément sélectionné.

use gpui::{Hsla, WindowAppearance, rgb};

/// Palette d'une apparence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    /// Bandes du haut et du bas (cadre du Panneau).
    pub shell: Hsla,
    /// Colonne de la liste.
    pub list: Hsla,
    /// Zone d'aperçu, la plus claire : le contenu y prime.
    pub preview: Hsla,
    /// Filets de séparation (1 px).
    pub rule: Hsla,
    /// Texte principal.
    pub ink: Hsla,
    /// Texte secondaire : en-têtes de jour, libellés, aide.
    pub ink_muted: Hsla,
    /// Survol d'une ligne.
    pub hover: Hsla,
    /// Surligneur : fond de l'Élément sélectionné.
    pub marker: Hsla,
    /// Texte sur le surligneur.
    pub marker_ink: Hsla,
    /// Fond des touches dans la barre d'aide et des icônes absentes.
    pub key: Hsla,
    /// Repère de défilement de la liste.
    pub thumb: Hsla,
}

impl Theme {
    /// Palette claire, papier froid et surligneur jaune.
    pub fn light() -> Theme {
        Theme {
            shell: rgb(0xeceff3).into(),
            list: rgb(0xf4f6f9).into(),
            preview: rgb(0xfcfdfe).into(),
            rule: rgb(0xd5dae2).into(),
            ink: rgb(0x1b1e23).into(),
            ink_muted: rgb(0x5b6270).into(),
            hover: rgb(0xe6e9ef).into(),
            marker: rgb(0xf7e36a).into(),
            marker_ink: rgb(0x1b1e23).into(),
            key: rgb(0xdfe3ea).into(),
            thumb: rgb(0xc3c9d2).into(),
        }
    }

    /// Palette sombre, graphite bleuté et le même surligneur, à peine adouci.
    pub fn dark() -> Theme {
        Theme {
            shell: rgb(0x1a1c20).into(),
            list: rgb(0x1f2125).into(),
            preview: rgb(0x15171a).into(),
            rule: rgb(0x30343b).into(),
            ink: rgb(0xeceef2).into(),
            ink_muted: rgb(0xa1a7b2).into(),
            hover: rgb(0x2a2d33).into(),
            marker: rgb(0xd9c24f).into(),
            marker_ink: rgb(0x1b1e23).into(),
            key: rgb(0x2e3238).into(),
            thumb: rgb(0x454a53).into(),
        }
    }

    /// Palette qui suit l'apparence du système.
    pub fn for_appearance(appearance: WindowAppearance) -> Theme {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Theme::dark(),
            WindowAppearance::Light | WindowAppearance::VibrantLight => Theme::light(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rapport de contraste WCAG entre deux couleurs opaques.
    fn contrast(a: Hsla, b: Hsla) -> f32 {
        fn luminance(c: Hsla) -> f32 {
            let c = c.to_rgb();
            let channel = |v: f32| {
                if v <= 0.039_28 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b)
        }
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn text_is_readable_on_every_surface_in_both_appearances() {
        for theme in [Theme::light(), Theme::dark()] {
            for surface in [
                theme.shell,
                theme.list,
                theme.preview,
                theme.hover,
                theme.key,
            ] {
                assert!(contrast(theme.ink, surface) >= 7.0);
                assert!(contrast(theme.ink_muted, surface) >= 4.5, "{theme:?}");
            }
            assert!(contrast(theme.marker_ink, theme.marker) >= 7.0);
            // Survol du bouton secondaire de l'Accueil.
            assert!(contrast(theme.ink, theme.thumb) >= 4.5);
            // Bouton principal de l'Accueil : papier d'aperçu sur aplat d'encre.
            assert!(contrast(theme.preview, theme.ink) >= 7.0);
            // Le surligneur se voit d'un coup d'œil sur la liste.
            assert!(contrast(theme.marker, theme.list) >= 1.15);
            // Fonds froids : le bleu domine le rouge dans les neutres.
            for neutral in [theme.shell, theme.list, theme.preview] {
                let c = neutral.to_rgb();
                assert!(c.b >= c.r, "{neutral:?}");
            }
        }
    }

    #[test]
    fn appearance_picks_the_matching_palette() {
        assert_eq!(Theme::for_appearance(WindowAppearance::Dark), Theme::dark());
        assert_eq!(
            Theme::for_appearance(WindowAppearance::VibrantLight),
            Theme::light()
        );
    }
}
