//! La combinaison de touches du raccourci global, avec ses codes pour
//! chaque système (Windows, X11, portail XDG). Du code pur : il compile
//! partout, les essais tournent sur tous les systèmes.

use std::fmt;

/// Une touche permise : lettre, chiffre, F1 à F12, Espace, Échap.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    /// `'A'..='Z'`.
    Letter(char),
    /// `0..=9`.
    Digit(u8),
    /// `1..=12`.
    F(u8),
    Space,
    Escape,
}

/// Ce que `Hotkey::parse` et `Hotkey::from_keystroke` refusent.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ComboError {
    /// Aucun Ctrl, Alt ou Super (Maj seule ne compte pas).
    NoModifier,
    /// Une touche hors de la liste ; le texte est ce qui a été lu.
    Unsupported(String),
}

impl ComboError {
    pub fn message(&self) -> &'static str {
        match self {
            ComboError::NoModifier => dysflow::tr!(
                "Add Ctrl, Alt or Super to the key",
                "Ajoutez Ctrl, Alt ou Super à la touche"
            ),
            ComboError::Unsupported(_) => dysflow::tr!(
                "This key can't be used as a shortcut",
                "Cette touche ne peut pas servir de raccourci"
            ),
        }
    }
}

/// Les modificateurs et la touche d'un raccourci.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// La touche Windows (Super sous Linux).
    pub super_key: bool,
    pub key: Key,
}

const MOD_ALT: u32 = 0x1;
const MOD_CONTROL: u32 = 0x2;
const MOD_SHIFT: u32 = 0x4;
const MOD_WIN: u32 = 0x8;
const MOD_NOREPEAT: u32 = 0x4000;

const SHIFT_MASK: u16 = 0x1;
const CONTROL_MASK: u16 = 0x4;
const MOD1_MASK: u16 = 0x8;
const MOD4_MASK: u16 = 0x40;

/// La touche d'après son nom, sans tenir compte de la casse.
fn key_from_name(name: &str) -> Option<Key> {
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "space" => return Some(Key::Space),
        "esc" | "escape" => return Some(Key::Escape),
        _ => {}
    }
    let mut chars = lower.chars();
    let first = chars.next()?;
    if chars.clone().next().is_none() {
        return match first {
            'a'..='z' => Some(Key::Letter(first.to_ascii_uppercase())),
            '0'..='9' => Some(Key::Digit(first as u8 - b'0')),
            _ => None,
        };
    }
    if first == 'f' {
        if let Ok(n) = chars.as_str().parse::<u8>() {
            if (1..=12).contains(&n) && !chars.as_str().starts_with('0') {
                return Some(Key::F(n));
            }
        }
    }
    None
}

impl Hotkey {
    /// Échap sans modificateur : l'annulation de la dictée.
    pub fn escape() -> Hotkey {
        Hotkey {
            ctrl: false,
            alt: false,
            shift: false,
            super_key: false,
            key: Key::Escape,
        }
    }

