//! Raccourci global qui ouvre le Panneau.

use std::fmt;

use anyhow::{Context, Result, anyhow};
use futures::channel::mpsc::UnboundedSender;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use tray_icon::menu::accelerator::Accelerator;

use crate::PlatformEvent;

/// Touches de modification d'un raccourci.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
}

/// Touche principale d'un raccourci : une lettre (minuscule) ou un chiffre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key(char);

impl Key {
    /// Crée une touche à partir d'une lettre ASCII ou d'un chiffre.
    pub fn new(c: char) -> Option<Key> {
        c.is_ascii_alphanumeric()
            .then(|| Key(c.to_ascii_lowercase()))
    }

    pub fn as_char(self) -> char {
        self.0
    }
}

/// Raccourci clavier global, par exemple `cmd+shift+v`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    pub modifiers: Modifiers,
    pub key: Key,
}

impl Shortcut {
    /// ⌘⇧V, raccourci par défaut du Panneau.
    pub const DEFAULT: Shortcut = Shortcut {
        modifiers: Modifiers {
            ctrl: false,
            alt: false,
            shift: true,
            cmd: true,
        },
        key: Key('v'),
    };

    /// Lit un raccourci au format texte (`cmd+shift+v`), insensible à la casse, à
    /// l'ordre et aux espaces. Exige au moins un modificateur et exactement une touche.
    pub fn parse(text: &str) -> Option<Shortcut> {
        let mut modifiers = Modifiers::default();
        let mut key = None;
        for part in text.split('+') {
            let part = part.trim().to_ascii_lowercase();
            match part.as_str() {
                "cmd" | "command" => modifiers.cmd = true,
                "shift" => modifiers.shift = true,
                "ctrl" | "control" => modifiers.ctrl = true,
                "alt" | "option" | "opt" => modifiers.alt = true,
                _ => {
                    let mut chars = part.chars();
                    let (Some(c), None) = (chars.next(), chars.next()) else {
                        return None;
                    };
                    if key.replace(Key::new(c)?).is_some() {
                        return None;
                    }
                }
            }
        }
        let has_modifier = modifiers != Modifiers::default();
        has_modifier.then_some(Shortcut {
            modifiers,
            key: key?,
        })
    }
}

impl Shortcut {
    /// Le raccourci au format texte commun à `global-hotkey` et `muda`
    /// (`shift+super+KeyV`).
    fn spec(self) -> String {
        let m = self.modifiers;
        let mut parts: Vec<String> = [
            (m.ctrl, "control"),
            (m.alt, "alt"),
            (m.shift, "shift"),
            (m.cmd, "super"),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, name)| name.to_string())
        .collect();
        let c = self.key.0.to_ascii_uppercase();
        parts.push(if c.is_ascii_digit() {
            format!("Digit{c}")
        } else {
            format!("Key{c}")
        });
        parts.join("+")
    }

    /// Convertit le raccourci au format de `global-hotkey`.
    pub fn to_hotkey(self) -> Result<HotKey> {
        self.spec()
            .parse::<HotKey>()
            .map_err(|e| anyhow!("raccourci {self} invalide : {e}"))
    }

    /// Le raccourci affiché à droite d'un choix de menu (`⇧⌘V`).
    pub fn to_menu_accelerator(self) -> Option<Accelerator> {
        self.spec().parse().ok()
    }
}

/// Raccourci global enregistré auprès de macOS ; le désenregistre quand il est libéré.
pub struct GlobalShortcut {
    _manager: GlobalHotKeyManager,
}

impl GlobalShortcut {
    /// Enregistre `shortcut` et envoie [`PlatformEvent::TogglePanel`] à chaque appui.
    ///
    /// Échoue si le raccourci est déjà pris par une autre application.
    pub fn register(
        shortcut: Shortcut,
        events: UnboundedSender<PlatformEvent>,
    ) -> Result<GlobalShortcut> {
        let manager = GlobalHotKeyManager::new().context("gestionnaire de raccourcis")?;
        let hotkey = shortcut.to_hotkey()?;
        manager
            .register(hotkey)
            .with_context(|| format!("enregistrement du raccourci {shortcut}"))?;
        let id = hotkey.id();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.id == id && event.state == HotKeyState::Pressed {
                let _ = events.unbounded_send(PlatformEvent::TogglePanel);
            }
        }));
        Ok(GlobalShortcut { _manager: manager })
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let m = self.modifiers;
        for (on, name) in [
            (m.ctrl, "ctrl"),
            (m.alt, "alt"),
            (m.shift, "shift"),
            (m.cmd, "cmd"),
        ] {
            if on {
                write!(f, "{name}+")?;
            }
        }
        write!(f, "{}", self.key.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_shortcut_is_cmd_shift_v() {
        assert_eq!(Shortcut::parse("cmd+shift+v"), Some(Shortcut::DEFAULT));
    }

    #[test]
    fn parse_ignores_order_case_and_spaces() {
        assert_eq!(Shortcut::parse("Shift + CMD + V"), Some(Shortcut::DEFAULT));
    }

    #[test]
    fn parse_rejects_incomplete_or_unknown_shortcuts() {
        assert_eq!(Shortcut::parse(""), None);
        assert_eq!(Shortcut::parse("cmd+"), None);
        assert_eq!(Shortcut::parse("cmd+shift"), None);
        assert_eq!(Shortcut::parse("v"), None);
        assert_eq!(Shortcut::parse("cmd+hyper+v"), None);
        assert_eq!(Shortcut::parse("cmd+v+b"), None);
    }

    #[test]
    fn default_shortcut_maps_to_meta_shift_v_hotkey() {
        use global_hotkey::hotkey::{Code, HotKey, Modifiers as M};
        let expected = HotKey::new(Some(M::META | M::SHIFT), Code::KeyV);
        assert_eq!(Shortcut::DEFAULT.to_hotkey().unwrap(), expected);
    }

    #[test]
    fn digit_shortcut_maps_to_a_hotkey() {
        use global_hotkey::hotkey::{Code, HotKey, Modifiers as M};
        let s = Shortcut::parse("ctrl+alt+5").unwrap();
        let expected = HotKey::new(Some(M::CONTROL | M::ALT), Code::Digit5);
        assert_eq!(s.to_hotkey().unwrap(), expected);
    }

    #[test]
    fn shortcut_round_trips_through_its_text_form() {
        let s = Shortcut::parse("ctrl+alt+p").unwrap();
        assert_eq!(Shortcut::parse(&s.to_string()), Some(s));
    }

    #[test]
    fn default_shortcut_is_shown_in_the_menu_as_shift_cmd_v() {
        use tray_icon::menu::accelerator::{Code, Modifiers as M};
        let expected = Accelerator::new(M::META | M::SHIFT, Code::KeyV);
        assert_eq!(Shortcut::DEFAULT.to_menu_accelerator(), Some(expected));
    }
}
