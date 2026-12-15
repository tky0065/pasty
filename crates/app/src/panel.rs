//! Le Panneau : fenêtre flottante où l'utilisateur cherche et choisit un Élément.
//!
//! À gauche, l'Historique groupé par jour ; à droite, l'aperçu de l'Élément sélectionné.
//! La bande du haut accueillera la recherche et les Filtres ; celle du bas, l'aide.
//! ⏎ colle l'Élément sélectionné dans l'app qui était au premier plan ([`Panel::paste`]),
//! avec toutes ses Représentations ; ⇧⏎ le colle sans mise en forme. L'aperçu et la
//! ligne s'adaptent au Type d'élément (texte enrichi, lien, couleur).
//! Un Élément sensible est masqué (•••) tant qu'on ne le survole pas ou qu'on ne
//! maintient pas ⌥ ([`Reveal`]).

use std::{collections::HashMap, rc::Rc, sync::Arc, time::Duration};

use chrono::NaiveDate;
use gpui::{
    AnyElement, App, Bounds, Context, Div, FocusHandle, FontStyle, FontWeight, HighlightStyle,
    Hsla, Image, KeyBinding, ListAlignment, ListState, Modifiers, ModifiersChangedEvent,
    MouseMoveEvent, SharedString, StrikethroughStyle, StyledText, Subscription, UnderlineStyle,
    Window, WindowBounds, WindowHandle, WindowId, WindowKind, WindowOptions, actions, div, img,
    list, prelude::*, px, size, svg,
};
use pasty_core::{
    HTML, Item, ItemId, ItemType, PasteFormat, RTF, Representation, Rgba, link_domain, parse_color,
    rich,
};
use pasty_platform::{PreviousApp, accessibility_granted, post_paste_keystroke};

use crate::{
    assets::{LINK_ICON, RICH_TEXT_ICON},
    format,
    history::{Reveal, Row, Rows, Selection},
    i18n::Catalog,
    notice,
    theme::Theme,
};

actions!(
    panel,
    [Dismiss, SelectNext, SelectPrevious, Paste, PastePlain]
);

/// Remet l'Élément donné dans le presse-papiers (texte complet, et ses autres
/// Représentations sauf sans mise en forme) et compte l'Utilisation. Renvoie `false` si
/// c'est impossible (Élément supprimé, presse-papiers refusé).
pub type Copier = Rc<dyn Fn(ItemId, PasteFormat) -> bool>;

