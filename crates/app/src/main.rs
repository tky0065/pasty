//! pasty : gestionnaire de presse-papiers macOS.
//!
//! Point d'entrée : installe l'icône de barre des menus et le raccourci global, capture
//! ce que l'utilisateur copie, puis affiche ou masque le Panneau à la demande. Au premier
//! lancement, affiche l'Accueil.

mod assets;
mod data_dir;
mod format;
mod history;
mod i18n;
mod notice;
mod panel;
mod theme;
mod welcome;

use std::{
    cell::RefCell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use futures::{StreamExt, channel::mpsc};
use gpui::{ActivationPolicy, App, AppContext, AsyncApp, Image, ImageFormat};
use pasty_core::{AppSource, ItemId, PasteFormat, Representation, Timestamp, resolve_language};
use pasty_platform::{
    ClipboardWatcher, Copied, GlobalShortcut, MenuBar, MenuLabels, PlatformEvent, PreviousApp,
    Shortcut,
};
use pasty_store::{CopiedContent, Store};

use crate::{
    i18n::Catalog,
    panel::{AppIcons, Copier, Panel, PanelContent, PanelWindow, RepresentationsReader},
    welcome::Welcome,
};

/// Intervalle entre deux lectures du presse-papiers : macOS ne signale pas les copies.
const CLIPBOARD_POLL: Duration = Duration::from_millis(300);

/// Intervalle entre deux passages de la Rétention, après celui du lancement.
const RETENTION_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// Variable d'environnement qui affiche le temps d'ouverture du Panneau.
const TIMING_VAR: &str = "PASTY_TIMING";

/// Nombre d'Éléments chargés à l'ouverture du Panneau.
const PANEL_HISTORY_LIMIT: usize = 1_000;

/// État partagé par la Capture et le Panneau, sur le thread principal.
struct History {
    store: Option<Store>,
    icons: AppIcons,
    watcher: ClipboardWatcher,
}

impl History {
    fn open() -> History {
        let store = data_dir::database_path()
            .ok_or_else(|| anyhow::anyhow!("dossier personnel introuvable"))
            .and_then(|path| Store::open(&path));
        let store = match store {
            Ok(store) => Some(store),
            Err(error) => {
                eprintln!("pasty : Historique indisponible, rien ne sera conservé : {error:#}");
                None
            }
        };
        let icons = store
            .as_ref()
            .and_then(|store| store.app_icons().ok())
            .unwrap_or_default()
            .into_iter()
            .map(|(bundle_id, icon)| (bundle_id, tiff_image(icon)))
            .collect();
        History {
            store,
            icons,
            watcher: ClipboardWatcher::new(),
        }
    }

    /// Supprime les Éléments que la Rétention enregistrée ne garde plus.
    fn apply_retention(&mut self) {
        if let Some(store) = self.store.as_mut()
            && let Err(error) = store.apply_retention(Timestamp::now())
        {
            eprintln!("pasty : Rétention impossible : {error:#}");
        }
    }

    /// Capture le texte copié depuis la dernière lecture, s'il y en a un.
    fn poll(&mut self) {
        if let Some(copied) = self.watcher.poll() {
            self.capture(copied);
        }
    }

    /// Enregistre une copie, et l'icône de son App source si elle manque encore.
    fn capture(&mut self, copied: Copied) {
        let Some(store) = self.store.as_mut() else {
            return;
        };
        let app = copied.app.as_ref().map(|app| AppSource {
            bundle_id: app.bundle_id.clone(),
            name: app.name.clone(),
        });
        let content = CopiedContent {
            text: &copied.text,
            representations: &copied.representations,
            app: app.as_ref(),
            sensitive: copied.sensitive,
        };
        if let Err(error) = store.capture(content, Timestamp::now()) {
            eprintln!("pasty : Capture impossible : {error:#}");
            return;
        }
        let Some((front, bundle_id)) = copied
            .app
            .as_ref()
            .and_then(|app| Some((app, app.bundle_id.clone()?)))
        else {
            return;
        };
        if self.icons.contains_key(&bundle_id) || store.has_app_icon(&bundle_id).unwrap_or(true) {
            return;
        }
        if let Some(icon) = front.icon_tiff() {
            match store.save_app_icon(&bundle_id, &icon) {
                Ok(()) => {
                    self.icons.insert(bundle_id, tiff_image(icon));
                }
                Err(error) => eprintln!("pasty : icône de {bundle_id} non enregistrée : {error:#}"),
            }
        }
    }

    /// Remet l'Élément `id` dans le presse-papiers pour le coller, avec son texte complet
    /// et, sauf pour Coller sans mise en forme, toutes ses autres Représentations
    /// (marqué confidentiel s'il est sensible), et compte l'Utilisation. Ce changement
    /// du presse-papiers n'est pas recapturé.
    fn copy_for_paste(&mut self, id: ItemId, format: PasteFormat) -> bool {
        let Some(store) = self.store.as_mut() else {
            return false;
        };
        let pasted = match store.use_for_paste(id, format, Timestamp::now()) {
            Ok(Some(pasted)) => pasted,
            Ok(None) => {
                eprintln!("pasty : Élément introuvable, rien à coller");
                return false;
            }
            Err(error) => {
                eprintln!("pasty : Élément illisible, rien à coller : {error:#}");
                return false;
            }
        };
        let written = self
            .watcher
            .write(&pasted.text, &pasted.representations, pasted.sensitive);
        if !written {
            eprintln!("pasty : presse-papiers refusé, rien à coller");
        }
        written
    }

    /// Les Représentations enrichies de l'Élément `id`, pour son aperçu.
    fn representations(&self, id: ItemId) -> Vec<Representation> {
        let Some(store) = self.store.as_ref() else {
            return Vec::new();
        };
        store.representations(id).unwrap_or_else(|error| {
            eprintln!("pasty : Représentations illisibles : {error:#}");
            Vec::new()
        })
    }

    /// Ce que le Panneau montre. Lit d'abord le presse-papiers : un texte copié juste
    /// avant ⌘⇧V doit déjà y être, avec la bonne App source.
    fn panel_content(&mut self) -> PanelContent {
        self.poll();
        let items = self
            .store
            .as_ref()
            .map(|store| store.recent(PANEL_HISTORY_LIMIT, panel::PREVIEW_CHARS))
            .transpose()
            .unwrap_or_else(|error| {
                eprintln!("pasty : lecture de l'Historique impossible : {error:#}");
                None
            })
            .unwrap_or_default();
        PanelContent {
            available: self.store.is_some(),
            items,
            icons: self.icons.clone(),
            today: Timestamp::now().local_date(),
        }
    }
}

fn tiff_image(bytes: Vec<u8>) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Tiff, bytes))
}

