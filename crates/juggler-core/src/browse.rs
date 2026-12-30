//! Browse requests (SPEC section 17): match songs field by field with the classic operators,
//! then sort them.

use std::cmp::Ordering;

use crate::ids::SongId;
use crate::library::Song;
use crate::search::{artist_matches, glob, title_matches};
use crate::station::StationState;
use crate::time::{Date, Runtime};

macro_rules! items {
    ($($v:ident = $code:literal, $label:literal, $kind:ident;)*) => {
        /// A song field a request can match or sort on.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
        pub enum Item { $($v),* }

        impl Item {
            pub const ALL: &'static [Item] = &[$(Item::$v),*];
            /// Short name used in the stored text form.
            pub fn code(self) -> &'static str { match self { $(Item::$v => $code),* } }
            pub fn label(self) -> &'static str { match self { $(Item::$v => $label),* } }
            fn kind(self) -> Kind { match self { $(Item::$v => Kind::$kind),* } }
            pub fn parse(s: &str) -> Option<Item> {
                Item::ALL.iter().copied().find(|i| i.code() == s)
            }
        }
    };
}

items! {
    Id = "id", "ID", Id;
    Category = "cat", "Category", Category;
    Level = "level", "Level", Num;
    Packet = "packet", "Packet", Num;
    PacketTarget = "target", "Packet target", Num;
    Title = "title", "Title", Title;
    Artist = "artist", "Artist (either)", Artist;
    Artist1 = "artist1", "Artist 1", Artist;
    Artist2 = "artist2", "Artist 2", Artist;
    Album = "album", "Album", Title;
    Runtime = "runtime", "Runtime", Time;
    Intro1 = "intro1", "Intro 1", Time;
    Intro2 = "intro2", "Intro 2", Time;
    Intro3 = "intro3", "Intro 3", Time;
    Ending = "ending", "Ending", Code;
    Energy = "energy", "Energy", Num;
    Mood = "mood", "Mood", Num;
    Tempo = "tempo", "Tempo", Tempo;
    Texture = "texture", "Texture", Code;
    Bpm = "bpm", "BPM", Num;
    SoundCodes = "sound", "Sound codes", CodesCased;
    Roles = "roles", "Roles", Codes;
    ArtistGroups = "groups", "Artist groups", CodesCased;
    Opener = "opener", "Opener", Code;
    Era = "era", "Era", Code;
    Type = "type", "Type", Code;
    Pattern = "pattern", "Pattern", Code;
    Media = "media", "Media", Code;
    KeyChord = "key", "Key/chord", Code;
    DaypartGrid = "grid", "Daypart grid", Num;
    PercentBack = "back", "Percent back", Num;
    Content = "content", "Content (Y/N)", YesNo;
    Address = "address", "Address", Id;
    SongNotes = "notes", "Song notes", NoteList;
    Themes = "themes", "Themes", NoteList;
    DateAdded = "added", "Date added", Day;
    LastEdited = "edited", "Last edited", Day;
    ExtraArtists = "artists", "Additional artists", Id;
    Composers = "composers", "Composers", Id;
    Publishers = "publishers", "Publishers", Id;
    Arrangers = "arrangers", "Arrangers", Id;
    Licence = "licence", "Licence", Id;
    Label = "label", "Label", Id;
    Record = "record", "Record number", Id;
    Promoter = "promoter", "Promoter", Id;
    Country = "country", "Country", Id;
    ThisWeek = "this_week", "CHART: this week", Num;
    LastWeek = "last_week", "CHART: last week", Num;
    WeeksOn = "weeks_on", "CHART: weeks on", Num;
    WeeksAtPeak = "weeks_at_peak", "CHART: weeks at peak", Num;
    PeakPosition = "peak_position", "CHART: peak position", Num;
    PeakMonth = "peak_month", "CHART: peak month", Num;
    PeakYear = "peak_year", "CHART: peak year", Num;
    YearEndRank = "year_end_rank", "CHART: year-end rank", Num;
    ChartNote = "chart_note", "CHART: chart note", Id;
    Rotation = "rotation", "CHART: rotation", Id;
    ChartDebut = "chart_debut", "CHART: debut date", Day;
    Score11 = "research11", "Research score 11", Score;
    Score12 = "research12", "Research score 12", Score;
    Score13 = "research13", "Research score 13", Score;
    Score14 = "research14", "Research score 14", Score;
    Score21 = "research21", "Research score 21", Score;
    Score22 = "research22", "Research score 22", Score;
    Score23 = "research23", "Research score 23", Score;
    Score24 = "research24", "Research score 24", Score;
    Score31 = "research31", "Research score 31", Score;
    Score32 = "research32", "Research score 32", Score;
    Score33 = "research33", "Research score 33", Score;
    Score34 = "research34", "Research score 34", Score;
    Score41 = "research41", "Research score 41", Score;
    Score42 = "research42", "Research score 42", Score;
    Score43 = "research43", "Research score 43", Score;
    Score44 = "research44", "Research score 44", Score;
    TestAgain = "test_again", "RESEARCH: test again", Day;
    ResearchNote = "research_note", "RESEARCH: note", Id;
    Entered = "entered", "Entered category", Day;
}

