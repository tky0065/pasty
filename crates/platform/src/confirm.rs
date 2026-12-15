//! Dialogues de confirmation natifs (`NSAlert`).

use std::cell::Cell;

use block2::RcBlock;
use futures::channel::oneshot;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSAlertSecondButtonReturn, NSAlertStyle, NSApplication};
use objc2_foundation::{NSRunLoop, NSString};

use crate::PreviousApp;

/// Textes d'un dialogue qui confirme une action irréversible.
pub struct Confirmation {
    pub title: String,
    pub message: String,
    /// Bouton qui exécute l'action, présenté comme destructif.
    pub confirm: String,
    pub cancel: String,
}

/// Pose la question dans un dialogue modal au premier plan ; la réponse vaut `true`
/// si l'utilisateur confirme (`false` aussi si le dialogue n'a pas pu s'ouvrir).
///
/// Le dialogue s'ouvre depuis la boucle d'exécution principale et non depuis une
/// tâche GPUI : la file principale, où passent les tâches GPUI (Capture, rendu),
/// continue d'être servie pendant qu'il est ouvert. À la fermeture, le focus revient
/// à l'app qui était au premier plan.
pub fn confirm(text: Confirmation) -> oneshot::Receiver<bool> {
    let (answer, response) = oneshot::channel();
    let pending = Cell::new(Some((text, answer)));
    let block = RcBlock::new(move || {
        if let Some((text, answer)) = pending.take() {
            let _ = answer.send(ask(&text));
        }
    });
    // SAFETY : le bloc s'exécute sur le thread principal, celui qui l'a créé ; il ne
    // capture que des valeurs possédées (`String`, émetteur `oneshot`). La liaison
    // objc2 est `unsafe` faute de pouvoir exiger un bloc `Send`.
    #[allow(unsafe_code)]
    unsafe {
        NSRunLoop::mainRunLoop().performBlock(&block)
    };
    response
}

fn ask(text: &Confirmation) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        eprintln!("pasty : confirmation demandée hors du thread principal, refusée");
        return false;
    };
    let previous_app = PreviousApp::capture();
    // pasty n'a pas de fenêtre au premier plan : sans activation, le dialogue
    // s'ouvrirait derrière l'app en cours. `activate` n'existe qu'à partir de macOS 14.
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str(&text.title));
    alert.setInformativeText(&NSString::from_str(&text.message));
    // « Annuler », ajouté en premier, prend la place de droite. Il répond à Échap
    // dans toutes les langues (AppKit ne reconnaît que son propre « Cancel ») ; aucun
    // bouton ne répond à ⏎ : une frappe distraite n'efface rien.
    let cancel = alert.addButtonWithTitle(&NSString::from_str(&text.cancel));
    cancel.setKeyEquivalent(&NSString::from_str("\u{1b}"));
    let confirm = alert.addButtonWithTitle(&NSString::from_str(&text.confirm));
    confirm.setHasDestructiveAction(true);
    confirm.setKeyEquivalent(&NSString::from_str(""));
    let confirmed = alert.runModal() == NSAlertSecondButtonReturn;
    if let Some(app) = previous_app {
        app.restore();
    }
    confirmed
}
