//! Fenêtres natives (`NSWindow`) derrière les fenêtres GPUI.

use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSView, NSWindow};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Retire la fenêtre de l'écran et lui ôte tout répondeur, avant que GPUI ne la
/// détruise ; `false` si elle n'est pas (ou plus) une fenêtre AppKit.
///
/// Sur un Mac à Touch Bar, AppKit observe (par KVO) le `nextResponder` de chaque
/// répondeur de la fenêtre au premier plan, dont sa vue de contenu. AccessKit, que
/// GPUI branche sur cette vue en changeant sa classe, lui rend sa classe d'origine
/// quand GPUI détruit la fenêtre : la classe que KVO avait posée pour observer
/// disparaît avec, et AppKit, en retirant son observation au rafraîchissement
/// suivant, lève une exception qui arrête pasty (« Cannot remove an observer
/// <_NSTouchBarFinderObservation> for the key path "nextResponder" »).
///
/// Sans répondeur ni place à l'écran, la fenêtre ne retient plus l'attention
/// d'AppKit, qui défait ses observations au rafraîchissement suivant. L'appelant
/// laisse passer ce rafraîchissement avant de détruire la fenêtre.
pub fn retire_native_window(window: &impl HasWindowHandle) -> bool {
    if MainThreadMarker::new().is_none() {
        return false;
    }
    let Some(native) = native_window(window) else {
        return false;
    };
    native.makeFirstResponder(None);
    native.orderOut(None);
    true
}

fn native_window(window: &impl HasWindowHandle) -> Option<Retained<NSWindow>> {
    let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    // SAFETY : la poignée AppKit pointe sur la `NSView` de la fenêtre GPUI, vivante
    // pendant l'emprunt de `window`, et n'est lue que sur le thread principal
    // (vérifié par l'appelant).
    #[allow(unsafe_code)]
    let view: &NSView = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    view.window()
}