impl Item {
    /// The additional information field this item is, as an index into `EXTRA_FIELDS`.
    pub fn extra(self) -> Option<usize> {
        match self {
            Item::ExtraArtists => Some(0),
            Item::Composers => Some(1),
            Item::Publishers => Some(2),
            Item::Arrangers => Some(3),
            Item::Licence => Some(4),
            Item::Label => Some(5),
            Item::Record => Some(6),
            Item::Promoter => Some(7),
            Item::Country => Some(8),
            _ => None,
        }
    }
}

impl Item {
    /// The chart field this item is, as an index into `CHART_FIELDS`.
    pub fn chart(self) -> Option<usize> {
        use Item::*;
        [
            ThisWeek,
            LastWeek,
            WeeksOn,
            WeeksAtPeak,
            PeakPosition,
            PeakMonth,
            PeakYear,
            YearEndRank,
            ChartNote,
            Rotation,
            ChartDebut,
        ]
        .iter()
        .position(|i| *i == self)
    }

    /// A research score cell: (row, column) from 0.
    pub fn score(self) -> Option<(usize, usize)> {
        let c = self.code().strip_prefix("research")?.as_bytes();
        match c {
            [r, k] => Some(((r - b'1') as usize, (k - b'1') as usize)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Kind {
    /// Wildcard text, case ignored.
    Id,
    Category,
    Num,
    /// `m:ss` or seconds.
    Time,
    /// `YYYY-MM-DD`.
    Day,
    Tempo,
    Title,
    Artist,
    /// One code, case ignored.
    Code,
    /// Several codes, case ignored.
    Codes,
    /// Several codes, case kept.
    CodesCased,
    YesNo,
    /// Note numbers.
    NoteList,
    /// A research score in half points; typed as a score (`70`, `89.5`).
    Score,
}

/// The nine tempo codes in scale order.
pub const TEMPO_SCALE: [&str; 9] = ["SS", "SM", "SF", "MS", "MM", "MF", "FS", "FM", "FF"];

pub fn tempo_index(t: &str) -> Option<i64> {
    let t = t.to_ascii_uppercase();
    TEMPO_SCALE
        .iter()
        .position(|x| *x == t)
        .map(|i| i as i64 + 1)
}

/// One field's value, as the operators see it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Value {
    Empty,
    Num(i64),
    Text(String),
}

impl Value {
    fn cmp_key(&self) -> (u8, i64, String) {
        match self {
            Value::Empty => (0, 0, String::new()),
            Value::Num(n) => (1, *n, String::new()),
            Value::Text(t) => (1, 0, t.to_lowercase()),
        }
    }
}

fn text(s: &str) -> Value {
    if s.is_empty() {
        Value::Empty
    } else {
        Value::Text(s.to_string())
    }
}

fn opt_text(s: &Option<String>) -> Value {
    s.as_deref().map_or(Value::Empty, text)
}

fn num<T: Into<i64>>(n: Option<T>) -> Value {
    n.map_or(Value::Empty, |n| Value::Num(n.into()))
}

fn day(d: Option<Date>) -> Value {
    d.map_or(Value::Empty, |d| Value::Num(d.0 as i64))
}

fn value(item: Item, s: &Song) -> Value {
    match item {
        Item::Id => text(s.id.as_str()),
        Item::Category => Value::Text(format!("{}{}", s.category.as_char(), s.level)),
        Item::Level => num(Some(s.level)),
        Item::Packet => num(s.packet),
        Item::PacketTarget => num(s.packet.map(|_| s.packet_target)),
        Item::Title => text(&s.title),
        Item::Artist | Item::Artist1 => text(&s.artist1),
        Item::Artist2 => opt_text(&s.artist2),
        Item::Album => opt_text(&s.album),
        Item::Runtime => num(Some(s.runtime.0)),
        Item::Intro1 => num(s.intros[0]),
        Item::Intro2 => num(s.intros[1]),
        Item::Intro3 => num(s.intros[2]),
        Item::Ending => opt_text(&s.ending),
        Item::Energy => num(s.energy),
        Item::Mood => num(s.mood),
        Item::Tempo => s
            .tempo
            .as_deref()
            .and_then(tempo_index)
            .map_or(Value::Empty, Value::Num),
        Item::Texture => opt_text(&s.texture),
        Item::Bpm => num(s.bpm),
        Item::SoundCodes => text(&s.sound_codes),
        Item::Roles => text(&s.roles),
        Item::ArtistGroups => text(&s.artist_groups),
        Item::Opener => opt_text(&s.opener),
        Item::Era => opt_text(&s.era),
        Item::Type => opt_text(&s.kind),
        Item::Pattern => opt_text(&s.pattern),
        Item::Media => opt_text(&s.media),
        Item::KeyChord => s
            .key_chord
            .map_or(Value::Empty, |k| Value::Text(k.to_string())),
        Item::DaypartGrid => num(s.daypart_grid),
        Item::PercentBack => num(Some(s.percent_back)),
        Item::Content => Value::Text(if s.content { "Y" } else { "N" }.into()),
        Item::Address => opt_text(&s.address),
        Item::ThisWeek => num(s.chart.get(0).parse::<i64>().ok()),
        Item::LastWeek => num(s.chart.get(1).parse::<i64>().ok()),
        Item::WeeksOn => num(s.chart.get(2).parse::<i64>().ok()),
        Item::WeeksAtPeak => num(s.chart.get(3).parse::<i64>().ok()),
        Item::PeakPosition => num(s.chart.get(4).parse::<i64>().ok()),
        Item::PeakMonth => num(s.chart.get(5).parse::<i64>().ok()),
        Item::PeakYear => num(s.chart.peak_year),
        Item::YearEndRank => num(s.chart.get(7).parse::<i64>().ok()),
        Item::ChartNote => text(&s.chart.get(8)),
        Item::Rotation => text(&s.chart.get(9)),
        Item::ChartDebut => day(s.chart.debut),
        Item::Score11 => num(s.research.rows[0].scores[0]),
        Item::Score12 => num(s.research.rows[0].scores[1]),
        Item::Score13 => num(s.research.rows[0].scores[2]),
        Item::Score14 => num(s.research.rows[0].scores[3]),
        Item::Score21 => num(s.research.rows[1].scores[0]),
        Item::Score22 => num(s.research.rows[1].scores[1]),
        Item::Score23 => num(s.research.rows[1].scores[2]),
        Item::Score24 => num(s.research.rows[1].scores[3]),
        Item::Score31 => num(s.research.rows[2].scores[0]),
        Item::Score32 => num(s.research.rows[2].scores[1]),
        Item::Score33 => num(s.research.rows[2].scores[2]),
        Item::Score34 => num(s.research.rows[2].scores[3]),
        Item::Score41 => num(s.research.rows[3].scores[0]),
        Item::Score42 => num(s.research.rows[3].scores[1]),
        Item::Score43 => num(s.research.rows[3].scores[2]),
        Item::Score44 => num(s.research.rows[3].scores[3]),
        Item::TestAgain => day(s.research.test_again),
        Item::ResearchNote => text(&s.research.note),
        Item::Entered => day(s.entered),
        Item::ExtraArtists
        | Item::Composers
        | Item::Publishers
        | Item::Arrangers
        | Item::Licence
        | Item::Label
        | Item::Record
        | Item::Promoter
        | Item::Country => text(s.extra.get(item.extra().unwrap_or_default())),
        Item::SongNotes => {
            if s.notes.is_empty() {
                Value::Empty
            } else {
                Value::Text(
                    s.notes
                        .iter()
                        .map(|n| n.to_string())
                        .collect::<Vec<_>>()
                        .join(","),
                )
            }
        }
        Item::Themes => {
            if s.themes.is_empty() {
                Value::Empty
            } else {
                Value::Text(
                    s.themes
                        .iter()
                        .map(|n| n.to_string())
                        .collect::<Vec<_>>()
                        .join(","),
                )
            }
        }
        Item::DateAdded => day(s.date_added),
        Item::LastEdited => day(s.last_edited),
    }
}

// ---------------------------------------------------------------- match expressions

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Atom {
    Any,
    Lit(String),
    Range(Value, Value),
    Gt(Value),
    Lt(Value),
    Top(i64),
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Term {
    not: bool,
    atom: Atom,
}

/// A parsed match: alternatives (`;`) of conjunctions (`+`) of terms.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Matcher {
    item: Item,
    any_of: Vec<Vec<Term>>,
}

/// A bound for a comparison or range, in the field's terms.
fn bound(item: Item, s: &str) -> Result<Value, String> {
    let bad = || format!("{}: \"{s}\" is not a valid value", item.label());
    let s = s.trim();
    if s.is_empty() {
        return Err(bad());
    }
    Ok(match item.kind() {
        Kind::Num => Value::Num(s.parse::<i64>().map_err(|_| bad())?),
        Kind::Time => {
            if let Ok(n) = s.parse::<i64>() {
                Value::Num(n)
            } else {
                Value::Num(Runtime::parse(s).ok_or_else(bad)?.0 as i64)
            }
        }
        Kind::Day => Value::Num(Date::parse(s).ok_or_else(bad)?.0 as i64),
        Kind::Tempo => Value::Num(tempo_index(s).ok_or_else(bad)?),
        Kind::Score => Value::Num(crate::library::parse_score(s).ok_or_else(bad)? as i64),
        _ => Value::Text(s.to_string()),
    })
}

fn parse_term(item: Item, t: &str) -> Result<Term, String> {
    let t = t.trim();
    let (not, rest) = match t.strip_prefix('\\') {
        Some(r) => (true, r.trim()),
        None => (false, t),
    };
    let atom = if rest == "*" {
        Atom::Any
    } else if let Some(n) = rest.strip_prefix('^') {
        let n: i64 = n
            .trim()
            .parse()
            .map_err(|_| format!("{}: ^ needs a number", item.label()))?;
        Atom::Top(n)
    } else if let Some(v) = rest.strip_prefix('>') {
        Atom::Gt(bound(item, v)?)
    } else if let Some(v) = rest.strip_prefix('<') {
        Atom::Lt(bound(item, v)?)
    } else if let Some((a, b)) = rest.split_once('~') {
        Atom::Range(bound(item, a)?, bound(item, b)?)
    } else {
        if rest.is_empty() {
            return Err(format!("{}: an operator needs a value", item.label()));
        }
        // Check the literal makes sense for the field.
        match item.kind() {
            Kind::Num | Kind::Time | Kind::Day | Kind::Tempo | Kind::Score => {
                bound(item, rest)?;
            }
            Kind::YesNo if !matches!(rest.to_ascii_uppercase().as_str(), "Y" | "N") => {
                return Err(format!("{}: Y or N", item.label()));
            }
            _ => {}
        }
        Atom::Lit(rest.to_string())
    };
    Ok(Term { not, atom })
}

impl Matcher {
    pub fn parse(item: Item, s: &str) -> Result<Matcher, String> {
        let mut any_of = Vec::new();
        for alt in s.split(';') {
            let mut all = Vec::new();
            for t in alt.split('+') {
                all.push(parse_term(item, t)?);
            }
            any_of.push(all);
        }
        Ok(Matcher { item, any_of })
    }

    pub fn matches(&self, s: &Song) -> bool {
        self.any_of
            .iter()
            .any(|all| all.iter().all(|t| self.term(t, s)))
    }

    fn term(&self, t: &Term, s: &Song) -> bool {
        let hit = match self.item {
            // Either artist slot; a negated term means neither slot.
            Item::Artist => {
                let v1 = value(Item::Artist1, s);
                let v2 = value(Item::Artist2, s);
                atom_matches(self.item, &t.atom, &v1) || atom_matches(self.item, &t.atom, &v2)
            }
            _ => atom_matches(self.item, &t.atom, &value(self.item, s)),
        };
        hit != t.not
    }
}

fn atom_matches(item: Item, a: &Atom, v: &Value) -> bool {
    if *v == Value::Empty {
        return false;
    }
    let ord = |b: &Value| v.cmp_key().cmp(&b.cmp_key());
    match a {
        Atom::Any => true,
        Atom::Gt(b) => ord(b) == Ordering::Greater,
        Atom::Lt(b) => ord(b) == Ordering::Less,
        Atom::Range(lo, hi) => ord(lo) != Ordering::Less && ord(hi) != Ordering::Greater,
        Atom::Top(n) => matches!(v, Value::Num(x) if *x >= 1 && x <= n),
        Atom::Lit(l) => literal(item, l, v),
    }
}

fn literal(item: Item, l: &str, v: &Value) -> bool {
    match (item.kind(), v) {
        (Kind::Num | Kind::Time | Kind::Day | Kind::Tempo | Kind::Score, Value::Num(_)) => {
            bound(item, l).is_ok_and(|b| b == *v)
        }
        (Kind::Title, Value::Text(t)) => title_matches(l, t),
        (Kind::Artist, Value::Text(t)) => artist_matches(l, t),
        (Kind::Id, Value::Text(t)) => glob(l, t),
        (Kind::Category, Value::Text(t)) => {
            let l = l.to_ascii_uppercase();
            match l.len() {
                1 => t.starts_with(&l),
                _ => *t == l,
            }
        }
        (Kind::Code | Kind::YesNo, Value::Text(t)) => t.eq_ignore_ascii_case(l),
        (Kind::Codes, Value::Text(t)) => {
            let t = t.to_ascii_uppercase();
            l.to_ascii_uppercase().chars().all(|c| t.contains(c))
        }
        (Kind::CodesCased, Value::Text(t)) => l.chars().all(|c| t.contains(c)),
        (Kind::NoteList, Value::Text(t)) => l
            .trim()
            .parse::<u32>()
            .is_ok_and(|n| t.split(',').any(|x| x == n.to_string())),
        _ => false,
    }
}

// ---------------------------------------------------------------- requests

/// A saved browse list: song IDs in order and the cursor when saved.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct List {
    pub songs: Vec<SongId>,
    pub bookmark: usize,
}

/// The names kept automatically.
pub const LAST_BROWSE: &str = "Last browse";
pub const LAST_REQUEST: &str = "Last browse request";

/// A browse request: rows of (item, match, sort number), and the sort direction.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Request {
    pub rows: Vec<(Item, String, Option<u8>)>,
    pub descending: bool,
}

impl Request {
    /// One `item=match;sort` line per used row; `order=desc` when descending.
    pub fn encode(&self) -> String {
        let mut out = String::new();
        if self.descending {
            out.push_str("order=desc\n");
        }
        for (item, m, sort) in &self.rows {
            if m.is_empty() && sort.is_none() {
                continue;
            }
            out.push_str(item.code());
            out.push('=');
            out.push_str(&sort.map_or(String::new(), |n| n.to_string()));
            out.push('|');
            out.push_str(m);
            out.push('\n');
        }
        out
    }

