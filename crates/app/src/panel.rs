//! Le Panneau : fenêtre flottante où l'utilisateur cherche et choisit un Élément.
//!
//! À gauche, l'Historique groupé par jour ; à droite, l'aperçu de l'Élément sélectionné
//! (texte, image, ou icône et nom des fichiers). Espace l'agrandit à tout le Panneau.
//! La bande du haut porte le champ de recherche, focalisé à l'ouverture : chaque frappe
//! filtre l'Historique par recherche floue ([`pasty_core::Query`]) et surligne les
//! correspondances. Celle du bas rappelle les raccourcis.
//! ⏎ ou ⌘1…⌘9 collent un Élément dans l'app qui était au premier plan
//! ([`Panel::paste`]), avec toutes ses Représentations ; ⇧⏎ le colle sans mise en forme.
//! ⌘⌫ supprime l'Élément sélectionné, ⌘P l'épingle. Sous le champ, les Filtres
//! ([`Filter`]) restreignent la liste (clic, ⇥ ou ⇧⇥) et se combinent avec la recherche ;
//! ⌘K ouvre le Menu d'actions de l'Élément sélectionné ; « Ajouter à la collection… » y
//! range l'Élément dans une Collection, créée au besoin, qui devient une pastille de
//! Filtre. Ligne et aperçu s'adaptent au Type d'élément (texte enrichi, lien, couleur,
//! image, fichiers).
//! Un Élément sensible est masqué (•••) tant qu'on ne le survole pas ou qu'on ne
//! maintient pas ⌥ ([`Reveal`]) ; la recherche ne lit jamais son texte.

