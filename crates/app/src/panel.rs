//! Le Panneau : fenêtre flottante où l'utilisateur cherche et choisit un Élément.
//!
//! Pour l'instant vide ; l'Historique s'y affichera (issue #3).

use gpui::{
    App, Bounds, Context, FocusHandle, KeyBinding, SharedString, Subscription, Window,
    WindowBounds, WindowHandle, WindowKind, WindowOptions, actions, div, prelude::*, px, size,
};

use pasty_platform::PreviousApp;

actions!(panel, [Dismiss]);

/// Taille du Panneau en points.
const PANEL_SIZE: (f32, f32) = (720., 460.);

/// Contexte des raccourcis clavier propres au Panneau.
const KEY_CONTEXT: &str = "Panel";

/// Vue racine du Panneau.
pub struct Panel {
    focus: FocusHandle,
    empty_label: SharedString,
    previous_app: Option<PreviousApp>,
    _activation: Subscription,
}

impl Panel {
    /// Enregistre les raccourcis du Panneau ; à appeler une fois au lancement.
    pub fn bind_keys(cx: &mut App) {
        cx.bind_keys([KeyBinding::new("escape", Dismiss, Some(KEY_CONTEXT))]);
    }

    /// Options de la fenêtre : flottante au-dessus des autres apps, sans barre de titre, centrée.
    pub fn window_options(cx: &App) -> WindowOptions {
        let bounds = Bounds::centered(None, size(px(PANEL_SIZE.0), px(PANEL_SIZE.1)), cx);
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            kind: WindowKind::PopUp,
            titlebar: None,
            is_resizable: false,
            ..Default::default()
        }
    }

    /// `previous_app` : l'app au premier plan avant l'ouverture, à qui rendre le focus.
    pub fn new(
        empty_label: SharedString,
        previous_app: Option<PreviousApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Panel {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // Un clic hors du Panneau (perte d'activation) le ferme ; l'utilisateur a déjà
        // choisi où va le focus, on ne le déplace donc pas.
        let activation = cx.observe_window_activation(window, |_, window, _| {
            if !window.is_window_active() {
                window.remove_window();
            }
        });
        Panel {
            focus,
            empty_label,
            previous_app,
            _activation: activation,
        }
    }

    /// Ferme le Panneau et rend le focus à l'app qui était au premier plan avant lui ;
    /// sans cela, la frappe suivante de l'utilisateur n'irait nulle part.
    pub fn close(&mut self, window: &mut Window, cx: &mut App) {
        window.remove_window();
        let restored = self.previous_app.take().is_some_and(|app| app.restore());
        if !restored {
            cx.hide();
        }
    }

    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let appearance = window.appearance();
        let dark = matches!(
            appearance,
            gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
        );
        let (bg, fg) = if dark {
            (gpui::rgb(0x1e1e1e), gpui::rgb(0x9a9a9a))
        } else {
            (gpui::rgb(0xf6f6f6), gpui::rgb(0x6e6e6e))
        };
        div()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::dismiss))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(bg)
            .text_color(fg)
            .child(self.empty_label.clone())
    }
}

/// Fenêtre du Panneau actuellement ouverte, s'il y en a une.
pub type PanelWindow = WindowHandle<Panel>;
