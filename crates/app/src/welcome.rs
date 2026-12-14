//! Accueil du premier lancement : ce que fait pasty, la permission Accessibilité dont le
//! collage a besoin (détectée en direct) et le lancement à l'ouverture de session.

use std::{
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    App, Bounds, Context, FocusHandle, FontWeight, KeyBinding, PathBuilder, Task, TitlebarOptions,
    Window, WindowBounds, WindowKind, WindowOptions, actions, canvas, div, point, prelude::*, px,
    size,
};
use pasty_platform::{
    accessibility_granted, open_accessibility_settings, request_accessibility, set_launch_at_login,
};

use crate::{data_dir, i18n::Catalog, panel::keycap, theme::Theme};

actions!(welcome, [Start]);

/// Contexte des raccourcis clavier propres à l'Accueil.
const KEY_CONTEXT: &str = "Welcome";

/// Taille du contenu de la fenêtre, en points.
const WELCOME_SIZE: (f32, f32) = (480., 476.);

/// Après l'ouverture ou un retour au premier plan, ⏎ est ignoré ce temps-là : une
/// frappe destinée à une autre app ne doit pas valider l'Accueil.
const KEY_GRACE: Duration = Duration::from_millis(600);

/// Intervalle entre deux lectures de la permission Accessibilité.
const PERMISSION_POLL: Duration = Duration::from_secs(1);

/// Vue de l'Accueil.
pub struct Welcome {
    catalog: Rc<Catalog>,
    focus: FocusHandle,
    /// Fichier qui retient que l'Accueil a été vu.
    marker: PathBuf,
    granted: bool,
    launch_at_login: bool,
    finished: bool,
    /// ⏎ n'est pris en compte qu'à partir de cet instant (voir [`KEY_GRACE`]).
    keys_from: Instant,
    _poll: Task<()>,
}

impl Welcome {
    /// Enregistre les raccourcis de l'Accueil ; à appeler une fois au lancement.
    pub fn bind_keys(cx: &mut App) {
        cx.bind_keys([KeyBinding::new("enter", Start, Some(KEY_CONTEXT))]);
    }

