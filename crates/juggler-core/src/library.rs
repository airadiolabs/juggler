//! The music library (SPEC section 5).

use crate::ids::{CatCode, LevelKey, SongId};
use crate::time::{Date, Runtime};

/// One song. Fields marked reserved in the spec are stored and edited but read by no
/// milestone 1 rule.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Song {
    pub id: SongId,
    pub title: String,
    pub artist1: String,
    pub artist2: Option<String>,
    pub album: Option<String>,
    pub category: CatCode,
    pub level: u8,
    pub packet: Option<u16>,
    /// Plays a packeted song stays at the front of its packet for, 1–99.
    pub packet_target: u8,
    pub runtime: Runtime,
    pub intros: [Option<u16>; 3],
    pub ending: Option<String>,
    pub energy: Option<u8>,
    pub mood: Option<u8>,
    pub tempo: Option<String>,
    pub texture: Option<String>,
    pub bpm: Option<u8>,
    pub sound_codes: String,
    pub roles: String,
    pub artist_groups: String,
    pub opener: Option<String>,
    pub era: Option<String>,
    pub kind: Option<String>,
    pub pattern: Option<String>,
    pub media: Option<String>,
    pub daypart_grid: Option<u8>,
    pub percent_back: u8,
    /// Meets the content requirement of the content quota.
    pub content: bool,
    pub address: Option<String>,
    pub date_added: Option<Date>,
    pub last_edited: Option<Date>,
    /// Song notes by number, up to five (SPEC section 19).
    pub notes: Vec<u32>,
    /// Themes by number, up to 32 (SPEC section 20).
    pub themes: Vec<u16>,
    /// Opening and closing key/chord (SPEC section 25).
    pub key_chord: Option<KeyChord>,
    /// Up to five future moves, dated ones in date order.
    pub future_moves: Vec<FutureMove>,
    /// Another category and level for the hours its grid leaves blank (SPEC section 26).
    pub alternate: Option<Alternate>,
    /// Additional information (SPEC section 28). No rule reads it.
    pub extra: Extra,
    /// Chart information (SPEC section 29).
    pub chart: Chart,
    /// Research scores.
    pub research: Research,
    /// When the song entered its current category, level and packet (Q-138).
    pub entered: Option<Date>,
    /// Up to four earlier assignments, the latest first.
    pub history: Vec<Assignment>,
}

/// Earlier assignments kept per song.
pub const HISTORY_MAX: usize = 4;

/// An earlier category, level and packet: when the song entered it and its plays there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Assignment {
    pub cat: CatCode,
    pub level: u8,
    pub packet: Option<u16>,
    pub entered: Option<Date>,
    pub plays: u32,
}

impl Assignment {
    /// `A1/22/2026-10-01/3`, joined by `;`.
    pub fn encode_all(v: &[Assignment]) -> String {
        v.iter()
            .map(|a| {
                format!(
                    "{}{}/{}/{}/{}",
                    a.cat,
                    a.level,
                    a.packet.map(|p| p.to_string()).unwrap_or_default(),
                    a.entered.map(|d| d.to_string()).unwrap_or_default(),
                    a.plays
                )
            })
            .collect::<Vec<_>>()
            .join(";")
    }

    pub fn parse_all(s: &str) -> Result<Vec<Assignment>, String> {
        let mut out = Vec::new();
        for part in s.split(';').filter(|p| !p.trim().is_empty()) {
            let bad = || format!("assignment `{part}`");
            let f: Vec<&str> = part.split('/').collect();
            if f.len() != 4 {
                return Err(bad());
            }
            let mut c = f[0].chars();
            out.push(Assignment {
                cat: CatCode::new(c.next().ok_or_else(bad)?)?,
                level: c.as_str().parse().map_err(|_| bad())?,
                packet: if f[1].is_empty() {
                    None
                } else {
                    Some(f[1].parse().map_err(|_| bad())?)
                },
                entered: if f[2].is_empty() {
                    None
                } else {
                    Some(Date::parse(f[2]).ok_or_else(bad)?)
                },
                plays: f[3].parse().map_err(|_| bad())?,
            });
        }
        Ok(out)
    }
}

/// Chart information (Q-136). Every field is optional.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Chart {
    pub this_week: Option<u8>,
    pub last_week: Option<u8>,
    pub weeks_on: Option<u8>,
    pub weeks_at_peak: Option<u8>,
    pub peak_position: Option<u8>,
    pub peak_month: Option<u8>,
    pub peak_year: Option<u16>,
    pub year_end: Option<u8>,
    /// `Add`, `Drop`… up to 5 characters.
    pub note: String,
    /// `Power`, `Heavy`… up to 6 characters.
    pub rotation: String,
    pub debut: Option<Date>,
}

