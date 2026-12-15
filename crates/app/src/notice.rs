//! Mention affichée après ⏎ sans permission Accessibilité : l'Élément est copié, il reste
//! à appuyer sur ⌘V. Fenêtre non activante, pour que ⌘V aille bien à l'app où
//! l'utilisateur est revenu.

use std::{rc::Rc, time::Duration};

use gpui::{
    App, Bounds, Context, FontWeight, Global, Window, WindowBounds, WindowHandle, WindowKind,
    WindowOptions, div, prelude::*, px, size,
};
use pasty_platform::{open_accessibility_settings, request_accessibility};

use crate::{
    i18n::Catalog,
    panel::{close_window, keycap},
    theme::Theme,
};

/// Taille de la mention en points.
const NOTICE_SIZE: (f32, f32) = (460., 44.);

/// Durée d'affichage : le temps de lire et d'appuyer sur ⌘V.
const NOTICE_DURATION: Duration = Duration::from_secs(6);

/// La mention affichée, s'il y en a une : une nouvelle remplace la précédente.
#[derive(Default)]
struct CurrentNotice(Option<WindowHandle<Notice>>);

impl Global for CurrentNotice {}

/// Vue de la mention.
pub struct Notice {
    catalog: Rc<Catalog>,
}

/// Affiche la mention au centre de l'écran, à la place du Panneau, pour quelques
/// secondes.
pub fn show(catalog: Rc<Catalog>, cx: &mut App) {
    close_current(cx);
    let bounds = Bounds::centered(None, size(px(NOTICE_SIZE.0), px(NOTICE_SIZE.1)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        kind: WindowKind::PopUp,
        titlebar: None,
        focus: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    let opening = cx.open_window(options, |_, cx| cx.new(|_| Notice { catalog }));
    cx.spawn(async move |cx| {
        let window = match opening.await {
            Ok(window) => window,
            Err(error) => {
                eprintln!("pasty : mention « Appuyez sur ⌘V » impossible à afficher : {error:#}");
                return;
            }
        };
        cx.update(|cx| cx.set_global(CurrentNotice(Some(window))));
        cx.background_executor().timer(NOTICE_DURATION).await;
        // Déjà fermée (lien suivi, ou remplacée) : rien à faire.
        let _ = window.update(cx, |_, window, cx| close_window(window, cx));
    })
    .detach();
}

/// Ferme la mention affichée, s'il y en a une.
fn close_current(cx: &mut App) {
    if let Some(window) = cx.default_global::<CurrentNotice>().0.take() {
        let _ = window.update(cx, |_, window, cx| close_window(window, cx));
    }
}

impl Notice {
    /// Inscrit pasty dans la liste Accessibilité et ouvre le bon panneau des Réglages.
    fn enable(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        request_accessibility();
        if !open_accessibility_settings() {
            eprintln!("pasty : Réglages Système impossibles à ouvrir");
        }
        close_window(window, cx);
    }
}

impl Render for Notice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_appearance(window.appearance());
        let catalog = &self.catalog;
        div()
            .size_full()
            .px(px(16.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .font_family(".SystemUIFont")
            .text_size(px(12.))
            .bg(theme.shell)
            .border_1()
            .border_color(theme.rule)
            .text_color(theme.ink)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(catalog.t("notice.before").to_owned())
                    .child(keycap("⌘V", &theme).font_weight(FontWeight::SEMIBOLD))
                    .child(catalog.t("notice.after").to_owned()),
            )
            .child(
                div()
                    .id("enable-paste")
                    .flex_none()
                    .text_color(theme.ink_muted)
                    .underline()
                    .cursor_pointer()
                    .hover(|link| link.text_color(theme.ink))
                    .on_click(cx.listener(|this, _, window, cx| this.enable(window, cx)))
                    .child(catalog.t("notice.enable").to_owned()),
            )
    }
}
