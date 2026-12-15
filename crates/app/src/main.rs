//! pasty : gestionnaire de presse-papiers macOS.
//!
//! Point d'entrée : installe l'icône de barre des menus et le raccourci global, capture
//! ce que l'utilisateur copie, puis affiche ou masque le Panneau à la demande. Au premier
//! lancement, affiche l'Accueil.

mod action_menu;
mod assets;
mod data_dir;
mod format;
mod history;
mod i18n;
mod notice;
mod panel;
mod search_field;
mod theme;
mod welcome;

use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use futures::{StreamExt, channel::mpsc};
use gpui::{ActivationPolicy, App, AppContext, AsyncApp, Image, ImageFormat};
use pasty_core::{
    AppSource, Collection, CollectionId, ItemId, PasteFormat, Representation, Thumbnail, Timestamp,
    resolve_language, thumbnail,
};
use pasty_platform::{
    Clip, ClipboardWatcher, Confirmation, Copied, FrontApp, GlobalShortcut, MenuBar, MenuLabels,
    PlatformEvent, PreviousApp, Shortcut, confirm, recognize_text,
};
use pasty_store::{CopiedText, ImageToRead, NewImage, PasteContent, Pasted, Store};

use crate::{
    i18n::Catalog,
    panel::{AppIcons, HistoryAccess, Panel, PanelContent, PanelWindow},
    welcome::Welcome,
};

/// Intervalle entre deux lectures du presse-papiers : macOS ne signale pas les copies.
const CLIPBOARD_POLL: Duration = Duration::from_millis(300);

/// Attente avant de chercher à nouveau une image à lire, quand toutes l'ont été.
const TEXT_READING_POLL: Duration = Duration::from_secs(1);

/// Attente avant de relire une image dont le texte n'a pas pu être enregistré.
const TEXT_READING_RETRY: Duration = Duration::from_secs(60);

/// Intervalle entre deux passages de la Rétention, après celui du lancement.
const RETENTION_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// Variable d'environnement qui ouvre le Panneau au lancement (build de développement).
const OPEN_PANEL_VAR: &str = "PASTY_OPEN_PANEL";

/// Variable d'environnement qui affiche le temps d'ouverture du Panneau.
const TIMING_VAR: &str = "PASTY_TIMING";

/// Nombre d'Éléments chargés à l'ouverture du Panneau.
const PANEL_HISTORY_LIMIT: usize = 1_000;

