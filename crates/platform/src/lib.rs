//! Intégration macOS de pasty : icône de barre des menus, raccourci global,
//! presse-papiers (texte, images, fichiers), collage simulé et lancement à l'ouverture de session.

pub mod clipboard;
pub mod focus;
pub mod hotkey;
pub mod login_item;
pub mod menu_bar;
pub mod paste;

pub use clipboard::{Clip, ClipboardWatcher, Copied, CopiedImage, FrontApp, file_icon_tiff};
pub use focus::PreviousApp;
pub use hotkey::{GlobalShortcut, Key, Modifiers, Shortcut};
pub use login_item::{launch_at_login, set_launch_at_login};
pub use menu_bar::{MenuBar, MenuLabels};
pub use paste::{
    accessibility_granted, open_accessibility_settings, post_paste_keystroke, request_accessibility,
};

/// Demande venue du système (raccourci global, menu de la barre des menus).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformEvent {
    /// Afficher le Panneau s'il est fermé, le fermer s'il est ouvert.
    TogglePanel,
    /// Quitter pasty.
    Quit,
}
