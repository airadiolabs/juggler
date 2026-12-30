//! Clocks, breaknotes and the clock assignment grid (SPEC section 5).

use std::collections::BTreeMap;

use crate::ids::{CatCode, ClockCode};
use crate::time::{Runtime, Weekday};

pub const CLOCK_POSITIONS_MAX: usize = 99;
pub const CLOCK_NAME_MAX: usize = 24;
pub const BREAKNOTE_TEXT_MAX: usize = 76;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ClockPos {
    /// A music position. A blank level is allowed only when the category has one populated
    /// level (Q-06, milestone 1).
    Music {
        cat: CatCode,
        level: Option<u8>,
    },
    Breaknote(u32),
    /// A theme position: a song with this theme, or a rolling theme (None) (SPEC section 20).
    Theme(Option<u16>),
    /// Another song by the artist of the song in the preceding position.
    Twofer,
    /// A floating position: categories float to it under the clock's floating rules (SPEC
    /// section 21).
    Float,
    /// A timing position, filled by the timing scheduler.
    Timing,
    /// A category artist position: a song by the clock artist its rules name, filled by the
    /// twofer scheduler (SPEC section 25).
    Artist,
}

impl ClockPos {
    /// Music for every rule and the log: a category, theme, twofer, floating or timing
    /// position.
    pub fn is_music(self) -> bool {
        !matches!(self, ClockPos::Breaknote(_))
    }

    /// Compact text form used in setup files and the store: `A1`, `A` (blank level), `#7`,
    /// `@5` (theme), `@?` (rolling theme), `!` (twofer), `*` (floating), `#` (timing), `&`
    /// (category artist).
    pub fn parse(s: &str) -> Result<ClockPos, String> {
        let s = s.trim();
        match s {
            "!" => return Ok(ClockPos::Twofer),
            "*" => return Ok(ClockPos::Float),
            "#" => return Ok(ClockPos::Timing),
            "&" => return Ok(ClockPos::Artist),
            _ => {}
        }
        if let Some(t) = s.strip_prefix('@') {
            if t == "?" {
                return Ok(ClockPos::Theme(None));
            }
            return t
                .parse::<u16>()
                .ok()
                .filter(|n| (1..=crate::themes::THEMES_MAX).contains(n))
                .map(|n| ClockPos::Theme(Some(n)))
                .ok_or_else(|| format!("theme position `{s}` needs a theme 1–999 or ?"));
        }
        if let Some(n) = s.strip_prefix('#') {
            return n
                .parse()
                .map(ClockPos::Breaknote)
                .map_err(|_| format!("breaknote `{s}` needs a number"));
        }
        let mut cs = s.chars();
        let cat = CatCode::new(cs.next().ok_or("empty clock position")?)?;
        let level = match cs.as_str() {
            "" => None,
            l => {
                let n: u8 = l
                    .parse()
                    .map_err(|_| format!("clock position `{s}`: bad level"))?;
                if !(1..=crate::ids::LEVELS).contains(&n) {
                    return Err(format!("clock position `{s}`: level must be 1 to 3"));
                }
                Some(n)
            }
        };
        Ok(ClockPos::Music { cat, level })
    }
}

impl std::fmt::Display for ClockPos {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClockPos::Music {
                cat,
                level: Some(l),
            } => write!(f, "{cat}{l}"),
            ClockPos::Music { cat, level: None } => write!(f, "{cat}"),
            ClockPos::Breaknote(n) => write!(f, "#{n}"),
            ClockPos::Theme(Some(t)) => write!(f, "@{t}"),
            ClockPos::Theme(None) => write!(f, "@?"),
            ClockPos::Twofer => write!(f, "!"),
            ClockPos::Float => write!(f, "*"),
            ClockPos::Timing => write!(f, "#"),
            ClockPos::Artist => write!(f, "&"),
        }
    }
}

/// A position's status.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum Status {
    #[default]
    Normal,
    /// Deleted, lowest order first, when the hour runs long (Q-82).
    Drop(u8),
    /// Filled, lowest order first, when the hour runs short; passes never fill it.
    Add(u8),
    /// Left for later; passes never fill it.
    Unscheduled,
    /// Shown only.
    Fixed,
}

/// The rules a clock position carries (SPEC section 16). Codes are ASCII bytes; `*` in an
/// opener means "any opener".
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct PosRules {
    /// Level `*`: search through the category's levels.
    pub search_levels: bool,
    /// Seconds past the top of the hour this position should start.
    pub exact: Option<u16>,
    /// (NOT, opener code or `*`).
    pub opener: Option<(bool, u8)>,
    /// (NOT, one or two sound codes; the second is 0 when there is one).
    pub sound: Option<(bool, [u8; 2])>,
    /// Lowest and highest mood allowed.
    pub mood: Option<(u8, u8)>,
    /// Pattern and its fallback pattern.
    pub pattern: Option<(u8, Option<u8>)>,
    pub status: Status,
    /// Fallback category, level (None: by proportion) and whether to search its levels.
    pub fallback: Option<(CatCode, Option<u8>, bool)>,
    /// Clock artist: an index into the clock's (or generated hour's) artist list.
    pub artist: Option<u16>,
}

