//! Le Panneau : fenêtre flottante où l'utilisateur cherche et choisit un Élément.
//!
//! À gauche, l'Historique groupé par jour ; à droite, l'aperçu de l'Élément sélectionné
//! (texte, image, ou icône et nom des fichiers). Espace l'agrandit à tout le Panneau.
//! La bande du haut accueillera la recherche et les Filtres ; celle du bas, l'aide.
//! ⏎ colle l'Élément sélectionné dans l'app qui était au premier plan ([`Panel::paste`]).
//! Un Élément sensible est masqué (•••) tant qu'on ne le survole pas ou qu'on ne
//! maintient pas ⌥ ([`Reveal`]).

use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use chrono::NaiveDate;
use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, FocusHandle, FontWeight, Image, ImageFormat,
    KeyBinding, ListAlignment, ListState, Modifiers, ModifiersChangedEvent, MouseMoveEvent,
    ObjectFit, Resource, RetainAllImageCache, SharedString, Subscription, Window, WindowBounds,
    WindowHandle, WindowId, WindowKind, WindowOptions, actions, div, img, list, prelude::*, px,
    size,
};
use pasty_core::{ImageFiles, Item, ItemId, ItemKind};
use pasty_platform::{PreviousApp, accessibility_granted, file_icon_tiff, post_paste_keystroke};

use crate::{
    format,
    history::{Reveal, Row, Rows, Selection},
    i18n::Catalog,
    notice,
    theme::Theme,
};

actions!(
    panel,
    [Dismiss, SelectNext, SelectPrevious, Paste, ToggleEnlarged]
);

/// Remet l'Élément donné dans le presse-papiers (texte complet) et compte l'Utilisation.
/// Renvoie `false` si c'est impossible (Élément supprimé, presse-papiers refusé).
pub type Copier = Rc<dyn Fn(ItemId) -> bool>;

/// Attente maximale du retour de l'app précédente au premier plan avant ⌘V.
const FRONTMOST_POLL: Duration = Duration::from_millis(10);
const FRONTMOST_POLLS: u32 = 100;
/// Délai laissé à l'app revenue au premier plan pour rendre le focus à son champ.
const PASTE_SETTLE: Duration = Duration::from_millis(30);

/// Taille du Panneau en points.
const PANEL_SIZE: (f32, f32) = (720., 460.);

/// Contexte des raccourcis clavier propres au Panneau.
const KEY_CONTEXT: &str = "Panel";

/// Mesures, sur une grille de 4 pt.
const BAR_HEIGHT: f32 = 44.;
const HELP_HEIGHT: f32 = 28.;
const LIST_WIDTH: f32 = 300.;
const ROW_HEIGHT: f32 = 32.;
const ICON_SIZE: f32 = 16.;
const LABEL_WIDTH: f32 = 112.;
const THUMBNAIL_SIZE: f32 = 20.;
const FILE_ICON_SIZE: f32 = 64.;
const LARGE_FILE_ICON_SIZE: f32 = 128.;
const FACT_HEIGHT: f32 = 24.;
/// Marges de l'aperçu (horizontale, verticale) et de l'aperçu agrandi.
const PREVIEW_MARGIN: (f32, f32) = (24., 20.);
const ENLARGED_MARGIN: f32 = 16.;
/// Au-delà, la liste des fichiers d'un Élément s'arrête sur « et N autres ».
const MAX_FILE_ROWS: usize = 200;

/// Au-delà, l'aperçu tronque le contenu : l'afficher en entier figerait le Panneau.
pub const PREVIEW_CHARS: usize = 20_000;
/// Longueur maximale du résumé d'une ligne de la liste.
const ROW_CHARS: usize = 200;
/// Ce qu'affiche un Élément sensible masqué : toujours la même longueur, pour ne pas
/// trahir celle du secret.
const MASK: &str = "••••••••";

/// Icônes des apps, par identifiant de bundle.
pub type AppIcons = HashMap<String, Arc<Image>>;

/// Ce que le Panneau affiche à son ouverture.
pub struct PanelContent {
    /// Faux si l'Historique n'a pas pu être ouvert : rien n'est conservé.
    pub available: bool,
    /// Du plus récent au plus ancien ; textes limités à [`PREVIEW_CHARS`] caractères.
    pub items: Vec<Item>,
    pub icons: AppIcons,
    pub today: NaiveDate,
}

/// Vue racine du Panneau.
pub struct Panel {
    focus: FocusHandle,
    catalog: Rc<Catalog>,
    previous_app: Option<PreviousApp>,
    copier: Copier,
    /// Permission Accessibilité à l'ouverture : ⏎ colle, ou copie seulement.
    paste_allowed: bool,
    /// Vrai pendant l'aperçu agrandi (Espace).
    enlarged: bool,
    content: PanelContent,
    /// Images affichées (vignettes, aperçus), libérées à la fermeture du Panneau.
    images: Entity<RetainAllImageCache>,
    /// Icônes Finder des fichiers déjà affichés, demandées une fois par chemin. GPUI
    /// garde leur décodage dans son cache global : il y en a une par fichier distinct.
    file_icons: RefCell<HashMap<PathBuf, Option<Arc<Image>>>>,
    /// Existence des fichiers affichés, vérifiée une fois par ouverture du Panneau : un
    /// volume réseau absent ne fige pas chaque rendu.
    file_exists: RefCell<HashMap<PathBuf, bool>>,
    /// Taille totale des fichiers d'un Élément, lue une fois sur le disque.
    file_sizes: RefCell<HashMap<ItemId, Option<u64>>>,
    rows: Rows,
    selection: Selection,
    reveal: Reveal,
    list: ListState,
    _subscriptions: [Subscription; 2],
}