    /// Lit `Ctrl+Alt+D` (ordre et casse libres).
    pub fn parse(text: &str) -> Result<Hotkey, ComboError> {
        let mut found = Hotkey {
            ctrl: false,
            alt: false,
            shift: false,
            super_key: false,
            key: Key::Space,
        };
        let mut key = None;
        for part in text.split('+') {
            let part = part.trim();
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => found.ctrl = true,
                "alt" => found.alt = true,
                "shift" => found.shift = true,
                "super" | "win" | "meta" => found.super_key = true,
                _ => match key_from_name(part) {
                    Some(k) if key.is_none() => key = Some(k),
                    _ => return Err(ComboError::Unsupported(part.to_string())),
                },
            }
        }
        found.key = key.ok_or_else(|| ComboError::Unsupported(text.to_string()))?;
        found.checked()
    }

    /// La combinaison d'une frappe de GPUI.
    pub fn from_keystroke(keystroke: &gpui::Keystroke) -> Result<Hotkey, ComboError> {
        let key = key_from_name(&keystroke.key)
            .ok_or_else(|| ComboError::Unsupported(keystroke.key.to_string()))?;
        let m = &keystroke.modifiers;
        Hotkey {
            ctrl: m.control,
            alt: m.alt,
            shift: m.shift,
            super_key: m.platform,
            key,
        }
        .checked()
    }

    /// Refuse une touche sans Ctrl, Alt ni Super.
    fn checked(self) -> Result<Hotkey, ComboError> {
        if self.ctrl || self.alt || self.super_key {
            Ok(self)
        } else {
            Err(ComboError::NoModifier)
        }
    }

    /// Le déclencheur préféré du portail (`CTRL+ALT+d`, `LOGO+F7`).
    pub fn portal_trigger(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        for (on, name) in [
            (self.ctrl, "CTRL"),
            (self.alt, "ALT"),
            (self.shift, "SHIFT"),
            (self.super_key, "LOGO"),
        ] {
            if on {
                parts.push(name.to_string());
            }
        }
        parts.push(match self.key {
            Key::Letter(c) => c.to_ascii_lowercase().to_string(),
            Key::Digit(n) => n.to_string(),
            Key::F(n) => format!("F{n}"),
            Key::Space => "space".to_string(),
            Key::Escape => "Escape".to_string(),
        });
        parts.join("+")
    }

    /// Pour `RegisterHotKey` : (`MOD_*` avec `MOD_NOREPEAT`, code de touche).
    pub fn virtual_key(&self) -> (u32, u32) {
        let mut modifiers = MOD_NOREPEAT;
        for (on, bit) in [
            (self.ctrl, MOD_CONTROL),
            (self.alt, MOD_ALT),
            (self.shift, MOD_SHIFT),
            (self.super_key, MOD_WIN),
        ] {
            if on {
                modifiers |= bit;
            }
        }
        let vk = match self.key {
            Key::Letter(c) => c.to_ascii_uppercase() as u32,
            Key::Digit(n) => 0x30 + u32::from(n),
            Key::F(n) => 0x6F + u32::from(n),
            Key::Space => 0x20,
            Key::Escape => 0x1B,
        };
        (modifiers, vk)
    }

    /// Pour `XGrabKey` : (masque de modificateurs, keysym).
    pub fn x11(&self) -> (u16, u32) {
        let mut mask = 0;
        for (on, bit) in [
            (self.shift, SHIFT_MASK),
            (self.ctrl, CONTROL_MASK),
            (self.alt, MOD1_MASK),
            (self.super_key, MOD4_MASK),
        ] {
            if on {
                mask |= bit;
            }
        }
        let keysym = match self.key {
            Key::Letter(c) => c.to_ascii_lowercase() as u32,
            Key::Digit(n) => 0x30 + u32::from(n),
            Key::F(n) => 0xFFBD + u32::from(n),
            Key::Space => 0x20,
            Key::Escape => 0xFF1B,
        };
        (mask, keysym)
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
            (self.super_key, "Super"),
        ] {
            if on {
                write!(f, "{name}+")?;
            }
        }
        match self.key {
            Key::Letter(c) => write!(f, "{c}"),
            Key::Digit(n) => write!(f, "{n}"),
            Key::F(n) => write!(f, "F{n}"),
            Key::Space => write!(f, "Space"),
            Key::Escape => write!(f, "Esc"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_parses_and_prints_back() {
        let h = Hotkey::parse("Ctrl+Alt+D").unwrap();
        assert_eq!(
            (h.ctrl, h.alt, h.shift, h.super_key, h.key),
            (true, true, false, false, Key::Letter('D'))
        );
        assert_eq!(h.to_string(), "Ctrl+Alt+D");
        assert_eq!(
            Hotkey::parse("alt+ctrl+d").unwrap().to_string(),
            "Ctrl+Alt+D"
        );
    }

    #[test]
    fn a_key_needs_ctrl_alt_or_super() {
        assert_eq!(Hotkey::parse("D"), Err(ComboError::NoModifier));
        assert_eq!(Hotkey::parse("Shift+D"), Err(ComboError::NoModifier));
        assert!(Hotkey::parse("Super+Space").is_ok());
    }

    #[test]
    fn each_system_gets_its_codes() {
        let h = Hotkey::parse("Ctrl+Alt+D").unwrap();
        assert_eq!(h.portal_trigger(), "CTRL+ALT+d");
        assert_eq!(h.virtual_key(), (0x2 | 0x1 | 0x4000, 0x44));
        assert_eq!(h.x11(), (0x4 | 0x8, 0x64));
        let f = Hotkey::parse("Super+Shift+F7").unwrap();
        assert_eq!(f.portal_trigger(), "SHIFT+LOGO+F7");
        assert_eq!(f.virtual_key(), (0x8 | 0x4 | 0x4000, 0x76));
        assert_eq!(f.x11(), (0x40 | 0x1, 0xFFC4));
        assert_eq!(Hotkey::escape().virtual_key(), (0x4000, 0x1B));
        assert_eq!(Hotkey::escape().x11(), (0, 0xFF1B));
    }

    #[test]
    fn a_gpui_keystroke_becomes_a_combo() {
        let k = gpui::Keystroke::parse("ctrl-alt-d").unwrap();
        assert_eq!(
            Hotkey::from_keystroke(&k).unwrap().to_string(),
            "Ctrl+Alt+D"
        );
        let tab = gpui::Keystroke::parse("ctrl-tab").unwrap();
        assert!(matches!(
            Hotkey::from_keystroke(&tab),
            Err(ComboError::Unsupported(_))
        ));
    }

    #[test]
    fn keys_round_trip_and_bad_text_is_refused() {
        for text in ["Ctrl+5", "Alt+F12", "Ctrl+Space", "Ctrl+Esc", "Super+Z"] {
            assert_eq!(Hotkey::parse(text).unwrap().to_string(), text);
        }
        assert_eq!(
            Hotkey::parse("Ctrl+CTRL+Alt+D").unwrap().to_string(),
            "Ctrl+Alt+D"
        );
        for bad in ["", "Ctrl+", "Ctrl+F13", "Ctrl+F0", "Ctrl+A+B", "Ctrl+Tab"] {
            assert!(
                matches!(Hotkey::parse(bad), Err(ComboError::Unsupported(_))),
                "{bad}"
            );
        }
    }
}