impl PosRules {
    pub fn is_empty(&self) -> bool {
        *self == PosRules::default()
    }

    /// Text form inside braces, for clocks and log entries: `{op=!O;sc=BM;mo=3+;pa=3/2;
    /// st=drop1;fb=S1;at=16:00;ar=0}`. Search through levels is the `*` level instead.
    pub fn encode(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        let not = |b: bool| if b { "!" } else { "" };
        if let Some(t) = self.exact {
            parts.push(format!("at={}:{:02}", t / 60, t % 60));
        }
        if let Some((n, c)) = self.opener {
            parts.push(format!("op={}{}", not(n), c as char));
        }
        if let Some((n, c)) = self.sound {
            let codes: String = c.iter().filter(|b| **b != 0).map(|b| *b as char).collect();
            parts.push(format!("sc={}{codes}", not(n)));
        }
        if let Some((lo, hi)) = self.mood {
            parts.push(match (lo, hi) {
                (a, b) if a == b => format!("mo={a}"),
                (a, 5) => format!("mo={a}+"),
                (a, b) => format!("mo={a}{b}"),
            });
        }
        if let Some((p, f)) = self.pattern {
            parts.push(match f {
                Some(f) => format!("pa={p}/{f}"),
                None => format!("pa={p}"),
            });
        }
        match self.status {
            Status::Normal => {}
            Status::Drop(o) => parts.push(format!("st=drop{o}")),
            Status::Add(o) => parts.push(format!("st=add{o}")),
            Status::Unscheduled => parts.push("st=unsch".into()),
            Status::Fixed => parts.push("st=fixed".into()),
        }
        if let Some((c, l, search)) = self.fallback {
            let l = match (l, search) {
                (_, true) => "*".to_string(),
                (Some(l), _) => l.to_string(),
                (None, _) => String::new(),
            };
            parts.push(format!("fb={c}{l}"));
        }
        if let Some(a) = self.artist {
            parts.push(format!("ar={a}"));
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!("{{{}}}", parts.join(";"))
        }
    }

    /// Parse the inside of the braces.
    pub fn parse(s: &str) -> Result<PosRules, String> {
        let mut r = PosRules::default();
        for part in s.split(';').map(str::trim).filter(|p| !p.is_empty()) {
            let (k, v) = part
                .split_once('=')
                .ok_or_else(|| format!("position rule `{part}`: key=value"))?;
            let bad = || format!("position rule `{part}`");
            let (not, rest) = match v.strip_prefix('!') {
                Some(r) => (true, r),
                None => (false, v),
            };
            match k {
                "at" => {
                    let (m, sec) = v.split_once(':').ok_or_else(bad)?;
                    let (m, sec): (u16, u16) = (
                        m.parse().map_err(|_| bad())?,
                        sec.parse().map_err(|_| bad())?,
                    );
                    if m > 59 || sec > 59 {
                        return Err(bad());
                    }
                    r.exact = Some(m * 60 + sec);
                }
                "op" => {
                    let b = rest.as_bytes();
                    if b.len() != 1 || !(b[0].is_ascii_alphanumeric() || b[0] == b'*') {
                        return Err(bad());
                    }
                    r.opener = Some((not, b[0]));
                }
                "sc" => {
                    let b = rest.as_bytes();
                    if b.is_empty() || b.len() > 2 || !b.iter().all(u8::is_ascii_alphabetic) {
                        return Err(bad());
                    }
                    r.sound = Some((not, [b[0], *b.get(1).unwrap_or(&0)]));
                }
                "mo" => {
                    let d = |c: u8| (b'1'..=b'5').contains(&c).then(|| c - b'0');
                    let b = v.as_bytes();
                    r.mood = Some(match b {
                        [a] => (d(*a).ok_or_else(bad)?, d(*a).ok_or_else(bad)?),
                        [a, b'+'] => (d(*a).ok_or_else(bad)?, 5),
                        [a, c] => {
                            let (a, c) = (d(*a).ok_or_else(bad)?, d(*c).ok_or_else(bad)?);
                            if a > c {
                                return Err(bad());
                            }
                            (a, c)
                        }
                        _ => return Err(bad()),
                    });
                }
                "pa" => {
                    let d = |c: &str| c.parse::<u8>().ok().filter(|n| (1..=9).contains(n));
                    r.pattern = Some(match v.split_once('/') {
                        Some((p, f)) => (d(p).ok_or_else(bad)?, Some(d(f).ok_or_else(bad)?)),
                        None => (d(v).ok_or_else(bad)?, None),
                    });
                }
                "st" => {
                    let order = |o: &str| o.parse::<u8>().ok().filter(|n| (1..=9).contains(n));
                    r.status = if let Some(o) = v.strip_prefix("drop") {
                        Status::Drop(order(o).ok_or_else(bad)?)
                    } else if let Some(o) = v.strip_prefix("add") {
                        Status::Add(order(o).ok_or_else(bad)?)
                    } else {
                        match v {
                            "unsch" => Status::Unscheduled,
                            "fixed" => Status::Fixed,
                            _ => return Err(bad()),
                        }
                    };
                }
                "fb" => {
                    let mut cs = v.chars();
                    let c = CatCode::new(cs.next().ok_or_else(bad)?)?;
                    r.fallback = Some(match cs.as_str() {
                        "" => (c, None, false),
                        "*" => (c, None, true),
                        l => (
                            c,
                            Some(
                                l.parse()
                                    .ok()
                                    .filter(|n| (1..=3).contains(n))
                                    .ok_or_else(bad)?,
                            ),
                            false,
                        ),
                    });
                }
                "ar" => r.artist = Some(v.parse().map_err(|_| bad())?),
                _ => return Err(format!("unknown position rule `{k}`")),
            }
        }
        Ok(r)
    }
}