impl Panel {
    /// Enregistre les raccourcis du Panneau ; à appeler une fois au lancement.
    pub fn bind_keys(cx: &mut App) {
        cx.bind_keys([
            KeyBinding::new("escape", Dismiss, Some(KEY_CONTEXT)),
            KeyBinding::new("down", SelectNext, Some(KEY_CONTEXT)),
            KeyBinding::new("up", SelectPrevious, Some(KEY_CONTEXT)),
            KeyBinding::new("enter", Paste, Some(KEY_CONTEXT)),
            KeyBinding::new("space", ToggleEnlarged, Some(KEY_CONTEXT)),
        ]);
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

    /// `previous_app` : l'app au premier plan avant l'ouverture, à qui rendre le focus et
    /// où coller ; `copier` remet un Élément dans le presse-papiers.
    pub fn new(
        content: PanelContent,
        catalog: Rc<Catalog>,
        previous_app: Option<PreviousApp>,
        copier: Copier,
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
        // Passer du clair au sombre pendant que le Panneau est ouvert le redessine.
        let appearance = cx.observe_window_appearance(window, |_, _, cx| cx.notify());
        let rows = Rows::new(&content.items, content.today);
        let list = ListState::new(rows.rows.len(), ListAlignment::Top, px(200.));
        // Le repère de défilement est dessiné par le Panneau : le redessiner à chaque
        // défilement de la liste.
        let panel = cx.entity_id();
        list.set_scroll_handler(move |_, _, cx| cx.notify(panel));
        Panel {
            focus,
            catalog,
            previous_app,
            copier,
            paste_allowed: accessibility_granted(),
            enlarged: false,
            images: RetainAllImageCache::new(cx),
            file_icons: RefCell::default(),
            file_exists: RefCell::default(),
            file_sizes: RefCell::default(),
            selection: Selection::new(content.items.len()),
            reveal: Reveal::default(),
            content,
            rows,
            list,
            _subscriptions: [activation, appearance],
        }
    }

    /// Ferme le Panneau et rend le focus à l'app qui était au premier plan avant lui ;
    /// sans cela, la frappe suivante de l'utilisateur n'irait nulle part.
    pub fn close(&mut self, window: &mut Window, cx: &mut App) {
        let closing = window.window_handle().window_id();
        window.remove_window();
        let restored = self.previous_app.take().is_some_and(|app| app.restore());
        if !restored {
            hide_unless_other_windows(closing, cx);
        }
    }

    /// Colle l'Élément d'indice `index` de la liste affichée : point d'entrée unique du
    /// collage (⏎, et plus tard ⌘1…⌘9).
    ///
    /// L'Élément est remis dans le presse-papiers, le Panneau se ferme et l'app
    /// précédente revient au premier plan. Avec la permission Accessibilité, pasty y
    /// simule ⌘V ; sans elle, une mention invite à appuyer sur ⌘V. Sans app précédente,
    /// l'Élément est seulement copié.
    pub fn paste(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.content.items.get(index) else {
            return;
        };
        if !(self.copier)(item.id) {
            return;
        }
        let closing = window.window_handle().window_id();
        window.remove_window();
        let restored = self.previous_app.take().filter(PreviousApp::restore);
        match (
            after_copy(restored.is_some(), accessibility_granted()),
            restored,
        ) {
            (AfterCopy::Paste, Some(app)) => paste_when_frontmost(app, self.catalog.clone(), cx),
            (AfterCopy::Notice, _) => notice::show(self.catalog.clone(), cx),
            _ => hide_unless_other_windows(closing, cx),
        }
    }

    fn paste_selected(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.selection.index() {
            self.paste(index, window, cx);
        }
    }

    /// Échap réduit d'abord l'aperçu agrandi, puis ferme le Panneau.
    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.enlarged {
            self.enlarged = false;
            cx.notify();
        } else {
            self.close(window, cx);
        }
    }

    /// Espace ouvre ou ferme l'aperçu agrandi de l'Élément sélectionné.
    fn toggle_enlarged(&mut self, _: &ToggleEnlarged, _: &mut Window, cx: &mut Context<Self>) {
        self.enlarged = !self.enlarged && self.selected_item().is_some();
        cx.notify();
    }

    fn select_next(&mut self, _: &SelectNext, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.preview_image();
        self.selection.next();
        self.forget_image(before, window, cx);
        self.reveal_selection(cx);
    }

