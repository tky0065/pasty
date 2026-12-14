//! pasty : gestionnaire de presse-papiers macOS.
//!
//! Point d'entrée : installe l'icône de barre des menus et le raccourci global, puis
//! affiche ou masque le Panneau à la demande.

mod i18n;
mod panel;

use futures::{StreamExt, channel::mpsc};
use gpui::{ActivationPolicy, App, AppContext, AsyncApp, SharedString};
use pasty_core::resolve_language;
use pasty_platform::{GlobalShortcut, MenuBar, MenuLabels, PlatformEvent, PreviousApp, Shortcut};

use crate::{
    i18n::Catalog,
    panel::{Panel, PanelWindow},
};

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        cx.set_activation_policy(ActivationPolicy::Accessory);
        Panel::bind_keys(cx);

        let catalog = Catalog::load(resolve_language(sys_locale::get_locale().as_deref()));
        let (events_tx, events) = mpsc::unbounded();

        let labels = MenuLabels {
            open: catalog.t("menu.open").to_owned(),
            quit: catalog.t("menu.quit").to_owned(),
        };
        let menu_bar = match MenuBar::install(&labels, events_tx.clone()) {
            Ok(menu_bar) => Some(menu_bar),
            Err(error) => {
                eprintln!("pasty : icône de barre des menus indisponible : {error:#}");
                None
            }
        };
        // Un raccourci déjà pris par une autre app ne doit pas empêcher pasty de démarrer.
        let shortcut = match GlobalShortcut::register(Shortcut::DEFAULT, events_tx) {
            Ok(shortcut) => Some(shortcut),
            Err(error) => {
                eprintln!("pasty : raccourci global indisponible : {error:#}");
                None
            }
        };

        let empty_label: SharedString = catalog.t("panel.empty").to_owned().into();
        cx.spawn(async move |cx| {
            // Garder l'icône et le raccourci vivants aussi longtemps que l'app.
            let _platform = (menu_bar, shortcut);
            run_event_loop(events, empty_label, cx).await;
        })
        .detach();
    });
}

/// Traite les demandes du système jusqu'à la fin de l'app.
async fn run_event_loop(
    mut events: mpsc::UnboundedReceiver<PlatformEvent>,
    empty_label: SharedString,
    cx: &mut AsyncApp,
) {
    let mut panel: Option<PanelWindow> = None;
    while let Some(event) = events.next().await {
        match event {
            PlatformEvent::Quit => cx.update(|cx| cx.quit()),
            PlatformEvent::TogglePanel => {
                // Fermer le Panneau s'il est encore ouvert. S'il a déjà été fermé
                // (Échap, clic extérieur), la mise à jour échoue et on le rouvre.
                if let Some(window) = panel.take()
                    && window
                        .update(cx, |panel, window, cx| panel.close(window, cx))
                        .is_ok()
                {
                    continue;
                }
                let label = empty_label.clone();
                // À retenir avant d'activer pasty, qui deviendrait sinon l'app au premier plan.
                let previous_app = PreviousApp::capture();
                let opening = cx.update(|cx| {
                    cx.activate(true);
                    cx.open_window(Panel::window_options(cx), move |window, cx| {
                        cx.new(|cx| Panel::new(label, previous_app, window, cx))
                    })
                });
                match opening.await {
                    Ok(window) => panel = Some(window),
                    Err(error) => eprintln!("pasty : ouverture du Panneau impossible : {error:#}"),
                }
            }
        }
    }
}