use std::{
    borrow::Cow,
    cell::RefCell,
    cmp::Reverse,
    collections::HashMap,
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use chrono::NaiveDate;
use gpui::{
    Action, AnyElement, App, Bounds, Context, Div, Entity, FocusHandle, FontStyle, FontWeight,
    HighlightStyle, Hsla, Image, ImageFormat, KeyBinding, KeyBindingContextPredicate,
    ListAlignment, ListOffset, ListState, Modifiers, ModifiersChangedEvent, MouseDownEvent,
    MouseMoveEvent, ObjectFit, Resource, RetainAllImageCache, ScrollHandle, SharedString,
    StrikethroughStyle, StyledText, Subscription, UnderlineStyle, Window, WindowBounds,
    WindowHandle, WindowId, WindowKind, WindowOptions, actions, div, img, list, prelude::*, px,
    size, svg,
};
use pasty_core::{
    Collection, CollectionId, Filter, HTML, ImageFiles, Index, Item, ItemId, ItemKind, PasteFormat,
    Query, RTF, Representation, Rgba, chips, link_domain, listed, parse_color, rich,
};
use pasty_platform::{
    PreviousApp, accessibility_granted, file_icon_tiff, post_paste_keystroke, retire_native_window,
};

use crate::{
    action_menu::{ActionMenu, MenuAction, PickerChoice, has_plain_text},
    assets::{CHECK_ICON, CHEVRON_ICON, LINK_ICON, PIN_ICON, PLUS_ICON, RICH_TEXT_ICON},
    format,
    history::{Reveal, Row, Rows, Selection, place_after},
    i18n::Catalog,
    notice,
    search_field::{QueryChanged, SearchField},
    theme::Theme,
};

actions!(
    panel,
    [
        Dismiss,
        SelectNext,
        SelectPrevious,
        Paste,
        PastePlain,
        DeleteSelected,
        ToggleEnlarged,
        TogglePin,
        ToggleActions,
        NextFilter,
        PreviousFilter,
        OpenSettings
    ]
);

/// ⌘1…⌘9 : coller le n-ième Élément affiché (à partir de 1).
#[derive(Clone, PartialEq, Action)]
#[action(namespace = panel, no_json)]
pub struct PasteNth(pub usize);

/// Remet l'Élément donné dans le presse-papiers (avec toutes ses Représentations, ou
/// sans mise en forme) et compte l'Utilisation. Renvoie `false` si c'est impossible
/// (Élément supprimé, presse-papiers refusé).
pub type Copier = Rc<dyn Fn(ItemId, PasteFormat) -> bool>;

/// Lit le début des Représentations enrichies d'un Élément (RTF, HTML…), au plus
/// [`PREVIEW_SOURCE_BYTES`] chacune, pour son aperçu.
pub type RepresentationsReader = Rc<dyn Fn(ItemId) -> Vec<Representation>>;

/// Octets lus au plus de chaque Représentation pour l'aperçu : assez pour en tirer
/// [`PREVIEW_CHARS`] caractères, sans lire sur la file principale une image RTF de
/// plusieurs mégaoctets.
pub const PREVIEW_SOURCE_BYTES: usize = 512 * 1024;

/// Supprime l'Élément donné de l'Historique, avec ses binaires. Renvoie `false` si la
/// suppression a échoué : il reste alors affiché.
pub type Deleter = Rc<dyn Fn(ItemId) -> bool>;

/// Épingle (second argument vrai) ou désépingle l'Élément donné. Renvoie `false` si
/// l'enregistrement a échoué : l'Élément reste alors comme il était.
pub type Pinner = Rc<dyn Fn(ItemId, bool) -> bool>;

/// Range l'Élément donné dans une Collection, ou l'en retire (`None`). Renvoie `false`
/// si l'enregistrement a échoué : l'Élément reste alors où il était.
pub type Collector = Rc<dyn Fn(ItemId, Option<CollectionId>) -> bool>;

/// Crée la Collection du nom donné, ou renvoie celle qui le porte déjà. `None` si
/// l'enregistrement a échoué.
pub type CollectionCreator = Rc<dyn Fn(&str) -> Option<Collection>>;

/// Ouvre les Réglages (⌘, dans le Panneau).
pub type SettingsOpener = Rc<dyn Fn()>;

/// Ce que le Panneau peut demander à l'Historique.
#[derive(Clone)]
pub struct HistoryAccess {
    /// Remet un Élément dans le presse-papiers.
    pub copier: Copier,
    /// Le supprime de l'Historique.
    pub deleter: Deleter,
    /// L'épingle ou le désépingle.
    pub pinner: Pinner,
    /// Le range dans une Collection.
    pub collector: Collector,
    /// Crée une Collection.
    pub creator: CollectionCreator,
    /// Lit ses Représentations enrichies pour l'aperçu.
    pub reader: RepresentationsReader,
    /// Ouvre les Réglages.
    pub settings: SettingsOpener,
}

/// Attente maximale du retour de l'app précédente au premier plan avant ⌘V.
const FRONTMOST_POLL: Duration = Duration::from_millis(10);
const FRONTMOST_POLLS: u32 = 100;
/// Délai laissé à l'app revenue au premier plan pour rendre le focus à son champ.
const PASTE_SETTLE: Duration = Duration::from_millis(30);

/// Taille du Panneau en points.
const PANEL_SIZE: (f32, f32) = (720., 460.);

/// Variable d'environnement qui préremplit la recherche à l'ouverture (captures et
/// essais manuels sans simuler de frappes).
const SEARCH_VAR: &str = "PASTY_SEARCH";
/// Build de développement : Filtre choisi (`links`, `pinned`…) et Menu d'actions ouvert à
/// l'ouverture, pour les captures d'écran sans simuler de frappe.
const FILTER_VAR: &str = "PASTY_FILTER";
const ACTIONS_VAR: &str = "PASTY_ACTIONS";

/// Contexte des raccourcis clavier propres au Panneau.
const KEY_CONTEXT: &str = "Panel";

/// Mesures, sur une grille de 4 pt.
const BAR_HEIGHT: f32 = 44.;
/// Bande des Filtres, sous le champ de recherche, et hauteur d'une pastille.
const FILTER_HEIGHT: f32 = 32.;
const CHIP_HEIGHT: f32 = 20.;
/// Largeur du Menu d'actions, et son écart aux bords du Panneau.
const MENU_WIDTH: f32 = 264.;
const MENU_INSET: f32 = 8.;
/// Largeur maximale du nom d'une Collection dans sa pastille.
const CHIP_NAME_WIDTH: f32 = 160.;
const HELP_HEIGHT: f32 = 28.;
const LIST_WIDTH: f32 = 300.;
const ROW_HEIGHT: f32 = 32.;
const ICON_SIZE: f32 = 16.;
const LABEL_WIDTH: f32 = 112.;
const THUMBNAIL_SIZE: f32 = 20.;
/// Icône de Type d'élément (lien, texte enrichi), centrée dans la place d'une vignette.
const KIND_ICON_SIZE: f32 = 12.;
/// Pastille de l'aperçu d'une couleur.
const SWATCH_SIZE: f32 = 64.;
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
/// Quand la première correspondance arrive après ce nombre de caractères, le résumé
/// commence un peu avant elle (précédé de « … ») pour qu'elle reste visible.
const ROW_LEAD_MAX: usize = 24;
const ROW_LEAD: usize = 12;
/// Ce qu'affiche un Élément sensible masqué : toujours la même longueur, pour ne pas
/// trahir celle du secret.
const MASK: &str = "••••••••";

/// Icônes des apps, par identifiant de bundle.
pub type AppIcons = HashMap<String, Arc<Image>>;

/// Ce que le Panneau affiche à son ouverture.
pub struct PanelContent {
    /// Faux si l'Historique n'a pas pu être ouvert : rien n'est conservé.
    pub available: bool,
    /// Dans l'ordre de `Store::recent` (Épingles en tête), retrié par récence à
    /// l'ouverture du Panneau ; textes limités à [`PREVIEW_CHARS`] caractères.
    pub items: Vec<Item>,
    /// Les Collections, dans l'ordre de leur création (celui des pastilles).
    pub collections: Vec<Collection>,
    pub icons: AppIcons,
    pub today: NaiveDate,
}

/// Vue racine du Panneau.
pub struct Panel {
    search: Entity<SearchField>,
    catalog: Rc<Catalog>,
    previous_app: Option<PreviousApp>,
    copier: Copier,
    deleter: Deleter,
    pinner: Pinner,
    collector: Collector,
    creator: CollectionCreator,
    reader: RepresentationsReader,
    settings: SettingsOpener,
    /// Aperçu mis en forme du dernier texte enrichi sélectionné, lu à la sélection
    /// plutôt qu'à l'ouverture du Panneau. `None` dedans : rien de lisible, le texte brut
    /// sert d'aperçu.
    rich: Option<(ItemId, Option<rich::StyledText>)>,
    /// Permission Accessibilité à l'ouverture : ⏎ colle, ou copie seulement.
    paste_allowed: bool,
    /// Vrai pendant l'aperçu agrandi (Espace).
    enlarged: bool,
    content: PanelContent,
    /// Focus du Panneau pendant l'aperçu agrandi, quand le champ de recherche est caché.
    focus: FocusHandle,
    /// Recherche en cours ; vide, tout l'Historique est affiché par jour.
    query: Query,
    /// Filtre choisi : il restreint la liste, avec ou sans recherche.
    filter: Filter,
    /// Menu d'actions ouvert (⌘K), et son focus : tant qu'il est ouvert, ↑ ↓ ⏎ Échap
    /// le pilotent et la frappe ne va plus au champ de recherche.
    menu: Option<ActionMenu>,
    menu_focus: FocusHandle,
    /// Champ du sélecteur de Collection, où l'on tape le nom d'une Collection.
    picker_field: Entity<SearchField>,
    /// Défilement de la bande des Filtres, quand les Collections la font déborder.
    chips_scroll: ScrollHandle,
    /// Textes préparés pour la recherche : construits en arrière-plan à l'ouverture, ou
    /// à la première frappe s'ils ne sont pas encore prêts.
    index: Option<Index>,
    /// Compte les suppressions : un index construit avant l'une d'elles est périmé.
    deletions: usize,
    /// Indices dans `content.items` des Éléments affichés, dans l'ordre de la liste.
    visible: Vec<usize>,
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
    /// Place dans la liste affichée (indice dans `visible`).
    selection: Selection,
    reveal: Reveal,
    list: ListState,
    _subscriptions: [Subscription; 4],
}

impl Panel {
    /// Enregistre les raccourcis du Panneau ; à appeler une fois au lancement.
    pub fn bind_keys(cx: &mut App) {
        cx.bind_keys([
            KeyBinding::new("escape", Dismiss, Some(KEY_CONTEXT)),
            KeyBinding::new("down", SelectNext, Some(KEY_CONTEXT)),
            KeyBinding::new("up", SelectPrevious, Some(KEY_CONTEXT)),
            KeyBinding::new("enter", Paste, Some(KEY_CONTEXT)),
            KeyBinding::new("shift-enter", PastePlain, Some(KEY_CONTEXT)),
            KeyBinding::new("cmd-backspace", DeleteSelected, Some(KEY_CONTEXT)),
            KeyBinding::new("space", ToggleEnlarged, Some(KEY_CONTEXT)),
            KeyBinding::new("cmd-p", TogglePin, Some(KEY_CONTEXT)),
            KeyBinding::new("cmd-k", ToggleActions, Some(KEY_CONTEXT)),
            KeyBinding::new("tab", NextFilter, Some(KEY_CONTEXT)),
            KeyBinding::new("shift-tab", PreviousFilter, Some(KEY_CONTEXT)),
            KeyBinding::new("cmd-,", OpenSettings, Some(KEY_CONTEXT)),
        ]);
        const DIGITS: [&str; 9] = [
            "cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5", "cmd-6", "cmd-7", "cmd-8", "cmd-9",
        ];
        // Deux liaisons par chiffre : la touche « 1 » telle quelle (QWERTY), et son
        // équivalent dans la disposition du clavier au lancement. En AZERTY, ⌘ + la
        // touche du 1 donne « ⌘& » : l'équivalent la rattache à ⌘1.
        let context = KeyBindingContextPredicate::parse(KEY_CONTEXT)
            .ok()
            .map(Rc::new);
        let mut digits = Vec::new();
        for (keys, n) in DIGITS.iter().zip(1..) {
            digits.push(KeyBinding::new(keys, PasteNth(n), Some(KEY_CONTEXT)));
            match KeyBinding::load(keys, Box::new(PasteNth(n)), context.clone(), true, None, cx) {
                Ok(binding) => digits.push(binding),
                Err(error) => eprintln!("pasty : raccourci {keys} indisponible : {error}"),
            }
        }
        cx.bind_keys(digits);
        SearchField::bind_keys(cx);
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
    /// où coller ; `history` copie, supprime, épingle et lit les Éléments.
    pub fn new(
        mut content: PanelContent,
        catalog: Rc<Catalog>,
        previous_app: Option<PreviousApp>,
        history: HistoryAccess,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Panel {
        let HistoryAccess {
            copier,
            deleter,
            pinner,
            collector,
            creator,
            reader,
            settings,
        } = history;
        let placeholder = catalog.t("search.placeholder").to_owned();
        let search = cx.new(|cx| SearchField::new(placeholder, cx));
        // On tape tout de suite : le champ a le focus dès l'ouverture.
        let field_focus = search.read(cx).focus_handle().clone();
        window.focus(&field_focus, cx);
        let searching = cx.subscribe_in(
            &search,
            window,
            |panel, search, _: &QueryChanged, window, cx| {
                let query = Query::new(search.read(cx).text());
                panel.set_query(query, window, cx);
            },
        );
        let picker_placeholder = catalog.t("collection.placeholder").to_owned();
        let picker_field = cx.new(|cx| SearchField::new(picker_placeholder, cx));
        let naming = cx.subscribe_in(
            &picker_field,
            window,
            |panel, field, _: &QueryChanged, _, cx| {
                let typed = field.read(cx).text().to_owned();
                let collections = &panel.content.collections;
                if let Some(picker) = panel.menu.as_mut().and_then(ActionMenu::picker_mut) {
                    picker.type_name(collections, &typed);
                    cx.notify();
                }
            },
        );
        if let Some(query) = std::env::var(SEARCH_VAR).ok().filter(|q| !q.is_empty()) {
            search.update(cx, |field, cx| field.set_text(&query, cx));
        }
        // Un clic hors du Panneau (perte d'activation) le ferme ; l'utilisateur a déjà
        // choisi où va le focus, on ne le déplace donc pas.
        let activation = cx.observe_window_activation(window, |_, window, cx| {
            if !window.is_window_active() {
                close_window(window, cx);
            }
        });
        // Passer du clair au sombre pendant que le Panneau est ouvert le redessine.
        let appearance = cx.observe_window_appearance(window, |_, _, cx| cx.notify());
        // L'Historique arrive Épingles en tête (pour qu'aucune ne manque au-delà de la
        // limite de lecture) ; dans le Panneau, il reste du plus récent au plus ancien :
        // la recherche départage ainsi ses ex-aequo par la récence, et `listed` remet
        // les Épingles en tête de la liste.
        content
            .items
            .sort_by_key(|item| (Reverse(item.last_copied_at), Reverse(item.id.0)));
        // Préparer la recherche sans retarder l'ouverture ni la première frappe.
        let texts: Vec<String> = content
            .items
            .iter()
            .map(|item| searchable(item).into_owned())
            .collect();
        cx.spawn(async move |panel, cx| {
            let index = cx
                .background_spawn(async move { Index::new(texts.iter().map(String::as_str)) })
                .await;
            panel
                .update(cx, |panel, _| {
                    if panel.index.is_none() && panel.deletions == 0 {
                        panel.index = Some(index);
                    }
                })
                .ok();
        })
        .detach();
        let visible = listed(&content.items, Filter::All);
        let rows = Rows::by_day(&content.items, &visible, content.today);
        let list = ListState::new(rows.rows.len(), ListAlignment::Top, px(200.));
        // Le repère de défilement est dessiné par le Panneau : le redessiner à chaque
        // défilement de la liste.
        let panel = cx.entity_id();
        list.set_scroll_handler(move |_, _, cx| cx.notify(panel));
        let mut panel = Panel {
            search,
            focus: cx.focus_handle(),
            catalog,
            previous_app,
            copier,
            deleter,
            pinner,
            collector,
            creator,
            reader,
            settings,
            rich: None,
            paste_allowed: accessibility_granted(),
            enlarged: false,
            images: RetainAllImageCache::new(cx),
            file_icons: RefCell::default(),
            file_exists: RefCell::default(),
            file_sizes: RefCell::default(),
            selection: Selection::new(content.items.len()),
            query: Query::new(""),
            filter: Filter::All,
            menu: None,
            menu_focus: cx.focus_handle(),
            picker_field,
            chips_scroll: ScrollHandle::new(),
            index: None,
            deletions: 0,
            visible,
            reveal: Reveal::default(),
            content,
            rows,
            list,
            _subscriptions: [activation, appearance, searching, naming],
        };
        if cfg!(debug_assertions) {
            panel.apply_debug_state(window, cx);
        }
        panel
    }

    /// `PASTY_FILTER` (clé d'un Filtre ou nom d'une Collection) et `PASTY_ACTIONS`
    /// (`collection` ouvre le sélecteur de Collection) : build de développement seulement.
    fn apply_debug_state(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(filter) = std::env::var(FILTER_VAR).ok().and_then(|key| {
            Filter::ALL
                .into_iter()
                .find(|filter| filter.key() == key)
                .or_else(|| {
                    pasty_core::find_by_name(&self.content.collections, &key)
                        .map(|collection| Filter::Collection(collection.id))
                })
        }) {
            self.set_filter(filter, window, cx);
        }
        if let Some(actions) = std::env::var_os(ACTIONS_VAR) {
            self.toggle_actions(&ToggleActions, window, cx);
            if actions == "collection" {
                self.open_picker(window, cx);
            }
        }
    }

    /// Filtre l'Historique avec une nouvelle recherche ; la sélection revient en tête.
    /// Une requête qui prolonge la précédente ne reclasse que ses résultats.
    fn set_query(&mut self, query: Query, window: &mut Window, cx: &mut Context<Self>) {
        if query == self.query {
            return;
        }
        let before = self.preview_image();
        let candidates = query
            .narrows(&self.query)
            .then(|| std::mem::take(&mut self.visible));
        self.query = query;
        self.refresh(0, candidates, false);
        self.forget_image(before, window, cx);
        cx.notify();
    }

    /// Recalcule la liste affichée, parmi `candidates` si elles sont données (elles
    /// passent déjà le Filtre), et place
    /// la sélection à la place `selected`. Avec `keep_scroll`, la liste reste où elle
    /// était (après une suppression) au lieu de remonter en tête.
    fn refresh(&mut self, selected: usize, candidates: Option<Vec<usize>>, keep_scroll: bool) {
        let scroll = keep_scroll.then(|| self.list.logical_scroll_top());
        let items = &self.content.items;
        if self.query.is_empty() {
            self.visible = listed(items, self.filter);
            self.rows = Rows::by_day(items, &self.visible, self.content.today);
        } else {
            let index = self.index.get_or_insert_with(|| search_index(items));
            // Le Filtre choisit les candidats, la recherche les classe.
            let candidates = candidates.unwrap_or_else(|| listed(items, self.filter));
            self.visible = self.query.rank_among(index, candidates);
            self.rows = Rows::ranked(self.visible.len());
        }
        self.list.reset(self.rows.rows.len());
        if let Some(scroll) = scroll.filter(|_| !self.rows.rows.is_empty()) {
            self.list.scroll_to(ListOffset {
                item_ix: scroll.item_ix.min(self.rows.rows.len() - 1),
                ..scroll
            });
        }
        self.selection = Selection::at(self.visible.len(), selected);
        self.reveal.select(self.selected_id());
        if let Some(index) = self.selection.index() {
            self.list.scroll_to_reveal_item(self.reveal_row(index));
        }
    }

    /// Ferme le Panneau et rend le focus à l'app qui était au premier plan avant lui ;
    /// sans cela, la frappe suivante de l'utilisateur n'irait nulle part.
    pub fn close(&mut self, window: &mut Window, cx: &mut App) {
        let closing = window.window_handle().window_id();
        close_window(window, cx);
        let restored = self.previous_app.take().is_some_and(|app| app.restore());
        if !restored {
            hide_unless_other_windows(closing, cx);
        }
    }

    /// Colle l'Élément d'indice `index` de l'Historique, avec toutes ses Représentations
    /// ou sans mise en forme : point d'entrée unique du collage (⏎, ⇧⏎, ⌘1…⌘9 et le
    /// Menu d'actions).
    ///
    /// L'Élément est remis dans le presse-papiers, le Panneau se ferme et l'app
    /// précédente revient au premier plan. Avec la permission Accessibilité, pasty y
    /// simule ⌘V ; sans elle, une mention invite à appuyer sur ⌘V. Sans app précédente,
    /// l'Élément est seulement copié.
    pub fn paste(
        &mut self,
        index: usize,
        format: PasteFormat,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self.content.items.get(index) else {
            return;
        };
        if !(self.copier)(item.id, format) {
            return;
        }
        let closing = window.window_handle().window_id();
        close_window(window, cx);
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

    /// ⏎ colle l'Élément sélectionné, ou exécute l'action choisie du Menu d'actions.
    fn paste_selected(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = &self.menu {
            if let Some(picker) = menu.picker() {
                if let Some(choice) = picker.selected().cloned() {
                    self.run_choice(choice, window, cx);
                }
            } else if let Some(action) = menu.selected() {
                self.run_action(action, window, cx);
            }
            return;
        }
        self.paste_selection(PasteFormat::Original, window, cx);
    }

    fn paste_selected_plain(
        &mut self,
        _: &PastePlain,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Dans le sélecteur de Collection, ⇧⏎ vaut ⏎ : on y range, on n'y colle pas.
        if self
            .menu
            .as_ref()
            .is_some_and(|menu| menu.picker().is_some())
        {
            self.paste_selected(&Paste, window, cx);
            return;
        }
        self.close_menu(window, cx);
        self.paste_selection(PasteFormat::Plain, window, cx);
    }

    fn paste_selection(
        &mut self,
        format: PasteFormat,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(&index) = self.selection.index().and_then(|at| self.visible.get(at)) {
            self.paste(index, format, window, cx);
        }
    }

    /// ⌘, ferme le Panneau et ouvre les Réglages, qui prennent le focus : il n'est pas
    /// rendu à l'app d'avant.
    fn open_settings(&mut self, _: &OpenSettings, window: &mut Window, cx: &mut Context<Self>) {
        close_window(window, cx);
        (self.settings)();
    }

    /// ⌘K ouvre le Menu d'actions de l'Élément sélectionné, ou le referme.
    fn toggle_actions(&mut self, _: &ToggleActions, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_some() {
            self.close_menu(window, cx);
            return;
        }
        let Some(item) = self.selected_item() else {
            return;
        };
        self.menu = Some(ActionMenu::new(item));
        window.focus(&self.menu_focus, cx);
        cx.notify();
    }

    /// Referme le Menu d'actions et rend le focus au champ (ou au Panneau pendant
    /// l'aperçu agrandi).
    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            self.set_enlarged(self.enlarged, window, cx);
        }
    }

    /// Exécute une action du Menu d'actions sur l'Élément sélectionné.
    fn run_action(&mut self, action: MenuAction, window: &mut Window, cx: &mut Context<Self>) {
        if action == MenuAction::AddToCollection {
            self.open_picker(window, cx);
            return;
        }
        self.close_menu(window, cx);
        match action {
            MenuAction::Paste => self.paste_selection(PasteFormat::Original, window, cx),
            MenuAction::PastePlain => {
                if self.selected_item().is_some_and(has_plain_text) {
                    self.paste_selection(PasteFormat::Plain, window, cx);
                }
            }
            MenuAction::TogglePin => self.toggle_pin(&TogglePin, window, cx),
            MenuAction::AddToCollection => {}
            MenuAction::Delete => self.delete_selected(&DeleteSelected, window, cx),
        }
    }

    /// Remplace les actions du menu ouvert par le sélecteur de Collection, champ vide
    /// et focalisé.
    fn open_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.selected_item().and_then(|item| item.collection);
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        menu.open_picker(&self.content.collections, current);
        self.picker_field
            .update(cx, |field, cx| field.set_text("", cx));
        let focus = self.picker_field.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Vrai pendant qu'on tape le nom d'une Collection : ⌘⌫, ⌘P et ⌘1…⌘9 n'y agissent
    /// pas sur l'Élément (⌘⌫ efface d'ordinaire un champ ; rien ne les y annonce). La
    /// touche continue vers le champ.
    fn naming(&self, cx: &mut Context<Self>) -> bool {
        let naming = self
            .menu
            .as_ref()
            .is_some_and(|menu| menu.picker().is_some());
        if naming {
            cx.propagate();
        }
        naming
    }

    /// Échap dans le sélecteur : retour aux actions. Renvoie `false` s'il n'était pas
    /// ouvert.
    fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.menu.as_mut().is_some_and(ActionMenu::close_picker) {
            return false;
        }
        window.focus(&self.menu_focus, cx);
        cx.notify();
        true
    }

    /// Exécute une ligne du sélecteur : range l'Élément sélectionné dans une Collection
    /// (créée au besoin) ou l'en retire, puis referme le menu. La sélection suit
    /// l'Élément, ou passe au voisin s'il sort du Filtre en cours.
    fn run_choice(&mut self, choice: PickerChoice, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.selection.index() else {
            return;
        };
        let index = self.visible[at];
        let target = match choice {
            PickerChoice::Existing(id) => Some(id),
            PickerChoice::Remove(_) => None,
            PickerChoice::Create(name) => {
                let Some(created) = (self.creator)(&name) else {
                    return;
                };
                let id = created.id;
                if !self.content.collections.iter().any(|c| c.id == id) {
                    self.content.collections.push(created);
                }
                Some(id)
            }
        };
        self.close_menu(window, cx);
        let item = &mut self.content.items[index];
        if item.collection == target {
            return;
        }
        if !(self.collector)(item.id, target) {
            return;
        }
        item.collection = target;
        self.follow_item(at, index, window, cx);
    }

    /// ⌘P : épingle l'Élément sélectionné, ou le désépingle. La sélection le suit à sa
    /// nouvelle place (en tête, ou parmi les récents).
    fn toggle_pin(&mut self, _: &TogglePin, window: &mut Window, cx: &mut Context<Self>) {
        if self.naming(cx) {
            return;
        }
        // Le menu visait cet Élément : après ⌘P, la sélection peut passer à un autre.
        self.close_menu(window, cx);
        let Some(at) = self.selection.index() else {
            return;
        };
        let index = self.visible[at];
        let item = &mut self.content.items[index];
        let pinned = !item.pinned;
        if !(self.pinner)(item.id, pinned) {
            return;
        }
        item.pinned = pinned;
        self.follow_item(at, index, window, cx);
    }

    /// Après qu'un Élément affiché à la place `at` (indice `index` de l'Historique) a
    /// changé de place (Épingle, Collection) : la liste est recalculée sans remonter, la
    /// sélection le suit, ou passe au voisin s'il est sorti du Filtre.
    fn follow_item(
        &mut self,
        at: usize,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.preview_image();
        self.refresh(at, None, true);
        self.selection = Selection::at(self.visible.len(), place_after(&self.visible, index, at));
        self.reveal_selection(cx);
        self.forget_image(before, window, cx);
        if self.enlarged && self.selected_item().is_none() {
            self.set_enlarged(false, window, cx);
        }
        cx.notify();
    }

    /// Choisit un Filtre ; la liste est recalculée, la sélection revient en tête.
    fn set_filter(&mut self, filter: Filter, window: &mut Window, cx: &mut Context<Self>) {
        if filter == self.filter || self.enlarged {
            return;
        }
        self.close_menu(window, cx);
        let before = self.preview_image();
        self.filter = filter;
        // La pastille choisie au clavier reste visible quand la bande déborde.
        if let Some(at) = chips(&self.content.collections)
            .iter()
            .position(|&chip| chip == filter)
        {
            self.chips_scroll.scroll_to_item(chip_child(at));
        }
        self.refresh(0, None, false);
        self.forget_image(before, window, cx);
        cx.notify();
    }

    /// ⇥ : Filtre suivant, Collections comprises.
    fn next_filter(&mut self, _: &NextFilter, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_none() {
            let filter = self.filter.next(&chips(&self.content.collections));
            self.set_filter(filter, window, cx);
        }
    }

    /// ⇧⇥ : Filtre précédent.
    fn previous_filter(&mut self, _: &PreviousFilter, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_none() {
            let filter = self.filter.previous(&chips(&self.content.collections));
            self.set_filter(filter, window, cx);
        }
    }

    fn paste_nth(&mut self, action: &PasteNth, window: &mut Window, cx: &mut Context<Self>) {
        if self.naming(cx) {
            return;
        }
        if let Some(&index) = nth_visible(&self.visible, action.0) {
            self.paste(index, PasteFormat::Original, window, cx);
        }
    }

    /// Lit l'aperçu mis en forme de l'Élément sélectionné s'il est un texte enrichi et
    /// qu'il n'est pas déjà lu.
    fn load_rich_preview(&mut self) {
        let Some(item) = self.selected_item() else {
            return;
        };
        // Un Élément sensible masqué n'est pas lu : rien de lui ne s'affiche.
        if item.kind != ItemKind::RichText
            || !self.reveal.preview_shows(item)
            || self.rich.as_ref().is_some_and(|(id, _)| *id == item.id)
        {
            return;
        }
        let id = item.id;
        let styled = rich_preview(&(self.reader)(id));
        self.rich = Some((id, styled));
    }

    /// L'aperçu mis en forme de `item`, s'il est lu.
    fn rich_of(&self, item: &Item) -> Option<&rich::StyledText> {
        self.rich
            .as_ref()
            .filter(|(id, _)| *id == item.id)
            .and_then(|(_, styled)| styled.as_ref())
    }

    /// ⌘⌫ : supprime l'Élément sélectionné ; la sélection passe au suivant.
    fn delete_selected(&mut self, _: &DeleteSelected, window: &mut Window, cx: &mut Context<Self>) {
        if self.naming(cx) {
            return;
        }
        self.close_menu(window, cx);
        let Some(at) = self.selection.index() else {
            return;
        };
        let index = self.visible[at];
        if !(self.deleter)(self.content.items[index].id) {
            return;
        }
        let before = self.preview_image();
        self.content.items.remove(index);
        self.deletions += 1;
        if let Some(search) = self.index.as_mut() {
            search.remove(index);
        }
        self.refresh(at, None, true);
        self.forget_image(before, window, cx);
        if self.enlarged && self.selected_item().is_none() {
            self.set_enlarged(false, window, cx);
        }
        cx.notify();
    }

    /// Échap ramène du sélecteur de Collection aux actions, referme le Menu d'actions, puis réduit l'aperçu agrandi, puis ferme
    /// le Panneau.
    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_picker(window, cx) {
            return;
        }
        if self.menu.is_some() {
            self.close_menu(window, cx);
        } else if self.enlarged {
            self.set_enlarged(false, window, cx);
        } else {
            self.close(window, cx);
        }
    }

    /// Espace ouvre ou ferme l'aperçu agrandi de l'Élément sélectionné. Pendant une
    /// recherche, il tape une espace dans le champ.
    fn toggle_enlarged(&mut self, _: &ToggleEnlarged, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = &self.menu {
            // Dans le sélecteur de Collection, Espace tape une espace dans le nom.
            if menu.picker().is_some() {
                cx.propagate();
            }
            return;
        }
        if !self.enlarged && self.typing(cx) {
            cx.propagate();
            return;
        }
        let enlarged = !self.enlarged && self.selected_item().is_some();
        self.set_enlarged(enlarged, window, cx);
    }

    /// Vrai dès que le champ de recherche contient autre chose que des espaces : Espace y tape alors une
    /// espace au lieu d'agrandir l'aperçu.
    fn typing(&self, cx: &App) -> bool {
        !self.search.read(cx).text().trim().is_empty()
    }

    /// Ouvre ou ferme l'aperçu agrandi. Le champ de recherche, remplacé par le libellé
    /// de l'Élément, cède le focus au Panneau, puis le reprend au retour.
    fn set_enlarged(&mut self, enlarged: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.enlarged = enlarged;
        let focus = if enlarged {
            self.focus.clone()
        } else {
            self.search.read(cx).focus_handle().clone()
        };
        window.focus(&focus, cx);
        cx.notify();
    }

    fn select_next(&mut self, _: &SelectNext, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.menu.as_mut() {
            menu.next();
            cx.notify();
            return;
        }
        let before = self.preview_image();
        self.selection.next();
        self.forget_image(before, window, cx);
        self.reveal_selection(cx);
    }

    fn select_previous(&mut self, _: &SelectPrevious, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.menu.as_mut() {
            menu.previous();
            cx.notify();
            return;
        }
        let before = self.preview_image();
        self.selection.previous();
        self.forget_image(before, window, cx);
        self.reveal_selection(cx);
    }

    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menu(window, cx);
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

    /// Fait défiler la liste jusqu'à l'Élément sélectionné.
    fn reveal_selection(&mut self, cx: &mut Context<Self>) {
        self.reveal.select(self.selected_id());
        if let Some(index) = self.selection.index() {
            self.list.scroll_to_reveal_item(self.reveal_row(index));
        }
        cx.notify();
    }

    /// Ligne à montrer pour l'Élément affiché `index` ; pour le premier, l'en-tête
    /// au-dessus de lui (son jour, ou le nombre de résultats).
    fn reveal_row(&self, index: usize) -> usize {
        if index == 0 {
            0
        } else {
            self.rows.row_of_item[index]
        }
    }

    fn selected_item(&self) -> Option<&Item> {
        self.selection
            .index()
            .and_then(|at| self.visible.get(at))
            .and_then(|&index| self.content.items.get(index))
    }

    /// Plages à surligner dans le texte affiché de `item` pour la recherche en cours ;
    /// aucune pour un Élément sensible, que la recherche ne lit pas. Le texte lu dans
    /// une image n'est pas affiché : il n'a rien à surligner.
    fn highlights(&self, item: &Item) -> Vec<Range<usize>> {
        if self.query.is_empty() || item.searchable_text().is_none() {
            return Vec::new();
        }
        self.query.highlights(&item.text)
    }

    fn render_row(
        &mut self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::for_appearance(window.appearance());
        let header = |row: usize, label: String| {
            div()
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
                        .child(label),
                )
                .into_any_element()
        };
        match self.rows.rows[row] {
            // Chaque jour s'ouvre sur un filet, comme une nouvelle date dans un cahier.
            // Les lignes d'une liste GPUI ignorent les marges : l'espace au-dessus du filet
            // vient donc du rembourrage d'un conteneur.
            Row::Day(bucket) => header(
                row,
                format::day_header(bucket, self.content.today, &self.catalog),
            ),
            Row::Results(count) => header(row, format::results(count, &self.catalog)),
            Row::Pinned => header(row, self.catalog.t("panel.pinned").to_owned()),
            Row::Item(at) => {
                let index = self.visible[at];
                let item = &self.content.items[index];
                let selected = self.selection.index() == Some(at);
                let masked = !self.reveal.row_shows(item);
                let (background, ink) = match (selected, masked) {
                    (true, _) => (theme.marker, theme.marker_ink),
                    (false, true) => (theme.list, theme.ink_muted),
                    (false, false) => (theme.list, theme.ink),
                };
                let id = item.id;
                let label = if masked {
                    StyledText::new(MASK)
                } else {
                    self.row_text(item)
                };
                // La ligne occupe toute la largeur de la colonne, moins une marge : sans
                // ce conteneur, la marge pousserait le surligneur hors de la colonne.
                div()
                    .w_full()
                    .px(px(8.))
                    .child(
                        div()
                            .id(("item", at))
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
                            .on_click(
                                cx.listener(move |this, _, window, cx| this.select(at, window, cx)),
                            )
                            .when(item.sensitive, |row| {
                                row.on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                    this.reveal.hover_row(id, *hovered);
                                    cx.notify();
                                }))
                            })
                            .child(self.app_icon(item, &theme))
                            // Une vignette (ou la pastille d'une couleur) trahirait un
                            // secret masqué.
                            .children(
                                (!masked)
                                    .then(|| self.kind_mark(item, selected, &theme))
                                    .flatten(),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .child(label),
                            )
                            .when(item.pinned, |row| {
                                let ink = if selected {
                                    theme.marker_ink
                                } else {
                                    theme.ink_muted
                                };
                                row.child(
                                    svg()
                                        .path(PIN_ICON)
                                        .size(px(KIND_ICON_SIZE))
                                        .flex_none()
                                        .text_color(ink),
                                )
                            }),
                    )
                    .into_any_element()
            }
        }
    }

    /// Résumé d'une ligne, correspondances de la recherche en semi-gras.
    fn row_text(&self, item: &Item) -> StyledText {
        if !item.kind.is_text() {
            return StyledText::new(item_label(item, &self.catalog));
        }
        let (text, ranges) = summary(&item.text, &self.highlights(item));
        if text.is_empty() {
            return StyledText::new(self.catalog.t("panel.blank").to_owned());
        }
        let style = HighlightStyle {
            font_weight: Some(FontWeight::SEMIBOLD),
            ..Default::default()
        };
        StyledText::new(text).with_highlights(ranges.into_iter().map(|range| (range, style)))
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

    /// Marque du Type d'élément, entre l'icône d'App et le texte : vignette d'une image,
    /// icône du premier fichier, pastille d'une couleur, icône d'un lien ou d'un texte
    /// enrichi. Rien pour du texte brut, le cas courant.
    fn kind_mark(&self, item: &Item, selected: bool, theme: &Theme) -> Option<AnyElement> {
        let ink = if selected {
            theme.marker_ink
        } else {
            theme.ink_muted
        };
        let icon = |path: &'static str| {
            div()
                .size(px(THUMBNAIL_SIZE))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(svg().path(path).size(px(KIND_ICON_SIZE)).text_color(ink))
                .into_any_element()
        };
        match item.kind {
            ItemKind::Text => None,
            ItemKind::RichText => Some(icon(RICH_TEXT_ICON)),
            ItemKind::Link => Some(icon(LINK_ICON)),
            ItemKind::Color => parse_color(&item.text).map(|color| {
                div()
                    .size(px(THUMBNAIL_SIZE))
                    .flex_none()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(theme.rule)
                    .bg(to_hsla(color))
                    .into_any_element()
            }),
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
            ItemKind::Text | ItemKind::RichText | ItemKind::Link | ItemKind::Color => {
                Some(item.total_size())
            }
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
                .child(self.text_view(item, theme))
                .into_any_element(),
        }
    }

    /// Contenu d'un texte selon son Type : texte mis en forme, lien avec son domaine,
    /// couleur avec sa pastille, sinon le texte brut.
    fn text_view(&self, item: &Item, theme: &Theme) -> AnyElement {
        let plain = || self.preview_text(item, theme).into_any_element();
        match item.kind {
            ItemKind::RichText => match self.rich_of(item) {
                Some(styled) => styled_text(styled, item.is_excerpt()).into_any_element(),
                None => plain(),
            },
            ItemKind::Link => match link_domain(&item.text) {
                Some(domain) => div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                svg()
                                    .path(LINK_ICON)
                                    .size(px(ICON_SIZE))
                                    .flex_none()
                                    .text_color(theme.ink_muted),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(domain),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(18.))
                            .text_color(theme.ink_muted)
                            .child(preview_text(item).trim().to_owned()),
                    )
                    .into_any_element(),
                None => plain(),
            },
            ItemKind::Color => match parse_color(&item.text) {
                Some(color) => div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .child(
                        div()
                            .size(px(SWATCH_SIZE))
                            .flex_none()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(theme.rule)
                            .bg(to_hsla(color)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(item.text.trim().to_owned()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .line_height(px(18.))
                                    .text_color(theme.ink_muted)
                                    .child(color_values(color)),
                            ),
                    )
                    .into_any_element(),
                None => plain(),
            },
            ItemKind::Text | ItemKind::Image | ItemKind::File => plain(),
        }
    }

    /// Libellé de la pastille d'un Filtre : le nom d'une Collection, ou celui du
    /// catalogue.
    fn chip_label(&self, filter: Filter) -> String {
        match filter {
            Filter::Collection(id) => self.collection_name(id).unwrap_or_default().to_owned(),
            filter => self.catalog.t(filter_label(filter)).to_owned(),
        }
    }

    fn collection_name(&self, id: CollectionId) -> Option<&str> {
        self.content
            .collections
            .iter()
            .find(|collection| collection.id == id)
            .map(|collection| collection.name.as_str())
    }

    /// Bande des Filtres, sous le champ : une pastille par Filtre, puis, après un filet,
    /// une par Collection ; l'active en semi-gras sur fond de touche (jamais le
    /// surligneur), et le rappel de ⇥ à droite. Trop de Collections : la bande défile.
    fn render_filters(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let chip = |at: usize, filter: Filter| {
            let active = filter == self.filter;
            let collection = matches!(filter, Filter::Collection(_));
            div()
                .id(("filter", at))
                .flex_none()
                .h(px(CHIP_HEIGHT))
                .px(px(8.))
                .flex()
                .items_center()
                .rounded(px(4.))
                .map(|chip| {
                    if active {
                        chip.bg(theme.key)
                            .text_color(theme.ink)
                            .font_weight(FontWeight::SEMIBOLD)
                    } else {
                        chip.text_color(theme.ink_muted)
                            .hover(|chip| chip.bg(theme.hover).text_color(theme.ink))
                    }
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_filter(filter, window, cx);
                }))
                .child(
                    div()
                        .when(collection, |name| name.max_w(px(CHIP_NAME_WIDTH)))
                        .truncate()
                        .child(self.chip_label(filter)),
                )
                .into_any_element()
        };
        let mut children: Vec<AnyElement> = Vec::new();
        for (at, filter) in chips(&self.content.collections).into_iter().enumerate() {
            if at == Filter::ALL.len() {
                // Les Collections de l'utilisateur, après les Filtres fixes.
                children.push(
                    div()
                        .flex_none()
                        .mx(px(4.))
                        .w(px(1.))
                        .h(px(12.))
                        .bg(theme.rule)
                        .into_any_element(),
                );
            }
            children.push(chip(at, filter));
        }
        div()
            .flex_none()
            .h(px(FILTER_HEIGHT))
            // Le bord des pastilles s'aligne sur celui du champ, leur texte sur le sien.
            .px(px(16.))
            .pb(px(4.))
            .flex()
            .items_center()
            .gap(px(16.))
            .border_b_1()
            .border_color(theme.rule)
            .text_size(px(12.))
            .child(
                div()
                    .id("filter-chips")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .overflow_x_scroll()
                    .track_scroll(&self.chips_scroll)
                    .children(children),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(11.))
                    .text_color(theme.ink_muted)
                    .child(keycap("⇥", theme))
                    .child(self.catalog.t("filter.cycle").to_owned()),
            )
    }

    /// Menu d'actions : lignes de 32 pt comme celles de la liste, l'action que ⏎
    /// exécutera sous le surligneur, raccourcis en keycaps, chevron pour l'action qui
    /// ouvre le sélecteur de Collection. Posé sur un filet, sans ombre, au-dessus de la
    /// barre d'aide. Il ne montre rien du contenu de l'Élément.
    fn render_menu(
        &self,
        item: &Item,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.menu.as_ref()?;
        let rows: Vec<AnyElement> = match menu.picker() {
            Some(picker) => {
                let chosen = picker.selected_index();
                let mut rows = vec![
                    div()
                        .w_full()
                        .px(px(4.))
                        .pb(px(4.))
                        .child(self.picker_field.clone())
                        .into_any_element(),
                ];
                if picker.choices().is_empty() {
                    rows.push(
                        div()
                            .px(px(12.))
                            .py(px(8.))
                            .text_size(px(12.))
                            .text_color(theme.ink_muted)
                            .child(self.catalog.t("collection.none").to_owned())
                            .into_any_element(),
                    );
                }
                for (at, choice) in picker.choices().iter().enumerate() {
                    let selected = chosen == Some(at);
                    let ink = if selected {
                        theme.marker_ink
                    } else {
                        theme.ink_muted
                    };
                    let (label, icon) = match choice {
                        PickerChoice::Existing(id) => (
                            self.collection_name(*id).unwrap_or_default().to_owned(),
                            (picker.current() == Some(*id)).then_some(CHECK_ICON),
                        ),
                        PickerChoice::Create(name) => (
                            format::with_collection_name("collection.create", name, &self.catalog),
                            Some(PLUS_ICON),
                        ),
                        PickerChoice::Remove(id) => (
                            format::with_collection_name(
                                "collection.remove",
                                self.collection_name(*id).unwrap_or_default(),
                                &self.catalog,
                            ),
                            None,
                        ),
                    };
                    let choice = choice.clone();
                    let trailing = icon.map(|icon| {
                        svg()
                            .path(icon)
                            .size(px(KIND_ICON_SIZE))
                            .flex_none()
                            .text_color(ink)
                            .into_any_element()
                    });
                    rows.push(self.menu_row(
                        ("choice", at),
                        selected,
                        label,
                        trailing,
                        theme,
                        cx,
                        move |this, window, cx| this.run_choice(choice.clone(), window, cx),
                    ));
                }
                rows
            }
            None => {
                let chosen = menu.selected_index();
                menu.actions()
                    .iter()
                    .enumerate()
                    .map(|(at, &action)| {
                        let selected = chosen == Some(at);
                        let label = self
                            .catalog
                            .t(action.label_key(item, self.paste_allowed))
                            .to_owned();
                        let trailing = match action.shortcut() {
                            Some(keys) => keycap(keys, theme)
                                .flex_none()
                                .text_size(px(11.))
                                .into_any_element(),
                            None => svg()
                                .path(CHEVRON_ICON)
                                .size(px(KIND_ICON_SIZE))
                                .flex_none()
                                .text_color(if selected {
                                    theme.marker_ink
                                } else {
                                    theme.ink_muted
                                })
                                .into_any_element(),
                        };
                        self.menu_row(
                            ("action", at),
                            selected,
                            label,
                            Some(trailing),
                            theme,
                            cx,
                            move |this, window, cx| this.run_action(action, window, cx),
                        )
                    })
                    .collect()
            }
        };
        Some(
            div()
                .absolute()
                .right(px(MENU_INSET))
                .bottom(px(HELP_HEIGHT + MENU_INSET))
                .w(px(MENU_WIDTH))
                .py(px(4.))
                .rounded(px(6.))
                .border_1()
                .border_color(theme.rule)
                .bg(theme.list)
                // Le survol du menu ne doit pas atteindre l'aperçu dessous : il y
                // révélerait un Élément sensible.
                .occlude()
                .track_focus(&self.menu_focus)
                .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    this.close_menu(window, cx);
                }))
                .children(rows)
                .into_any_element(),
        )
    }

    /// Une ligne du Menu d'actions ou du sélecteur de Collection : le survol la choisit,
    /// le clic l'exécute.
    #[allow(clippy::too_many_arguments)]
    fn menu_row(
        &self,
        id: (&'static str, usize),
        selected: bool,
        label: String,
        trailing: Option<AnyElement>,
        theme: &Theme,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let at = id.1;
        div()
            .w_full()
            .px(px(4.))
            .child(
                div()
                    .id(id)
                    .w_full()
                    .h(px(ROW_HEIGHT))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(6.))
                    .text_size(px(13.))
                    .map(|row| {
                        if selected {
                            row.bg(theme.marker).text_color(theme.marker_ink)
                        } else {
                            row.text_color(theme.ink)
                        }
                    })
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered && let Some(menu) = this.menu.as_mut() {
                            menu.select(at);
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| run(this, window, cx)))
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .children(trailing),
            )
            .into_any_element()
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
        let collection = item.collection.and_then(|id| self.collection_name(id));
        let facts = 3
            + usize::from(collection.is_some())
            + shown * (1 + usize::from(dimensions.is_some()) + usize::from(size.is_some()));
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
                    // Le Type d'un secret masqué en dirait trop (une couleur, un lien).
                    .when(self.reveal.preview_shows(item), |facts| {
                        facts.child(fact(
                            "preview.type",
                            div()
                                .child(catalog.t(kind_label(item.kind)).to_owned())
                                .into_any_element(),
                        ))
                    })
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
                    // Le nom de la Collection est celui de l'utilisateur, pas le contenu :
                    // il reste visible pour un Élément sensible masqué.
                    .children(collection.map(|name| {
                        fact(
                            "preview.collection",
                            div().truncate().child(name.to_owned()).into_any_element(),
                        )
                    }))
                    .child(fact(
                        "preview.uses",
                        div().child(item.uses.to_string()).into_any_element(),
                    )),
            )
    }

    /// Contenu de l'aperçu ; les correspondances sont en semi-gras sur le fond des
    /// touches (le surligneur reste réservé à la sélection).
    fn preview_text(&self, item: &Item, theme: &Theme) -> StyledText {
        let style = HighlightStyle {
            font_weight: Some(FontWeight::SEMIBOLD),
            background_color: Some(theme.key),
            ..Default::default()
        };
        let ranges = self.highlights(item);
        StyledText::new(preview_text(item))
            .with_highlights(ranges.into_iter().map(|range| (range, style)))
    }

    fn render_empty(&self, theme: &Theme) -> impl IntoElement {
        let (title, hint) = if !self.content.available {
            ("panel.unavailable", "panel.unavailable_hint")
        } else if self.content.items.is_empty() {
            ("panel.empty", "panel.empty_hint")
        } else if !self.query.is_empty() {
            ("search.none", "search.none_hint")
        } else if self.filter == Filter::Pinned {
            ("filter.no_pins", "filter.no_pins_hint")
        } else if matches!(self.filter, Filter::Collection(_)) {
            ("collection.empty", "collection.empty_hint")
        } else {
            ("filter.none", "filter.none_hint")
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

    /// `typing` : le champ contient du texte, Espace y tape une espace.
    fn render_help(&self, typing: bool, theme: &Theme) -> impl IntoElement {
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
            .when(!self.visible.is_empty(), |bar| {
                bar.child(hint("⏎", paste_label(self.paste_allowed)))
                    // ⇧⏎ marche toujours, mais ne change rien sans mise en forme.
                    .when(
                        self.selected_item().is_some_and(|item| {
                            item.kind == ItemKind::RichText && self.reveal.preview_shows(item)
                        }),
                        |bar| bar.child(hint("⇧⏎", "help.plain")),
                    )
                    .child(hint("↑ ↓", "help.navigate"))
                    .child(hint("⌘1…9", "help.paste_nth"))
                    .child(hint("⌘K", "help.actions"))
            })
            .when(
                self.selected_item().is_some_and(|item| item.sensitive),
                |bar| bar.child(hint("⌥", "help.reveal")),
            )
            .map(|bar| {
                if self.enlarged {
                    bar.child(hints(&[space, "esc"], "help.shrink"))
                } else if self.visible.is_empty() || typing {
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
        self.load_rich_preview();
        let scale = window.scale_factor();
        let enlarged = self.selected_item().filter(|_| self.enlarged);
        // L'aperçu agrandi remplace le champ de recherche par le libellé de l'Élément.
        let title: Option<SharedString> = enlarged.map(|item| {
            if self.reveal.preview_shows(item) {
                item_label(item, &self.catalog).into()
            } else {
                MASK.into()
            }
        });
        let show_filters = !self.enlarged && self.content.available;
        let menu = self
            .selected_item()
            .and_then(|item| self.render_menu(item, &theme, cx));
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
            // Le Panneau ne prend le focus que pendant l'aperçu agrandi : sinon un clic
            // sur une ligne ou l'aperçu l'ôterait au champ de recherche.
            .when(self.enlarged, |root| root.track_focus(&self.focus))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::paste_selected))
            .on_action(cx.listener(Self::paste_selected_plain))
            .on_action(cx.listener(Self::paste_nth))
            .on_action(cx.listener(Self::delete_selected))
            .on_action(cx.listener(Self::toggle_enlarged))
            .on_action(cx.listener(Self::toggle_pin))
            .on_action(cx.listener(Self::toggle_actions))
            .on_action(cx.listener(Self::next_filter))
            .on_action(cx.listener(Self::previous_filter))
            .on_action(cx.listener(Self::open_settings))
            .image_cache(self.images.clone())
            .on_modifiers_changed(cx.listener(Self::modifiers_changed))
            .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| {
                if this.reveal.mouse_moved() {
                    cx.notify();
                }
            }))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .font_family(".SystemUIFont")
            .bg(theme.shell)
            .text_color(theme.ink)
            .child(
                // Recherche ; les Filtres dessous, sauf pendant l'aperçu agrandi.
                div()
                    .flex_none()
                    .h(px(BAR_HEIGHT))
                    .px(px(16.))
                    .flex()
                    .items_center()
                    .when(!show_filters, |bar| {
                        bar.border_b_1().border_color(theme.rule)
                    })
                    .map(|bar| match title {
                        Some(title) => bar
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(div().min_w_0().truncate().child(title)),
                        None => bar.child(self.search.clone()),
                    }),
            )
            .when(show_filters, |root| {
                root.child(self.render_filters(&theme, cx))
            })
            .child(body)
            .child(self.render_help(self.typing(cx), &theme))
            .children(menu)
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
/// Délai entre le retrait d'une fenêtre de l'écran et sa destruction : quelques
/// rafraîchissements d'écran, le temps qu'AppKit défasse ses observations.
const RETIRE_GRACE: Duration = Duration::from_millis(100);

/// Ferme `window` sans faire planter pasty sur un Mac à Touch Bar : elle quitte
/// l'écran aussitôt, mais GPUI ne la détruit qu'après [`RETIRE_GRACE`] (voir
/// [`pasty_platform::retire_native_window`]). Toutes les fenêtres de pasty se ferment
/// par ici.
pub(crate) fn close_window(window: &mut Window, cx: &mut App) {
    if !retire_native_window(window) {
        window.remove_window();
        return;
    }
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(RETIRE_GRACE).await;
        // Déjà détruite (fermée deux fois) : rien à faire.
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    })
    .detach();
}