    fn select_previous(&mut self, _: &SelectPrevious, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.preview_image();
        self.selection.previous();
        self.forget_image(before, window, cx);
        self.reveal_selection(cx);
    }

    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.preview_image();
        self.selection.select(index);
        self.forget_image(before, window, cx);
        self.reveal.select(self.selected_id());
        cx.notify();
    }

    /// Image entière montrée par l'aperçu de l'Élément sélectionné.
    fn preview_image(&self) -> Option<PathBuf> {
        self.selected_item()
            .and_then(|item| item.image.as_ref())
            .map(|image| image.content.clone())
    }

    /// Libère l'image entière de l'Élément quitté : décodée, une capture d'écran pèse
    /// des dizaines de Mo, et parcourir l'Historique en accumulerait. Les vignettes
    /// restent.
    fn forget_image(&self, before: Option<PathBuf>, window: &mut Window, cx: &mut App) {
        if let Some(before) = before
            && self.preview_image().as_ref() != Some(&before)
        {
            self.images.update(cx, |images, cx| {
                images.remove(&Resource::from(before), window, cx);
            });
        }
    }

    /// ⌥ seul, maintenu, montre l'Élément sensible sélectionné ; relâché, il le masque.
    fn modifiers_changed(
        &mut self,
        event: &ModifiersChangedEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let held = event.modifiers == Modifiers::alt();
        self.reveal.hold_key(held, self.selected_id());
        cx.notify();
    }

    fn selected_id(&self) -> Option<ItemId> {
        self.selected_item().map(|item| item.id)
    }

    /// Fait défiler la liste jusqu'à l'Élément sélectionné. Pour le premier, on montre
    /// aussi l'en-tête de son jour.
    fn reveal_selection(&mut self, cx: &mut Context<Self>) {
        self.reveal.select(self.selected_id());
        if let Some(index) = self.selection.index() {
            let row = self.rows.row_of_item[index];
            let row = if index == 0 { 0 } else { row };
            self.list.scroll_to_reveal_item(row);
        }
        cx.notify();
    }

    fn selected_item(&self) -> Option<&Item> {
        self.selection
            .index()
            .and_then(|index| self.content.items.get(index))
    }

    fn render_row(
        &mut self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::for_appearance(window.appearance());
        match self.rows.rows[row] {
            // Chaque jour s'ouvre sur un filet, comme une nouvelle date dans un cahier.
            // Les lignes d'une liste GPUI ignorent les marges : l'espace au-dessus du filet
            // vient donc du rembourrage d'un conteneur.
            Row::Day(bucket) => div()
                .when(row > 0, |gap| gap.pt(px(8.)))
                .child(
                    div()
                        .when(row > 0, |header| {
                            header.border_t_1().border_color(theme.rule)
                        })
                        .px(px(16.))
                        .pt(px(16.))
                        .pb(px(4.))
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.ink_muted)
                        .child(format::day_header(
                            bucket,
                            self.content.today,
                            &self.catalog,
                        )),
                )
                .into_any_element(),
            Row::Item(index) => {
                let item = &self.content.items[index];
                let selected = self.selection.index() == Some(index);
                let masked = !self.reveal.row_shows(item);
                let (background, ink) = match (selected, masked) {
                    (true, _) => (theme.marker, theme.marker_ink),
                    (false, true) => (theme.list, theme.ink_muted),
                    (false, false) => (theme.list, theme.ink),
                };
                let id = item.id;
                let label = if masked {
                    MASK.to_owned()
                } else {
                    item_label(item, &self.catalog)
                };
                // La ligne occupe toute la largeur de la colonne, moins une marge : sans
                // ce conteneur, la marge pousserait le surligneur hors de la colonne.
                div()
                    .w_full()
                    .px(px(8.))
                    .child(
                        div()
                            .id(("item", index))
                            .w_full()
                            .px(px(8.))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .rounded(px(6.))
                            .bg(background)
                            .text_color(ink)
                            .when(!selected, |row| row.hover(|row| row.bg(theme.hover)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select(index, window, cx)
                            }))
                            .when(item.sensitive, |row| {
                                row.on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                    this.reveal.hover_row(id, *hovered);
                                    cx.notify();
                                }))
                            })
                            .child(self.app_icon(item, &theme))
                            // Une vignette trahirait un secret masqué.
                            .children((!masked).then(|| self.kind_mark(item, &theme)).flatten())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .child(label),
                            ),
                    )
                    .into_any_element()
            }
        }
    }

    /// Icône de l'App source, ou une pastille neutre si elle est inconnue.
    fn app_icon(&self, item: &Item, theme: &Theme) -> AnyElement {
        let icon = item
            .app
            .as_ref()
            .and_then(|app| app.bundle_id.as_ref())
            .and_then(|bundle_id| self.content.icons.get(bundle_id));
        match icon {
            Some(icon) => img(icon.clone())
                .size(px(ICON_SIZE))
                .flex_none()
                .into_any_element(),
            // Sans icône : l'initiale de l'app, ou une pastille vide si elle est inconnue.
            None => div()
                .size(px(ICON_SIZE))
                .flex_none()
                .rounded(px(4.))
                .bg(theme.key)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.ink_muted)
                .children(item.app.as_ref().and_then(|app| monogram(&app.name)))
                .into_any_element(),
        }
    }

    /// Vignette d'une image ou icône du premier fichier, entre l'icône d'App et le texte.
    fn kind_mark(&self, item: &Item, theme: &Theme) -> Option<AnyElement> {
        match item.kind {
            ItemKind::Text => None,
            ItemKind::Image => {
                let frame = || {
                    div()
                        .size(px(THUMBNAIL_SIZE))
                        .flex_none()
                        .rounded(px(4.))
                        .bg(theme.key)
                };
                let thumbnail = item
                    .image
                    .as_ref()
                    .and_then(|image| image.thumbnail.clone());
                Some(match thumbnail {
                    Some(path) => {
                        let key = theme.key;
                        img(path)
                            .size(px(THUMBNAIL_SIZE))
                            .flex_none()
                            .rounded(px(4.))
                            .object_fit(ObjectFit::Cover)
                            .with_fallback(move || {
                                div()
                                    .size(px(THUMBNAIL_SIZE))
                                    .rounded(px(4.))
                                    .bg(key)
                                    .into_any_element()
                            })
                            .into_any_element()
                    }
                    None => frame().into_any_element(),
                })
            }
            ItemKind::File => {
                let first = *item.file_paths().first()?;
                Some(self.file_icon_view(first, THUMBNAIL_SIZE, theme))
            }
        }
    }

    /// Icône Finder d'un fichier à la taille `side`, ou une pastille neutre.
    fn file_icon_view(&self, path: &Path, side: f32, theme: &Theme) -> AnyElement {
        match self.file_icon(path) {
            Some(icon) => img(icon).size(px(side)).flex_none().into_any_element(),
            None => div()
                .size(px(side))
                .flex_none()
                .rounded(px(4.))
                .bg(theme.key)
                .into_any_element(),
        }
    }

    fn exists(&self, path: &Path) -> bool {
        *self
            .file_exists
            .borrow_mut()
            .entry(path.to_path_buf())
            .or_insert_with(|| path.exists())
    }

    fn file_icon(&self, path: &Path) -> Option<Arc<Image>> {
        self.file_icons
            .borrow_mut()
            .entry(path.to_path_buf())
            .or_insert_with(|| {
                file_icon_tiff(path)
                    .map(|tiff| Arc::new(Image::from_bytes(ImageFormat::Tiff, tiff)))
            })
            .clone()
    }

    /// Taille affichée d'un Élément : l'image, les fichiers sur le disque, ou le texte.
    /// `None` quand aucun des fichiers n'existe plus.
    fn displayed_size(&self, item: &Item) -> Option<u64> {
        match item.kind {
            ItemKind::Text => Some(item.byte_size),
            ItemKind::Image => Some(item.image.as_ref().map_or(item.byte_size, |i| i.byte_size)),
            ItemKind::File => *self
                .file_sizes
                .borrow_mut()
                .entry(item.id)
                .or_insert_with(|| files_size(&item.file_paths())),
        }
    }

    /// Image entière, sans agrandissement au-delà de sa taille réelle, ajustée à
    /// `max` points et cernée d'un filet.
    fn picture(
        &self,
        image: &ImageFiles,
        max: (f32, f32),
        scale: f32,
        theme: &Theme,
    ) -> AnyElement {
        let (width, height) = fit(
            (image.width as f32 / scale, image.height as f32 / scale),
            (max.0 - 2., max.1 - 2.),
        );
        let missing = self.catalog.t("preview.image_missing").to_owned();
        let muted = theme.ink_muted;
        let picture = img(image.content.clone())
            .object_fit(ObjectFit::Contain)
            .with_fallback(move || {
                div()
                    .text_size(px(12.))
                    .text_color(muted)
                    .child(missing.clone())
                    .into_any_element()
            });
        let picture = if width > 0. && height > 0. {
            picture.w(px(width)).h(px(height))
        } else {
            // Dimensions inconnues : toute la place, l'image s'y ajuste.
            picture.w(px(max.0 - 2.)).h(px(max.1 - 2.))
        };
        div()
            .flex_none()
            .border_1()
            .border_color(theme.rule)
            .child(picture)
            .into_any_element()
    }

    /// Fichiers d'un Élément : un seul en grand (icône, nom, dossier), plusieurs en
    /// liste. Un fichier qui n'existe plus le dit.
    fn files_view(&self, item: &Item, icon_side: f32, theme: &Theme) -> AnyElement {
        let paths = item.file_paths();
        if let [path] = paths.as_slice() {
            let folder = path
                .parent()
                .map(|folder| folder.to_string_lossy().into_owned())
                .unwrap_or_default();
            return div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(4.))
                .child(
                    div()
                        .pb(px(8.))
                        .child(self.file_icon_view(path, icon_side, theme)),
                )
                .child(
                    div()
                        .max_w_full()
                        .text_center()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format::file_name(path)),
                )
                .child(
                    div()
                        .max_w_full()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(theme.ink_muted)
                        .child(folder),
                )
                .when(!self.exists(path), |view| {
                    view.child(
                        div()
                            .pt(px(8.))
                            .text_size(px(12.))
                            .text_color(theme.ink_muted)
                            .child(self.catalog.t("preview.file_missing").to_owned()),
                    )
                })
                .into_any_element();
        }
        let hidden = paths.len().saturating_sub(MAX_FILE_ROWS);
        div()
            .id(("files", item.id.0 as usize))
            .size_full()
            .overflow_y_scroll()
            .children(paths.iter().take(MAX_FILE_ROWS).map(|path| {
                let exists = self.exists(path);
                div()
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(self.file_icon_view(path, ICON_SIZE, theme))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.))
                            .when(!exists, |name| name.text_color(theme.ink_muted))
                            .child(format::file_name(path)),
                    )
            }))
            .when(hidden > 0, |list| {
                list.child(
                    div()
                        .h(px(ROW_HEIGHT))
                        .flex()
                        .items_center()
                        .text_size(px(12.))
                        .text_color(theme.ink_muted)
                        .child(format::more_files(hidden, &self.catalog)),
                )
            })
            .into_any_element()
    }

    /// Contenu de l'aperçu, masqué pour un Élément sensible tant qu'on ne le survole pas
    /// ou qu'on ne le révèle pas au clavier (⌥).
    fn revealable_content(
        &self,
        item: &Item,
        enlarged: bool,
        facts: usize,
        scale: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let content = if self.reveal.preview_shows(item) {
            self.content_view(item, enlarged, facts, scale, theme)
        } else {
            div()
                .map(|mask| {
                    if enlarged {
                        mask.p(px(ENLARGED_MARGIN))
                    } else {
                        mask.px(px(PREVIEW_MARGIN.0)).py(px(PREVIEW_MARGIN.1))
                    }
                })
                .text_size(px(13.))
                .line_height(px(20.))
                .child(MASK)
                .child(
                    div()
                        .mt(px(8.))
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .text_color(theme.ink_muted)
                        .child(self.catalog.t("preview.sensitive_hint").to_owned()),
                )
                .into_any_element()
        };
        let id = item.id;
        div()
            .id(("preview-reveal", id.0 as usize))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .when(item.sensitive, |area| {
                area.on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    this.reveal.hover_preview(id, *hovered);
                    cx.notify();
                }))
            })
            .child(content)
            .into_any_element()
    }

    /// Contenu de l'aperçu (ou de l'aperçu agrandi si `enlarged`).
    fn content_view(
        &self,
        item: &Item,
        enlarged: bool,
        facts: usize,
        scale: f32,
        theme: &Theme,
    ) -> AnyElement {
        let (margin_x, margin_y) = if enlarged {
            (ENLARGED_MARGIN, ENLARGED_MARGIN)
        } else {
            PREVIEW_MARGIN
        };
        let area = if enlarged {
            enlarged_area()
        } else {
            preview_area(facts)
        };
        let max = (area.0 - 2. * margin_x, area.1 - 2. * margin_y);
        let frame = div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .px(px(margin_x))
            .py(px(margin_y));
        match (item.kind, item.image.as_ref()) {
            (ItemKind::Image, Some(image)) => frame
                .flex()
                .items_center()
                .justify_center()
                .child(self.picture(image, max, scale, theme))
                .into_any_element(),
            (ItemKind::File, _) => {
                let side = if enlarged {
                    LARGE_FILE_ICON_SIZE
                } else {
                    FILE_ICON_SIZE
                };
                frame
                    .child(self.files_view(item, side, theme))
                    .into_any_element()
            }
            _ => frame
                // Un identifiant par Élément : changer de sélection remonte en haut.
                .id(("preview-content", item.id.0 as usize))
                .overflow_y_scroll()
                .text_size(px(13.))
                .line_height(px(20.))
                .child(preview_text(item))
                .into_any_element(),
        }
    }

    /// Repère de défilement : montre qu'il y a plus de lignes et où l'on se trouve.
    /// Absent quand toute la liste tient à l'écran.
    fn render_scroll_thumb(&self, theme: &Theme) -> Option<impl IntoElement> {
        let viewport = f32::from(self.list.viewport_bounds().size.height);
        let max = f32::from(self.list.max_offset_for_scrollbar().y);
        let offset = -f32::from(self.list.scroll_px_offset_for_scrollbar().y);
        let (top, height) = scroll_thumb(viewport, max, offset)?;
        Some(
            div()
                .absolute()
                .right(px(2.))
                .top(px(top))
                .w(px(4.))
                .h(px(height))
                .rounded(px(2.))
                .bg(theme.thumb),
        )
    }

    fn render_preview(
        &self,
        item: &Item,
        scale: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let catalog = &self.catalog;
        let app_name: SharedString = item.app.as_ref().map_or_else(
            || catalog.t("panel.unknown_app").to_owned().into(),
            |app| app.name.clone().into(),
        );
        let fact = |label: &str, value: AnyElement| {
            div()
                .flex()
                .items_center()
                .min_h(px(FACT_HEIGHT))
                .child(
                    div()
                        .w(px(LABEL_WIDTH))
                        .flex_none()
                        .text_color(theme.ink_muted)
                        .child(catalog.t(label).to_owned()),
                )
                .child(div().flex_1().min_w_0().child(value))
        };
        let dimensions = item
            .image
            .as_ref()
            .filter(|image| image.width > 0 && image.height > 0)
            .map(|image| format::dimensions(image.width, image.height));
        let size = self.displayed_size(item);
        let shown = usize::from(self.reveal.preview_shows(item));
        let facts = 3 + shown * (usize::from(dimensions.is_some()) + usize::from(size.is_some()));
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(theme.preview)
            .child(self.revealable_content(item, false, facts, scale, theme, cx))
            .child(
                div()
                    .flex_none()
                    .border_t_1()
                    .border_color(theme.rule)
                    .px(px(24.))
                    .py(px(12.))
                    .text_size(px(12.))
                    .child(fact(
                        "preview.app",
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(self.app_icon(item, theme))
                            .child(div().truncate().child(app_name))
                            .into_any_element(),
                    ))
                    .child(fact(
                        "preview.copied",
                        div()
                            .child(format::copied_at(
                                item.last_copied_at,
                                self.content.today,
                                catalog,
                            ))
                            .into_any_element(),
                    ))
                    // La taille d'un secret masqué trahirait sa longueur.
                    .when(self.reveal.preview_shows(item), |facts| {
                        facts
                            .children(dimensions.map(|dimensions| {
                                fact(
                                    "preview.dimensions",
                                    div().child(dimensions).into_any_element(),
                                )
                            }))
                            .children(size.map(|size| {
                                fact(
                                    "preview.size",
                                    div().child(format::size(size, catalog)).into_any_element(),
                                )
                            }))
                    })
                    .child(fact(
                        "preview.uses",
                        div().child(item.uses.to_string()).into_any_element(),
                    )),
            )
    }

    fn render_empty(&self, theme: &Theme) -> impl IntoElement {
        let (title, hint) = if self.content.available {
            ("panel.empty", "panel.empty_hint")
        } else {
            ("panel.unavailable", "panel.unavailable_hint")
        };
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .bg(theme.preview)
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.catalog.t(title).to_owned()),
            )
            .child(
                div()
                    .max_w(px(320.))
                    .text_center()
                    .text_size(px(12.))
                    .text_color(theme.ink_muted)
                    .child(self.catalog.t(hint).to_owned()),
            )
    }

    fn render_help(&self, theme: &Theme) -> impl IntoElement {
        let hints = |keys: &[&str], label: &str| {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .children(keys.iter().map(|key| keycap(key.to_string(), theme)))
                .child(self.catalog.t(label).to_owned())
        };
        let hint = |keys: &str, label: &str| hints(&[keys], label);
        let space = self.catalog.t("key.space");
        div()
            .flex_none()
            .h(px(HELP_HEIGHT))
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(16.))
            .border_t_1()
            .border_color(theme.rule)
            .bg(theme.shell)
            .text_size(px(11.))
            .text_color(theme.ink_muted)
            .when(!self.content.items.is_empty(), |bar| {
                bar.child(hint("⏎", paste_label(self.paste_allowed)))
                    .child(hint("↑ ↓", "help.navigate"))
            })
            .when(
                self.selected_item().is_some_and(|item| item.sensitive),
                |bar| bar.child(hint("⌥", "help.reveal")),
            )
            .map(|bar| {
                if self.enlarged {
                    bar.child(hints(&[space, "esc"], "help.shrink"))
                } else if self.content.items.is_empty() {
                    bar.child(hint("esc", "help.close"))
                } else {
                    bar.child(hint(space, "help.enlarge"))
                        .child(hint("esc", "help.close"))
                }
            })
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_appearance(window.appearance());
        let scale = window.scale_factor();
        let enlarged = self.selected_item().filter(|_| self.enlarged);
        let title: SharedString = match enlarged {
            Some(item) if self.reveal.preview_shows(item) => item_label(item, &self.catalog).into(),
            Some(_) => MASK.into(),
            None => self.catalog.t("panel.title").to_owned().into(),
        };
        let body = match self.selected_item() {
            Some(item) if self.enlarged => div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .bg(theme.preview)
                .child(self.revealable_content(item, true, 0, scale, &theme, cx))
                .into_any_element(),
            None => div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(self.render_empty(&theme))
                .into_any_element(),
            Some(item) => div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(
                    div()
                        .w(px(LIST_WIDTH))
                        .flex_none()
                        .h_full()
                        .bg(theme.list)
                        .border_r_1()
                        .border_color(theme.rule)
                        .relative()
                        .child(
                            list(self.list.clone(), cx.processor(Self::render_row))
                                .size_full()
                                .pb(px(8.)),
                        )
                        .children(self.render_scroll_thumb(&theme)),
                )
                .child(self.render_preview(item, scale, &theme, cx))
                .into_any_element(),
        };
        div()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::paste_selected))
            .on_action(cx.listener(Self::toggle_enlarged))
            .image_cache(self.images.clone())
            .on_modifiers_changed(cx.listener(Self::modifiers_changed))
            .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| {
                if this.reveal.mouse_moved() {
                    cx.notify();
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .font_family(".SystemUIFont")
            .bg(theme.shell)
            .text_color(theme.ink)
            .child(
                // Place réservée à la recherche et aux Filtres.
                div()
                    .flex_none()
                    .h(px(BAR_HEIGHT))
                    .px(px(16.))
                    .flex()
                    .items_center()
                    .border_b_1()
                    .border_color(theme.rule)
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(div().min_w_0().truncate().child(title)),
            )
            .child(body)
            .child(self.render_help(&theme))
    }
}

