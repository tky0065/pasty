//! Intégration macOS de pasty : icône et menu de barre des menus, dialogues de
//! confirmation, raccourci global,
//! presse-papiers (texte, images, fichiers), collage simulé, lecture du texte des images
//! (OCR local) et lancement à l'ouverture de session.

pub mod appearance;
pub mod clipboard;
pub mod confirm;
pub mod focus;
pub mod hotkey;
pub mod key_event;
pub mod login_item;
pub mod menu_bar;
pub mod ocr;
pub mod paste;
pub mod window;

pub use appearance::force_appearance;
pub use clipboard::{Clip, ClipboardWatcher, Copied, CopiedImage, FrontApp, file_icon_tiff};
pub use confirm::{Confirmation, confirm};
pub use focus::PreviousApp;
pub use hotkey::{GlobalShortcut, Key, Modifiers, Shortcut};
pub use key_event::{PressedKey, pressed_key};
pub use login_item::{launch_at_login, set_launch_at_login};
pub use menu_bar::{MenuBar, MenuLabels};
pub use ocr::recognize_text;
pub use paste::{
    accessibility_granted, open_accessibility_settings, post_paste_keystroke, request_accessibility,
};
pub use window::retire_native_window;

/// Demande venue du système (raccourci global, menu de la barre des menus).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformEvent {
    /// Afficher le Panneau s'il est fermé, le fermer s'il est ouvert.
    TogglePanel,
    /// Mettre en pause la Capture, ou la reprendre.
    ToggleCapturePause,
    /// Effacer l'Historique, après confirmation.
    ClearHistory,
    /// Ouvrir les Réglages (ou les ramener au premier plan).
    OpenSettings,
    /// Quitter pasty.
    Quit,
}
