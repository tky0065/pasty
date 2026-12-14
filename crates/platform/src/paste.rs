//! Coller à la place de l'utilisateur : permission Accessibilité, frappe ⌘V simulée et
//! panneau Accessibilité des Réglages Système.

use std::ffi::OsString;

use objc2_app_kit::NSWorkspace;
use objc2_core_graphics::{
    CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation, CGKeyCode,
    CGPreflightPostEventAccess, CGRequestPostEventAccess,
};
use objc2_foundation::{NSString, NSURL};

/// Variable d'environnement qui, à `off`, fait comme si la permission était refusée
/// (essais manuels du repli sans Accessibilité).
pub const ACCESSIBILITY_VAR: &str = "PASTY_ACCESSIBILITY";

/// Panneau Confidentialité et sécurité › Accessibilité des Réglages Système.
pub const ACCESSIBILITY_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

/// Touche physique V (`kVK_ANSI_V`) : même position en QWERTY, AZERTY et QWERTZ.
const V_KEY: CGKeyCode = 9;

/// Vrai si macOS autorise pasty à simuler des frappes (permission Accessibilité).
/// Relu à chaque appel : l'utilisateur peut l'accorder pendant que pasty tourne.
/// `AXIsProcessTrusted` suit les changements en direct ; `CGPreflightPostEventAccess`
/// couvre une autorisation donnée seulement pour l'envoi d'évènements.
pub fn accessibility_granted() -> bool {
    !forced_off(std::env::var_os(ACCESSIBILITY_VAR))
        && (ax::process_trusted() || CGPreflightPostEventAccess())
}

/// `AXIsProcessTrusted`, dont la liaison objc2 est marquée `unsafe` faute d'audit.
#[allow(unsafe_code)]
mod ax {
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        /// Renvoie un `Boolean` (octet) ; sans argument ni effet de bord.
        fn AXIsProcessTrusted() -> u8;
    }

    pub fn process_trusted() -> bool {
        // SAFETY : fonction C sans argument, qui ne fait que lire l'autorisation TCC du
        // processus et renvoie un octet.
        unsafe { AXIsProcessTrusted() != 0 }
    }
}

/// Vrai si la variable [`ACCESSIBILITY_VAR`] demande de faire comme si la permission
/// était refusée. Elle ne peut pas l'accorder.
fn forced_off(value: Option<OsString>) -> bool {
    value.is_some_and(|value| value.eq_ignore_ascii_case("off"))
}

/// Inscrit pasty dans la liste Accessibilité des Réglages Système, où l'utilisateur n'a
/// plus qu'à l'activer. macOS peut afficher sa propre demande la première fois.
pub fn request_accessibility() {
    CGRequestPostEventAccess();
}

/// Ouvre le panneau Accessibilité des Réglages Système. Renvoie `false` en cas d'échec.
pub fn open_accessibility_settings() -> bool {
    NSURL::URLWithString(&NSString::from_str(ACCESSIBILITY_SETTINGS_URL))
        .is_some_and(|url| NSWorkspace::sharedWorkspace().openURL(&url))
}

/// Simule ⌘V dans l'app au premier plan. Sans la permission, macOS ignore la frappe.
/// Renvoie `false` si l'évènement n'a pas pu être créé.
pub fn post_paste_keystroke() -> bool {
    let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState);
    for key_down in [true, false] {
        let Some(event) = CGEvent::new_keyboard_event(source.as_deref(), V_KEY, key_down) else {
            return false;
        };
        CGEvent::set_flags(Some(&event), CGEventFlags::MaskCommand);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_variable_can_only_force_the_permission_off() {
        assert!(forced_off(Some("off".into())));
        assert!(forced_off(Some("OFF".into())));
        assert!(!forced_off(Some("on".into())));
        assert!(!forced_off(Some("".into())));
        assert!(!forced_off(None));
    }

    #[test]
    fn the_permission_check_does_not_crash() {
        // La valeur dépend de la machine ; l'appel doit seulement aboutir.
        let _ = ax::process_trusted();
    }

    #[test]
    fn the_settings_url_is_valid() {
        assert!(NSURL::URLWithString(&NSString::from_str(ACCESSIBILITY_SETTINGS_URL)).is_some());
    }
}