/// The chart fields: (CSV column, label, highest number or longest text, is text).
pub const CHART_FIELDS: [(&str, &str, u16, bool); 11] = [
    ("this_week", "This week", 99, false),
    ("last_week", "Last week", 99, false),
    ("weeks_on", "Weeks on", 99, false),
    ("weeks_at_peak", "Weeks at peak", 99, false),
    ("peak_position", "Peak position", 99, false),
    ("peak_month", "Peak month", 12, false),
    ("peak_year", "Peak year", 2999, false),
    ("year_end_rank", "Year-end rank", 250, false),
    ("chart_note", "Chart note", 5, true),
    ("rotation", "Rotation", 6, true),
    ("chart_debut", "Chart debut date", 0, false),
];

impl Chart {
    pub fn is_empty(&self) -> bool {
        *self == Chart::default()
    }

    /// Field `i` of [`CHART_FIELDS`] as text; blank when not set.
    pub fn get(&self, i: usize) -> String {
        let n = |v: Option<u8>| v.map(|x| x.to_string()).unwrap_or_default();
        match i {
            0 => n(self.this_week),
            1 => n(self.last_week),
            2 => n(self.weeks_on),
            3 => n(self.weeks_at_peak),
            4 => n(self.peak_position),
            5 => n(self.peak_month),
            6 => self.peak_year.map(|y| y.to_string()).unwrap_or_default(),
            7 => n(self.year_end),
            8 => self.note.clone(),
            9 => self.rotation.clone(),
            _ => self.debut.map(|d| d.to_string()).unwrap_or_default(),
        }
    }

    /// Set field `i` from text; blank clears it.
    pub fn set(&mut self, i: usize, v: &str) -> Result<(), String> {
        let (code, _, max, text) = CHART_FIELDS[i];
        let v = v.trim();
        if text {
            if v.chars().count() > max as usize || v.contains('|') {
                return Err(format!("{code}: up to {max} characters, no `|`"));
            }
            if i == 8 {
                self.note = v.into();
            } else {
                self.rotation = v.into();
            }
            return Ok(());
        }
        if i == 10 {
            self.debut = if v.is_empty() {
                None
            } else {
                Some(Date::parse(v).ok_or_else(|| format!("{code} `{v}` is not YYYY-MM-DD"))?)
            };
            return Ok(());
        }
        let n: Option<u16> = if v.is_empty() {
            None
        } else {
            let lo = if i == 6 { 1900 } else { 1 };
            Some(
                v.parse::<u16>()
                    .ok()
                    .filter(|n| (lo..=max).contains(n))
                    .ok_or_else(|| format!("{code} `{v}`: {lo}–{max}"))?,
            )
        };
        let b = n.map(|x| x as u8);
        match i {
            0 => self.this_week = b,
            1 => self.last_week = b,
            2 => self.weeks_on = b,
            3 => self.weeks_at_peak = b,
            4 => self.peak_position = b,
            5 => self.peak_month = b,
            6 => self.peak_year = n,
            _ => self.year_end = b,
        }
        Ok(())
    }

    /// The fields in [`CHART_FIELDS`] order, joined by `|`.
    pub fn encode(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        (0..CHART_FIELDS.len())
            .map(|i| self.get(i))
            .collect::<Vec<_>>()
            .join("|")
    }

    pub fn parse(s: &str) -> Result<Chart, String> {
        let mut c = Chart::default();
        if s.is_empty() {
            return Ok(c);
        }
        let f: Vec<&str> = s.split('|').collect();
        if f.len() != CHART_FIELDS.len() {
            return Err(format!("chart `{s}`"));
        }
        for (i, v) in f.iter().enumerate() {
            c.set(i, v)?;
        }
        Ok(c)
    }
}

/// Research rows and score columns.
pub const RESEARCH_ROWS: usize = 4;
pub const RESEARCH_COLS: usize = 4;
pub const RESEARCH_NOTE_MAX: usize = 60;

/// One research row: its date and four scores in half points (1 is .5, 200 is 100).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ResearchRow {
    pub date: Option<Date>,
    pub scores: [Option<u8>; RESEARCH_COLS],
}

/// Research scores, a test again date and a note (Q-137).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Research {
    pub rows: [ResearchRow; RESEARCH_ROWS],
    pub test_again: Option<Date>,
    pub note: String,
}