/// A position with its rules as text: `P*{op=O}`, `#3{at=16:00}`.
pub fn encode_position(pos: ClockPos, rules: &PosRules) -> String {
    let base = match (pos, rules.search_levels) {
        (ClockPos::Music { cat, .. }, true) => format!("{cat}*"),
        _ => pos.to_string(),
    };
    let mut r = *rules;
    r.search_levels = false;
    format!("{base}{}", r.encode())
}

pub fn parse_position(s: &str) -> Result<(ClockPos, PosRules), String> {
    let s = s.trim();
    let (base, rules) = match s.split_once('{') {
        Some((b, r)) => (
            b,
            PosRules::parse(r.strip_suffix('}').ok_or("position rules end with `}`")?)?,
        ),
        None => (s, PosRules::default()),
    };
    let mut rules = rules;
    let pos = match base.strip_suffix('*') {
        Some(cat) if !cat.starts_with('#') && !cat.is_empty() => {
            rules.search_levels = true;
            ClockPos::parse(cat)?
        }
        _ => ClockPos::parse(base)?,
    };
    Ok((pos, rules))
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Clock {
    pub code: ClockCode,
    pub name: String,
    pub positions: Vec<ClockPos>,
    /// Rules per position, same length as `positions`.
    pub rules: Vec<PosRules>,
    /// Clock artists the position rules refer to.
    pub artists: Vec<String>,
    /// Use policy: overrides the policy grid in this clock's hours.
    pub policy: Option<u8>,
    /// Floating rules and priorities for its floating positions.
    pub floating: crate::floating::FloatRules,
    /// The day it was last saved in the clock editor.
    #[serde(default)]
    pub edited: Option<crate::Date>,
}

impl Clock {
    pub fn new(code: ClockCode, name: &str, positions: Vec<ClockPos>) -> Clock {
        let rules = vec![PosRules::default(); positions.len()];
        Clock {
            code,
            name: name.into(),
            positions,
            rules,
            artists: Vec::new(),
            policy: None,
            floating: Default::default(),
            edited: None,
        }
    }

    /// The rules of position `i`.
    pub fn rules_at(&self, i: usize) -> PosRules {
        self.rules.get(i).copied().unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Breaknote {
    pub id: u32,
    pub text: String,
    pub runtime: Runtime,
    pub stopset: bool,
}

/// 7 × 24 grid of clock codes; an empty cell means the hour has no clock and is never
/// generated.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Assignment {
    pub cells: BTreeMap<(Weekday, u8), ClockCode>,
}

/// Grids 2–9, their names, the rotation and dated overrides. Grid 1 is the
/// station's `assignment`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Grids {
    /// Grids 2–9 by number.
    pub more: BTreeMap<u8, Assignment>,
    /// Names of grids 1–9, index 0 is grid 1.
    pub names: [String; 9],
    /// Grid number for each day of the rotation; never empty.
    pub rotation: Vec<u8>,
    /// The date that is day 1 of the rotation (Q-83).
    pub anchor: crate::time::Date,
    /// Dated overrides.
    pub dates: BTreeMap<crate::time::Date, u8>,
}

impl Default for Grids {
    fn default() -> Self {
        Grids {
            more: BTreeMap::new(),
            names: Default::default(),
            rotation: vec![1],
            anchor: crate::time::Date::from_ymd(2026, 1, 5).expect("a valid date"),
            dates: BTreeMap::new(),
        }
    }
}

impl Grids {
    /// The grid a date uses: a dated override, else the rotation (Q-83).
    pub fn grid_for(&self, date: crate::time::Date) -> u8 {
        if let Some(g) = self.dates.get(&date) {
            return *g;
        }
        let n = self.rotation.len().max(1) as i64;
        let day = (date.0 as i64 - self.anchor.0 as i64).rem_euclid(n) as usize;
        self.rotation.get(day).copied().unwrap_or(1).clamp(1, 9)
    }
}

impl Assignment {
    pub fn get(&self, day: Weekday, hour: u8) -> Option<ClockCode> {
        self.cells.get(&(day, hour)).copied()
    }
}
