//! Raccourci global qui ouvre le Panneau.

use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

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
///
/// `key` est une position sur le clavier, nommée comme sur un clavier QWERTY : c'est
/// elle que macOS surveille. `label` est la lettre que porte cette touche dans la
/// disposition de l'utilisateur quand elle diffère (en AZERTY, la touche de position
/// `q` porte un A) : c'est elle qu'on affiche.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    pub modifiers: Modifiers,
    pub key: Key,
    pub label: Option<Key>,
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
        label: None,
    };

    /// Le raccourci de la touche `key` (position), qui porte `label` à l'écran.
    pub fn new(modifiers: Modifiers, key: Key, label: Key) -> Shortcut {
        Shortcut {
            modifiers,
            key,
            label: (label != key).then_some(label),
        }
    }

    /// La lettre ou le chiffre affiché pour la touche.
    pub fn shown_key(self) -> Key {
        self.label.unwrap_or(self.key)
    }

    /// Lit un raccourci au format texte (`cmd+shift+v`, ou `cmd+shift+q@a` quand la
    /// touche porte une autre lettre), insensible à la casse, à l'ordre et aux espaces.
    /// Exige au moins un modificateur et exactement une touche.
    pub fn parse(text: &str) -> Option<Shortcut> {
        let (text, label) = match text.split_once('@') {
            Some((text, label)) => {
                let mut chars = label.trim().chars();
                let (Some(c), None) = (chars.next(), chars.next()) else {
                    return None;
                };
                (text, Some(Key::new(c)?))
            }
            None => (text, None),
        };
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
        let key = key?;
        has_modifier.then(|| Shortcut::new(modifiers, key, label.unwrap_or(key)))
    }
}

impl Shortcut {
    /// Le raccourci tel que macOS l'écrit dans les menus : modificateurs dans l'ordre
    /// ⌃⌥⇧⌘, puis la touche en capitale (`⇧⌘V`).
    pub fn symbols(self) -> String {
        let m = self.modifiers;
        let mut text: String = [(m.ctrl, '⌃'), (m.alt, '⌥'), (m.shift, '⇧'), (m.cmd, '⌘')]
            .into_iter()
            .filter_map(|(on, symbol)| on.then_some(symbol))
            .collect();
        text.push(self.shown_key().0.to_ascii_uppercase());
        text
    }

    /// Vrai si le raccourci peut servir de raccourci global sans gêner la frappe ni
    /// les autres apps : ⌘ ou ⌃ avec au moins une autre touche de modification. ⌘ ou ⌃
    /// seuls (⌘C, ⌘V, ⌃A, ⌃E…) appartiennent aux apps et aux champs de texte.
    pub fn is_usable(self) -> bool {
        let m = self.modifiers;
        let count = [m.ctrl, m.alt, m.shift, m.cmd]
            .iter()
            .filter(|on| **on)
            .count();
        (m.cmd || m.ctrl) && count >= 2
    }

    /// Le raccourci au format texte commun à `global-hotkey` et `muda`
    /// (`shift+super+KeyV`), pour la touche `key`.
    fn spec(self, key: Key) -> String {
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
        let c = key.0.to_ascii_uppercase();
        parts.push(if c.is_ascii_digit() {
            format!("Digit{c}")
        } else {
            format!("Key{c}")
        });
        parts.join("+")
    }

    /// Convertit le raccourci au format de `global-hotkey` : la position de la touche.
    pub fn to_hotkey(self) -> Result<HotKey> {
        self.spec(self.key)
            .parse::<HotKey>()
            .map_err(|e| anyhow!("raccourci {self} invalide : {e}"))
    }

    /// Le raccourci affiché à droite d'un choix de menu (`⇧⌘V`). macOS lit un menu
    /// par caractère : c'est la lettre portée par la touche qui compte.
    pub fn to_menu_accelerator(self) -> Option<Accelerator> {
        self.spec(self.shown_key()).parse().ok()
    }
}

