//! Le Panneau : fenêtre flottante où l'utilisateur cherche et choisit un Élément.
//!
//! À gauche, l'Historique groupé par jour ; à droite, l'aperçu de l'Élément sélectionné
//! (texte, image, ou icône et nom des fichiers). Espace l'agrandit à tout le Panneau.
//! La bande du haut porte le champ de recherche, focalisé à l'ouverture : chaque frappe
//! filtre l'Historique par recherche floue ([`pasty_core::Query`]) et surligne les
//! correspondances. Celle du bas rappelle les raccourcis.
//! ⏎ ou ⌘1…⌘9 collent un Élément dans l'app qui était au premier plan
//! ([`Panel::paste`]) ; ⌘⌫ supprime l'Élément sélectionné, ⌘P l'épingle.
//! Sous le champ, les Filtres ([`Filter`]) restreignent la liste (clic, ⇥ ou ⇧⇥) ; ils se
//! combinent avec la recherche. ⌘K ouvre le Menu d'actions de l'Élément sélectionné.
//! Un Élément sensible est masqué (•••) tant qu'on ne le survole pas ou qu'on ne
//! maintient pas ⌥ ([`Reveal`]) ; la recherche ne lit jamais son texte.

use std::{
    cell::RefCell,
    collections::HashMap,
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use chrono::NaiveDate;
use gpui::{
    Action, AnyElement, App, Bounds, Context, Div, Entity, FocusHandle, FontWeight, HighlightStyle,
    Hsla, Image, ImageFormat, KeyBinding, KeyBindingContextPredicate, ListAlignment, ListOffset,
    ListState, Modifiers, ModifiersChangedEvent, MouseDownEvent, MouseMoveEvent, ObjectFit,
    Resource, RetainAllImageCache, Rgba, SharedString, StyledText, Subscription, Window,
    WindowBounds, WindowHandle, WindowId, WindowKind, WindowOptions, actions, div, img, list,
    prelude::*, px, size,
};
use pasty_core::{Filter, ImageFiles, Index, Item, ItemId, ItemKind, Query, listed};
use pasty_platform::{PreviousApp, accessibility_granted, file_icon_tiff, post_paste_keystroke};

use crate::{
    action_menu::{ActionMenu, MenuAction, has_plain_text},
    format,
    history::{Reveal, Row, Rows, Selection},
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
        DeleteSelected,
        ToggleEnlarged,
        PastePlain,
        TogglePin,
        ToggleActions,
        NextFilter,
        PreviousFilter
    ]
);

/// ⌘1…⌘9 : coller le n-ième Élément affiché (à partir de 1).
#[derive(Clone, PartialEq, Action)]
#[action(namespace = panel, no_json)]
pub struct PasteNth(pub usize);

/// Remet l'Élément donné dans le presse-papiers (texte complet, ou seulement son texte
/// brut si le second argument est vrai) et compte l'Utilisation. Renvoie `false` si
/// c'est impossible (Élément supprimé, rien en texte brut, presse-papiers refusé).
pub type Copier = Rc<dyn Fn(ItemId, bool) -> bool>;

/// Épingle (second argument vrai) ou désépingle l'Élément donné. Renvoie `false` si
/// l'enregistrement a échoué : l'Élément reste alors comme il était.
pub type Pinner = Rc<dyn Fn(ItemId, bool) -> bool>;

/// Supprime l'Élément donné de l'Historique, avec ses binaires. Renvoie `false` si la
/// suppression a échoué : il reste alors affiché.
pub type Deleter = Rc<dyn Fn(ItemId) -> bool>;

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
/// Glyphe d'Épingle, à droite d'une ligne épinglée.
const PIN_SIZE: f32 = 12.;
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
    /// Du plus récent au plus ancien ; textes limités à [`PREVIEW_CHARS`] caractères.
    pub items: Vec<Item>,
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
    /// Glyphe d'Épingle, par couleur (dessiné une fois par apparence).
    pin_glyphs: RefCell<HashMap<u32, Arc<Image>>>,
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
    _subscriptions: [Subscription; 3],
}

