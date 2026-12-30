//! Keys as the UI sees them, independent of any windowing library.
//!
//! A [`Chord`] is what a binding matches: a key plus Ctrl/Alt (and Shift for non-character
//! keys). Character keys carry the character the keyboard layout produced, Shift already
//! applied, so `?` is bound as `?` and letters match in either case. The window layer must
//! build chords from the logical key and modifiers, never from the text a key produces: Ctrl-M
//! produces "\r" but is not Enter.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    /// A character key. Letters are stored lower-case.
    Char(char),
    F(u8),
    Esc,
    Enter,
    Tab,
    Space,
    Backspace,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    PrintScreen,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Mods(u8);

impl Mods {
    pub const NONE: Mods = Mods(0);
    pub const CTRL: Mods = Mods(1);
    pub const ALT: Mods = Mods(2);
    pub const SHIFT: Mods = Mods(4);

    pub fn ctrl(self) -> bool {
        self.0 & 1 != 0
    }
    pub fn alt(self) -> bool {
        self.0 & 2 != 0
    }
    pub fn shift(self) -> bool {
        self.0 & 4 != 0
    }
    pub fn with(self, other: Mods) -> Mods {
        Mods(self.0 | other.0)
    }
    pub fn without(self, other: Mods) -> Mods {
        Mods(self.0 & !other.0)
    }
}

/// The identity of a key binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Chord {
    pub key: Key,
    pub mods: Mods,
}

impl Chord {
    /// Normalise: letters lower-case; Shift is dropped from character keys because the
    /// character already reflects it.
    pub fn new(key: Key, mods: Mods) -> Self {
        match key {
            Key::Char(c) => Chord {
                key: Key::Char(fold(c)),
                mods: mods.without(Mods::SHIFT),
            },
            k => Chord { key: k, mods },
        }
    }

    pub fn plain(key: Key) -> Self {
        Chord::new(key, Mods::NONE)
    }

    /// Parse the profile syntax: optional `Ctrl-`, `Alt-`, `Shift-` prefixes, then a key name
    /// (`F1`–`F12`, `Esc`, `Enter`, `Tab`, `Space`, `Backspace`, `Insert`, `Delete`, `Home`,
    /// `End`, `PgUp`, `PgDn`, `Up`, `Down`, `Left`, `Right`, `PrtSc`, `Plus`, `Minus`) or a
    /// single character.
    pub fn parse(s: &str) -> Result<Chord, String> {
        let mut rest = s;
        let mut mods = Mods::NONE;
        loop {
            let lower = rest.to_ascii_lowercase();
            let (m, n) = if lower.starts_with("ctrl-") && rest.len() > 5 {
                (Mods::CTRL, 5)
            } else if lower.starts_with("alt-") && rest.len() > 4 {
                (Mods::ALT, 4)
            } else if lower.starts_with("shift-") && rest.len() > 6 {
                (Mods::SHIFT, 6)
            } else {
                break;
            };
            if mods.with(m) == mods {
                return Err(format!("`{s}`: modifier given twice"));
            }
            mods = mods.with(m);
            rest = &rest[n..];
        }
        let key = match rest.to_ascii_lowercase().as_str() {
            "esc" | "escape" => Key::Esc,
            "enter" | "return" => Key::Enter,
            "tab" => Key::Tab,
            "space" => Key::Space,
            "backspace" => Key::Backspace,
            "insert" | "ins" => Key::Insert,
            "delete" | "del" => Key::Delete,
            "home" => Key::Home,
            "end" => Key::End,
            "pgup" | "pageup" => Key::PageUp,
            "pgdn" | "pagedown" => Key::PageDown,
            "up" => Key::Up,
            "down" => Key::Down,
            "left" => Key::Left,
            "right" => Key::Right,
            "prtsc" | "printscreen" => Key::PrintScreen,
            "plus" => Key::Char('+'),
            "minus" => Key::Char('-'),
            l if l.len() > 1 && l.starts_with('f') && l[1..].parse::<u8>().is_ok() => {
                let n: u8 = l[1..].parse().unwrap();
                if !(1..=12).contains(&n) {
                    return Err(format!("`{s}`: no such function key"));
                }
                Key::F(n)
            }
            _ => {
                let mut cs = rest.chars();
                match (cs.next(), cs.next()) {
                    (Some(c), None) if !c.is_control() && c != ' ' => {
                        if mods.shift() {
                            return Err(format!(
                                "`{s}`: write the shifted character itself instead of Shift- on a character key"
                            ));
                        }
                        Key::Char(c)
                    }
                    _ => return Err(format!("`{s}`: unknown key")),
                }
            }
        };
        Ok(Chord::new(key, mods))
    }
}