/// A typed score as half points: rounded to the nearest half point, kept within .5–100.
pub fn parse_score(s: &str) -> Option<u8> {
    let v: f64 = s.trim().parse().ok()?;
    if !v.is_finite() || v < 0.0 {
        return None;
    }
    Some((v * 2.0).round().clamp(1.0, 200.0) as u8)
}

/// Half points as text: `89.5`, `90`.
pub fn score_text(h: u8) -> String {
    if h.is_multiple_of(2) {
        (h / 2).to_string()
    } else {
        format!("{}.5", h / 2)
    }
}

impl Research {
    pub fn is_empty(&self) -> bool {
        *self == Research::default()
    }

    /// `date:s,s,s,s` per row joined by `;`, then `;` and the test again date. The note is kept
    /// apart.
    pub fn encode(&self) -> String {
        if self.rows == <[ResearchRow; RESEARCH_ROWS]>::default() && self.test_again.is_none() {
            return String::new();
        }
        let mut parts: Vec<String> = self
            .rows
            .iter()
            .map(|r| {
                let s: Vec<String> = r
                    .scores
                    .iter()
                    .map(|x| x.map(|h| h.to_string()).unwrap_or_default())
                    .collect();
                format!(
                    "{}:{}",
                    r.date.map(|d| d.to_string()).unwrap_or_default(),
                    s.join(",")
                )
            })
            .collect();
        parts.push(self.test_again.map(|d| d.to_string()).unwrap_or_default());
        parts.join(";")
    }

    pub fn parse(s: &str, note: &str) -> Result<Research, String> {
        let mut r = Research {
            note: note.to_string(),
            ..Default::default()
        };
        if s.is_empty() {
            return Ok(r);
        }
        let bad = || format!("research `{s}`");
        let parts: Vec<&str> = s.split(';').collect();
        if parts.len() != RESEARCH_ROWS + 1 {
            return Err(bad());
        }
        for (i, p) in parts[..RESEARCH_ROWS].iter().enumerate() {
            let (d, sc) = p.split_once(':').ok_or_else(bad)?;
            r.rows[i].date = if d.is_empty() {
                None
            } else {
                Some(Date::parse(d).ok_or_else(bad)?)
            };
            for (j, x) in sc.split(',').enumerate().take(RESEARCH_COLS) {
                r.rows[i].scores[j] = if x.is_empty() {
                    None
                } else {
                    Some(x.parse().map_err(|_| bad())?)
                };
            }
        }
        let t = parts[RESEARCH_ROWS];
        r.test_again = if t.is_empty() {
            None
        } else {
            Some(Date::parse(t).ok_or_else(bad)?)
        };
        Ok(r)
    }
}

/// The additional information fields: (CSV column, label, longest) (Q-133).
pub const EXTRA_FIELDS: [(&str, &str, usize); 9] = [
    ("artists", "Additional artists", 60),
    ("composers", "Composers", 60),
    ("publishers", "Publishers", 60),
    ("arrangers", "Arrangers", 60),
    ("licence", "Licence", 20),
    ("label", "Label", 30),
    ("record", "Record number", 20),
    ("promoter", "Promoter", 30),
    ("country", "Country", 20),
];

/// A song's additional information, in [`EXTRA_FIELDS`] order; empty is none.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Extra(pub [String; 9]);

impl Extra {
    /// The field with this CSV column name.
    pub fn index(code: &str) -> Option<usize> {
        EXTRA_FIELDS.iter().position(|f| f.0 == code)
    }

    pub fn get(&self, i: usize) -> &str {
        &self.0[i]
    }

    /// Set field `i`, refusing a value longer than the field.
    pub fn set(&mut self, i: usize, v: &str) -> Result<(), String> {
        let (code, _, max) = EXTRA_FIELDS[i];
        let v = v.trim();
        if v.chars().count() > max {
            return Err(format!("{code} is longer than {max} characters"));
        }
        self.0[i] = v.to_string();
        Ok(())
    }
}

/// An alternate assignment: where the grid is marked the song keeps its own category
/// and level; where it is blank, it takes these (Q-123).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Alternate {
    pub cat: CatCode,
    pub level: u8,
    /// A daypart grid number.
    pub grid: u8,
}

impl Alternate {
    pub fn key(&self) -> LevelKey {
        LevelKey::new(self.cat, self.level)
    }

    /// `A1/19`.
    pub fn encode(&self) -> String {
        format!("{}{}/{}", self.cat, self.level, self.grid)
    }

