//! Couleurs du Panneau, en clair et en sombre (voir `DESIGN.md`).
//!
//! Un cahier ligné : fond papier froid (graphite en sombre), filets d'un point, et une
//! seule couleur franche, le surligneur, réservée à l'Élément sélectionné.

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
}

impl Theme {
    /// Palette claire, papier froid et surligneur jaune.
    pub fn light() -> Theme {
        Theme {
            shell: rgb(0xeceee8).into(),
            list: rgb(0xf3f4f0).into(),
            preview: rgb(0xfbfbf9).into(),
            rule: rgb(0xd7dad1).into(),
            ink: rgb(0x1c1e1a).into(),
            ink_muted: rgb(0x5f645b).into(),
            hover: rgb(0xe6e9e1).into(),
            marker: rgb(0xf7e36a).into(),
            marker_ink: rgb(0x1c1e1a).into(),
            key: rgb(0xdfe2d9).into(),
        }
    }

    /// Palette sombre, graphite et surligneur ocre.
    pub fn dark() -> Theme {
        Theme {
            shell: rgb(0x1a1b19).into(),
            list: rgb(0x1f201d).into(),
            preview: rgb(0x161715).into(),
            rule: rgb(0x31342e).into(),
            ink: rgb(0xecede7).into(),
            ink_muted: rgb(0xa2a69b).into(),
            hover: rgb(0x292b27).into(),
            marker: rgb(0x5c5216).into(),
            marker_ink: rgb(0xfaf6dc).into(),
            key: rgb(0x2d2f2a).into(),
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
