//! Dialogues de confirmation natifs (`NSAlert`).

use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSApplication};
use objc2_foundation::NSString;

/// Textes d'un dialogue qui confirme une action irréversible.
pub struct Confirmation<'a> {
    pub title: &'a str,
    pub message: &'a str,
    /// Bouton qui exécute l'action, présenté comme destructif.
    pub confirm: &'a str,
    pub cancel: &'a str,
}

/// Pose la question dans un dialogue modal au premier plan et renvoie `true` si
/// l'utilisateur confirme. « Annuler » est le bouton par défaut (⏎) : une frappe
/// distraite n'efface rien. Hors du thread principal, rien n'est confirmé.
pub fn confirm(text: &Confirmation<'_>) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        eprintln!("pasty : confirmation demandée hors du thread principal, refusée");
        return false;
    };
    // pasty n'a pas de fenêtre au premier plan : sans activation, le dialogue
    // s'ouvrirait derrière l'app en cours. `activate` n'existe qu'à partir de macOS 14.
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str(text.title));
    alert.setInformativeText(&NSString::from_str(text.message));
    // Le premier bouton ajouté, à droite, reçoit ⏎.
    alert.addButtonWithTitle(&NSString::from_str(text.cancel));
    let confirm = alert.addButtonWithTitle(&NSString::from_str(text.confirm));
    confirm.setHasDestructiveAction(true);
    confirm.setKeyEquivalent(&NSString::from_str(""));
    // Second bouton ajouté : NSAlertFirstButtonReturn + 1.
    alert.runModal() == NSAlertFirstButtonReturn + 1
}