/// Simule ⌘V dès que l'app précédente est revenue au premier plan ; sinon, la frappe
/// irait à une autre app. Abandonne au bout d'une seconde.
fn paste_when_frontmost(app: PreviousApp, catalog: Rc<Catalog>, cx: &mut App) {
    cx.spawn(async move |cx| {
        for _ in 0..FRONTMOST_POLLS {
            if app.is_frontmost() {
                cx.background_executor().timer(PASTE_SETTLE).await;
                if !post_paste_keystroke() {
                    eprintln!("pasty : frappe ⌘V impossible à simuler");
                }
                return;
            }
            cx.background_executor().timer(FRONTMOST_POLL).await;
        }
        // Pas de frappe à l'aveugle : l'Élément est copié, l'utilisateur colle lui-même.
        eprintln!("pasty : l'app précédente n'est pas revenue au premier plan, collage annulé");
        cx.update(|cx| notice::show(catalog, cx));
    })
    .detach();
}

/// Ce que ⏎ fait une fois l'Élément copié.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AfterCopy {
    /// Simuler ⌘V dans l'app précédente, revenue au premier plan.
    Paste,
    /// Sans la permission Accessibilité : inviter à appuyer sur ⌘V.
    Notice,
    /// Aucune app où revenir : l'Élément reste simplement copié.
    CopyOnly,
}

