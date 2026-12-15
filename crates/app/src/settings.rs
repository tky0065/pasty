//! Fenêtre de Réglages : un seul écran à sections. Raccourci global, ouverture de
//! session, Rétention, taille maximale, Effacer l'historique et Collections. Chaque
//! changement s'applique aussitôt, sans bouton « Enregistrer ».
//!
//! Les Réglages n'affichent aucun Élément : un Élément sensible ne peut pas y paraître.

use std::rc::Rc;

use gpui::{
    App, Bounds, Context, Entity, FocusHandle, FontWeight, KeyBinding, KeyDownEvent, Keystroke,
    Modifiers, ModifiersChangedEvent, SharedString, Subscription, TitlebarOptions, Window,
    WindowBounds, WindowKind, WindowOptions, actions, div, prelude::*, px, size,
};
use pasty_core::{Collection, CollectionId, RetentionPeriod, RetentionPolicy};
use pasty_platform::{
    Confirmation, Key, Modifiers as ShortcutModifiers, PressedKey, Shortcut, confirm,
    launch_at_login, pressed_key, set_launch_at_login,
};
use pasty_store::Rename;

use crate::{
    controls::{checkbox, secondary_button, segment, segmented, text_button},
    format,
    i18n::Catalog,
    panel::{close_window, hide_unless_other_windows, keycap},
    search_field::SearchField,
    theme::Theme,
};

actions!(settings, [Close, Cancel, Confirm]);

/// Contexte des raccourcis clavier propres aux Réglages.
const KEY_CONTEXT: &str = "Settings";

/// Taille de la fenêtre, en points ; le contenu défile au-delà.
const SETTINGS_SIZE: (f32, f32) = (560., 640.);

/// Build de développement : `rename` ou `recording` ouvre les Réglages dans cet état,
/// pour les captures d'écran sans simuler de frappe.
const STATE_VAR: &str = "PASTY_SETTINGS_STATE";

/// Largeur de la colonne des libellés.
const LABEL_WIDTH: f32 = 160.;

/// Plafonds de taille proposés, en octets (base 1 000, comme les tailles affichées).
const SIZE_CAPS: [u64; 5] = [
    500_000_000,
    1_000_000_000,
    2_000_000_000,
    5_000_000_000,
    10_000_000_000,
];

/// Ce que les Réglages lisent et changent ailleurs dans pasty : raccourci global,
/// Historique, Collections.
pub trait SettingsBackend {
    /// Le raccourci global en vigueur ; `None` si aucun n'a pu être enregistré.
    fn shortcut(&self) -> Option<Shortcut>;
    /// Suspend le raccourci le temps d'en taper un nouveau.
    fn suspend_shortcut(&self);
    /// Rétablit le raccourci suspendu.
    fn resume_shortcut(&self);
    /// Remplace le raccourci, l'enregistre et le montre dans la barre des menus.
    /// En cas d'échec, l'ancien reste.
    fn change_shortcut(&self, shortcut: Shortcut) -> Result<(), ShortcutRefusal>;
    /// Réglages de la Rétention ; `None` si l'Historique est indisponible.
    fn retention(&self) -> Option<RetentionPolicy>;
    /// Enregistre la Rétention et l'applique aussitôt. `false` en cas d'échec.
    fn set_retention(&self, policy: RetentionPolicy) -> bool;
    /// Taille actuelle de l'Historique, en octets.
    fn history_size(&self) -> Option<u64>;
    /// Les Collections, dans l'ordre de création.
    fn collections(&self) -> Vec<Collection>;
    /// Renomme une Collection ; `None` si l'enregistrement a échoué.
    fn rename_collection(&self, id: CollectionId, name: &str) -> Option<Rename>;
    /// Supprime une Collection ; ses Éléments restent dans l'Historique.
    fn delete_collection(&self, id: CollectionId) -> bool;
    /// « Effacer l'historique… » : même confirmation que la barre des menus.
    fn clear_history(&self);
}