    pub fn parse(s: &str) -> Result<Request, String> {
        let mut r = Request::default();
        for line in s.lines().filter(|l| !l.trim().is_empty()) {
            let (k, rest) = line
                .split_once('=')
                .ok_or_else(|| format!("bad request line: {line}"))?;
            if k == "order" {
                r.descending = rest == "desc";
                continue;
            }
            let item = Item::parse(k).ok_or_else(|| format!("unknown browse item: {k}"))?;
            let (sort, m) = rest
                .split_once('|')
                .ok_or_else(|| format!("bad request line: {line}"))?;
            let sort = if sort.is_empty() {
                None
            } else {
                Some(sort.parse().map_err(|_| format!("bad sort: {sort}"))?)
            };
            r.rows.push((item, m.to_string(), sort));
        }
        Ok(r)
    }

    /// Parse every used match, refusing the first bad one.
    pub fn matchers(&self) -> Result<Vec<Matcher>, String> {
        self.rows
            .iter()
            .filter(|(_, m, _)| !m.trim().is_empty())
            .map(|(i, m, _)| Matcher::parse(*i, m))
            .collect()
    }

    fn sort_keys(&self) -> Vec<Item> {
        let mut keys: Vec<(u8, Item)> = self
            .rows
            .iter()
            .filter_map(|(i, _, s)| s.map(|n| (n, *i)))
            .collect();
        keys.sort();
        keys.into_iter().map(|(_, i)| i).collect()
    }
}

/// Run a request over the library, or over `within` (a re-browse) keeping its order when
/// nothing sorts. Ties always fall back to song ID.
pub fn run(
    st: &StationState,
    req: &Request,
    within: Option<&[SongId]>,
) -> Result<Vec<SongId>, String> {
    let ms = req.matchers()?;
    let pool: Vec<&Song> = match within {
        Some(ids) => ids.iter().filter_map(|i| st.library.get(i)).collect(),
        None => st.library.values().collect(),
    };
    let mut out: Vec<&Song> = pool
        .into_iter()
        .filter(|s| ms.iter().all(|m| m.matches(s)))
        .collect();
    let keys = req.sort_keys();
    if !keys.is_empty() {
        out.sort_by(|a, b| {
            let mut o = Ordering::Equal;
            for k in &keys {
                o = value(*k, a).cmp_key().cmp(&value(*k, b).cmp_key());
                if o != Ordering::Equal {
                    break;
                }
            }
            if req.descending {
                o = o.reverse();
            }
            o.then_with(|| a.id.cmp(&b.id))
        });
    }
    Ok(out.into_iter().map(|s| s.id).collect())
}