/// `restored` : l'app précédente existe et revient au premier plan.
fn after_copy(restored: bool, granted: bool) -> AfterCopy {
    match (restored, granted) {
        (false, _) => AfterCopy::CopyOnly,
        (true, true) => AfterCopy::Paste,
        (true, false) => AfterCopy::Notice,
    }
}

/// Rend la main quand aucune app n'est à réactiver : masque pasty, sauf si une autre de
/// ses fenêtres (l'Accueil, une mention) est ouverte et doit rester visible.
fn hide_unless_other_windows(closing: WindowId, cx: &mut App) {
    if !cx
        .windows()
        .iter()
        .any(|window| window.window_id() != closing)
    {
        cx.hide();
    }
}

/// Libellé de ⏎ dans la barre d'aide : sans la permission, ⏎ copie seulement.
fn paste_label(allowed: bool) -> &'static str {
    if allowed { "help.paste" } else { "help.copy" }
}

/// Touche dessinée comme un keycap : barre d'aide, mention, Accueil.
pub fn keycap(label: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .px(px(4.))
        .rounded(px(4.))
        .bg(theme.key)
        .text_color(theme.ink)
        .child(label.into())
}

/// Résumé d'un Élément sur une ligne : espaces et retours à la ligne réduits à un espace,
/// au plus [`ROW_CHARS`] caractères, même pour un texte sans espaces.
fn summary(text: &str) -> String {
    text.split_whitespace()
        .flat_map(|word| std::iter::once(' ').chain(word.chars()))
        .skip(1)
        .take(ROW_CHARS)
        .collect()
}

