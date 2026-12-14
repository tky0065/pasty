//! Intégration macOS de pasty : icône de barre des menus, raccourci global et
//! presse-papiers.

pub mod clipboard;
pub mod focus;
pub mod hotkey;
pub mod menu_bar;

pub use clipboard::{ClipboardWatcher, Copied, FrontApp};
pub use focus::PreviousApp;
pub use hotkey::{GlobalShortcut, Key, Modifiers, Shortcut};
pub use menu_bar::{MenuBar, MenuLabels};

/// Demande venue du système (raccourci global, menu de la barre des menus).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformEvent {
    /// Afficher le Panneau s'il est fermé, le fermer s'il est ouvert.
    TogglePanel,
    /// Quitter pasty.
    Quit,
}