/// Lit les Représentations enrichies d'un Élément (RTF, HTML…), pour son aperçu.
pub type RepresentationsReader = Rc<dyn Fn(ItemId) -> Vec<Representation>>;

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
/// Marque de Type d'élément au bout d'une ligne.
const TYPE_MARK_SIZE: f32 = 12.;
/// Pastille de l'aperçu d'une couleur.
const SWATCH_SIZE: f32 = 64.;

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
    reader: RepresentationsReader,
    /// Aperçu mis en forme du dernier texte enrichi sélectionné, lu à la sélection
    /// plutôt qu'à l'ouverture du Panneau. `None` dedans : rien de lisible, le texte brut
    /// sert d'aperçu.
    rich: Option<(ItemId, Option<rich::StyledText>)>,
    /// Permission Accessibilité à l'ouverture : ⏎ colle, ou copie seulement.
    paste_allowed: bool,
    content: PanelContent,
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
            KeyBinding::new("shift-enter", PastePlain, Some(KEY_CONTEXT)),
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
    /// où coller ; `copier` remet un Élément dans le presse-papiers ; `reader` lit ses
    /// Représentations enrichies pour l'aperçu.
    pub fn new(
        content: PanelContent,
        catalog: Rc<Catalog>,
        previous_app: Option<PreviousApp>,
        copier: Copier,
        reader: RepresentationsReader,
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
            reader,
            rich: None,
            paste_allowed: accessibility_granted(),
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

    /// Colle l'Élément d'indice `index` de la liste affichée, avec toutes ses
    /// Représentations ou sans mise en forme : point d'entrée unique du collage (⏎, ⇧⏎,
    /// et plus tard ⌘1…⌘9).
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
            self.paste(index, PasteFormat::Original, window, cx);
        }
    }

    fn paste_selected_plain(
        &mut self,
        _: &PastePlain,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(index) = self.selection.index() {
            self.paste(index, PasteFormat::Plain, window, cx);
        }
    }

    /// Lit l'aperçu mis en forme de l'Élément sélectionné s'il est un texte enrichi et
    /// qu'il n'est pas déjà lu.
    fn load_rich_preview(&mut self) {
        let Some(item) = self.selected_item() else {
            return;
        };
        if item.item_type != ItemType::RichText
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

    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
    }

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.selection.next();
        self.reveal_selection(cx);
    }

    fn select_previous(&mut self, _: &SelectPrevious, _: &mut Window, cx: &mut Context<Self>) {
        self.selection.previous();
        self.reveal_selection(cx);
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selection.select(index);
        self.reveal.select(self.selected_id());
        cx.notify();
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
                    row_label(&item.text, &self.catalog)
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
                            .on_click(cx.listener(move |this, _, _, cx| this.select(index, cx)))
                            .when(item.sensitive, |row| {
                                row.on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                    this.reveal.hover_row(id, *hovered);
                                    cx.notify();
                                }))
                            })
                            .child(self.app_icon(item, &theme))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .child(label),
                            )
                            // Un Élément masqué ne trahit pas son Type (une couleur se
                            // lirait à sa pastille).
                            .when(!masked, |row| {
                                let mark_ink = if selected {
                                    theme.marker_ink
                                } else {
                                    theme.ink_muted
                                };
                                row.children(type_mark(item, mark_ink, &theme))
                            }),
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
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let catalog = &self.catalog;
        let app_name: SharedString = item.app.as_ref().map_or_else(
            || catalog.t("panel.unknown_app").to_owned().into(),
            |app| app.name.clone().into(),
        );
        let shows = self.reveal.preview_shows(item);
        let fact = |label: &str, value: AnyElement| {
            div()
                .flex()
                .items_center()
                .min_h(px(24.))
                .child(
                    div()
                        .w(px(LABEL_WIDTH))
                        .flex_none()
                        .text_color(theme.ink_muted)
                        .child(catalog.t(label).to_owned()),
                )
                .child(div().flex_1().min_w_0().child(value))
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(theme.preview)
            .child(
                div()
                    // Un identifiant par Élément : changer de sélection remonte en haut.
                    .id(("preview-content", item.id.0 as usize))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(24.))
                    .py(px(20.))
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .when(item.sensitive, |content| {
                        let id = item.id;
                        content.on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            this.reveal.hover_preview(id, *hovered);
                            cx.notify();
                        }))
                    })
                    .map(|content| {
                        if self.reveal.preview_shows(item) {
                            content.child(self.render_content(item, theme))
                        } else {
                            content.child(MASK).child(
                                div()
                                    .mt(px(8.))
                                    .text_size(px(12.))
                                    .line_height(px(18.))
                                    .text_color(theme.ink_muted)
                                    .child(catalog.t("preview.sensitive_hint").to_owned()),
                            )
                        }
                    }),
            )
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
                    .when(shows, |facts| {
                        facts.child(fact(
                            "preview.type",
                            div()
                                .child(catalog.t(type_label(item.item_type)).to_owned())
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
                    .when(shows, |facts| {
                        facts.child(fact(
                            "preview.size",
                            div()
                                .child(format::size(item.total_size(), catalog))
                                .into_any_element(),
                        ))
                    })
                    .child(fact(
                        "preview.uses",
                        div().child(item.uses.to_string()).into_any_element(),
                    )),
            )
    }

    /// Le contenu de l'aperçu selon le Type d'élément : texte mis en forme, lien avec son
    /// domaine, couleur avec sa pastille, sinon le texte brut.
    fn render_content(&self, item: &Item, theme: &Theme) -> AnyElement {
        match item.item_type {
            ItemType::RichText => match self.rich_of(item) {
                Some(styled) => styled_text(styled, item.is_excerpt()).into_any_element(),
                None => div().child(preview_text(item)).into_any_element(),
            },
            ItemType::Link => match link_domain(&item.text) {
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
                None => div().child(preview_text(item)).into_any_element(),
            },
            ItemType::Color => match parse_color(&item.text) {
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
                None => div().child(preview_text(item)).into_any_element(),
            },
            ItemType::Text => div().child(preview_text(item)).into_any_element(),
        }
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
        let hint = |keys: &'static str, label: &str| {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(keycap(keys, theme))
                .child(self.catalog.t(label).to_owned())
        };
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
                    // ⇧⏎ marche toujours, mais ne change rien sans mise en forme.
                    .when(
                        self.selected_item().is_some_and(|item| {
                            item.item_type == ItemType::RichText && self.reveal.preview_shows(item)
                        }),
                        |bar| bar.child(hint("⇧⏎", "help.plain")),
                    )
                    .child(hint("↑ ↓", "help.navigate"))
            })
            .when(
                self.selected_item().is_some_and(|item| item.sensitive),
                |bar| bar.child(hint("⌥", "help.reveal")),
            )
            .child(hint("esc", "help.close"))
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_appearance(window.appearance());
        self.load_rich_preview();
        let body = match self.selected_item() {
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
                .child(self.render_preview(item, &theme, cx))
                .into_any_element(),
        };
        div()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::paste_selected))
            .on_action(cx.listener(Self::paste_selected_plain))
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
                    .child(self.catalog.t("panel.title").to_owned()),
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
    let styled = find(RTF)
        .map(|rep| rich::parse_rtf(&rep.data, PREVIEW_CHARS))
        .filter(|styled| !styled.text.trim().is_empty())
        .or_else(|| {
            find(HTML)
                .map(|rep| rich::parse_html(&String::from_utf8_lossy(&rep.data), PREVIEW_CHARS))
        })?;
    (!styled.text.trim().is_empty()).then_some(styled)
}