/// Position et hauteur du repère de défilement, pour une vue de `viewport` points sur un
/// contenu qui défile de `max` points, déjà défilé de `offset`.
fn scroll_thumb(viewport: f32, max: f32, offset: f32) -> Option<(f32, f32)> {
    const MIN_THUMB: f32 = 24.;
    const INSET: f32 = 4.;
    if viewport <= 0. || max <= 0. {
        return None;
    }
    let track = viewport - 2. * INSET;
    let height = (track * viewport / (viewport + max)).clamp(MIN_THUMB.min(track), track);
    let top = INSET + (track - height) * (offset / max).clamp(0., 1.);
    Some((top, height))
}

/// Initiale d'une app sans icône (« M » pour Mail).
fn monogram(name: &str) -> Option<String> {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
}

/// Texte d'une ligne de la liste ; un Élément fait seulement d'espaces reste visible.
fn row_label(text: &str, catalog: &Catalog) -> String {
    let summary = summary(text);
    if summary.is_empty() {
        catalog.t("panel.blank").to_owned()
    } else {
        summary
    }
}

/// Texte d'une ligne de la liste et titre de l'aperçu agrandi, selon le Type d'élément.
fn item_label(item: &Item, catalog: &Catalog) -> String {
    match item.kind {
        ItemKind::Text => row_label(&item.text, catalog),
        ItemKind::Image => item.image.as_ref().map_or_else(
            || format::image_label(0, 0, catalog),
            |image| format::image_label(image.width, image.height, catalog),
        ),
        ItemKind::File => format::files_label(&item.file_paths(), catalog),
    }
}