/// La touche (position nommée comme sur un clavier QWERTY) de code virtuel macOS
/// `code`, pour les lettres et les chiffres ; ces codes ne dépendent pas de la
/// disposition du clavier.
pub fn key_at(code: u16) -> Option<Key> {
    const KEYS: [(u16, char); 36] = [
        (0, 'a'),
        (1, 's'),
        (2, 'd'),
        (3, 'f'),
        (4, 'h'),
        (5, 'g'),
        (6, 'z'),
        (7, 'x'),
        (8, 'c'),
        (9, 'v'),
        (11, 'b'),
        (12, 'q'),
        (13, 'w'),
        (14, 'e'),
        (15, 'r'),
        (16, 'y'),
        (17, 't'),
        (18, '1'),
        (19, '2'),
        (20, '3'),
        (21, '4'),
        (22, '6'),
        (23, '5'),
        (25, '9'),
        (26, '7'),
        (28, '8'),
        (29, '0'),
        (31, 'o'),
        (32, 'u'),
        (34, 'i'),
        (35, 'p'),
        (37, 'l'),
        (38, 'j'),
        (40, 'k'),
        (45, 'n'),
        (46, 'm'),
    ];
    KEYS.iter()
        .find(|(at, _)| *at == code)
        .map(|&(_, c)| Key(c))
}

/// Raccourci global enregistré auprès de macOS ; le désenregistre quand il est libéré.
///
/// Un seul gestionnaire pour toute la vie de l'app : le raccourci se change sans
/// redémarrer ([`GlobalShortcut::change`]) et se suspend le temps d'en enregistrer un
/// nouveau dans les Réglages.
pub struct GlobalShortcut {
    manager: GlobalHotKeyManager,
    /// Raccourci choisi et accepté par macOS ; `None` si aucun n'a pu l'être.
    shortcut: Option<Shortcut>,
    /// Vrai tant que `shortcut` est enregistré (faux pendant une suspension).
    registered: bool,
    /// Vrai pendant une suspension demandée ([`GlobalShortcut::suspend`]).
    suspended: bool,
    /// Identifiant du raccourci auquel répond le gestionnaire d'événements.
    active_id: Arc<AtomicU32>,
}