    /// Ouvre l'Accueil au premier plan.
    pub fn open(catalog: Rc<Catalog>, marker: PathBuf, cx: &mut App) {
        let bounds = Bounds::centered(None, size(px(WELCOME_SIZE.0), px(WELCOME_SIZE.1)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(catalog.t("welcome.window_title").to_owned().into()),
                ..Default::default()
            }),
            kind: WindowKind::Normal,
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        };
        cx.activate(true);
        let opening = cx.open_window(options, |window, cx| {
            cx.new(|cx| Welcome::new(catalog, marker, window, cx))
        });
        cx.spawn(async move |_| {
            if let Err(error) = opening.await {
                eprintln!("pasty : Accueil impossible à afficher : {error:#}");
            }
        })
        .detach();
    }

    fn new(
        catalog: Rc<Catalog>,
        marker: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Welcome {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // Fermer la fenêtre par son bouton vaut « Commencer ».
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = this.update(cx, |this, _| this.finish());
            true
        });
        // L'utilisateur accorde la permission dans les Réglages Système : l'Accueil le
        // voit et revient au premier plan.
        let poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PERMISSION_POLL).await;
                let granted = accessibility_granted();
                let updated = this.update(cx, |this, cx| {
                    if granted && !this.granted {
                        this.keys_from = Instant::now() + KEY_GRACE;
                        cx.activate(true);
                    }
                    if granted != this.granted {
                        this.granted = granted;
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        });
        Welcome {
            catalog,
            focus,
            marker,
            granted: accessibility_granted(),
            launch_at_login: true,
            finished: false,
            keys_from: Instant::now() + KEY_GRACE,
            _poll: poll,
        }
    }

    /// Applique le choix du lancement à l'ouverture de session et retient que l'Accueil
    /// a été vu. Une seule fois, quelle que soit la façon de fermer.
    fn finish(&mut self) {
        if std::mem::replace(&mut self.finished, true) {
            return;
        }
        if let Err(error) = set_launch_at_login(self.launch_at_login) {
            eprintln!("pasty : lancement à l'ouverture de session non modifié : {error:#}");
        }
        if let Err(error) = data_dir::mark_welcomed(&self.marker) {
            eprintln!("pasty : Accueil non retenu, il reviendra au prochain lancement : {error}");
        }
    }

    /// ⏎ : comme « Commencer », sauf juste après l'apparition de l'Accueil.
    fn start_from_keyboard(&mut self, _: &Start, window: &mut Window, cx: &mut Context<Self>) {
        if Instant::now() >= self.keys_from {
            self.start(window, cx);
        }
    }

    fn start(&mut self, window: &mut Window, _: &mut Context<Self>) {
        self.finish();
        window.remove_window();
    }

    fn open_settings(&mut self, _: &mut Window, _: &mut Context<Self>) {
        request_accessibility();
        if !open_accessibility_settings() {
            eprintln!("pasty : Réglages Système impossibles à ouvrir");
        }
    }

    fn toggle_launch_at_login(&mut self, cx: &mut Context<Self>) {
        self.launch_at_login = !self.launch_at_login;
        cx.notify();
    }

    fn render_intro(&self, theme: &Theme) -> impl IntoElement {
        let catalog = &self.catalog;
        let hint = |keys: &'static str, label: &str| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(keycap(keys, theme))
                .child(catalog.t(label).to_owned())
        };
        div()
            .px(px(24.))
            .pt(px(24.))
            .pb(px(20.))
            .flex()
            .flex_col()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(catalog.t("welcome.title").to_owned()),
            )
            .child(
                div()
                    .mt(px(4.))
                    .text_color(theme.ink_muted)
                    .child(catalog.t("welcome.intro").to_owned()),
            )
            .child(
                div()
                    .mt(px(16.))
                    .flex()
                    .gap(px(24.))
                    .text_size(px(12.))
                    .child(hint("⌘⇧V", "welcome.open"))
                    .child(hint("⏎", "welcome.paste")),
            )
    }

    fn render_permission(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let catalog = &self.catalog;
        let (status, dot) = if self.granted {
            (
                "welcome.permission_granted",
                div().size(px(8.)).rounded_full().bg(theme.ink),
            )
        } else {
            (
                "welcome.permission_missing",
                div()
                    .size(px(8.))
                    .rounded_full()
                    .border_1()
                    .border_color(theme.ink_muted),
            )
        };
        div()
            .px(px(24.))
            .py(px(20.))
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(theme.rule)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(catalog.t("welcome.permission_title").to_owned()),
            )
            .child(
                div()
                    .mt(px(4.))
                    .child(catalog.t("welcome.permission_body").to_owned()),
            )
            .child(
                div()
                    .mt(px(16.))
                    .min_h(px(28.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(dot)
                            .child(catalog.t(status).to_owned()),
                    )
                    .when(!self.granted, |row| {
                        row.child(
                            div()
                                .id("open-settings")
                                .flex_none()
                                .h(px(28.))
                                .px(px(12.))
                                .flex()
                                .items_center()
                                .rounded(px(6.))
                                .bg(theme.key)
                                .cursor_pointer()
                                .hover(|button| button.bg(theme.thumb))
                                .on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.open_settings(window, cx)
                                    }),
                                )
                                .child(catalog.t("welcome.open_settings").to_owned()),
                        )
                    }),
            )
            .when(!self.granted, |section| {
                section.child(
                    div()
                        .mt(px(8.))
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .text_color(theme.ink_muted)
                        .child(catalog.t("welcome.permission_hint").to_owned()),
                )
            })
    }

    fn render_launch_at_login(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let checked = self.launch_at_login;
        let check_color = theme.preview;
        let checkbox = div()
            .mt(px(3.))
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
            });
        div()
            .id("launch-at-login")
            .px(px(24.))
            .py(px(16.))
            .flex()
            .gap(px(8.))
            .border_t_1()
            .border_color(theme.rule)
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.toggle_launch_at_login(cx)))
            .child(checkbox)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(self.catalog.t("welcome.login").to_owned())
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(18.))
                            .text_color(theme.ink_muted)
                            .child(self.catalog.t("welcome.login_hint").to_owned()),
                    ),
            )
    }

    fn render_footer(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .mt_auto()
            .flex_none()
            .h(px(52.))
            .px(px(24.))
            .flex()
            .items_center()
            .justify_end()
            .border_t_1()
            .border_color(theme.rule)
            .bg(theme.shell)
            .child(
                div()
                    .id("start")
                    .h(px(28.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(6.))
                    .bg(theme.ink)
                    .text_color(theme.preview)
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .hover(|button| button.opacity(0.9))
                    .on_click(cx.listener(|this, _, window, cx| this.start(window, cx)))
                    .child(self.catalog.t("welcome.start").to_owned())
                    .child(div().text_size(px(11.)).opacity(0.7).child("⏎")),
            )
    }
}

impl Render for Welcome {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_appearance(window.appearance());
        div()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::start_from_keyboard))
            .size_full()
            .flex()
            .flex_col()
            .font_family(".SystemUIFont")
            .text_size(px(13.))
            .line_height(px(20.))
            .bg(theme.preview)
            .text_color(theme.ink)
            .child(self.render_intro(&theme))
            .child(self.render_permission(&theme, cx))
            .child(self.render_launch_at_login(&theme, cx))
            .child(self.render_footer(&theme, cx))
    }
}