/// Taille totale des fichiers qui existent encore ; `None` si aucun n'existe.
fn files_size(paths: &[&Path]) -> Option<u64> {
    paths
        .iter()
        .filter_map(|path| std::fs::metadata(path).ok())
        .map(|metadata| metadata.len())
        .reduce(|a, b| a.saturating_add(b))
}

/// Dimensions affichées d'une image de `natural` points dans `max` points : réduite
/// pour tenir en gardant ses proportions, jamais agrandie.
fn fit(natural: (f32, f32), max: (f32, f32)) -> (f32, f32) {
    let (width, height) = natural;
    if width <= 0. || height <= 0. {
        return (0., 0.);
    }
    let scale = (max.0 / width).min(max.1 / height).clamp(0., 1.);
    (width * scale, height * scale)
}

/// Place du contenu dans l'aperçu (sans ses marges), au-dessus de `facts` faits.
fn preview_area(facts: usize) -> (f32, f32) {
    let facts_height = 2. * 12. + 1. + FACT_HEIGHT * facts as f32;
    (
        PANEL_SIZE.0 - LIST_WIDTH - 1.,
        PANEL_SIZE.1 - BAR_HEIGHT - HELP_HEIGHT - facts_height,
    )
}

/// Place du contenu dans l'aperçu agrandi : tout le corps du Panneau.
fn enlarged_area() -> (f32, f32) {
    (PANEL_SIZE.0, PANEL_SIZE.1 - BAR_HEIGHT - HELP_HEIGHT)
}

/// Contenu montré dans l'aperçu, marqué « … » quand ce n'est que son début.
fn preview_text(item: &Item) -> String {
    if item.is_excerpt() {
        format!("{}…", item.text)
    } else {
        item.text.clone()
    }
}

