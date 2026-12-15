//! Contrôles dessinés communs aux fenêtres de pasty (Accueil, Réglages) : case à
//! cocher, bouton secondaire, contrôle segmenté. Jamais de surligneur : il reste à
//! l'Élément sélectionné du Panneau (`DESIGN.md`).

use gpui::{
    Div, ElementId, FontWeight, PathBuilder, SharedString, Stateful, canvas, div, point,
    prelude::*, px,
};

use crate::theme::Theme;

/// Case à cocher de 14 pt : aplat d'encre et coche tracée quand elle est cochée,
/// contour d'encre atténuée sinon.
pub fn checkbox(checked: bool, theme: &Theme) -> Div {
    let check_color = theme.preview;
    div()
        .size(px(14.))
        .flex_none()
        .rounded(px(4.))
        .map(|checkbox| {
            if checked {
                checkbox.bg(theme.ink).child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            let at = |x: f32, y: f32| {
                                point(bounds.origin.x + px(x), bounds.origin.y + px(y))
                            };
                            let mut check = PathBuilder::stroke(px(1.5));
                            check.move_to(at(3.5, 7.));
                            check.line_to(at(6., 9.5));
                            check.line_to(at(10.5, 4.5));
                            if let Ok(path) = check.build() {
                                window.paint_path(path, check_color);
                            }
                        },
                    )
                    .size_full(),
                )
            } else {
                checkbox.border_1().border_color(theme.ink_muted)
            }
        })
}

/// Bouton secondaire de 28 pt : fond `key`, rayon 6, survol `thumb`.
pub fn secondary_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    theme: &Theme,
) -> Stateful<Div> {
    let hover = theme.thumb;
    div()
        .id(id)
        .flex_none()
        .h(px(28.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded(px(6.))
        .bg(theme.key)
        .text_color(theme.ink)
        .cursor_pointer()
        .hover(move |button| button.bg(hover))
        .child(label.into())
}

/// Lien d'action discret : 12 pt, encre atténuée, encre pleine et souligné au survol.
pub fn text_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    theme: &Theme,
) -> Stateful<Div> {
    let ink = theme.ink;
    div()
        .id(id)
        .flex_none()
        .h(px(24.))
        .px(px(4.))
        .flex()
        .items_center()
        .text_size(px(12.))
        .text_color(theme.ink_muted)
        .cursor_pointer()
        .hover(move |button| button.text_color(ink).underline())
        .child(label.into())
}

/// Un segment d'un contrôle segmenté : 20 pt (24 avec son cadre), 12 pt de texte. Actif : fond `key`,
/// encre pleine, semi-gras. Inactif : encre atténuée, survol `hover` et encre pleine.
pub fn segment(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let (hover, ink) = (theme.hover, theme.ink);
    div()
        .id(id)
        .h(px(20.))
        .px(px(8.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .text_size(px(12.))
        .map(|segment| {
            if active {
                segment
                    .bg(theme.key)
                    .text_color(theme.ink)
                    .font_weight(FontWeight::SEMIBOLD)
            } else {
                segment
                    .text_color(theme.ink_muted)
                    .cursor_pointer()
                    .hover(move |segment| segment.bg(hover).text_color(ink))
            }
        })
        .child(label.into())
}

/// Cadre d'un contrôle segmenté : filet `rule` d'un point, rayon 6, 1 pt entre les
/// segments.
pub fn segmented(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(1.))
        .p(px(1.))
        .rounded(px(6.))
        .border_1()
        .border_color(theme.rule)
}