fn main() {
    gpui_platform::application()
        .with_assets(assets::Assets)
        .run(|cx: &mut App| {
            cx.set_activation_policy(ActivationPolicy::Accessory);
            Panel::bind_keys(cx);
            Welcome::bind_keys(cx);

            let catalog = Rc::new(Catalog::load(resolve_language(
                sys_locale::get_locale().as_deref(),
            )));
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

            if let Some(marker) = data_dir::welcomed_marker()
                && data_dir::needs_welcome(&marker)
            {
                Welcome::open(catalog.clone(), marker, cx);
            }

            let history = Rc::new(RefCell::new(History::open()));
            cx.spawn({
                let history = history.clone();
                async move |cx| retention_loop(history, cx).await
            })
            .detach();
            cx.spawn({
                let history = history.clone();
                async move |cx| capture_loop(history, cx).await
            })
            .detach();
            cx.spawn(async move |cx| {
                // Garder l'icône et le raccourci vivants aussi longtemps que l'app.
                let _platform = (menu_bar, shortcut);
                run_event_loop(events, history, catalog, cx).await;
            })
            .detach();
        });
}

/// Capture chaque nouveau texte copié, tant que l'app tourne.
async fn capture_loop(history: Rc<RefCell<History>>, cx: &mut AsyncApp) {
    loop {
        cx.background_executor().timer(CLIPBOARD_POLL).await;
        history.borrow_mut().poll();
    }
}

/// Applique la Rétention au lancement, puis toutes les heures.
async fn retention_loop(history: Rc<RefCell<History>>, cx: &mut AsyncApp) {
    loop {
        history.borrow_mut().apply_retention();
        cx.background_executor().timer(RETENTION_INTERVAL).await;
    }
}

/// Traite les demandes du système jusqu'à la fin de l'app.
async fn run_event_loop(
    mut events: mpsc::UnboundedReceiver<PlatformEvent>,
    history: Rc<RefCell<History>>,
    catalog: Rc<Catalog>,
    cx: &mut AsyncApp,
) {
    let mut panel: Option<PanelWindow> = None;
    let copier: Copier = {
        let history = history.clone();
        Rc::new(move |id, format| history.borrow_mut().copy_for_paste(id, format))
    };
    let reader: RepresentationsReader = {
        let history = history.clone();
        Rc::new(move |id| history.borrow().representations(id))
    };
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
                // À retenir avant d'activer pasty, qui deviendrait sinon l'app au premier plan.
                let previous_app = PreviousApp::capture();
                let content = history.borrow_mut().panel_content();
                let catalog = catalog.clone();
                let copier = copier.clone();
                let reader = reader.clone();
                let started = Instant::now();
                let opening = cx.update(|cx| {
                    cx.activate(true);
                    cx.open_window(Panel::window_options(cx), move |window, cx| {
                        cx.new(|cx| {
                            Panel::new(content, catalog, previous_app, copier, reader, window, cx)
                        })
                    })
                });
                match opening.await {
                    Ok(window) => {
                        // Mesure de l'objectif « Panneau ouvert en moins de 50 ms ».
                        if std::env::var_os(TIMING_VAR).is_some() {
                            eprintln!("pasty : Panneau ouvert en {:?}", started.elapsed());
                        }
                        panel = Some(window);
                    }
                    Err(error) => eprintln!("pasty : ouverture du Panneau impossible : {error:#}"),
                }
            }
        }
    }
}