    pub fn parse(s: &str) -> Result<Option<Alternate>, String> {
        let s = s.trim();
        if s.is_empty() {
            return Ok(None);
        }
        let bad = || format!("alternate `{s}`: like A1/19");
        let (k, g) = s.split_once('/').ok_or_else(bad)?;
        let mut c = k.chars();
        let cat = CatCode::new(c.next().ok_or_else(bad)?)?;
        let level: u8 = c.as_str().parse().map_err(|_| bad())?;
        let grid: u8 = g.parse().map_err(|_| bad())?;
        Ok(Some(Alternate { cat, level, grid }))
    }
}

/// A key/chord: a root 0–11 (C to B) and major or minor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Chord {
    pub root: u8,
    pub minor: bool,
}

const ROOTS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

impl Chord {
    /// `C`, `C#m`, `FM`: a root, then `M` major (the default) or `m` minor.
    pub fn parse(s: &str) -> Result<Chord, String> {
        let s = s.trim();
        let (body, minor) = match s.strip_suffix('m') {
            Some(b) => (b, true),
            None => (s.strip_suffix('M').unwrap_or(s), false),
        };
        let root = ROOTS
            .iter()
            .position(|r| r.eq_ignore_ascii_case(body))
            .ok_or_else(|| format!("key/chord `{s}`: a root C, C#, D … B, then M or m"))?;
        Ok(Chord {
            root: root as u8,
            minor,
        })
    }

    /// The relative major or minor: A minor for C major, and back (Q-119).
    pub fn relative(self) -> Chord {
        if self.minor {
            Chord {
                root: (self.root + 3) % 12,
                minor: false,
            }
        } else {
            Chord {
                root: (self.root + 9) % 12,
                minor: true,
            }
        }
    }

    /// Perfect Harmony from `self` into `next` (Q-119).
    pub fn perfect(self, next: Chord) -> bool {
        next == self || next == self.relative()
    }

    /// Reasonable Harmony: perfect, a fifth either way in the same mode, or the parallel key.
    pub fn reasonable(self, next: Chord) -> bool {
        self.perfect(next)
            || (next.minor == self.minor
                && (next.root == (self.root + 7) % 12 || next.root == (self.root + 5) % 12))
            || (next.root == self.root && next.minor != self.minor)
    }
}

impl std::fmt::Display for Chord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}{}",
            ROOTS[self.root as usize % 12],
            if self.minor { "m" } else { "M" }
        )
    }
}

/// A song's opening and closing key/chord.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct KeyChord {
    pub open: Chord,
    pub close: Chord,
}

impl KeyChord {
    /// `FM FM`, or one chord for both.
    pub fn parse(s: &str) -> Result<Option<KeyChord>, String> {
        let parts: Vec<&str> = s.split_whitespace().collect();
        match parts.as_slice() {
            [] => Ok(None),
            [one] => {
                let c = Chord::parse(one)?;
                Ok(Some(KeyChord { open: c, close: c }))
            }
            [a, b] => Ok(Some(KeyChord {
                open: Chord::parse(a)?,
                close: Chord::parse(b)?,
            })),
            _ => Err(format!("key/chord `{s}`: an opening and a closing chord")),
        }
    }
}

impl std::fmt::Display for KeyChord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.open, self.close)
    }
}

pub const FUTURE_MOVES_MAX: usize = 5;

/// A future move: on a date and/or after a number of plays, to another category,
/// level and packet.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FutureMove {
    pub date: Option<Date>,
    pub plays: Option<u16>,
    /// The day the move was entered: plays count from here (Q-120).
    pub since: Date,
    pub cat: CatCode,
    pub level: u8,
    pub packet: Option<u16>,
}

impl FutureMove {
    /// `date/plays/since/C1/packet`, blanks empty.
    pub fn encode(&self) -> String {
        format!(
            "{}/{}/{}/{}{}/{}",
            self.date.map(|d| d.to_string()).unwrap_or_default(),
            self.plays.map(|p| p.to_string()).unwrap_or_default(),
            self.since,
            self.cat,
            self.level,
            self.packet.map(|p| p.to_string()).unwrap_or_default()
        )
    }

