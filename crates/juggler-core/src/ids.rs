//! Small, copyable identifiers.

use std::fmt;

/// A song ID: up to 7 ASCII letters or digits (SPEC section 5). Letters are stored upper-case,
/// so IDs compare case-insensitively.
#[derive(
    Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct SongId {
    len: u8,
    bytes: [u8; 7],
}

pub const SONG_ID_MAX: usize = 7;

impl SongId {
    pub fn new(s: &str) -> Result<SongId, String> {
        let s = s.trim();
        if s.is_empty() || s.len() > SONG_ID_MAX {
            return Err(format!(
                "song id `{s}` must be 1 to {SONG_ID_MAX} characters"
            ));
        }
        let mut bytes = [0u8; 7];
        for (i, b) in s.bytes().enumerate() {
            if !b.is_ascii_alphanumeric() {
                return Err(format!("song id `{s}` may contain only letters and digits"));
            }
            bytes[i] = b.to_ascii_uppercase();
        }
        Ok(SongId {
            len: s.len() as u8,
            bytes,
        })
    }

    pub fn as_str(&self) -> &str {
        // Only ASCII is ever stored.
        std::str::from_utf8(&self.bytes[..self.len as usize]).unwrap_or("")
    }

    pub fn is_numeric(&self) -> bool {
        self.as_str().bytes().all(|b| b.is_ascii_digit())
    }
}

impl fmt::Display for SongId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for SongId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.as_str())
    }
}

/// A category code: one character, A–Z or 0–9 (Q-33).
#[derive(
    Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct CatCode(u8);

impl CatCode {
    pub fn new(c: char) -> Result<CatCode, String> {
        let u = c.to_ascii_uppercase();
        if u.is_ascii_uppercase() || u.is_ascii_digit() {
            Ok(CatCode(u as u8))
        } else {
            Err(format!("category code `{c}` must be a letter or digit"))
        }
    }

    pub fn parse(s: &str) -> Result<CatCode, String> {
        let mut cs = s.trim().chars();
        match (cs.next(), cs.next()) {
            (Some(c), None) => CatCode::new(c),
            _ => Err(format!("category code `{s}` must be one character")),
        }
    }

    pub fn as_char(self) -> char {
        self.0 as char
    }
}

impl fmt::Display for CatCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0 as char)
    }
}

impl fmt::Debug for CatCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0 as char)
    }
}

/// Levels are 1–3 (Q-33).
pub const LEVELS: u8 = 3;

/// One stack: a category and level.
#[derive(
    Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct LevelKey {
    pub cat: CatCode,
    pub level: u8,
}

impl LevelKey {
    pub fn new(cat: CatCode, level: u8) -> LevelKey {
        LevelKey { cat, level }
    }
}

impl fmt::Debug for LevelKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.cat, self.level)
    }
}

impl fmt::Display for LevelKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.cat, self.level)
    }
}

/// A clock code: two characters, case-sensitive (SPEC section 5).
#[derive(
    Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct ClockCode([u8; 2]);

impl ClockCode {
    pub fn parse(s: &str) -> Result<ClockCode, String> {
        let b = s.as_bytes();
        if b.len() != 2 || !b.iter().all(|c| c.is_ascii_graphic()) {
            return Err(format!("clock code `{s}` must be two printable characters"));
        }
        Ok(ClockCode([b[0], b[1]]))
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or("??")
    }
}

impl fmt::Display for ClockCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for ClockCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn song_ids_fold_case_and_check_length() {
        assert_eq!(SongId::new("ab12").unwrap(), SongId::new("AB12").unwrap());
        assert_eq!(SongId::new(" 1234567 ").unwrap().as_str(), "1234567");
        assert!(SongId::new("12345678").is_err());
        assert!(SongId::new("a-b").is_err());
        assert!(SongId::new("").is_err());
    }

    #[test]
    fn codes() {
        assert_eq!(CatCode::parse("h").unwrap().as_char(), 'H');
        assert!(CatCode::parse("#").is_err());
        assert_ne!(
            ClockCode::parse("Ab").unwrap(),
            ClockCode::parse("AB").unwrap()
        );
    }
}