pub(crate) fn hide_unless_other_windows(closing: WindowId, cx: &mut App) {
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

/// Texte où la recherche peut chercher (avec celui lu dans une image) : vide pour un
/// Élément sensible, qu'on ne doit jamais retrouver en tapant une partie du secret.
fn searchable(item: &Item) -> Cow<'_, str> {
    item.searchable_text().unwrap_or_default()
}

/// Index de recherche de ces Éléments, dans leur ordre.
fn search_index(items: &[Item]) -> Index {
    let texts: Vec<Cow<'_, str>> = items.iter().map(searchable).collect();
    Index::new(texts.iter().map(|text| text.as_ref()))
}

/// Élément affiché à la place `n` (⌘n, à partir de 1).
fn nth_visible(visible: &[usize], n: usize) -> Option<&usize> {
    visible.get(n.checked_sub(1)?)
}

/// Résumé d'un Élément sur une ligne : espaces et retours à la ligne réduits à un espace,
/// au plus [`ROW_CHARS`] caractères, même pour un texte sans espaces. `highlights`
/// (plages d'octets de `text`) devient les plages correspondantes du résumé ; si la
/// première arrive loin, le résumé commence peu avant elle, précédé de « … ».
fn summary(text: &str, highlights: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let highlighted = |offset: usize| {
        highlights
            .iter()
            .any(|range| range.start <= offset && offset < range.end)
    };
    let window_start = |first: usize| {
        if first > ROW_LEAD_MAX {
            first - ROW_LEAD
        } else {
            0
        }
    };
    // Caractères du résumé, chacun marqué s'il correspond, jusqu'à la fin de la fenêtre.
    let mut chars: Vec<(char, bool)> = Vec::new();
    let mut first_hit = None;
    let mut pending_space = false;
    for (offset, c) in text.char_indices() {
        if c.is_whitespace() {
            pending_space = !chars.is_empty();
            continue;
        }
        if pending_space {
            chars.push((' ', false));
            pending_space = false;
        }
        let hit = highlighted(offset);
        if hit && first_hit.is_none() {
            first_hit = Some(chars.len());
        }
        chars.push((c, hit));
        let start = first_hit.map_or(0, window_start);
        if (first_hit.is_some() || highlights.is_empty()) && chars.len() >= start + ROW_CHARS {
            break;
        }
    }
    let start = first_hit.map_or(0, window_start);
    let mut summary = String::new();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    if start > 0 {
        summary.push('…');
    }
    // Après « … », pas d'espace : la coupure tombe parfois juste avant un mot.
    let skip_space = usize::from(start > 0 && chars.get(start).is_some_and(|&(c, _)| c == ' '));
    for &(c, hit) in chars.iter().skip(start + skip_space).take(ROW_CHARS) {
        let at = summary.len();
        summary.push(c);
        if hit {
            match ranges.last_mut() {
                Some(last) if last.end == at => last.end = summary.len(),
                _ => ranges.push(at..summary.len()),
            }
        }
    }
    (summary, ranges)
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
    let summary = summary(text, &[]);
    if summary.0.is_empty() {
        catalog.t("panel.blank").to_owned()
    } else {
        summary.0
    }
}