    pub fn parse(s: &str) -> Result<FutureMove, String> {
        let f: Vec<&str> = s.split('/').collect();
        let bad = || format!("future move `{s}`");
        if f.len() != 5 {
            return Err(bad());
        }
        let opt_date = |v: &str| -> Result<Option<Date>, String> {
            if v.is_empty() {
                Ok(None)
            } else {
                Date::parse(v).map(Some).ok_or_else(bad)
            }
        };
        let mut ck = f[3].chars();
        let cat = CatCode::new(ck.next().ok_or_else(bad)?)?;
        let level: u8 = ck.as_str().parse().map_err(|_| bad())?;
        Ok(FutureMove {
            date: opt_date(f[0])?,
            plays: if f[1].is_empty() {
                None
            } else {
                Some(f[1].parse().map_err(|_| bad())?)
            },
            since: Date::parse(f[2]).ok_or_else(bad)?,
            cat,
            level,
            packet: if f[4].is_empty() {
                None
            } else {
                Some(f[4].parse().map_err(|_| bad())?)
            },
        })
    }

    pub fn encode_all(moves: &[FutureMove]) -> String {
        moves
            .iter()
            .map(FutureMove::encode)
            .collect::<Vec<_>>()
            .join(";")
    }

    pub fn parse_all(s: &str) -> Result<Vec<FutureMove>, String> {
        s.split(';')
            .filter(|x| !x.is_empty())
            .map(FutureMove::parse)
            .collect()
    }
}

pub const TITLE_MAX: usize = 48;
pub const ALBUM_MAX: usize = 37;
pub const ADDRESS_MAX: usize = 24;

impl Song {
    /// A song with only the required fields set; everything else blank.
    pub fn new(
        id: SongId,
        title: &str,
        artist: &str,
        category: CatCode,
        level: u8,
        runtime: Runtime,
    ) -> Song {
        Song {
            id,
            title: title.into(),
            artist1: artist.into(),
            artist2: None,
            album: None,
            category,
            level,
            packet: None,
            packet_target: 1,
            runtime,
            intros: [None; 3],
            ending: None,
            energy: None,
            mood: None,
            tempo: None,
            texture: None,
            bpm: None,
            sound_codes: String::new(),
            roles: String::new(),
            artist_groups: String::new(),
            opener: None,
            era: None,
            kind: None,
            pattern: None,
            media: None,
            daypart_grid: None,
            percent_back: 100,
            content: false,
            address: None,
            date_added: None,
            last_edited: None,
            notes: Vec::new(),
            themes: Vec::new(),
            key_chord: None,
            future_moves: Vec::new(),
            alternate: None,
            extra: Extra::default(),
            chart: Chart::default(),
            research: Research::default(),
            entered: None,
            history: Vec::new(),
        }
    }

    pub fn key(&self) -> LevelKey {
        LevelKey::new(self.category, self.level)
    }

    /// Is the alternate assignment in force in this hour (Q-123)? Never without its grid.
    pub fn alternate_at(
        &self,
        st: &crate::station::StationState,
        at: crate::time::DateHour,
    ) -> bool {
        self.alternate.is_some_and(|a| {
            st.daypart_grids
                .get(&a.grid)
                .is_some_and(|g| !g.restricts(at.date.weekday(), at.hour))
        })
    }

    /// The category and level the song is assigned to in this hour.
    pub fn key_at(&self, st: &crate::station::StationState, at: crate::time::DateHour) -> LevelKey {
        match self.alternate {
            Some(a) if self.alternate_at(st, at) => a.key(),
            _ => self.key(),
        }
    }

    /// The song as assigned in this hour: with its alternate category and level when that is
    /// in force, so rules judge it there (SPEC section 26).
    pub fn as_at(
        &self,
        st: &crate::station::StationState,
        at: crate::time::DateHour,
    ) -> std::borrow::Cow<'_, Song> {
        match self.alternate {
            Some(a) if self.alternate_at(st, at) => {
                let mut s = self.clone();
                s.category = a.cat;
                s.level = a.level;
                std::borrow::Cow::Owned(s)
            }
            _ => std::borrow::Cow::Borrowed(self),
        }
    }

    /// After a category change: an alternate that is now the song's own level goes (SPEC 26).
    pub fn drop_alternate_if_own(&mut self) {
        if self.alternate.is_some_and(|a| a.key() == self.key()) {
            self.alternate = None;
        }
    }

    /// Every stack the song stands in: its own, and its alternate's.
    pub fn stack_keys(&self) -> impl Iterator<Item = LevelKey> + use<> {
        std::iter::once(self.key()).chain(self.alternate.map(|a| a.key()))
    }

    /// Does this song have `name` as either artist? Identity is the exact name.
    pub fn has_artist(&self, name: &str) -> bool {
        self.artist1 == name || self.artist2.as_deref() == Some(name)
    }
}