impl Panel {
    /// Enregistre les raccourcis du Panneau ; à appeler une fois au lancement.
    pub fn bind_keys(cx: &mut App) {
        cx.bind_keys([
            KeyBinding::new("escape", Dismiss, Some(KEY_CONTEXT)),
            KeyBinding::new("down", SelectNext, Some(KEY_CONTEXT)),
            KeyBinding::new("up", SelectPrevious, Some(KEY_CONTEXT)),
            KeyBinding::new("enter", Paste, Some(KEY_CONTEXT)),
            KeyBinding::new("cmd-backspace", DeleteSelected, Some(KEY_CONTEXT)),
            KeyBinding::new("space", ToggleEnlarged, Some(KEY_CONTEXT)),
            KeyBinding::new("shift-enter", PastePlain, Some(KEY_CONTEXT)),
            KeyBinding::new("cmd-p", TogglePin, Some(KEY_CONTEXT)),
            KeyBinding::new("cmd-k", ToggleActions, Some(KEY_CONTEXT)),
            KeyBinding::new("tab", NextFilter, Some(KEY_CONTEXT)),
            KeyBinding::new("shift-tab", PreviousFilter, Some(KEY_CONTEXT)),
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
    /// où coller ; `copier` remet un Élément dans le presse-papiers, `deleter` le
    /// supprime de l'Historique, `pinner` l'épingle ou le désépingle.
    pub fn new(
        content: PanelContent,
        catalog: Rc<Catalog>,
        previous_app: Option<PreviousApp>,
        copier: Copier,
        deleter: Deleter,
        pinner: Pinner,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Panel {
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
        if let Some(query) = std::env::var(SEARCH_VAR).ok().filter(|q| !q.is_empty()) {
            search.update(cx, |field, cx| field.set_text(&query, cx));
        }
        // Un clic hors du Panneau (perte d'activation) le ferme ; l'utilisateur a déjà
        // choisi où va le focus, on ne le déplace donc pas.
        let activation = cx.observe_window_activation(window, |_, window, _| {
            if !window.is_window_active() {
                window.remove_window();
            }
        });
        // Passer du clair au sombre pendant que le Panneau est ouvert le redessine.
        let appearance = cx.observe_window_appearance(window, |_, _, cx| cx.notify());
        // Préparer la recherche sans retarder l'ouverture ni la première frappe.
        let texts: Vec<String> = content
            .items
            .iter()
            .map(|item| searchable(item).to_owned())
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
        Panel {
            search,
            focus: cx.focus_handle(),
            catalog,
            previous_app,
            copier,
            deleter,
            pinner,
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
            pin_glyphs: RefCell::default(),
            index: None,
            deletions: 0,
            visible,
            reveal: Reveal::default(),
            content,
            rows,
            list,
            _subscriptions: [activation, appearance, searching],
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
            let index = self
                .index
                .get_or_insert_with(|| Index::new(items.iter().map(searchable)));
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
        window.remove_window();
        let restored = self.previous_app.take().is_some_and(|app| app.restore());
        if !restored {
            hide_unless_other_windows(closing, cx);
        }
    }

    /// Colle l'Élément d'indice `index` de l'Historique : point d'entrée unique du
    /// collage (⏎, ⇧⏎, ⌘1…⌘9 et le Menu d'actions). Avec `plain`, seule sa
    /// Représentation texte brut est collée.
    ///
    /// L'Élément est remis dans le presse-papiers, le Panneau se ferme et l'app
    /// précédente revient au premier plan. Avec la permission Accessibilité, pasty y
    /// simule ⌘V ; sans elle, une mention invite à appuyer sur ⌘V. Sans app précédente,
    /// l'Élément est seulement copié.
    pub fn paste(
        &mut self,
        index: usize,
        plain: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self.content.items.get(index) else {
            return;
        };
        if plain && !has_plain_text(item) {
            return;
        }
        if !(self.copier)(item.id, plain) {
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

    /// ⏎ colle l'Élément sélectionné, ou exécute l'action choisie du Menu d'actions.
    fn paste_selected(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = &self.menu {
            if let Some(action) = menu.selected() {
                self.run_action(action, window, cx);
            }
            return;
        }
        self.paste_selection(false, window, cx);
    }

    /// ⇧⏎ : colle l'Élément sélectionné sans mise en forme.
    fn paste_plain(&mut self, _: &PastePlain, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_selection(true, window, cx);
    }

    fn paste_selection(&mut self, plain: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(&index) = self.selection.index().and_then(|at| self.visible.get(at)) {
            self.paste(index, plain, window, cx);
        }
    }

    fn paste_nth(&mut self, action: &PasteNth, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(&index) = nth_visible(&self.visible, action.0) {
            self.paste(index, false, window, cx);
        }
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
        self.close_menu(window, cx);
        match action {
            MenuAction::Paste => self.paste_selection(false, window, cx),
            MenuAction::PastePlain => self.paste_selection(true, window, cx),
            MenuAction::TogglePin => self.toggle_pin(&TogglePin, window, cx),
            MenuAction::Delete => self.delete_selected(&DeleteSelected, window, cx),
        }
    }

    /// ⌘P : épingle l'Élément sélectionné, ou le désépingle. La sélection le suit à sa
    /// nouvelle place (en tête, ou parmi les récents).
    fn toggle_pin(&mut self, _: &TogglePin, window: &mut Window, cx: &mut Context<Self>) {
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
        let before = self.preview_image();
        self.refresh(at, None, true);
        if let Some(place) = self.visible.iter().position(|&shown| shown == index) {
            self.selection.select(place);
            self.reveal_selection(cx);
        }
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
        self.refresh(0, None, false);
        self.forget_image(before, window, cx);
        cx.notify();
    }

    /// ⇥ : Filtre suivant.
    fn next_filter(&mut self, _: &NextFilter, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_none() {
            self.set_filter(self.filter.next(), window, cx);
        }
    }

    /// ⇧⇥ : Filtre précédent.
    fn previous_filter(&mut self, _: &PreviousFilter, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_none() {
            self.set_filter(self.filter.previous(), window, cx);
        }
    }

    /// ⌘⌫ : supprime l'Élément sélectionné ; la sélection passe au suivant.
    fn delete_selected(&mut self, _: &DeleteSelected, window: &mut Window, cx: &mut Context<Self>) {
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

    /// Échap referme d'abord le Menu d'actions, puis réduit l'aperçu agrandi, puis ferme
    /// le Panneau.
    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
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
        if self.menu.is_some() {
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

    /// Plages à surligner dans le texte de `item` pour la recherche en cours ; aucune
    /// pour un Élément sensible, que la recherche ne lit pas.
    fn highlights(&self, item: &Item) -> Vec<Range<usize>> {
        match item.searchable_text() {
            Some(text) if !self.query.is_empty() => self.query.highlights(text),
            _ => Vec::new(),
        }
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
                            // Une vignette trahirait un secret masqué.
                            .children((!masked).then(|| self.kind_mark(item, &theme)).flatten())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .child(label),
                            )
                            .when(item.pinned, |row| {
                                let color = if selected {
                                    theme.marker_ink
                                } else {
                                    theme.ink_muted
                                };
                                row.child(img(self.pin_glyph(color)).size(px(PIN_SIZE)).flex_none())
                            }),
                    )
                    .into_any_element()
            }
        }
    }

    /// Résumé d'une ligne, correspondances de la recherche en semi-gras.
    fn row_text(&self, item: &Item) -> StyledText {
        if item.kind != ItemKind::Text {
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
                .child(self.preview_text(item, theme))
                .into_any_element(),
        }
    }

    /// Glyphe d'Épingle dans la couleur `color`, dessiné une fois par couleur.
    fn pin_glyph(&self, color: Hsla) -> Arc<Image> {
        let rgba = Rgba::from(color);
        let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u32;
        let hex = (channel(rgba.r) << 16) | (channel(rgba.g) << 8) | channel(rgba.b);
        self.pin_glyphs
            .borrow_mut()
            .entry(hex)
            .or_insert_with(|| {
                Arc::new(Image::from_bytes(
                    ImageFormat::Svg,
                    pin_svg(hex).into_bytes(),
                ))
            })
            .clone()
    }

    /// Bande des Filtres, sous le champ : une pastille par Filtre, l'actif en semi-gras
    /// sur fond de touche (jamais le surligneur), et le rappel de ⇥ à droite.
    fn render_filters(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_none()
            .h(px(FILTER_HEIGHT))
            .px(px(12.))
            .pb(px(4.))
            .flex()
            .items_center()
            .gap(px(4.))
            .border_b_1()
            .border_color(theme.rule)
            .text_size(px(12.))
            .children(Filter::ALL.iter().enumerate().map(|(at, &filter)| {
                let active = filter == self.filter;
                div()
                    .id(("filter", at))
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
                        self.catalog
                            .t(&format!("filter.{}", filter.key()))
                            .to_owned(),
                    )
            }))
            .child(
                div()
                    .ml_auto()
                    .pr(px(4.))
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
    /// exécutera sous le surligneur, raccourcis en keycaps. Posé sur un filet, sans
    /// ombre, au-dessus de la barre d'aide.
    fn render_menu(
        &self,
        item: &Item,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.menu.as_ref()?;
        let chosen = menu.selected_index();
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
                .track_focus(&self.menu_focus)
                .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    this.close_menu(window, cx);
                }))
                .children(menu.actions().iter().enumerate().map(|(at, &action)| {
                    let selected = chosen == Some(at);
                    let label = self
                        .catalog
                        .t(action.label_key(item.pinned, self.paste_allowed))
                        .to_owned();
                    div().w_full().px(px(4.)).child(
                        div()
                            .id(("action", at))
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
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.run_action(action, window, cx);
                            }))
                            .child(div().flex_1().min_w_0().truncate().child(label))
                            .child(
                                keycap(action.shortcut(), theme)
                                    .flex_none()
                                    .text_size(px(11.)),
                            ),
                    )
                }))
                .into_any_element(),
        )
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
            .on_action(cx.listener(Self::paste_nth))
            .on_action(cx.listener(Self::delete_selected))
            .on_action(cx.listener(Self::toggle_enlarged))
            .on_action(cx.listener(Self::paste_plain))
            .on_action(cx.listener(Self::toggle_pin))
            .on_action(cx.listener(Self::toggle_actions))
            .on_action(cx.listener(Self::next_filter))
            .on_action(cx.listener(Self::previous_filter))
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

/// Texte où la recherche peut chercher : vide pour un Élément sensible, qu'on ne doit
/// jamais retrouver en tapant une partie du secret.
fn searchable(item: &Item) -> &str {
    item.searchable_text().unwrap_or_default()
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

/// Glyphe d'Épingle (une punaise vue de face), dessiné sur une grille de 16 et rendu au
/// triple pour rester net sur un écran Retina. `hex` : couleur `0xRRGGBB`.
fn pin_svg(hex: u32) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"48\" height=\"48\" \
         viewBox=\"0 0 16 16\"><path fill=\"#{hex:06x}\" d=\"M5.25 1h5.5a.75.75 0 0 1 0 \
         1.5H10.25v4.1l2.35 2.05c.25.22.4.53.4.86v.74H8.75v4.5L8 16l-.75-1.25v-4.5H3v-.74\
         c0-.33.15-.64.4-.86L5.75 6.6V2.5h-.5a.75.75 0 0 1 0-1.5z\"/></svg>"
    )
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
            app: None,
            first_copied_at: pasty_core::Timestamp(0),
            last_copied_at: pasty_core::Timestamp(0),
            uses: 1,
            sensitive: false,
            pinned: false,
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
            app: None,
            first_copied_at: pasty_core::Timestamp(0),
            last_copied_at: pasty_core::Timestamp(0),
            uses: 1,
            sensitive,
            pinned: false,
        };
        let items = [
            item("motdepasse123", true),
            item("motdepasse du wifi", false),
        ];
        let index = Index::new(items.iter().map(searchable));
        assert_eq!(Query::new("motdepasse").rank(&index), vec![1]);
        assert_eq!(searchable(&items[0]), "");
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
            app: None,
            first_copied_at: pasty_core::Timestamp(0),
            last_copied_at: pasty_core::Timestamp(0),
            uses: 1,
            sensitive: false,
            pinned: false,
        };
        assert_eq!(preview_text(&item), "début");
        item.byte_size = 60_000;
        assert_eq!(preview_text(&item), "début…");
    }
}