/// Le texte mis en forme, en gardant l'encre et la taille du Panneau.
fn styled_text(styled: &rich::StyledText, excerpt: bool) -> StyledText {
    let mut text = styled.text.clone();
    if excerpt || text.chars().count() >= PREVIEW_CHARS {
        text.push('…');
    }
    let highlights = styled.spans.iter().map(|(range, style)| {
        let line = px(1.);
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
    });
    StyledText::new(text).with_highlights(highlights.collect::<Vec<_>>())
}

/// Marque de Type d'élément au bout d'une ligne : icône du lien ou du texte enrichi,
/// pastille d'une couleur ; rien pour du texte brut, le cas courant.
fn type_mark(item: &Item, ink: Hsla, theme: &Theme) -> Option<AnyElement> {
    let icon = |path: &'static str| {
        svg()
            .path(path)
            .size(px(TYPE_MARK_SIZE))
            .flex_none()
            .text_color(ink)
            .into_any_element()
    };
    match item.item_type {
        ItemType::Text => None,
        ItemType::RichText => Some(icon(RICH_TEXT_ICON)),
        ItemType::Link => Some(icon(LINK_ICON)),
        ItemType::Color => parse_color(&item.text).map(|color| {
            div()
                .size(px(TYPE_MARK_SIZE))
                .flex_none()
                .rounded(px(2.))
                .border_1()
                .border_color(theme.rule)
                .bg(to_hsla(color))
                .into_any_element()
        }),
    }
}

/// Libellé du Type d'élément, dans les faits de l'aperçu.
fn type_label(item_type: ItemType) -> &'static str {
    match item_type {
        ItemType::Text => "type.text",
        ItemType::RichText => "type.rich_text",
        ItemType::Link => "type.link",
        ItemType::Color => "type.color",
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

/// Fenêtre du Panneau actuellement ouverte, s'il y en a une.
pub type PanelWindow = WindowHandle<Panel>;

#[cfg(test)]
mod tests {
    use super::*;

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
            text: "début".into(),
            byte_size: 6,
            extra_size: 0,
            item_type: ItemType::Text,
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
        assert_eq!(rich_preview(&[html.clone()]).unwrap().text, "autre");
        // Un RTF illisible laisse la place au HTML ; rien de lisible : le texte brut.
        let empty = Representation::new(RTF, br"{\rtf1 {\*\x}}".to_vec());
        assert_eq!(rich_preview(&[empty.clone(), html]).unwrap().text, "autre");
        assert_eq!(rich_preview(&[empty]), None);
        assert_eq!(rich_preview(&[]), None);
    }

    #[test]
    fn every_item_type_has_a_label_in_both_languages() {
        for language in [pasty_core::Language::Fr, pasty_core::Language::En] {
            let catalog = Catalog::load(language);
            for item_type in [
                ItemType::Text,
                ItemType::RichText,
                ItemType::Link,
                ItemType::Color,
            ] {
                let key = type_label(item_type);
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
        let hsla = to_hsla(color);
        assert!((hsla.a - 1.).abs() < 1e-6);
    }
}