fn fold(c: char) -> char {
    if c.is_uppercase() {
        let mut l = c.to_lowercase();
        match (l.next(), l.next()) {
            (Some(x), None) => x,
            _ => c,
        }
    } else {
        c
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.mods.ctrl() {
            f.write_str("Ctrl-")?;
        }
        if self.mods.alt() {
            f.write_str("Alt-")?;
        }
        if self.mods.shift() {
            f.write_str("Shift-")?;
        }
        match self.key {
            Key::Char(c) => write!(f, "{}", c.to_uppercase()),
            Key::F(n) => write!(f, "F{n}"),
            Key::Esc => f.write_str("Esc"),
            Key::Enter => f.write_str("Enter"),
            Key::Tab => f.write_str("Tab"),
            Key::Space => f.write_str("Space"),
            Key::Backspace => f.write_str("Backspace"),
            Key::Insert => f.write_str("Ins"),
            Key::Delete => f.write_str("Del"),
            Key::Home => f.write_str("Home"),
            Key::End => f.write_str("End"),
            Key::PageUp => f.write_str("PgUp"),
            Key::PageDown => f.write_str("PgDn"),
            Key::Up => f.write_str("Up"),
            Key::Down => f.write_str("Down"),
            Key::Left => f.write_str("Left"),
            Key::Right => f.write_str("Right"),
            Key::PrintScreen => f.write_str("PrtSc"),
        }
    }
}

/// One key press as delivered to the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyInput {
    pub chord: Chord,
    /// The character this press types into a text field, if any: set only when neither Ctrl
    /// nor Alt is held.
    pub text: Option<char>,
}

impl KeyInput {
    /// A press of `key` with `mods`; `text` is filled in for typing keys.
    pub fn new(key: Key, mods: Mods) -> Self {
        let text = if mods.ctrl() || mods.alt() {
            None
        } else {
            match key {
                Key::Char(c) => Some(c),
                Key::Space => Some(' '),
                _ => None,
            }
        };
        KeyInput {
            chord: Chord::new(key, mods),
            text,
        }
    }

    /// Parse profile syntax into a press, for tests and the doctor.
    pub fn parse(s: &str) -> Result<Self, String> {
        let c = Chord::parse(s)?;
        Ok(KeyInput::new(c.key, c.mods))
    }

    /// A plain character press, as typed (case kept for the text). A space is the Space key.
    pub fn char(c: char) -> Self {
        if c == ' ' {
            return KeyInput::new(Key::Space, Mods::NONE);
        }
        let mut k = KeyInput::new(Key::Char(c), Mods::NONE);
        k.text = Some(c);
        k
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_prints() {
        for (s, shown) in [
            ("F1", "F1"),
            ("alt-f4", "Alt-F4"),
            ("Ctrl-M", "Ctrl-M"),
            ("ctrl-m", "Ctrl-M"),
            ("Shift-Tab", "Shift-Tab"),
            ("Ctrl--", "Ctrl--"),
            ("Ctrl-Plus", "Ctrl-+"),
            ("?", "?"),
            ("K", "K"),
            ("Ctrl-Alt-F3", "Ctrl-Alt-F3"),
            ("PgDn", "PgDn"),
        ] {
            assert_eq!(Chord::parse(s).unwrap().to_string(), shown, "{s}");
        }
    }

    #[test]
    fn rejects_bad_keys() {
        for s in ["", "F13", "F0", "Shift-k", "Ctrl-Ctrl-M", "Hyper-X", "ab"] {
            assert!(Chord::parse(s).is_err(), "{s} should not parse");
        }
    }

    #[test]
    fn letters_match_either_case_and_ctrl_m_is_not_enter() {
        assert_eq!(KeyInput::char('K').chord, Chord::parse("k").unwrap());
        assert_ne!(
            Chord::parse("Ctrl-M").unwrap(),
            Chord::parse("Enter").unwrap()
        );
        assert_eq!(KeyInput::char('K').text, Some('K'));
        assert_eq!(KeyInput::parse("Ctrl-M").unwrap().text, None);
    }
}
