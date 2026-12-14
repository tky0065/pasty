//! Retour du focus à l'application qui était au premier plan avant le Panneau.

use objc2::rc::Retained;
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSWorkspace};

/// Application qui était au premier plan quand le Panneau s'est ouvert.
pub struct PreviousApp(Retained<NSRunningApplication>);

impl PreviousApp {
    /// Retient l'application au premier plan, sauf si c'est pasty lui-même.
    pub fn capture() -> Option<PreviousApp> {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        is_other_app(Some(app.processIdentifier()), std::process::id() as i32)
            .then_some(PreviousApp(app))
    }

    /// Remet cette application au premier plan, avec le focus clavier.
    /// Renvoie `false` si elle a quitté entre-temps.
    pub fn restore(&self) -> bool {
        self.0
            .activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows)
    }

    /// Vrai quand cette application est revenue au premier plan : une frappe simulée
    /// lui parviendra.
    pub fn is_frontmost(&self) -> bool {
        NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .is_some_and(|front| front.processIdentifier() == self.0.processIdentifier())
    }
}

/// Vrai si l'application au premier plan (`frontmost`) existe et n'est pas pasty (`own`).
pub(crate) fn is_other_app(frontmost: Option<i32>, own: i32) -> bool {
    frontmost.is_some_and(|pid| pid != own)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_app_is_worth_restoring() {
        assert!(is_other_app(Some(42), 7));
    }

    #[test]
    fn pasty_itself_or_no_app_is_not_restored() {
        assert!(!is_other_app(Some(7), 7));
        assert!(!is_other_app(None, 7));
    }
}