/// Pourquoi macOS n'a pas pris un nouveau raccourci.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutRefusal {
    /// Une autre app l'utilise déjà.
    Taken,
    /// Le gestionnaire de raccourcis n'a pas pu démarrer.
    Unavailable,
}

/// Pourquoi une frappe ne devient pas le raccourci global.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutProblem {
    /// Il manque ⌘ ou ⌃, ou une deuxième touche de modification (⌘C, ⌘V, ⌃A
    /// appartiennent aux apps).
    Modifiers,
    /// La touche n'est ni une lettre ni un chiffre.
    Key,
}

/// Le raccourci global que donne la frappe `keystroke`, pendant son enregistrement.
/// `pressed` est la touche réellement enfoncée : macOS surveille sa position, qui
/// diffère de sa lettre hors QWERTY (en AZERTY, le A est à la place du Q), et ⇧ y reste
/// visible quand le caractère tapé l'a absorbé (⇧1 donne « ! »).
pub fn shortcut_from_keystroke(
    keystroke: &Keystroke,
    pressed: Option<PressedKey>,
) -> Result<Shortcut, ShortcutProblem> {
    let m = keystroke.modifiers;
    let modifiers = ShortcutModifiers {
        ctrl: m.control,
        alt: m.alt,
        shift: m.shift || pressed.is_some_and(|pressed| pressed.shift),
        cmd: m.platform,
    };
    let mut chars = keystroke.key.chars();
    let typed = match (chars.next(), chars.next()) {
        (Some(c), None) => Key::new(c),
        _ => None,
    };
    // Sans événement natif (essais), la lettre tapée tient lieu de position. Sinon la
    // position doit être une lettre ou un chiffre (le M d'un AZERTY est à la place du
    // « ; » : refusé), et la touche doit porter une lettre ou un chiffre, sauf un
    // chiffre dont ⇧ a changé le caractère (⇧1 donne « ! »).
    let (key, label) = match pressed {
        None => (typed, typed),
        Some(pressed) => match (pressed.key, typed) {
            (Some(place), Some(typed)) => (Some(place), Some(typed)),
            (Some(place), None) if place.as_char().is_ascii_digit() => (Some(place), Some(place)),
            _ => (None, None),
        },
    };
    let (Some(key), Some(label)) = (key, label) else {
        return Err(ShortcutProblem::Key);
    };
    let shortcut = Shortcut::new(modifiers, key, label);
    if shortcut.is_usable() {
        Ok(shortcut)
    } else {
        Err(ShortcutProblem::Modifiers)
    }
}

/// Plafonds à proposer : ceux de la liste, plus `current` à sa place s'il n'y figure
/// pas (une valeur enregistrée autrement reste visible et choisie).
pub fn size_cap_choices(current: u64) -> Vec<u64> {
    let mut caps = SIZE_CAPS.to_vec();
    if !caps.contains(&current) {
        caps.push(current);
        caps.sort_unstable();
    }
    caps
}

/// Symboles des modificateurs tenus pendant l'enregistrement (`⇧⌘`).
fn held_symbols(m: Modifiers) -> String {
    [
        (m.control, '⌃'),
        (m.alt, '⌥'),
        (m.shift, '⇧'),
        (m.platform, '⌘'),
    ]
    .into_iter()
    .filter_map(|(on, symbol)| on.then_some(symbol))
    .collect()
}

/// Clé de traduction du nom d'une durée de Rétention.
fn period_label(period: RetentionPeriod) -> &'static str {
    match period {
        RetentionPeriod::OneDay => "settings.retention_day",
        RetentionPeriod::OneWeek => "settings.retention_week",
        RetentionPeriod::OneMonth => "settings.retention_month",
        RetentionPeriod::Unlimited => "settings.retention_unlimited",
    }
}

/// Ce qui est expliqué sous le raccourci.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ShortcutNote {
    Problem(ShortcutProblem),
    /// macOS n'a pas pris la combinaison.
    Refused(Shortcut, ShortcutRefusal),
}

