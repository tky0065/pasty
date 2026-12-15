//! Apparence imposée à pasty seul, pour les captures d'écran d'un build de
//! développement : rien ne change dans les réglages du Mac.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSAppearance, NSApplication};
use objc2_foundation::NSString;

/// Impose l'apparence sombre (`true`) ou claire à toutes les fenêtres de pasty, barre
/// de titre comprise. Sans effet hors du thread principal.
pub fn force_appearance(dark: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let name = if dark {
        "NSAppearanceNameDarkAqua"
    } else {
        "NSAppearanceNameAqua"
    };
    let appearance = NSAppearance::appearanceNamed(&NSString::from_str(name));
    NSApplication::sharedApplication(mtm).setAppearance(appearance.as_deref());
}