impl GlobalShortcut {
    /// Prépare le raccourci global, qui enverra [`PlatformEvent::TogglePanel`] à chaque
    /// appui, sans encore en enregistrer.
    pub fn new(events: UnboundedSender<PlatformEvent>) -> Result<GlobalShortcut> {
        let manager = GlobalHotKeyManager::new().context("gestionnaire de raccourcis")?;
        let active_id = Arc::new(AtomicU32::new(0));
        let id = active_id.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.id == id.load(Ordering::Relaxed) && event.state == HotKeyState::Pressed {
                let _ = events.unbounded_send(PlatformEvent::TogglePanel);
            }
        }));
        Ok(GlobalShortcut {
            manager,
            shortcut: None,
            registered: false,
            suspended: false,
            active_id,
        })
    }

    /// Le raccourci en vigueur, `None` si aucun n'a pu être enregistré (ou rétabli
    /// après une suspension). Pendant une suspension, le raccourci suspendu.
    pub fn current(&self) -> Option<Shortcut> {
        self.shortcut.filter(|_| self.registered || self.suspended)
    }

    /// Remplace le raccourci par `shortcut` et lève une suspension. Échoue s'il est
    /// déjà pris par une autre application : l'ancien reste alors en vigueur.
    pub fn change(&mut self, shortcut: Shortcut) -> Result<()> {
        let previous = self.shortcut.filter(|_| self.registered || self.suspended);
        self.unregister();
        self.suspended = false;
        match self.register(shortcut) {
            Ok(()) => {
                self.shortcut = Some(shortcut);
                self.registered = true;
                Ok(())
            }
            Err(error) => {
                if let Some(previous) = previous {
                    match self.register(previous) {
                        Ok(()) => self.registered = true,
                        Err(again) => eprintln!("pasty : ancien raccourci non rétabli : {again:#}"),
                    }
                }
                Err(error)
            }
        }
    }

    /// Désenregistre le raccourci sans l'oublier, le temps que l'utilisateur en tape un
    /// nouveau : sans cela, taper l'actuel ouvrirait le Panneau.
    pub fn suspend(&mut self) {
        if self.registered {
            self.unregister();
            self.suspended = true;
        }
    }

    /// Rétablit le raccourci suspendu. S'il ne peut pas l'être, il n'y a plus de
    /// raccourci en vigueur ([`GlobalShortcut::current`] le dit).
    pub fn resume(&mut self) -> Result<()> {
        if !std::mem::replace(&mut self.suspended, false) {
            return Ok(());
        }
        let Some(shortcut) = self.shortcut else {
            return Ok(());
        };
        self.register(shortcut)?;
        self.registered = true;
        Ok(())
    }

    /// Désenregistre le raccourci en vigueur, s'il l'est.
    fn unregister(&mut self) {
        if let (true, Some(shortcut)) = (self.registered, self.shortcut) {
            if let Ok(hotkey) = shortcut.to_hotkey()
                && let Err(error) = self.manager.unregister(hotkey)
            {
                eprintln!("pasty : raccourci {shortcut} non désenregistré : {error}");
            }
            self.registered = false;
        }
    }

    fn register(&self, shortcut: Shortcut) -> Result<()> {
        let hotkey = shortcut.to_hotkey()?;
        self.manager
            .register(hotkey)
            .with_context(|| format!("enregistrement du raccourci {shortcut}"))?;
        self.active_id.store(hotkey.id(), Ordering::Relaxed);
        Ok(())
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
        write!(f, "{}", self.key.0)?;
        if let Some(label) = self.label {
            write!(f, "@{}", label.0)?;
        }
        Ok(())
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

    #[test]
    fn shortcuts_read_like_macos_menus() {
        assert_eq!(Shortcut::DEFAULT.symbols(), "⇧⌘V");
        assert_eq!(
            Shortcut::parse("cmd+alt+ctrl+shift+1").unwrap().symbols(),
            "⌃⌥⇧⌘1"
        );
    }

    #[test]
    fn a_global_shortcut_needs_command_or_control_and_more_than_command() {
        let usable = |text: &str| Shortcut::parse(text).unwrap().is_usable();
        assert!(usable("cmd+shift+v"));
        assert!(usable("ctrl+alt+v"));
        assert!(usable("cmd+alt+v"));
        assert!(!usable("cmd+v"));
        assert!(!usable("ctrl+v"));
        assert!(!usable("alt+v"));
        assert!(!usable("shift+v"));
        assert!(!usable("alt+shift+v"));
    }

    #[test]
    fn a_key_that_carries_another_letter_is_watched_at_its_place_and_shown_by_its_letter() {
        // En AZERTY, la touche de position Q porte un A.
        let shortcut = Shortcut::new(Shortcut::DEFAULT.modifiers, Key('q'), Key('a'));
        assert_eq!(shortcut.symbols(), "⇧⌘A");
        assert_eq!(shortcut.to_string(), "shift+cmd+q@a");
        assert_eq!(Shortcut::parse(&shortcut.to_string()), Some(shortcut));
        use global_hotkey::hotkey::{Code, HotKey, Modifiers as M};
        assert_eq!(
            shortcut.to_hotkey().unwrap(),
            HotKey::new(Some(M::META | M::SHIFT), Code::KeyQ)
        );
        use tray_icon::menu::accelerator::{Code as MenuCode, Modifiers as MenuM};
        assert_eq!(
            shortcut.to_menu_accelerator(),
            Some(Accelerator::new(MenuM::META | MenuM::SHIFT, MenuCode::KeyA))
        );
        // Une touche qui porte sa propre lettre n'a pas d'étiquette à part.
        assert_eq!(
            Shortcut::new(Shortcut::DEFAULT.modifiers, Key('v'), Key('v')),
            Shortcut::DEFAULT
        );
        assert_eq!(Shortcut::parse("cmd+shift+q@é"), None);
    }

    #[test]
    fn key_codes_name_their_qwerty_place() {
        assert_eq!(key_at(0), Some(Key('a')));
        assert_eq!(key_at(12), Some(Key('q')));
        assert_eq!(key_at(9), Some(Key('v')));
        assert_eq!(key_at(29), Some(Key('0')));
        assert_eq!(key_at(49), None); // espace
        // Chaque lettre et chaque chiffre a sa place, une seule fois.
        let mut keys: Vec<char> = (0..128).filter_map(key_at).map(Key::as_char).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), 36);
    }
}
