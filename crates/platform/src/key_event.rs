//! La touche réellement enfoncée, lue dans l'événement que macOS est en train de
//! traiter : sa position ne dépend pas de la disposition du clavier.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSEventType};

use crate::{Key, hotkey::key_at};

/// Touche de l'appui en cours de traitement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PressedKey {
    /// Position de la touche (nommée comme sur un clavier QWERTY), si c'est une
    /// lettre ou un chiffre.
    pub key: Option<Key>,
    /// ⇧ tenu, même quand le caractère tapé l'a déjà absorbé (⇧1 donne « ! »).
    pub shift: bool,
}

/// L'appui de touche que l'app traite en ce moment ; `None` hors d'un appui ou hors du
/// thread principal.
pub fn pressed_key() -> Option<PressedKey> {
    let mtm = MainThreadMarker::new()?;
    let event = NSApplication::sharedApplication(mtm).currentEvent()?;
    if event.r#type() != NSEventType::KeyDown {
        return None;
    }
    Some(PressedKey {
        key: key_at(event.keyCode()),
        shift: event.modifierFlags().contains(NSEventModifierFlags::Shift),
    })
}