/// Texte d'une ligne de la liste et titre de l'aperçu agrandi, selon le Type d'élément.
fn item_label(item: &Item, catalog: &Catalog) -> String {
    match item.kind {
        ItemKind::Text | ItemKind::RichText | ItemKind::Link | ItemKind::Color => {
            row_label(&item.text, catalog)
        }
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
        PANEL_SIZE.1 - BAR_HEIGHT - FILTER_HEIGHT - HELP_HEIGHT - facts_height,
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

/// L'aperçu mis en forme d'un texte enrichi : son RTF de préférence (Pages, TextEdit,
/// Mail), sinon son HTML. `None` si aucun ne donne de texte.
fn rich_preview(representations: &[Representation]) -> Option<rich::StyledText> {
    let find = |uti: &str| representations.iter().find(|rep| rep.uti == uti);
    let readable = |styled: &rich::StyledText| !styled.text.trim().is_empty();
    find(RTF)
        .map(|rep| rich::parse_rtf(&rep.data, PREVIEW_CHARS))
        .filter(readable)
        .or_else(|| {
            find(HTML)
                .map(|rep| rich::parse_html(&String::from_utf8_lossy(&rep.data), PREVIEW_CHARS))
                .filter(readable)
        })
}

/// Le texte mis en forme, avec l'encre et la taille du Panneau ; « … » quand ce n'est
/// que son début.
fn styled_text(styled: &rich::StyledText, excerpt: bool) -> StyledText {
    let mut text = styled.text.clone();
    if excerpt || text.chars().count() >= PREVIEW_CHARS {
        text.push('…');
    }
    let line = px(1.);
    let highlights: Vec<_> = styled
        .spans
        .iter()
        .map(|(range, style)| {
            (
                range.clone(),
                HighlightStyle {
                    font_weight: style.bold.then_some(FontWeight::BOLD),
                    font_style: style.italic.then_some(FontStyle::Italic),
                    underline: style.underline.then_some(UnderlineStyle {
                        thickness: line,
                        ..Default::default()
                    }),
                    strikethrough: style.strike.then_some(StrikethroughStyle {
                        thickness: line,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            )
        })
        .collect();
    StyledText::new(text).with_highlights(highlights)
}

/// Libellé du Type d'élément, dans les faits de l'aperçu.
fn kind_label(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Text => "kind.text",
        ItemKind::RichText => "kind.rich_text",
        ItemKind::Link => "kind.link",
        ItemKind::Color => "kind.color",
        ItemKind::Image => "kind.image",
        ItemKind::File => "kind.file",
    }
}

/// Les deux écritures d'une couleur : `#FF5733 · rgb(255, 87, 51)`.
fn color_values(color: Rgba) -> String {
    format!("{} · {}", color.hex(), color.css())
}

fn to_hsla(color: Rgba) -> Hsla {
    gpui::Rgba {
        r: f32::from(color.r) / 255.,
        g: f32::from(color.g) / 255.,
        b: f32::from(color.b) / 255.,
        a: color.a,
    }
    .into()
}

/// Place parmi les enfants de la bande des Filtres de la pastille `at` : un filet
/// sépare les Filtres fixes des Collections.
fn chip_child(at: usize) -> usize {
    if at < Filter::ALL.len() { at } else { at + 1 }
}

/// Libellé de la pastille d'un Filtre fixe (une Collection s'affiche sous son nom).
fn filter_label(filter: Filter) -> &'static str {
    match filter {
        Filter::All => "filter.all",
        Filter::Text => "filter.text",
        Filter::Links => "filter.links",
        Filter::Images => "filter.images",
        Filter::Files => "filter.files",
        Filter::Pinned => "filter.pinned",
        Filter::Collection(_) => "preview.collection",
    }
}

/// Fenêtre du Panneau actuellement ouverte, s'il y en a une.
pub type PanelWindow = WindowHandle<Panel>;

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> String {
        summary(text, &[]).0
    }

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
        assert_eq!(height, 460. - 44. - 32. - 28. - 25. - 96.);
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
            extra_size: 0,
            collection: None,
            pinned: false,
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
            recognized_text: String::new(),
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
        assert_eq!(plain("  Bonjour\n\tà   tous  "), "Bonjour à tous");
        assert_eq!(plain(" \n "), "");
        let long = "mot ".repeat(500);
        assert_eq!(plain(&long).chars().count(), ROW_CHARS);
        let token = "x".repeat(1_000_000);
        assert_eq!(plain(&token).chars().count(), ROW_CHARS);
    }

    #[test]
    fn summary_highlights_follow_the_collapsed_text() {
        let text = "Un\n  été chaud";
        let ranges = Query::new("ete").highlights(text);
        let (summary, highlights) = summary(text, &ranges);
        assert_eq!(summary, "Un été chaud");
        assert_eq!(highlights, vec![3..8]);
        assert_eq!(&summary[3..8], "été");
    }

    #[test]
    fn a_far_match_stays_visible_in_the_summary() {
        let text = format!("{} facture 42", "mot ".repeat(100));
        let ranges = Query::new("facture").highlights(&text);
        let (summary, highlights) = summary(&text, &ranges);
        assert!(summary.starts_with('…'));
        assert_eq!(highlights.len(), 1);
        assert_eq!(&summary[highlights[0].clone()], "facture");
        assert!(summary.chars().count() <= ROW_CHARS + 1);
    }

    #[test]
    fn a_cut_summary_does_not_start_with_a_space() {
        // La fenêtre commence 12 caractères avant « fac » : sur l'espace.
        let text = format!("{} {}fac", "a".repeat(30), "b".repeat(11));
        let ranges = Query::new("fac").highlights(&text);
        let (summary, highlights) = summary(&text, &ranges);
        assert!(summary.starts_with("…b"), "{summary}");
        assert_eq!(&summary[highlights[0].clone()], "fac");
    }

    #[test]
    fn sensitive_items_are_never_found_by_the_search() {
        let item = |text: &str, sensitive| Item {
            id: pasty_core::ItemId(1),
            kind: ItemKind::Text,
            text: text.into(),
            image: None,
            byte_size: text.len() as u64,
            extra_size: 0,
            collection: None,
            pinned: false,
            app: None,
            first_copied_at: pasty_core::Timestamp(0),
            last_copied_at: pasty_core::Timestamp(0),
            uses: 1,
            sensitive,
        };
        let items = [
            item("motdepasse123", true),
            item("motdepasse du wifi", false),
        ];
        let index = search_index(&items);
        assert_eq!(Query::new("motdepasse").rank(&index), vec![1]);
        assert_eq!(searchable(&items[0]), "");
    }

    #[test]
    fn an_image_is_found_by_the_text_read_in_it_unless_it_is_sensitive() {
        let image = |recognized: &str, sensitive| Item {
            id: pasty_core::ItemId(1),
            kind: ItemKind::Image,
            text: String::new(),
            image: Some(ImageFiles {
                content: "/tmp/1.bin".into(),
                byte_size: 10,
                thumbnail: None,
                width: 640,
                height: 480,
                recognized_text: recognized.into(),
            }),
            byte_size: 0,
            extra_size: 0,
            collection: None,
            app: None,
            first_copied_at: pasty_core::Timestamp(0),
            last_copied_at: pasty_core::Timestamp(0),
            uses: 1,
            sensitive,
            pinned: false,
        };
        let items = [
            image("Code de vérification 123456 facture", true),
            image("Réunion de lundi", false),
            image("FACTURE n° 2026-118\nTotal : 42,00 EUR", false),
        ];
        let index = search_index(&items);
        assert_eq!(Query::new("facture").rank(&index), vec![2]);
        assert_eq!(Query::new("123456").rank(&index), Vec::<usize>::new());
    }

    #[test]
    fn blank_items_get_a_visible_label() {
        let catalog = Catalog::load(pasty_core::Language::Fr);
        assert_eq!(row_label(" \n\t", &catalog), "Espaces seulement");
        assert_eq!(row_label("a  b", &catalog), "a b");
    }

    #[test]
    fn command_digits_pick_the_nth_visible_item() {
        let visible = [4, 0, 7];
        assert_eq!(nth_visible(&visible, 1), Some(&4));
        assert_eq!(nth_visible(&visible, 3), Some(&7));
        assert_eq!(nth_visible(&visible, 4), None);
        assert_eq!(nth_visible(&visible, 0), None);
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
    fn every_filter_has_a_label_in_both_languages() {
        for language in [pasty_core::Language::Fr, pasty_core::Language::En] {
            let catalog = Catalog::load(language);
            for filter in Filter::ALL {
                let key = filter_label(filter);
                assert_ne!(catalog.t(key), key, "{filter:?}");
            }
        }
    }

    #[test]
    fn collection_chips_come_after_the_separator() {
        let fixed = Filter::ALL.len();
        assert_eq!(chip_child(0), 0);
        assert_eq!(chip_child(fixed - 1), fixed - 1);
        // Le filet occupe la place `fixed` : la première Collection vient juste après.
        assert_eq!(chip_child(fixed), fixed + 1);
        assert_eq!(chip_child(fixed + 2), fixed + 3);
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
    fn excerpts_are_marked_in_the_preview() {
        let mut item = Item {
            id: pasty_core::ItemId(1),
            kind: ItemKind::Text,
            text: "début".into(),
            image: None,
            byte_size: 6,
            extra_size: 0,
            collection: None,
            pinned: false,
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

    #[test]
    fn the_rich_preview_prefers_rtf_then_html() {
        let rtf = Representation::new(RTF, br"{\rtf1 Le \b gras\b0}".to_vec());
        let html = Representation::new(HTML, b"<i>autre</i>".to_vec());
        let styled = rich_preview(&[html.clone(), rtf.clone()]).unwrap();
        assert_eq!(styled.text, "Le gras");
        assert_eq!(
            rich_preview(std::slice::from_ref(&html)).unwrap().text,
            "autre"
        );
        // Un RTF illisible laisse la place au HTML ; rien de lisible : le texte brut.
        let empty = Representation::new(RTF, br"{\rtf1 {\*\x}}".to_vec());
        assert_eq!(rich_preview(&[empty.clone(), html]).unwrap().text, "autre");
        assert_eq!(rich_preview(&[empty]), None);
        assert_eq!(rich_preview(&[]), None);
    }

    #[test]
    fn every_item_kind_has_a_label_in_both_languages() {
        for language in [pasty_core::Language::Fr, pasty_core::Language::En] {
            let catalog = Catalog::load(language);
            for kind in [
                ItemKind::Text,
                ItemKind::RichText,
                ItemKind::Link,
                ItemKind::Color,
                ItemKind::Image,
                ItemKind::File,
            ] {
                let key = kind_label(kind);
                assert_ne!(catalog.t(key), key);
            }
            assert_ne!(catalog.t("help.plain"), "help.plain");
            assert_ne!(catalog.t("preview.type"), "preview.type");
        }
    }

    #[test]
    fn colors_are_shown_in_both_notations() {
        let color = parse_color("#FF5733").unwrap();
        assert_eq!(color_values(color), "#FF5733 · rgb(255, 87, 51)");
        assert!((to_hsla(color).a - 1.).abs() < 1e-6);
    }
}