/// État partagé par la Capture et le Panneau, sur le thread principal.
struct History {
    store: Option<Store>,
    icons: AppIcons,
    watcher: ClipboardWatcher,
    /// Images capturées dont la vignette reste à calculer (Élément, fichier de l'image).
    thumbnails_to_make: Vec<(ItemId, PathBuf)>,
    /// Pause de capture demandée depuis la barre des menus. Jamais enregistrée : elle
    /// est levée au redémarrage.
    paused: bool,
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
        let thumbnails_to_make = store
            .as_ref()
            .and_then(|store| store.images_without_thumbnail().ok())
            .unwrap_or_default();
        History {
            store,
            icons,
            watcher: ClipboardWatcher::new(),
            // Vignettes que pasty n'a pas eu le temps de calculer avant de quitter.
            thumbnails_to_make,
            paused: false,
        }
    }

    /// Met en pause ou reprend la Capture. Ce qui a été copié pendant la pause n'est
    /// pas capturé à la reprise, même si c'est encore dans le presse-papiers.
    fn set_paused(&mut self, paused: bool) {
        if paused {
            // Une copie faite juste avant la pause, pas encore lue, reste capturée.
            self.poll();
        } else {
            // Une copie faite pendant la pause, pas encore vue, ne l'est jamais.
            self.watcher.skip();
        }
        self.paused = paused;
    }

    /// « Effacer l'historique » confirmé : tout part, sauf les Épingles et les
    /// Collections.
    fn clear(&mut self) {
        let Some(store) = self.store.as_mut() else {
            return;
        };
        match store.clear_history() {
            Ok(_) => {
                // Ne garder que les vignettes en attente d'images encore là.
                self.thumbnails_to_make = store.images_without_thumbnail().unwrap_or_default();
            }
            Err(error) => eprintln!("pasty : effacement de l'Historique impossible : {error:#}"),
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

    /// Capture ce qui a été copié depuis la dernière lecture, sauf pendant une Pause
    /// de capture. La vignette d'une nouvelle
    /// image viendra plus tard ([`History::thumbnails_to_make`]).
    fn poll(&mut self) {
        if self.paused {
            self.watcher.skip();
            return;
        }
        if let Some(Copied {
            clip,
            representations,
            app,
            sensitive,
        }) = self.watcher.poll()
        {
            self.capture(&clip, &representations, app, sensitive);
        }
    }

    /// Enregistre la vignette calculée pour l'image `id`.
    fn save_thumbnail(&mut self, id: ItemId, thumbnail: &Thumbnail) {
        if let Some(store) = self.store.as_mut()
            && let Err(error) = store.set_thumbnail(id, thumbnail)
        {
            eprintln!("pasty : vignette non enregistrée : {error:#}");
        }
    }

    /// La prochaine image dont lire le texte (OCR) ; jamais un Élément sensible.
    fn next_image_to_read(&self) -> Option<ImageToRead> {
        let store = self.store.as_ref()?;
        store
            .next_image_to_read()
            .inspect_err(|error| eprintln!("pasty : images à lire introuvables : {error:#}"))
            .ok()
            .flatten()
    }

    /// Enregistre le texte lu dans l'image `image`. Renvoie `false` en cas d'échec.
    fn save_recognized_text(&mut self, image: &ImageToRead, text: &str) -> bool {
        let Some(store) = self.store.as_mut() else {
            return false;
        };
        match store.set_recognized_text(image, text) {
            Ok(()) => true,
            Err(error) => {
                eprintln!("pasty : texte de l'image non enregistré : {error:#}");
                false
            }
        }
    }

    /// Enregistre une copie (avec les autres Représentations d'un texte), et l'icône de
    /// son App source si elle manque encore.
    fn capture(
        &mut self,
        clip: &Clip,
        representations: &[Representation],
        front: Option<FrontApp>,
        sensitive: bool,
    ) {
        let Some(store) = self.store.as_mut() else {
            return;
        };
        let app = front.as_ref().map(|app| AppSource {
            bundle_id: app.bundle_id.clone(),
            name: app.name.clone(),
        });
        let now = Timestamp::now();
        let captured = match clip {
            Clip::Text(text) => store.capture_rich_text(
                CopiedText {
                    text,
                    representations,
                    app: app.as_ref(),
                    sensitive,
                },
                now,
            ),
            Clip::Files(paths) => store.capture_files(paths, app.as_ref(), sensitive, now),
            Clip::Image(image) => store.capture_image(
                &NewImage {
                    bytes: &image.bytes,
                    uti: &image.uti,
                    thumbnail: None,
                    text: &image.text,
                    sensitive,
                },
                app.as_ref(),
                now,
            ),
        };
        let captured = match captured {
            Ok(captured) => captured,
            Err(error) => {
                eprintln!("pasty : Capture impossible : {error:#}");
                return;
            }
        };
        // Décoder une grande capture d'écran prendrait plus d'une image à l'écran : la
        // vignette d'une nouvelle image se calcule hors du thread principal.
        if let (Clip::Image(_), Some(captured)) = (clip, captured)
            && captured.is_new
            && let Some(content) = store
                .binary_paths(captured.id)
                .ok()
                .and_then(|p| p.into_iter().next())
        {
            self.thumbnails_to_make.push((captured.id, content));
        }
        let Some((front, bundle_id)) = front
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

    /// Remet l'Élément `id` dans le presse-papiers pour le coller (texte complet avec
    /// toutes ses Représentations ou sans mise en forme selon `format`, image ou
    /// fichiers, marqués confidentiels s'il est sensible) et compte l'Utilisation. Ce
    /// changement du presse-papiers n'est pas recapturé.
    fn copy_for_paste(&mut self, id: ItemId, format: PasteFormat) -> bool {
        let Some(store) = self.store.as_mut() else {
            return false;
        };
        let pasted = store.use_for_paste(id, format, Timestamp::now());
        let Pasted { content, sensitive } = match pasted {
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
        let written = match content {
            PasteContent::Text(text) => self.watcher.write_text(&text, sensitive),
            PasteContent::RichText {
                text,
                representations,
            } => self.watcher.write_rich(&text, &representations, sensitive),
            PasteContent::Files(paths) => self.watcher.write_files(&paths, sensitive),
            PasteContent::Image { path, uti, text } => match std::fs::read(&path) {
                Ok(bytes) => self.watcher.write_image(&bytes, &uti, &text, sensitive),
                Err(error) => {
                    eprintln!("pasty : image {} illisible : {error}", path.display());
                    // Sans l'image, son adresse reste utile si elle en a une.
                    !text.is_empty() && self.watcher.write_text(&text, sensitive)
                }
            },
        };
        if !written {
            eprintln!("pasty : presse-papiers refusé, rien à coller");
        }
        written
    }

    /// Le début des Représentations enrichies de l'Élément `id`, pour son aperçu.
    fn representations(&self, id: ItemId) -> Vec<Representation> {
        let Some(store) = self.store.as_ref() else {
            return Vec::new();
        };
        store
            .representation_heads(id, panel::PREVIEW_SOURCE_BYTES)
            .unwrap_or_else(|error| {
                eprintln!("pasty : Représentations illisibles : {error:#}");
                Vec::new()
            })
    }

    /// Épingle ou désépingle l'Élément `id` (⌘P dans le Panneau).
    fn set_pinned(&mut self, id: ItemId, pinned: bool) -> bool {
        let Some(store) = self.store.as_mut() else {
            return false;
        };
        match store.set_pinned(id, pinned, Timestamp::now()) {
            Ok(changed) => changed,
            Err(error) => {
                eprintln!("pasty : Épingle non enregistrée : {error:#}");
                false
            }
        }
    }

    /// Range l'Élément `id` dans une Collection, ou l'en retire (Menu d'actions).
    fn set_collection(&mut self, id: ItemId, collection: Option<CollectionId>) -> bool {
        let Some(store) = self.store.as_mut() else {
            return false;
        };
        match store.set_collection(id, collection) {
            Ok(changed) => changed,
            Err(error) => {
                eprintln!("pasty : Collection non enregistrée : {error:#}");
                false
            }
        }
    }

    /// Crée la Collection `name`, ou retrouve celle qui porte déjà ce nom.
    fn create_collection(&mut self, name: &str) -> Option<Collection> {
        let store = self.store.as_mut()?;
        store
            .create_collection(name, Timestamp::now())
            .inspect_err(|error| eprintln!("pasty : Collection non créée : {error:#}"))
            .ok()
    }

    /// Supprime l'Élément `id` et ses binaires (⌘⌫ dans le Panneau).
    fn delete(&mut self, id: ItemId) -> bool {
        let Some(store) = self.store.as_mut() else {
            return false;
        };
        match store.delete_item(id) {
            Ok(_) => true,
            Err(error) => {
                eprintln!("pasty : suppression impossible : {error:#}");
                false
            }
        }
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
        let collections = self
            .store
            .as_ref()
            .map(Store::collections)
            .transpose()
            .unwrap_or_else(|error| {
                eprintln!("pasty : lecture des Collections impossible : {error:#}");
                None
            })
            .unwrap_or_default();
        PanelContent {
            available: self.store.is_some(),
            items,
            collections,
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
                pause: catalog.t("menu.pause").to_owned(),
                resume: catalog.t("menu.resume").to_owned(),
                clear_history: catalog.t("menu.clear_history").to_owned(),
                settings: catalog.t("menu.settings").to_owned(),
                quit: catalog.t("menu.quit").to_owned(),
                paused_tooltip: catalog.t("menu.paused_tooltip").to_owned(),
            };
            let menu_bar = match MenuBar::install(labels, Shortcut::DEFAULT, events_tx.clone()) {
                Ok(menu_bar) => Some(menu_bar),
                Err(error) => {
                    eprintln!("pasty : icône de barre des menus indisponible : {error:#}");
                    None
                }
            };
            // Build de développement : `PASTY_OPEN_PANEL` ouvre le Panneau au lancement, pour
            // les captures d'écran sans simuler de frappe.
            if cfg!(debug_assertions) && std::env::var_os(OPEN_PANEL_VAR).is_some() {
                events_tx.unbounded_send(PlatformEvent::TogglePanel).ok();
            }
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
            cx.spawn({
                let history = history.clone();
                async move |cx| text_reading_loop(history, cx).await
            })
            .detach();
            cx.spawn(async move |cx| {
                // Garder le raccourci vivant aussi longtemps que l'app ; l'icône vit dans
                // la boucle, qui la met à jour.
                let _shortcut = shortcut;
                run_event_loop(events, history, catalog, menu_bar, cx).await;
            })
            .detach();
        });
}

/// Capture chaque nouvelle copie, tant que l'app tourne, puis calcule hors du thread
/// principal les vignettes des nouvelles images (y compris celles capturées à
/// l'ouverture du Panneau).
async fn capture_loop(history: Rc<RefCell<History>>, cx: &mut AsyncApp) {
    loop {
        cx.background_executor().timer(CLIPBOARD_POLL).await;
        history.borrow_mut().poll();
        let jobs = std::mem::take(&mut history.borrow_mut().thumbnails_to_make);
        for (id, content) in jobs {
            let made = cx
                .background_executor()
                .spawn(async move {
                    std::fs::read(content)
                        .ok()
                        .and_then(|bytes| thumbnail(&bytes))
                })
                .await;
            if let Some(made) = made {
                history.borrow_mut().save_thumbnail(id, &made);
            }
        }
    }
}

/// Lit le texte des images (OCR local, Vision) pour la recherche, une à la fois et
/// hors du thread principal, qui ne fait que lire et écrire la base : la plus récente
/// d'abord, puis celles gardées avant le lancement. Une image illisible reçoit un texte
/// vide et n'est pas relue.
async fn text_reading_loop(history: Rc<RefCell<History>>, cx: &mut AsyncApp) {
    loop {
        let next = history.borrow().next_image_to_read();
        let Some(image) = next else {
            cx.background_executor().timer(TEXT_READING_POLL).await;
            continue;
        };
        let content = image.file.clone();
        let text = cx
            .background_executor()
            .spawn(async move {
                std::fs::read(&content)
                    .map_err(anyhow::Error::from)
                    .and_then(|bytes| recognize_text(&bytes))
                    .unwrap_or_else(|error| {
                        eprintln!("pasty : texte de l'image illisible : {error:#}");
                        String::new()
                    })
            })
            .await;
        if !history.borrow_mut().save_recognized_text(&image, &text) {
            // Ne pas relire la même image en boucle tant que la base refuse.
            cx.background_executor().timer(TEXT_READING_RETRY).await;
        }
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
    menu_bar: Option<MenuBar>,
    cx: &mut AsyncApp,
) {
    let mut panel: Option<PanelWindow> = None;
    let copier = {
        let history = history.clone();
        Rc::new(move |id, format| history.borrow_mut().copy_for_paste(id, format))
    };
    let access = HistoryAccess {
        copier,
        deleter: {
            let history = history.clone();
            Rc::new(move |id| history.borrow_mut().delete(id))
        },
        pinner: {
            let history = history.clone();
            Rc::new(move |id, pinned| history.borrow_mut().set_pinned(id, pinned))
        },
        collector: {
            let history = history.clone();
            Rc::new(move |id, collection| history.borrow_mut().set_collection(id, collection))
        },
        creator: {
            let history = history.clone();
            Rc::new(move |name: &str| history.borrow_mut().create_collection(name))
        },
        reader: {
            let history = history.clone();
            Rc::new(move |id| history.borrow().representations(id))
        },
    };
    while let Some(event) = events.next().await {
        match event {
            PlatformEvent::Quit => cx.update(|cx| cx.quit()),
            PlatformEvent::ToggleCapturePause => {
                let paused = !history.borrow().paused;
                history.borrow_mut().set_paused(paused);
                if let Some(menu_bar) = &menu_bar {
                    menu_bar.show_paused(paused);
                }
            }
            PlatformEvent::ClearHistory => {
                // La Capture continue pendant que le dialogue est ouvert ; les autres
                // demandes attendent sa réponse.
                let confirmed = confirm(Confirmation {
                    title: catalog.t("clear.title").to_owned(),
                    message: catalog.t("clear.message").to_owned(),
                    confirm: catalog.t("clear.confirm").to_owned(),
                    cancel: catalog.t("clear.cancel").to_owned(),
                })
                .await
                .unwrap_or(false);
                if confirmed {
                    history.borrow_mut().clear();
                }
            }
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
                let access = access.clone();
                let started = Instant::now();
                let opening = cx.update(|cx| {
                    cx.activate(true);
                    cx.open_window(Panel::window_options(cx), move |window, cx| {
                        cx.new(|cx| Panel::new(content, catalog, previous_app, access, window, cx))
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