/// Renommage d'une Collection en cours.
struct Renaming {
    id: CollectionId,
    /// Explication d'un nom refusé (clé de traduction).
    note: Option<&'static str>,
}

/// Vue des Réglages.
pub struct Settings {
    catalog: Rc<Catalog>,
    backend: Rc<dyn SettingsBackend>,
    focus: FocusHandle,
    shortcut: Option<Shortcut>,
    /// Vrai pendant l'enregistrement d'un nouveau raccourci.
    recording: bool,
    /// Modificateurs tenus pendant l'enregistrement.
    held: Modifiers,
    shortcut_note: Option<ShortcutNote>,
    launch_at_login: bool,
    /// macOS a refusé de changer l'ouverture de session.
    login_refused: bool,
    retention: Option<RetentionPolicy>,
    /// La dernière Rétention choisie n'a pas pu être enregistrée.
    retention_failed: bool,
    history_size: Option<u64>,
    collections: Vec<Collection>,
    renaming: Option<Renaming>,
    name_field: Entity<SearchField>,
    _subscriptions: [Subscription; 2],
}

impl Settings {
    /// Enregistre les raccourcis des Réglages ; à appeler une fois au lancement.
    pub fn bind_keys(cx: &mut App) {
        cx.bind_keys([
            KeyBinding::new("cmd-w", Close, Some(KEY_CONTEXT)),
            KeyBinding::new("escape", Cancel, Some(KEY_CONTEXT)),
            KeyBinding::new("enter", Confirm, Some(KEY_CONTEXT)),
        ]);
    }