/// Fenêtre du Panneau actuellement ouverte, s'il y en a une.
pub type PanelWindow = WindowHandle<Panel>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_shrink_to_fit_but_never_grow() {
        assert_eq!(fit((100., 50.), (400., 400.)), (100., 50.));
        assert_eq!(fit((800., 400.), (400., 400.)), (400., 200.));
        assert_eq!(fit((400., 800.), (400., 200.)), (100., 200.));
        assert_eq!(fit((0., 10.), (400., 400.)), (0., 0.));
    }

    #[test]
    fn the_preview_area_leaves_room_for_the_facts() {
        let (width, height) = preview_area(4);
        assert_eq!(width, 419.);
        assert_eq!(height, 460. - 44. - 28. - 25. - 96.);
        assert!(preview_area(5).1 < height);
        assert_eq!(enlarged_area(), (720., 388.));
    }

    #[test]
    fn items_are_labelled_by_kind() {
        let catalog = Catalog::load(pasty_core::Language::Fr);
        let mut item = Item {
            id: pasty_core::ItemId(1),
            kind: ItemKind::File,
            text: "/Users/x/a.pdf\n/Users/x/b.txt".into(),
            image: None,
            byte_size: 28,
            app: None,
            first_copied_at: pasty_core::Timestamp(0),
            last_copied_at: pasty_core::Timestamp(0),
            uses: 1,
            sensitive: false,
        };
        assert_eq!(item_label(&item, &catalog), "a.pdf et 1 autre");
        item.kind = ItemKind::Image;
        assert_eq!(item_label(&item, &catalog), "Image");
        item.image = Some(ImageFiles {
            content: "/tmp/1.bin".into(),
            byte_size: 10,
            thumbnail: None,
            width: 640,
            height: 480,
        });
        assert_eq!(item_label(&item, &catalog), "Image 640 × 480");
        item.kind = ItemKind::Text;
        assert_eq!(item_label(&item, &catalog), "/Users/x/a.pdf /Users/x/b.txt");
    }

    #[test]
    fn missing_files_have_no_size() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        std::fs::write(&file, b"12345").unwrap();
        let gone = dir.path().join("parti.txt");
        assert_eq!(files_size(&[&file, &gone]), Some(5));
        assert_eq!(files_size(&[&gone]), None);
    }

    #[test]
    fn summaries_fit_on_one_line() {
        assert_eq!(summary("  Bonjour\n\tà   tous  "), "Bonjour à tous");
        assert_eq!(summary(" \n "), "");
        let long = "mot ".repeat(500);
        assert_eq!(summary(&long).chars().count(), ROW_CHARS);
        let token = "x".repeat(1_000_000);
        assert_eq!(summary(&token).chars().count(), ROW_CHARS);
    }

    #[test]
    fn the_scroll_thumb_follows_the_offset_and_hides_when_everything_fits() {
        assert_eq!(scroll_thumb(400., 0., 0.), None);
        assert_eq!(scroll_thumb(0., 100., 0.), None);
        let (top, height) = scroll_thumb(400., 400., 0.).unwrap();
        assert_eq!((top, height), (4., 196.));
        let (bottom, _) = scroll_thumb(400., 400., 400.).unwrap();
        assert_eq!(bottom, 4. + 392. - 196.);
        // Une très longue liste garde un repère saisissable.
        assert_eq!(scroll_thumb(400., 1_000_000., 0.).unwrap().1, 24.);
    }

    #[test]
    fn app_monograms_use_the_first_letter() {
        assert_eq!(monogram("mail").as_deref(), Some("M"));
        assert_eq!(monogram("  1Password").as_deref(), Some("1"));
        assert_eq!(monogram("…"), None);
    }

    #[test]
    fn enter_pastes_only_into_a_restored_app_with_the_permission() {
        assert_eq!(after_copy(true, true), AfterCopy::Paste);
        assert_eq!(after_copy(true, false), AfterCopy::Notice);
        assert_eq!(after_copy(false, true), AfterCopy::CopyOnly);
        assert_eq!(after_copy(false, false), AfterCopy::CopyOnly);
    }

    #[test]
    fn enter_only_copies_without_the_accessibility_permission() {
        let catalog = Catalog::load(pasty_core::Language::Fr);
        assert_eq!(catalog.t(paste_label(true)), "Coller");
        assert_eq!(catalog.t(paste_label(false)), "Copier");
    }

    #[test]
    fn blank_items_get_a_visible_label() {
        let catalog = Catalog::load(pasty_core::Language::Fr);
        assert_eq!(row_label(" \n\t", &catalog), "Espaces seulement");
        assert_eq!(row_label("a  b", &catalog), "a b");
    }

    #[test]
    fn excerpts_are_marked_in_the_preview() {
        let mut item = Item {
            id: pasty_core::ItemId(1),
            kind: ItemKind::Text,
            text: "début".into(),
            image: None,
            byte_size: 6,
            app: None,
            first_copied_at: pasty_core::Timestamp(0),
            last_copied_at: pasty_core::Timestamp(0),
            uses: 1,
            sensitive: false,
        };
        assert_eq!(preview_text(&item), "début");
        item.byte_size = 60_000;
        assert_eq!(preview_text(&item), "début…");
    }
}