    /// Options de la fenêtre : native, titrée, centrée, de taille fixe.
    pub fn window_options(catalog: &Catalog, cx: &App) -> WindowOptions {
        let bounds = Bounds::centered(None, size(px(SETTINGS_SIZE.0), px(SETTINGS_SIZE.1)), cx);
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(catalog.t("settings.window_title").to_owned().into()),
                ..Default::default()
            }),
            kind: WindowKind::Normal,
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        }
    }

    pub fn new(
        catalog: Rc<Catalog>,
        backend: Rc<dyn SettingsBackend>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Settings {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let placeholder = catalog.t("collection.placeholder").to_owned();
        let name_field = cx.new(|cx| SearchField::new(placeholder, cx));
        // Revenir aux Réglages relit ce qui a pu changer ailleurs (Collection créée dans
        // le Panneau, ouverture de session changée dans Réglages Système) ; les quitter
        // annule l'enregistrement d'un raccourci.
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.reload(cx);
            } else if this.recording {
                this.stop_recording(cx);
            }
        });
        let appearance = cx.observe_window_appearance(window, |_, _, cx| cx.notify());
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.before_close(window, cx));
            true
        });
        let mut settings = Settings {
            catalog,
            backend,
            focus,
            shortcut: None,
            recording: false,
            held: Modifiers::default(),
            shortcut_note: None,
            launch_at_login: false,
            login_refused: false,
            retention: None,
            retention_failed: false,
            history_size: None,
            collections: Vec::new(),
            renaming: None,
            name_field,
            _subscriptions: [activation, appearance],
        };
        settings.reload(cx);
        if cfg!(debug_assertions) {
            match std::env::var(STATE_VAR).as_deref() {
                Ok("rename") => {
                    if let Some(first) = settings.collections.first().cloned() {
                        settings.start_rename(&first, window, cx);
                    }
                }
                Ok("recording") => settings.toggle_recording(window, cx),
                _ => {}
            }
        }
        settings
    }

    /// Relit l'état de chaque réglage (aussi après « Effacer l'historique »).
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        if !self.recording {
            self.shortcut = self.backend.shortcut();
        }
        self.launch_at_login = launch_at_login();
        self.retention = self.backend.retention();
        self.retention_failed = false;
        self.history_size = self.backend.history_size();
        self.collections = self.backend.collections();
        if let Some(renaming) = &self.renaming
            && !self.collections.iter().any(|c| c.id == renaming.id)
        {
            self.renaming = None;
        }
        cx.notify();
    }

    /// Fermeture par le bouton de la fenêtre ou ⌘W : rétablit un raccourci suspendu et
    /// rend la main si pasty n'a plus d'autre fenêtre.
    fn before_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording {
            self.stop_recording(cx);
        }
        hide_unless_other_windows(window.window_handle().window_id(), cx);
    }

    fn close(&mut self, _: &Close, window: &mut Window, cx: &mut Context<Self>) {
        self.before_close(window, cx);
        close_window(window, cx);
    }

    /// Échap : annule l'enregistrement du raccourci ou le renommage en cours.
    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording {
            self.stop_recording(cx);
        } else if self.renaming.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    /// ⏎ : valide le renommage en cours.
    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.renaming.as_ref().map(|renaming| renaming.id) else {
            return;
        };
        let name = self.name_field.read(cx).text().to_owned();
        let note = match self.backend.rename_collection(id, &name) {
            Some(Rename::Renamed(_)) | Some(Rename::Missing) => None,
            Some(Rename::EmptyName) => Some("settings.rename_empty"),
            Some(Rename::NameTaken) => Some("settings.rename_taken"),
            None => Some("settings.rename_failed"),
        };
        match note {
            None => {
                self.renaming = None;
                window.focus(&self.focus, cx);
                self.reload(cx);
            }
            Some(note) => {
                if let Some(renaming) = &mut self.renaming {
                    renaming.note = Some(note);
                }
                cx.notify();
            }
        }
    }

    fn toggle_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording {
            self.stop_recording(cx);
            return;
        }
        self.renaming = None;
        self.backend.suspend_shortcut();
        self.recording = true;
        self.held = window.modifiers();
        self.shortcut_note = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Fin de l'enregistrement sans nouveau raccourci : l'ancien revient.
    fn stop_recording(&mut self, cx: &mut Context<Self>) {
        self.recording = false;
        self.shortcut_note = None;
        self.backend.resume_shortcut();
        self.shortcut = self.backend.shortcut();
        cx.notify();
    }

    /// Pendant l'enregistrement, chaque frappe est lue ici avant toute action.
    fn record_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.recording {
            return;
        }
        cx.stop_propagation();
        // Échap seul annule (aussi par l'action `Cancel`, selon qui le reçoit d'abord).
        if event.keystroke.key == "escape" && event.keystroke.modifiers == Modifiers::default() {
            self.stop_recording(cx);
            return;
        }
        match shortcut_from_keystroke(&event.keystroke, pressed_key()) {
            Ok(shortcut) => self.apply_shortcut(shortcut, cx),
            Err(problem) => {
                self.shortcut_note = Some(ShortcutNote::Problem(problem));
                cx.notify();
            }
        }
    }

    fn record_modifiers(
        &mut self,
        event: &ModifiersChangedEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.recording {
            self.held = event.modifiers;
            cx.notify();
        }
    }

    fn apply_shortcut(&mut self, shortcut: Shortcut, cx: &mut Context<Self>) {
        self.recording = false;
        self.shortcut_note = match self.backend.change_shortcut(shortcut) {
            Ok(()) => None,
            Err(refusal) => Some(ShortcutNote::Refused(shortcut, refusal)),
        };
        self.shortcut = self.backend.shortcut();
        cx.notify();
    }

    fn restore_default_shortcut(&mut self, cx: &mut Context<Self>) {
        if self.recording {
            self.stop_recording(cx);
        }
        self.apply_shortcut(Shortcut::DEFAULT, cx);
    }

    fn toggle_launch_at_login(&mut self, cx: &mut Context<Self>) {
        let wanted = !self.launch_at_login;
        match set_launch_at_login(wanted) {
            Ok(()) => self.login_refused = false,
            Err(error) => {
                eprintln!("pasty : lancement à l'ouverture de session non modifié : {error:#}");
                self.login_refused = true;
            }
        }
        // L'état affiché est celui de macOS, pas celui demandé.
        self.launch_at_login = launch_at_login();
        cx.notify();
    }

    fn set_retention(&mut self, policy: RetentionPolicy, cx: &mut Context<Self>) {
        self.retention_failed = !self.backend.set_retention(policy);
        if !self.retention_failed {
            self.retention = Some(policy);
        }
        self.history_size = self.backend.history_size();
        cx.notify();
    }

    fn start_rename(
        &mut self,
        collection: &Collection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.recording {
            self.stop_recording(cx);
        }
        self.renaming = Some(Renaming {
            id: collection.id,
            note: None,
        });
        let name = collection.name.clone();
        self.name_field
            .update(cx, |field, cx| field.set_text(&name, cx));
        let focus = self.name_field.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    /// « Supprimer… » : après confirmation, la Collection part, ses Éléments restent.
    fn delete_collection(&mut self, collection: &Collection, cx: &mut Context<Self>) {
        let catalog = &self.catalog;
        let name = &collection.name;
        let answer = confirm(Confirmation {
            title: format::with_collection_name("settings.delete_title", name, catalog),
            message: catalog.t("settings.delete_message").to_owned(),
            confirm: catalog.t("settings.delete_confirm").to_owned(),
            cancel: catalog.t("clear.cancel").to_owned(),
        });
        let id = collection.id;
        cx.spawn(async move |this, cx| {
            if answer.await.unwrap_or(false) {
                this.update(cx, |this, cx| {
                    if !this.backend.delete_collection(id) {
                        eprintln!("pasty : Collection non supprimée");
                    }
                    this.reload(cx);
                })
                .ok();
            }
        })
        .detach();
    }

    fn t(&self, key: &'static str) -> String {
        self.catalog.t(key).to_owned()
    }

    /// Section ouverte par son titre et, s'il y en a une, une phrase d'aide 4 pt dessous.
    fn render_section(
        &self,
        title: &'static str,
        hint: Option<&'static str>,
        first: bool,
        theme: &Theme,
    ) -> gpui::Div {
        div()
            .px(px(24.))
            .pt(px(16.))
            .pb(px(20.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .when(!first, |section| {
                section.border_t_1().border_color(theme.rule)
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(self.t(title)))
                    .when_some(hint, |heading, hint| {
                        heading.child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(18.))
                                .text_color(theme.ink_muted)
                                .child(self.t(hint)),
                        )
                    }),
            )
    }

    /// Ligne libellé / contrôle, l'aide en 12/18 atténuée sous le contrôle.
    fn render_row(
        &self,
        label: Option<&'static str>,
        control_height: f32,
        control: impl IntoElement,
        help: Option<SharedString>,
        theme: &Theme,
    ) -> gpui::Div {
        div()
            .flex()
            .gap(px(12.))
            .child(
                div()
                    .w(px(LABEL_WIDTH))
                    .flex_none()
                    .h(px(control_height))
                    .flex()
                    .items_center()
                    .when_some(label, |cell, label| cell.child(self.t(label))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .min_h(px(control_height))
                            .flex()
                            .items_center()
                            .child(control),
                    )
                    .when_some(help, |column, help| {
                        column.child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(18.))
                                .text_color(theme.ink_muted)
                                .child(help),
                        )
                    }),
            )
    }

    fn render_general(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let catalog = &self.catalog;
        let field_text = if self.recording {
            let held = held_symbols(self.held);
            if held.is_empty() {
                self.t("settings.shortcut_recording")
            } else {
                format!("{held}…")
            }
        } else {
            self.shortcut
                .map(Shortcut::symbols)
                .unwrap_or_else(|| self.t("settings.shortcut_none"))
        };
        let field = div()
            .id("shortcut")
            .h(px(28.))
            .min_w(px(160.))
            .px(px(12.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .bg(theme.key)
            .border_1()
            // Le focus se lit à un filet d'encre atténuée, comme le champ de recherche.
            .border_color(if self.recording {
                theme.ink_muted
            } else {
                theme.key
            })
            .cursor_pointer()
            .when(!self.recording && self.shortcut.is_some(), |field| {
                field.font_weight(FontWeight::SEMIBOLD)
            })
            .when(self.recording, |field| field.text_color(theme.ink_muted))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_recording(window, cx)))
            .child(field_text);
        let restore = (!self.recording && self.shortcut != Some(Shortcut::DEFAULT)).then(|| {
            text_button(
                "restore-shortcut",
                format::filled(
                    "settings.shortcut_restore",
                    &[("shortcut", Shortcut::DEFAULT.symbols())],
                    catalog,
                ),
                theme,
            )
            .on_click(cx.listener(|this, _, _, cx| this.restore_default_shortcut(cx)))
        });
        let help = match (&self.shortcut_note, self.recording, self.shortcut) {
            (Some(ShortcutNote::Refused(taken, ShortcutRefusal::Taken)), _, _) => format::filled(
                "settings.shortcut_taken",
                &[("shortcut", taken.symbols())],
                catalog,
            ),
            (Some(ShortcutNote::Refused(_, ShortcutRefusal::Unavailable)), _, _) => {
                self.t("settings.shortcut_unavailable")
            }
            (Some(ShortcutNote::Problem(ShortcutProblem::Modifiers)), _, _) => {
                self.t("settings.shortcut_needs_modifier")
            }
            (Some(ShortcutNote::Problem(ShortcutProblem::Key)), _, _) => {
                self.t("settings.shortcut_needs_key")
            }
            (None, true, _) => self.t("settings.shortcut_recording_hint"),
            (None, false, None) => self.t("settings.shortcut_missing"),
            (None, false, Some(_)) => self.t("settings.shortcut_hint"),
        };
        let shortcut_row = self.render_row(
            Some("settings.shortcut"),
            28.,
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(field)
                .children(restore),
            Some(help.into()),
            theme,
        );
        let login = div()
            .id("launch-at-login")
            .flex()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.toggle_launch_at_login(cx)))
            .child(checkbox(self.launch_at_login, theme))
            .child(self.t("settings.login"));
        let login_help = if self.login_refused {
            "settings.login_refused"
        } else {
            "settings.login_hint"
        };
        let login_row = self.render_row(
            Some("settings.startup"),
            24.,
            login,
            Some(self.t(login_help).into()),
            theme,
        );
        self.render_section("settings.general", None, true, theme)
            .child(shortcut_row)
            .child(login_row)
    }

    fn render_history(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let section = self.render_section("settings.history", None, false, theme);
        let Some(policy) = self.retention else {
            return section.child(
                div()
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .text_color(theme.ink_muted)
                    .child(self.t("panel.unavailable_hint")),
            );
        };
        let periods = RetentionPeriod::ALL.into_iter().map(|period| {
            let active = period == policy.period;
            segment(
                SharedString::from(format!("retention-{}", period.key())),
                self.t(period_label(period)),
                active,
                theme,
            )
            .when(!active, |segment| {
                segment.on_click(cx.listener(move |this, _, _, cx| {
                    this.set_retention(RetentionPolicy { period, ..policy }, cx)
                }))
            })
        });
        let retention_row = self.render_row(
            Some("settings.retention"),
            24.,
            segmented(theme).children(periods),
            Some(
                self.t(if self.retention_failed {
                    "settings.retention_failed"
                } else {
                    "settings.retention_hint"
                })
                .into(),
            ),
            theme,
        );
        let caps = size_cap_choices(policy.size_cap).into_iter().map(|cap| {
            let active = cap == policy.size_cap;
            segment(
                SharedString::from(format!("cap-{cap}")),
                format::size(cap, &self.catalog),
                active,
                theme,
            )
            .when(!active, |segment| {
                segment.on_click(cx.listener(move |this, _, _, cx| {
                    this.set_retention(
                        RetentionPolicy {
                            size_cap: cap,
                            ..policy
                        },
                        cx,
                    )
                }))
            })
        });
        let cap_help = match self.history_size {
            Some(bytes) => format::filled(
                "settings.size_hint",
                &[("size", format::size(bytes, &self.catalog))],
                &self.catalog,
            ),
            None => self.t("settings.size_hint_unknown"),
        };
        let cap_row = self.render_row(
            Some("settings.size_cap"),
            24.,
            segmented(theme).children(caps),
            Some(cap_help.into()),
            theme,
        );
        let clear = secondary_button("clear-history", self.t("menu.clear_history"), theme)
            .on_click(cx.listener(|this, _, _, _| this.backend.clear_history()));
        let clear_row = self.render_row(
            None,
            28.,
            clear,
            Some(self.t("settings.clear_hint").into()),
            theme,
        );
        section.child(retention_row).child(cap_row).child(clear_row)
    }

    fn render_collections(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let section = self.render_section(
            "settings.collections",
            Some("settings.collections_hint"),
            false,
            theme,
        );
        if self.collections.is_empty() {
            return section.child(
                div()
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .text_color(theme.ink_muted)
                    .child(self.t("settings.collections_none")),
            );
        }
        let rows = self.collections.iter().map(|collection| {
            let row = div()
                .min_h(px(32.))
                .flex()
                .items_center()
                .gap(px(8.))
                .border_b_1()
                .border_color(theme.rule);
            match &self.renaming {
                Some(renaming) if renaming.id == collection.id => row
                    .py(px(8.))
                    .flex_col()
                    .items_stretch()
                    .child(self.name_field.clone())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .text_size(px(11.))
                            .text_color(theme.ink_muted)
                            .when_some(renaming.note, |hints, note| {
                                hints.child(
                                    div().mr(px(12.)).text_color(theme.ink).child(self.t(note)),
                                )
                            })
                            .child(keycap("⏎", theme))
                            .child(div().mr(px(12.)).child(self.t("settings.rename_confirm")))
                            .child(keycap("esc", theme))
                            .child(self.t("clear.cancel")),
                    ),
                _ => {
                    let (rename, delete) = (collection.clone(), collection.clone());
                    row.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(collection.name.clone()),
                    )
                    .child(
                        text_button(
                            SharedString::from(format!("rename-{}", collection.id.0)),
                            self.t("settings.rename"),
                            theme,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| this.start_rename(&rename, window, cx),
                        )),
                    )
                    .child(
                        text_button(
                            SharedString::from(format!("delete-{}", collection.id.0)),
                            self.t("settings.delete"),
                            theme,
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.delete_collection(&delete, cx)),
                        ),
                    )
                }
            }
        });
        section.child(
            div()
                .flex()
                .flex_col()
                .border_t_1()
                .border_color(theme.rule)
                .children(rows),
        )
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_appearance(window.appearance());
        div()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::close))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::confirm))
            .capture_key_down(cx.listener(Self::record_key))
            .on_modifiers_changed(cx.listener(Self::record_modifiers))
            .size_full()
            .font_family(".SystemUIFont")
            .text_size(px(13.))
            .line_height(px(20.))
            .bg(theme.preview)
            .text_color(theme.ink)
            .child(
                div()
                    .id("settings-content")
                    .size_full()
                    .overflow_y_scroll()
                    .child(self.render_general(&theme, cx))
                    .child(self.render_history(&theme, cx))
                    .child(self.render_collections(&theme, cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shortcut(keys: &'static str) -> Result<Shortcut, ShortcutProblem> {
        shortcut_from_keystroke(&Keystroke::parse(keys).unwrap(), None)
    }

    fn pressed(keys: &'static str, at: char, shift: bool) -> Result<Shortcut, ShortcutProblem> {
        let pressed = PressedKey {
            key: Key::new(at),
            shift,
        };
        shortcut_from_keystroke(&Keystroke::parse(keys).unwrap(), Some(pressed))
    }

    #[test]
    fn the_shortcut_follows_the_key_pressed_and_shows_its_letter() {
        // AZERTY : la touche A est à la place du Q d'un clavier QWERTY.
        let azerty = pressed("cmd-shift-a", 'q', true).unwrap();
        assert_eq!(
            (azerty.key.as_char(), azerty.symbols()),
            ('q', "⇧⌘A".into())
        );
        // QWERTY : ⇧1 arrive comme « ! », sans ⇧ ; la touche dit que c'est 1, avec ⇧.
        assert_eq!(
            pressed("cmd-!", '1', true),
            Ok(Shortcut::parse("cmd+shift+1").unwrap())
        );
        // AZERTY : le M est à la place du « ; » d'un clavier QWERTY, que macOS ne
        // peut pas surveiller ici ; et la touche « , » (place du M) ne porte pas de
        // lettre : les deux sont refusées plutôt que d'enregistrer une autre touche.
        assert_eq!(pressed("cmd-shift-m", ';', true), Err(ShortcutProblem::Key));
        assert_eq!(pressed("cmd-shift-,", 'm', true), Err(ShortcutProblem::Key));
        // Une touche sans lettre ni chiffre reste refusée.
        assert_eq!(
            shortcut_from_keystroke(
                &Keystroke::parse("cmd-shift-space").unwrap(),
                Some(PressedKey {
                    key: None,
                    shift: true
                })
            ),
            Err(ShortcutProblem::Key)
        );
    }

    #[test]
    fn a_typed_combination_becomes_the_shortcut() {
        assert_eq!(shortcut("cmd-shift-v"), Ok(Shortcut::DEFAULT));
        assert_eq!(
            shortcut("ctrl-alt-5"),
            Ok(Shortcut::parse("ctrl+alt+5").unwrap())
        );
        assert_eq!(
            shortcut("ctrl-shift-v"),
            Ok(Shortcut::parse("ctrl+shift+v").unwrap())
        );
    }

    #[test]
    fn a_combination_that_would_get_in_the_way_is_refused() {
        assert_eq!(shortcut("v"), Err(ShortcutProblem::Modifiers));
        assert_eq!(shortcut("shift-v"), Err(ShortcutProblem::Modifiers));
        assert_eq!(shortcut("alt-v"), Err(ShortcutProblem::Modifiers));
        assert_eq!(shortcut("cmd-v"), Err(ShortcutProblem::Modifiers));
        assert_eq!(shortcut("ctrl-a"), Err(ShortcutProblem::Modifiers));
        assert_eq!(shortcut("cmd-shift-space"), Err(ShortcutProblem::Key));
        assert_eq!(shortcut("cmd-shift-f1"), Err(ShortcutProblem::Key));
        assert_eq!(shortcut("cmd-shift-,"), Err(ShortcutProblem::Key));
    }

    #[test]
    fn size_caps_include_the_saved_one() {
        assert_eq!(size_cap_choices(2_000_000_000), SIZE_CAPS);
        assert_eq!(
            size_cap_choices(250_000_000),
            [
                250_000_000,
                500_000_000,
                1_000_000_000,
                2_000_000_000,
                5_000_000_000,
                10_000_000_000
            ]
        );
    }

    #[test]
    fn held_modifiers_read_in_macos_order() {
        let held = Modifiers {
            platform: true,
            shift: true,
            control: true,
            ..Default::default()
        };
        assert_eq!(held_symbols(held), "⌃⇧⌘");
        assert_eq!(held_symbols(Modifiers::default()), "");
    }

    #[test]
    fn every_label_of_the_settings_is_translated() {
        use pasty_core::Language;
        let source = include_str!("settings.rs");
        // Clés de la forme `settings.nom_en_minuscules`, hors fichiers source.
        let keys: Vec<&str> = source
            .split('"')
            .filter(|part| {
                part.strip_prefix("settings.").is_some_and(|name| {
                    !name.is_empty()
                        && name != "rs"
                        && name.chars().all(|c| c.is_ascii_lowercase() || c == '_')
                })
            })
            .collect();
        assert!(keys.len() > 30, "{keys:?}");
        for language in [Language::En, Language::Fr] {
            let catalog = Catalog::load(language);
            for key in &keys {
                assert_ne!(catalog.t(key), *key, "{key} manque en {language:?}");
            }
        }
    }
}
