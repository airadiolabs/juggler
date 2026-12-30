//! Reports about the library (SPEC section 27): report formats, their text form,
//! the standard formats, and making a report as text.

use std::collections::{BTreeMap, BTreeSet};

use crate::browse::Request;
use crate::ids::{CatCode, LevelKey, SongId};
use crate::library::Song;
use crate::station::StationState;
use crate::time::Date;

pub const FORMATS_MAX: u8 = 100;
pub const NAME_MAX: usize = 60;
pub const WIDTH: usize = 80;
pub const LINES: u8 = 5;
pub const HEADER_LINES: usize = 9;

macro_rules! items {
    ($($v:ident = $code:literal, $abbr:literal, $label:literal, $max:literal, $num:literal;)*) => {
        /// Song data a report can print.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
                 serde::Serialize, serde::Deserialize)]
        pub enum Item { $($v),* }
        impl Item {
            pub const ALL: &'static [Item] = &[$(Item::$v),*];
            pub fn code(self) -> &'static str { match self { $(Item::$v => $code),* } }
            /// Two letters for the mockup.
            pub fn abbr(self) -> &'static str { match self { $(Item::$v => $abbr),* } }
            pub fn label(self) -> &'static str { match self { $(Item::$v => $label),* } }
            /// The longest value; a blank length means this.
            pub fn max(self) -> u16 { match self { $(Item::$v => $max),* } }
            /// Sorted and aligned as a number.
            pub fn numeric(self) -> bool { match self { $(Item::$v => $num),* } }
            pub fn parse(s: &str) -> Option<Item> {
                Item::ALL.iter().copied().find(|i| i.code() == s)
            }
        }
    };
}

items! {
    Id = "id", "ID", "Song ID", 7, false;
    Title = "title", "TI", "Title", 48, false;
    Artist = "artist", "AR", "Artist (both, A/B)", 81, false;
    Artist1 = "artist1", "A1", "Artist 1", 40, false;
    Artist2 = "artist2", "A2", "Artist 2", 40, false;
    Album = "album", "AL", "Album", 37, false;
    Category = "category", "CA", "Category", 1, false;
    CategoryName = "category_name", "CN", "Category name", 20, false;
    Level = "level", "LV", "Level", 1, true;
    Packet = "packet", "PK", "Packet", 4, true;
    Clp = "clp", "CP", "Category, level, packet", 7, false;
    Runtime = "runtime", "RT", "Runtime", 5, true;
    Intro1 = "intro1", "I1", "Intro 1", 3, true;
    Intro2 = "intro2", "I2", "Intro 2", 3, true;
    Intro3 = "intro3", "I3", "Intro 3", 3, true;
    Ending = "ending", "EN", "Ending", 4, false;
    Energy = "energy", "NR", "Energy", 1, true;
    Mood = "mood", "MO", "Mood", 1, true;
    Tempo = "tempo", "TE", "Tempo", 2, false;
    Texture = "texture", "TX", "Texture", 2, false;
    Bpm = "bpm", "BP", "BPM", 3, true;
    SoundCodes = "sound", "SC", "Sound codes", 5, false;
    Roles = "roles", "RO", "Roles", 2, false;
    ArtistGroups = "groups", "GR", "Artist groups", 2, false;
    Opener = "opener", "OP", "Opener", 4, false;
    Era = "era", "ER", "Era", 4, false;
    Type = "type", "TY", "Type", 4, false;
    Pattern = "pattern", "PA", "Pattern", 4, false;
    Media = "media", "ME", "Media", 4, false;
    KeyChord = "key", "KC", "Key/chord", 7, false;
    Content = "content", "CO", "Content (Y)", 1, false;
    Address = "address", "AD", "Address", 24, false;
    PercentBack = "back", "PB", "Percent back", 3, true;
    DaypartGrid = "grid", "DG", "Daypart grid", 3, true;
    DaypartGridName = "grid_name", "DN", "Daypart grid name", 30, false;
    DateAdded = "added", "DA", "Date added", 10, false;
    LastEdited = "edited", "DE", "Last edited", 10, false;
    AltCategory = "alt_category", "XC", "ALTERNATE: category", 1, false;
    AltLevel = "alt_level", "XL", "ALTERNATE: level", 1, true;
    AltGrid = "alt_grid", "XG", "ALTERNATE: grid", 3, true;
    AltGridName = "alt_grid_name", "XN", "ALTERNATE: grid name", 30, false;
    Themes = "themes", "TH", "THEMES: themes", 40, false;
    NoteCount = "notes", "NC", "NOTES: number of song notes", 1, true;
    Note1 = "note1", "N1", "NOTES: note 1", 4, true;
    Note2 = "note2", "N2", "NOTES: note 2", 4, true;
    Note3 = "note3", "N3", "NOTES: note 3", 4, true;
    Note4 = "note4", "N4", "NOTES: note 4", 4, true;
    Note5 = "note5", "N5", "NOTES: note 5", 4, true;
    MoveCount = "moves", "MC", "FUTURE MOVES: number of moves", 1, true;
    Move1Date = "move1_date", "M1", "FUTURE MOVES: date 1", 10, false;
    Move1Plays = "move1_plays", "P1", "FUTURE MOVES: plays 1", 5, true;
    Move1Clp = "move1_clp", "C1", "FUTURE MOVES: C/L/P 1", 7, false;
    Move2Date = "move2_date", "M2", "FUTURE MOVES: date 2", 10, false;
    Move2Plays = "move2_plays", "P2", "FUTURE MOVES: plays 2", 5, true;
    Move2Clp = "move2_clp", "C2", "FUTURE MOVES: C/L/P 2", 7, false;
    Move3Date = "move3_date", "M3", "FUTURE MOVES: date 3", 10, false;
    Move3Plays = "move3_plays", "P3", "FUTURE MOVES: plays 3", 5, true;
    Move3Clp = "move3_clp", "C3", "FUTURE MOVES: C/L/P 3", 7, false;
    Move4Date = "move4_date", "M4", "FUTURE MOVES: date 4", 10, false;
    Move4Plays = "move4_plays", "P4", "FUTURE MOVES: plays 4", 5, true;
    Move4Clp = "move4_clp", "C4", "FUTURE MOVES: C/L/P 4", 7, false;
    Move5Date = "move5_date", "M5", "FUTURE MOVES: date 5", 10, false;
    Move5Plays = "move5_plays", "P5", "FUTURE MOVES: plays 5", 5, true;
    Move5Clp = "move5_clp", "C5", "FUTURE MOVES: C/L/P 5", 7, false;
    PacketTarget = "packet_target", "PT", "PACKET: target plays", 2, true;
    PacketCurrent = "packet_current", "PC", "PACKET: current plays", 2, true;
    TotalPlays = "plays", "TP", "HISTORY: total plays", 6, true;
    Play1Date = "play1_date", "D1", "HISTORY: last play date", 10, false;
    Play1Time = "play1_time", "T1", "HISTORY: last play time", 5, false;
    Play2Date = "play2_date", "D2", "HISTORY: 2 plays ago date", 10, false;
    Play2Time = "play2_time", "T2", "HISTORY: 2 plays ago time", 5, false;
    Play3Date = "play3_date", "D3", "HISTORY: 3 plays ago date", 10, false;
    Play3Time = "play3_time", "T3", "HISTORY: 3 plays ago time", 5, false;
    Play4Date = "play4_date", "D4", "HISTORY: 4 plays ago date", 10, false;
    Play4Time = "play4_time", "T4", "HISTORY: 4 plays ago time", 5, false;
    Play5Date = "play5_date", "D5", "HISTORY: 5 plays ago date", 10, false;
    Play5Time = "play5_time", "T5", "HISTORY: 5 plays ago time", 5, false;
    ExtraArtists = "artists", "XA", "Additional artists", 60, false;
    Composers = "composers", "CM", "Composers", 60, false;
    Publishers = "publishers", "PU", "Publishers", 60, false;
    Arrangers = "arrangers", "AN", "Arrangers", 60, false;
    Licence = "licence", "LI", "Licence", 20, false;
    Label = "label", "LB", "Label", 30, false;
    Record = "record", "RN", "Record number", 20, false;
    Promoter = "promoter", "PR", "Promoter", 30, false;
    Country = "country", "CY", "Country", 20, false;
    ThisWeek = "this_week", "TW", "CHART: this week", 2, true;
    LastWeek = "last_week", "LW", "CHART: last week", 2, true;
    WeeksOn = "weeks_on", "WO", "CHART: weeks on", 2, true;
    WeeksAtPeak = "weeks_at_peak", "WP", "CHART: weeks at peak", 2, true;
    PeakPosition = "peak_position", "PP", "CHART: peak position", 2, true;
    PeakMonth = "peak_month", "PM", "CHART: peak month", 2, true;
    PeakYear = "peak_year", "PY", "CHART: peak year", 4, true;
    YearEndRank = "year_end_rank", "YE", "CHART: year-end rank", 3, true;
    ChartNote = "chart_note", "CN", "CHART: chart note", 5, false;
    Rotation = "rotation", "RO", "CHART: rotation", 6, false;
    ChartDebut = "chart_debut", "DD", "CHART: debut date", 10, false;
    Entered = "entered", "EC", "CATEGORY HISTORY: entered", 10, false;
    CurrentPlays = "current_plays", "CP", "CATEGORY HISTORY: plays since entered", 5, true;
    Prev1Clp = "prev1_clp", "H1", "CATEGORY HISTORY: C/L/P 1 back", 7, false;
    Prev1Entered = "prev1_entered", "E1", "CATEGORY HISTORY: entered 1 back", 10, false;
    Prev1Plays = "prev1_plays", "Q1", "CATEGORY HISTORY: plays 1 back", 5, true;
    Prev2Clp = "prev2_clp", "H2", "CATEGORY HISTORY: C/L/P 2 back", 7, false;
    Prev2Entered = "prev2_entered", "E2", "CATEGORY HISTORY: entered 2 back", 10, false;
    Prev2Plays = "prev2_plays", "Q2", "CATEGORY HISTORY: plays 2 back", 5, true;
    Prev3Clp = "prev3_clp", "H3", "CATEGORY HISTORY: C/L/P 3 back", 7, false;
    Prev3Entered = "prev3_entered", "E3", "CATEGORY HISTORY: entered 3 back", 10, false;
    Prev3Plays = "prev3_plays", "Q3", "CATEGORY HISTORY: plays 3 back", 5, true;
    Prev4Clp = "prev4_clp", "H4", "CATEGORY HISTORY: C/L/P 4 back", 7, false;
    Prev4Entered = "prev4_entered", "E4", "CATEGORY HISTORY: entered 4 back", 10, false;
    Prev4Plays = "prev4_plays", "Q4", "CATEGORY HISTORY: plays 4 back", 5, true;
    TestAgain = "test_again", "TA", "RESEARCH: test again", 10, false;
    ResearchNote = "research_note", "RN", "RESEARCH: note", 60, false;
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

/// An item on the format: where, how long, and whether it sorts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Placed {
    pub item: Item,
    /// 1–5
    pub line: u8,
    /// 1–80
    pub col: u16,
    pub len: u16,
    /// 1–9, each used once.
    pub sort: Option<u8>,
}

/// One report format.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReportFormat {
    pub name: String,
    pub items: Vec<Placed>,
    pub punct: Vec<crate::logformat::Punct>,
    pub header: [String; HEADER_LINES],
    pub filter: Request,
    /// The `!` input's categories and levels.
    pub levels: BTreeSet<LevelKey>,
    pub lines_per_page: u8,
    pub between_songs: u8,
    pub after_header: u8,
    pub page_on: u8,
    pub suppress_on: u8,
    pub group_on: u8,
    pub between_groups: u8,
    pub descending: bool,
}

impl ReportFormat {
    pub fn blank(name: &str) -> ReportFormat {
        ReportFormat {
            name: name.into(),
            items: Vec::new(),
            punct: Vec::new(),
            header: Default::default(),
            filter: Request::default(),
            levels: BTreeSet::new(),
            lines_per_page: 62,
            between_songs: 0,
            after_header: 0,
            page_on: 0,
            suppress_on: 0,
            group_on: 0,
            between_groups: 0,
            descending: false,
        }
    }

    pub fn has_filter(&self) -> bool {
        self.filter.rows.iter().any(|r| !r.1.trim().is_empty())
    }

    /// The item sorting as `n`.
    pub fn sorted(&self, n: u8) -> Option<Item> {
        (n > 0)
            .then(|| {
                self.items
                    .iter()
                    .find(|p| p.sort == Some(n))
                    .map(|p| p.item)
            })
            .flatten()
    }

    /// Items in sort order.
    fn sort_items(&self) -> Vec<Item> {
        let mut v: Vec<(u8, Item)> = self
            .items
            .iter()
            .filter_map(|p| p.sort.map(|s| (s, p.item)))
            .collect();
        v.sort();
        v.into_iter().map(|x| x.1).collect()
    }

    /// Lines of `key=value`; the filter as browse request text after `filter:`.
    pub fn encode(&self) -> String {
        let mut out = format!("name={}\n", self.name);
        for p in &self.items {
            out.push_str(&format!(
                "item={},{},{},{},{}\n",
                p.item.code(),
                p.line,
                p.col,
                p.len,
                p.sort.map(|s| s.to_string()).unwrap_or_default()
            ));
        }
        for p in &self.punct {
            out.push_str(&format!(
                "punct={},{},{},{}\n",
                p.ch as u32, p.line, p.col, p.count
            ));
        }
        for (i, h) in self.header.iter().enumerate() {
            if !h.is_empty() {
                out.push_str(&format!("header{}={h}\n", i + 1));
            }
        }
        if !self.levels.is_empty() {
            let l: Vec<String> = self.levels.iter().map(|k| k.to_string()).collect();
            out.push_str(&format!("levels={}\n", l.join(",")));
        }
        out.push_str(&format!(
            "params={},{},{},{},{},{},{},{}\n",
            self.lines_per_page,
            self.between_songs,
            self.after_header,
            self.page_on,
            self.suppress_on,
            self.group_on,
            self.between_groups,
            if self.descending { "desc" } else { "asc" }
        ));
        for l in self.filter.encode().lines() {
            out.push_str(&format!("filter:{l}\n"));
        }
        out
    }

    pub fn parse(s: &str) -> Result<ReportFormat, String> {
        let mut f = ReportFormat::blank("");
        let mut filter = String::new();
        for line in s.lines() {
            if let Some(l) = line.strip_prefix("filter:") {
                filter.push_str(l);
                filter.push('\n');
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let bad = || format!("report format `{line}`");
            let nums = |v: &str| -> Vec<String> { v.split(',').map(str::to_string).collect() };
            match k {
                "name" => f.name = v.into(),
                "item" => {
                    let p = nums(v);
                    if p.len() != 5 {
                        return Err(bad());
                    }
                    f.items.push(Placed {
                        item: Item::parse(&p[0]).ok_or_else(bad)?,
                        line: p[1].parse().map_err(|_| bad())?,
                        col: p[2].parse().map_err(|_| bad())?,
                        len: p[3].parse().map_err(|_| bad())?,
                        sort: if p[4].is_empty() {
                            None
                        } else {
                            Some(p[4].parse().map_err(|_| bad())?)
                        },
                    });
                }
                "punct" => {
                    let p = nums(v);
                    if p.len() != 4 {
                        return Err(bad());
                    }
                    f.punct.push(crate::logformat::Punct {
                        ch: p[0]
                            .parse::<u32>()
                            .ok()
                            .and_then(char::from_u32)
                            .ok_or_else(bad)?,
                        line: p[1].parse().map_err(|_| bad())?,
                        col: p[2].parse().map_err(|_| bad())?,
                        count: p[3].parse().map_err(|_| bad())?,
                    });
                }
                "levels" => {
                    for k in v.split(',').filter(|x| !x.is_empty()) {
                        let mut c = k.chars();
                        let cat = CatCode::new(c.next().ok_or_else(bad)?)?;
                        let level: u8 = c.as_str().parse().map_err(|_| bad())?;
                        f.levels.insert(LevelKey::new(cat, level));
                    }
                }
                "params" => {
                    let p = nums(v);
                    if p.len() != 8 {
                        return Err(bad());
                    }
                    let n = |i: usize| p[i].parse::<u8>().map_err(|_| bad());
                    f.lines_per_page = n(0)?;
                    f.between_songs = n(1)?;
                    f.after_header = n(2)?;
                    f.page_on = n(3)?;
                    f.suppress_on = n(4)?;
                    f.group_on = n(5)?;
                    f.between_groups = n(6)?;
                    f.descending = p[7] == "desc";
                }
                h if h.starts_with("header") => {
                    let i: usize = h[6..].parse().map_err(|_| bad())?;
                    if (1..=HEADER_LINES).contains(&i) {
                        f.header[i - 1] = v.into();
                    }
                }
                _ => {}
            }
        }
        f.filter = Request::parse(&filter)?;
        Ok(f)
    }

    /// What is wrong with the format, if anything.
    pub fn check(&self) -> Result<(), String> {
        if self.name.chars().count() > NAME_MAX {
            return Err(format!("The name is longer than {NAME_MAX} characters"));
        }
        let mut sorts = BTreeSet::new();
        for p in &self.items {
            if !(1..=LINES).contains(&p.line) {
                return Err(format!("{}: line 1–5", p.item.label()));
            }
            if p.col == 0 || p.col as usize > WIDTH {
                return Err(format!("{}: column 1–80", p.item.label()));
            }
            if p.len == 0 || p.len > p.item.max() {
                return Err(format!("{}: length 1–{}", p.item.label(), p.item.max()));
            }
            if let Some(s) = p.sort
                && (!(1..=9).contains(&s) || !sorts.insert(s))
            {
                return Err(format!(
                    "{}: sort numbers are 1–9, each once",
                    p.item.label()
                ));
            }
        }
        if self.lines_per_page < 10 {
            return Err("At least 10 lines per page".into());
        }
        Ok(())
    }

    /// The mockup: each item's abbreviation repeated over its place.
    pub fn mockup(&self) -> Vec<String> {
        let mut lines = vec![vec![' '; WIDTH]; LINES as usize];
        for p in &self.punct {
            for k in 0..p.count {
                if let Some(c) = lines
                    .get_mut(p.line as usize - 1)
                    .and_then(|l| l.get_mut(p.col as usize - 1 + k as usize))
                {
                    *c = p.ch;
                }
            }
        }
        for p in &self.items {
            let a: Vec<char> = p.item.abbr().chars().collect();
            for k in 0..p.len as usize {
                if let Some(c) = lines
                    .get_mut(p.line as usize - 1)
                    .and_then(|l| l.get_mut(p.col as usize - 1 + k))
                {
                    *c = a[k % 2];
                }
            }
        }
        lines
            .into_iter()
            .map(|l| l.into_iter().collect::<String>().trim_end().to_string())
            .collect()
    }
}

/// Which songs a report covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    Category(CatCode),
    /// The format's saved categories and levels (`!`).
    Selected,
    All,
    List(Vec<SongId>),
}

/// Plays per song, oldest first: (date, seconds into the day). Q-127: the plays in the log the
/// station keeps, up to the day the report is made.
type Plays = BTreeMap<SongId, Vec<(Date, i64)>>;

fn plays(st: &StationState, today: Date) -> Plays {
    let tl = crate::rules::context::Timeline::new(st);
    let mut out: Plays = BTreeMap::new();
    for (at, h) in st.log.range(..=crate::time::DateHour::new(today, 23)) {
        for (i, e) in h.entries.iter().enumerate() {
            if let Some((id, _)) = e.song {
                let t = tl.time((*at, i as u8)).0
                    - crate::rules::context::hour_start(crate::time::DateHour::new(at.date, 0));
                out.entry(id).or_default().push((at.date, t));
            }
        }
    }
    out
}

fn date_text(d: Option<Date>) -> String {
    d.map(|d| d.to_string()).unwrap_or_default()
}

fn opt(v: &Option<String>) -> String {
    v.clone().unwrap_or_default()
}

/// A count, blank when none.
fn count(n: usize) -> String {
    if n == 0 { String::new() } else { n.to_string() }
}

fn num<T: ToString>(v: Option<T>) -> String {
    v.map(|x| x.to_string()).unwrap_or_default()
}

/// One item's text for one song. Multi-valued items give all their values joined; see
/// [`values`] for the split used when they sort first.
fn value(st: &StationState, s: &Song, item: Item, plays: &Plays) -> String {
    let mv = |n: usize| s.future_moves.get(n);
    let play = |n: usize| plays.get(&s.id).and_then(|v| v.iter().rev().nth(n));
    let hm = |t: i64| format!("{:02}:{:02}", t / 3600, (t % 3600) / 60);
    let clp = |c: CatCode, l: u8, p: Option<u16>| {
        format!("{c}{l}{}", p.map(|p| format!("{p:>4}")).unwrap_or_default())
    };
    match item {
        Item::Id => s.id.to_string(),
        Item::Title => s.title.clone(),
        Item::Artist => match &s.artist2 {
            Some(a2) => format!("{}/{a2}", s.artist1),
            None => s.artist1.clone(),
        },
        Item::Artist1 => s.artist1.clone(),
        Item::Artist2 => opt(&s.artist2),
        Item::Album => opt(&s.album),
        Item::Category => s.category.to_string(),
        Item::CategoryName => st
            .policy
            .categories
            .get(&s.category)
            .map(|c| c.name.clone())
            .unwrap_or_default(),
        Item::Level => s.level.to_string(),
        Item::Packet => num(s.packet),
        Item::Clp => clp(s.category, s.level, s.packet),
        Item::Runtime => s.runtime.to_string(),
        Item::Intro1 => num(s.intros[0]),
        Item::Intro2 => num(s.intros[1]),
        Item::Intro3 => num(s.intros[2]),
        Item::Ending => opt(&s.ending),
        Item::Energy => num(s.energy),
        Item::Mood => num(s.mood),
        Item::Tempo => opt(&s.tempo),
        Item::Texture => opt(&s.texture),
        Item::Bpm => num(s.bpm),
        Item::SoundCodes => s.sound_codes.clone(),
        Item::Roles => s.roles.clone(),
        Item::ArtistGroups => s.artist_groups.clone(),
        Item::Opener => opt(&s.opener),
        Item::Era => opt(&s.era),
        Item::Type => opt(&s.kind),
        Item::Pattern => opt(&s.pattern),
        Item::Media => opt(&s.media),
        Item::KeyChord => s.key_chord.map(|k| k.to_string()).unwrap_or_default(),
        Item::Content => if s.content { "Y" } else { "" }.into(),
        Item::Address => opt(&s.address),
        Item::ThisWeek => s.chart.get(0),
        Item::LastWeek => s.chart.get(1),
        Item::WeeksOn => s.chart.get(2),
        Item::WeeksAtPeak => s.chart.get(3),
        Item::PeakPosition => s.chart.get(4),
        Item::PeakMonth => s.chart.get(5),
        Item::PeakYear => s.chart.get(6),
        Item::YearEndRank => s.chart.get(7),
        Item::ChartNote => s.chart.get(8),
        Item::Rotation => s.chart.get(9),
        Item::ChartDebut => s.chart.get(10),
        Item::Entered => date_text(s.entered),
        Item::CurrentPlays => {
            let since = s.entered.or(s.date_added);
            plays
                .get(&s.id)
                .map(|v| {
                    v.iter()
                        .filter(|p| since.is_none_or(|d| p.0 >= d))
                        .count()
                        .to_string()
                })
                .unwrap_or_default()
        }
        Item::Prev1Clp => s
            .history
            .first()
            .map(|a| clp(a.cat, a.level, a.packet))
            .unwrap_or_default(),
        Item::Prev1Entered => date_text(s.history.first().and_then(|a| a.entered)),
        Item::Prev1Plays => s
            .history
            .first()
            .map(|a| a.plays.to_string())
            .unwrap_or_default(),
        Item::Prev2Clp => s
            .history
            .get(1)
            .map(|a| clp(a.cat, a.level, a.packet))
            .unwrap_or_default(),
        Item::Prev2Entered => date_text(s.history.get(1).and_then(|a| a.entered)),
        Item::Prev2Plays => s
            .history
            .get(1)
            .map(|a| a.plays.to_string())
            .unwrap_or_default(),
        Item::Prev3Clp => s
            .history
            .get(2)
            .map(|a| clp(a.cat, a.level, a.packet))
            .unwrap_or_default(),
        Item::Prev3Entered => date_text(s.history.get(2).and_then(|a| a.entered)),
        Item::Prev3Plays => s
            .history
            .get(2)
            .map(|a| a.plays.to_string())
            .unwrap_or_default(),
        Item::Prev4Clp => s
            .history
            .get(3)
            .map(|a| clp(a.cat, a.level, a.packet))
            .unwrap_or_default(),
        Item::Prev4Entered => date_text(s.history.get(3).and_then(|a| a.entered)),
        Item::Prev4Plays => s
            .history
            .get(3)
            .map(|a| a.plays.to_string())
            .unwrap_or_default(),
        Item::TestAgain => date_text(s.research.test_again),
        Item::ResearchNote => s.research.note.clone(),
        Item::ExtraArtists
        | Item::Composers
        | Item::Publishers
        | Item::Arrangers
        | Item::Licence
        | Item::Label
        | Item::Record
        | Item::Promoter
        | Item::Country => s.extra.get(item.extra().unwrap_or_default()).to_string(),
        Item::PercentBack => s.percent_back.to_string(),
        Item::DaypartGrid => num(s.daypart_grid),
        Item::DaypartGridName => s
            .daypart_grid
            .and_then(|g| st.daypart_grids.get(&g))
            .map(|g| g.name.clone())
            .unwrap_or_default(),
        Item::DateAdded => date_text(s.date_added),
        Item::LastEdited => date_text(s.last_edited),
        Item::AltCategory => s.alternate.map(|a| a.cat.to_string()).unwrap_or_default(),
        Item::AltLevel => s.alternate.map(|a| a.level.to_string()).unwrap_or_default(),
        Item::AltGrid => s.alternate.map(|a| a.grid.to_string()).unwrap_or_default(),
        Item::AltGridName => s
            .alternate
            .and_then(|a| st.daypart_grids.get(&a.grid))
            .map(|g| g.name.clone())
            .unwrap_or_default(),
        Item::Themes => s
            .themes
            .iter()
            .map(|t| t.to_string())
            .collect::<Vec<_>>()
            .join(","),
        Item::NoteCount => count(s.notes.len()),
        Item::Note1 => num(s.notes.first()),
        Item::Note2 => num(s.notes.get(1)),
        Item::Note3 => num(s.notes.get(2)),
        Item::Note4 => num(s.notes.get(3)),
        Item::Note5 => num(s.notes.get(4)),
        Item::MoveCount => count(s.future_moves.len()),
        Item::Move1Date => date_text(mv(0).and_then(|m| m.date)),
        Item::Move2Date => date_text(mv(1).and_then(|m| m.date)),
        Item::Move3Date => date_text(mv(2).and_then(|m| m.date)),
        Item::Move4Date => date_text(mv(3).and_then(|m| m.date)),
        Item::Move5Date => date_text(mv(4).and_then(|m| m.date)),
        Item::Move1Plays => num(mv(0).and_then(|m| m.plays)),
        Item::Move2Plays => num(mv(1).and_then(|m| m.plays)),
        Item::Move3Plays => num(mv(2).and_then(|m| m.plays)),
        Item::Move4Plays => num(mv(3).and_then(|m| m.plays)),
        Item::Move5Plays => num(mv(4).and_then(|m| m.plays)),
        Item::Move1Clp => mv(0)
            .map(|m| clp(m.cat, m.level, m.packet))
            .unwrap_or_default(),
        Item::Move2Clp => mv(1)
            .map(|m| clp(m.cat, m.level, m.packet))
            .unwrap_or_default(),
        Item::Move3Clp => mv(2)
            .map(|m| clp(m.cat, m.level, m.packet))
            .unwrap_or_default(),
        Item::Move4Clp => mv(3)
            .map(|m| clp(m.cat, m.level, m.packet))
            .unwrap_or_default(),
        Item::Move5Clp => mv(4)
            .map(|m| clp(m.cat, m.level, m.packet))
            .unwrap_or_default(),
        Item::PacketTarget => s
            .packet
            .map(|_| s.packet_target.to_string())
            .unwrap_or_default(),
        Item::PacketCurrent => st
            .packet_plays
            .get(&s.id)
            .map(|n| n.to_string())
            .unwrap_or_default(),
        Item::TotalPlays => plays
            .get(&s.id)
            .map(|v| v.len().to_string())
            .unwrap_or_default(),
        Item::Play1Date => date_text(play(0).map(|p| p.0)),
        Item::Play2Date => date_text(play(1).map(|p| p.0)),
        Item::Play3Date => date_text(play(2).map(|p| p.0)),
        Item::Play4Date => date_text(play(3).map(|p| p.0)),
        Item::Play5Date => date_text(play(4).map(|p| p.0)),
        Item::Play1Time => play(0).map(|p| hm(p.1)).unwrap_or_default(),
        Item::Play2Time => play(1).map(|p| hm(p.1)).unwrap_or_default(),
        Item::Play3Time => play(2).map(|p| hm(p.1)).unwrap_or_default(),
        Item::Play4Time => play(3).map(|p| hm(p.1)).unwrap_or_default(),
        Item::Play5Time => play(4).map(|p| hm(p.1)).unwrap_or_default(),
    }
}

/// An item's values when it sorts first: a row per value for the items that hold several
/// (SPEC section 27).
fn values(st: &StationState, s: &Song, item: Item, plays: &Plays) -> Vec<String> {
    match item {
        Item::Artist => match &s.artist2 {
            Some(a2) => vec![format!("{}/{a2}", s.artist1), format!("{a2}/{}", s.artist1)],
            None => vec![s.artist1.clone()],
        },
        Item::SoundCodes => s.sound_codes.chars().map(String::from).collect(),
        Item::ArtistGroups => s.artist_groups.chars().map(String::from).collect(),
        Item::Themes => s.themes.iter().map(|t| t.to_string()).collect(),
        _ => vec![value(st, s, item, plays)],
    }
}

/// The songs an input names, before the filter.
pub fn input_songs(st: &StationState, fmt: &ReportFormat, input: &Input) -> Vec<SongId> {
    match input {
        // A song whose alternate is the category belongs too.
        Input::Category(c) => st
            .library
            .values()
            .filter(|s| s.category == *c || s.alternate.is_some_and(|a| a.cat == *c))
            .map(|s| s.id)
            .collect(),
        Input::Selected => st
            .library
            .values()
            .filter(|s| fmt.levels.contains(&s.key()))
            .map(|s| s.id)
            .collect(),
        Input::All => st.library.keys().copied().collect(),
        Input::List(v) => v
            .iter()
            .copied()
            .filter(|id| st.library.contains_key(id))
            .collect(),
    }
}

/// A report row: the song, and its values for each item (the sort-1 item possibly split).
struct Row<'a> {
    song: &'a Song,
    vals: BTreeMap<Item, String>,
}

fn compare(a: &str, b: &str, numeric: bool) -> std::cmp::Ordering {
    if numeric {
        let n = |s: &str| -> f64 {
            s.trim()
                .replace(':', ".")
                .parse::<f64>()
                .unwrap_or(f64::MAX)
        };
        // Runtimes compare as m:ss by their seconds.
        let secs = |s: &str| -> Option<i64> {
            let (m, ss) = s.trim().split_once(':')?;
            Some(m.parse::<i64>().ok()? * 60 + ss.parse::<i64>().ok()?)
        };
        match (secs(a), secs(b)) {
            (Some(x), Some(y)) => x.cmp(&y),
            _ => n(a).partial_cmp(&n(b)).unwrap_or(std::cmp::Ordering::Equal),
        }
    } else {
        a.to_lowercase().cmp(&b.to_lowercase())
    }
}

/// The header lines with their variables filled in.
fn header(st: &StationState, fmt: &ReportFormat, today: Date, page: usize) -> Vec<String> {
    let (_, m, d) = today.ymd();
    let y = today.ymd().0 % 100;
    let fill = |text: &str| -> String {
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::new();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '@'
                && let Some(&c) = chars.get(i + 1)
                && matches!(c, 'M' | 'D' | 'Y' | 'P' | 'K' | 'S')
            {
                let run = chars[i + 1..].iter().take_while(|x| **x == c).count();
                // Dates print two digits; the rest as many as the letters.
                let width = if matches!(c, 'M' | 'D' | 'Y') { 2 } else { run };
                let v = match c {
                    'M' => format!("{m:02}"),
                    'D' => format!("{d:02}"),
                    'Y' => format!("{y:02}"),
                    'P' => format!("{page:>width$}"),
                    'K' => format!("{:<width$}", st.info.call_letters),
                    _ => format!("{:<width$}", st.info.slogan),
                };
                out.extend(v.chars().take(width));
                i += run + 1;
                continue;
            }
            out.push(chars[i]);
            i += 1;
        }
        out.trim_end().to_string()
    };
    // Unused upper lines print nothing.
    let used = |l: &&String| !l.is_empty();
    match (
        fmt.header.iter().position(|l| used(&l)),
        fmt.header.iter().rposition(|l| used(&l)),
    ) {
        (Some(f), Some(l)) => fmt.header[f..=l].iter().map(|l| fill(l)).collect(),
        _ => Vec::new(),
    }
}

/// One song's printed lines; a line whose items are all empty is left out. Line 1 is
/// left out too when `skip_first` (a grouped report's same group).
fn song_lines(fmt: &ReportFormat, row: &Row, skip_first: bool) -> Vec<String> {
    let mut out = Vec::new();
    for line in 1..=LINES {
        if skip_first && line == 1 {
            continue;
        }
        let on: Vec<&Placed> = fmt.items.iter().filter(|p| p.line == line).collect();
        if on.is_empty() || on.iter().all(|p| row.vals[&p.item].is_empty()) {
            continue;
        }
        let mut buf = vec![' '; WIDTH];
        for p in fmt.punct.iter().filter(|p| p.line == line) {
            for k in 0..p.count as usize {
                if let Some(c) = buf.get_mut(p.col as usize - 1 + k) {
                    *c = p.ch;
                }
            }
        }
        for p in on {
            let v: Vec<char> = row.vals[&p.item].chars().take(p.len as usize).collect();
            let start = p.col as usize - 1
                + if p.item.numeric() {
                    p.len as usize - v.len()
                } else {
                    0
                };
            for (k, c) in v.into_iter().enumerate() {
                if let Some(cell) = buf.get_mut(start + k) {
                    *cell = c;
                }
            }
        }
        out.push(buf.into_iter().collect::<String>().trim_end().to_string());
    }
    out
}

/// Make a report as text. `songs` are the input's songs; the filter
/// applies here.
pub fn render(st: &StationState, fmt: &ReportFormat, input: &Input, today: Date) -> String {
    let mut songs = input_songs(st, fmt, input);
    // A category input, or `!`, overrides the filter's category and level.
    if fmt.has_filter() {
        let mut req = fmt.filter.clone();
        if matches!(input, Input::Category(_) | Input::Selected) {
            req.rows.retain(|r| {
                !matches!(
                    r.0,
                    crate::browse::Item::Category | crate::browse::Item::Level
                )
            });
        }
        if req.rows.iter().any(|r| !r.1.trim().is_empty()) {
            songs = crate::browse::run(st, &req, Some(&songs)).unwrap_or_default();
        }
    }
    // History is read only when a format prints or sorts on it (rule 2).
    let history = fmt.items.iter().any(|p| {
        matches!(
            p.item,
            Item::TotalPlays
                | Item::CurrentPlays
                | Item::Play1Date
                | Item::Play1Time
                | Item::Play2Date
                | Item::Play2Time
                | Item::Play3Date
                | Item::Play3Time
                | Item::Play4Date
                | Item::Play4Time
                | Item::Play5Date
                | Item::Play5Time
        )
    });
    let plays = if history {
        plays(st, today)
    } else {
        Plays::new()
    };
    let sorts = fmt.sort_items();
    let first = sorts.first().copied();
    let mut rows: Vec<Row> = Vec::new();
    for id in &songs {
        let s = &st.library[id];
        let mut base: BTreeMap<Item, String> = BTreeMap::new();
        for p in &fmt.items {
            base.insert(p.item, value(st, s, p.item, &plays));
        }
        for f in &sorts {
            base.entry(*f).or_insert_with(|| value(st, s, *f, &plays));
        }
        let split = first.map(|f| values(st, s, f, &plays)).unwrap_or_default();
        if split.len() > 1 {
            for v in split {
                let mut vals = base.clone();
                vals.insert(first.unwrap(), v);
                rows.push(Row { song: s, vals });
            }
        } else {
            rows.push(Row {
                song: s,
                vals: base,
            });
        }
    }
    if let Some(item) = fmt.sorted(fmt.suppress_on) {
        rows.retain(|r| !r.vals[&item].is_empty());
    }
    rows.sort_by(|a, b| {
        for it in &sorts {
            let o = compare(&a.vals[it], &b.vals[it], it.numeric());
            if o != std::cmp::Ordering::Equal {
                return if fmt.descending { o.reverse() } else { o };
            }
        }
        a.song.id.cmp(&b.song.id)
    });
    let page_item = fmt.sorted(fmt.page_on);
    let group_item = fmt.sorted(fmt.group_on);
    let mut out: Vec<String> = Vec::new();
    let mut page = 0usize;
    let mut on_page = usize::MAX;
    let per_page = fmt.lines_per_page.max(10) as usize;
    let new_page = |out: &mut Vec<String>, on_page: &mut usize, page: &mut usize| {
        if *page > 0 {
            out.push("\u{c}".into());
        }
        *page += 1;
        let h = header(st, fmt, today, *page);
        *on_page = h.len() + fmt.after_header as usize;
        out.extend(h);
        out.extend(std::iter::repeat_n(
            String::new(),
            fmt.after_header as usize,
        ));
    };
    let mut sub = 0usize;
    let total = rows.len();
    for (k, row) in rows.iter().enumerate() {
        let prev = k.checked_sub(1).map(|j| &rows[j]);
        let new_section =
            page_item.is_some_and(|it| prev.is_none_or(|p| p.vals[&it] != row.vals[&it]));
        let new_group =
            group_item.is_some_and(|it| prev.is_none_or(|p| p.vals[&it] != row.vals[&it]));
        if new_section && prev.is_some() {
            out.push(format!("  Sub Total: {sub}"));
            sub = 0;
            on_page = usize::MAX;
        }
        let skip_first = group_item.is_some() && !new_group;
        let lines = song_lines(fmt, row, skip_first);
        let mut gap = if k > 0 { fmt.between_songs as usize } else { 0 };
        if new_group && k > 0 && !new_section {
            gap = gap.max(fmt.between_groups as usize);
        }
        if on_page == usize::MAX || on_page + gap + lines.len() > per_page {
            new_page(&mut out, &mut on_page, &mut page);
            gap = 0;
        }
        // A group continued on a new page repeats its first line.
        let lines = if skip_first && on_page == out_header_len(st, fmt, today, page) {
            song_lines(fmt, row, false)
        } else {
            lines
        };
        out.extend(std::iter::repeat_n(String::new(), gap));
        on_page += gap + lines.len();
        out.extend(lines);
        sub += 1;
    }
    if page_item.is_some() && total > 0 {
        out.push(format!("  Sub Total: {sub}"));
    }
    if page == 0 {
        new_page(&mut out, &mut on_page, &mut page);
    }
    out.push(format!("Grand Total: {total}"));
    let mut text = out.join("\n");
    text.push('\n');
    text
}

fn out_header_len(st: &StationState, fmt: &ReportFormat, today: Date, page: usize) -> usize {
    header(st, fmt, today, page).len() + fmt.after_header as usize
}

/// A heading line naming each item over its place; numbers' names end where they do.
fn heading(items: &[Placed]) -> String {
    use Item::*;
    let mut buf = vec![' '; WIDTH];
    for p in items {
        let name = match p.item {
            Category | AltCategory => "C",
            Level | AltLevel => "L",
            Packet => "Pack",
            Id => "ID",
            Title => "Title",
            Artist | Artist1 => "Artists",
            Album => "Album",
            Mood => "M",
            Tempo => "Te",
            Texture => "Tx",
            SoundCodes => "SC",
            Runtime => "Time",
            PacketTarget | TotalPlays => "Plays",
            AltGridName => "Alternate grid",
            ArtistGroups => "AG",
            Roles => "Ro",
            Opener => "O",
            Type => "T",
            Clp => "CL Pack",
            DaypartGrid => "Grid",
            DaypartGridName => "",
            Ending => "End",
            Entered => "Entered",
            CurrentPlays => "Plays",
            ThisWeek => "TW",
            LastWeek => "LW",
            Label => "Label",
            Prev1Clp | Prev1Entered | Prev1Plays | Prev2Clp | Prev2Entered | Prev2Plays
            | Prev3Clp | Prev3Entered | Prev3Plays | Prev4Clp | Prev4Entered | Prev4Plays => "",
            other => other.abbr(),
        };
        let n = name.chars().count();
        let len = p.len as usize;
        let start = p.col as usize - 1
            + if p.item.numeric() && n < len {
                len - n
            } else {
                0
            };
        for (k, c) in name.chars().enumerate() {
            if let Some(cell) = buf.get_mut(start + k) {
                *cell = c;
            }
        }
    }
    buf.into_iter().collect::<String>().trim_end().to_string()
}

/// The standard formats (Q-128), numbered from 1.
pub fn standard() -> Vec<ReportFormat> {
    let p = |item, line, col, len, sort| Placed {
        item,
        line,
        col,
        len,
        sort,
    };
    let mut out = Vec::new();
    let date =
        "@M/@D/@Y                               @KKKKKKK                           Page: @PP";
    let mk = |name: &str, title: &str, items: Vec<Placed>| {
        let mut f = ReportFormat::blank(name);
        f.header[6] = date.into();
        f.header[7] = format!("{:^80}", title).trim_end().to_string();
        f.header[8] = heading(&items);
        f.items = items;
        f
    };
    use Item::*;
    // Directory by Category: a page per level, with sub totals.
    let mut f = mk(
        "Directory by Category",
        "D i r e c t o r y   b y   C a t e g o r y",
        vec![
            p(Category, 1, 1, 1, Some(1)),
            p(Level, 1, 2, 1, Some(2)),
            p(Packet, 1, 4, 4, Some(3)),
            p(Id, 1, 9, 7, None),
            p(Title, 1, 17, 24, Some(5)),
            p(Artist, 1, 42, 25, Some(4)),
            p(Mood, 1, 68, 1, None),
            p(Tempo, 1, 70, 2, None),
            p(SoundCodes, 1, 73, 2, None),
            p(Runtime, 1, 76, 5, None),
        ],
    );
    f.page_on = 2;
    out.push(f);
    // Directory by Category Packeting: packeted songs only.
    let mut f = mk(
        "Directory by Category Packeting",
        "D i r e c t o r y   b y   C a t e g o r y   P a c k e t i n g",
        vec![
            p(Category, 1, 1, 1, Some(1)),
            p(Level, 1, 2, 1, Some(2)),
            p(Packet, 1, 4, 4, Some(3)),
            p(Id, 1, 9, 7, None),
            p(Title, 1, 17, 24, Some(4)),
            p(Artist, 1, 42, 25, Some(5)),
            p(PacketTarget, 1, 69, 2, None),
            p(Runtime, 1, 76, 5, None),
        ],
    );
    f.page_on = 2;
    f.suppress_on = 3;
    out.push(f);
    // Directory by Category/Alternate Category.
    let mut f = mk(
        "Directory by Category/Alternate Category",
        "C a t e g o r y  /  A l t e r n a t e   C a t e g o r y",
        vec![
            p(Category, 1, 1, 1, Some(1)),
            p(Level, 1, 2, 1, Some(2)),
            p(AltGridName, 1, 4, 15, Some(5)),
            p(AltCategory, 1, 20, 1, Some(3)),
            p(AltLevel, 1, 21, 1, Some(4)),
            p(Id, 1, 23, 7, None),
            p(Artist, 1, 31, 20, Some(6)),
            p(Title, 1, 52, 20, Some(7)),
            p(Runtime, 1, 76, 5, None),
        ],
    );
    f.page_on = 1;
    out.push(f);
    // Directory by Artists, brief: grouped under each artist, a duet under both.
    let mut f = mk(
        "Directory by Artists (Brief)",
        "D i r e c t o r y   b y   A r t i s t s",
        vec![
            p(Artist, 1, 1, 40, Some(1)),
            p(Id, 2, 25, 7, None),
            p(Clp, 2, 33, 7, None),
            p(Title, 2, 42, 24, Some(2)),
            p(ArtistGroups, 2, 67, 2, None),
        ],
    );
    f.group_on = 1;
    out.push(f);
    // Directory by Artists, detailed.
    let mut f = mk(
        "Directory by Artists (Detailed)",
        "D i r e c t o r y   b y   A r t i s t s",
        vec![
            p(Artist, 1, 1, 40, Some(1)),
            p(Title, 2, 10, 24, Some(2)),
            p(Id, 2, 35, 7, None),
            p(Clp, 2, 43, 7, None),
            p(ArtistGroups, 2, 51, 2, None),
            p(Roles, 2, 54, 2, None),
            p(Mood, 2, 57, 1, None),
            p(Tempo, 2, 59, 2, None),
            p(Texture, 2, 62, 2, None),
            p(SoundCodes, 2, 65, 5, None),
            p(Opener, 2, 71, 1, None),
            p(Type, 2, 73, 1, None),
            p(Runtime, 2, 75, 5, None),
        ],
    );
    f.group_on = 1;
    out.push(f);
    // Directory by Artist Group: songs without one left out, a song under each code.
    let mut f = mk(
        "Directory by Artist Group",
        "D i r e c t o r y   b y   A r t i s t   G r o u p",
        vec![
            p(ArtistGroups, 1, 1, 2, Some(1)),
            p(Id, 2, 16, 7, None),
            p(Artist, 2, 24, 24, Some(2)),
            p(Title, 2, 49, 24, Some(3)),
            p(Clp, 2, 74, 7, Some(4)),
        ],
    );
    f.group_on = 1;
    f.suppress_on = 1;
    out.push(f);
    // Directory by Title.
    out.push(mk(
        "Directory by Title",
        "D i r e c t o r y   b y   T i t l e",
        vec![
            p(Title, 1, 1, 28, Some(1)),
            p(Artist, 1, 30, 26, Some(2)),
            p(Id, 1, 57, 7, None),
            p(Clp, 1, 65, 7, Some(4)),
            p(Runtime, 1, 76, 5, Some(3)),
        ],
    ));
    // Directory by Album Title: songs without an album left out.
    let mut f = mk(
        "Directory by Album Title",
        "D i r e c t o r y   b y   A l b u m   T i t l e",
        vec![
            p(Album, 1, 1, 37, Some(1)),
            p(Id, 2, 39, 7, None),
            p(Title, 2, 47, 24, Some(2)),
            p(Artist1, 2, 72, 9, None),
        ],
    );
    f.group_on = 1;
    f.suppress_on = 1;
    out.push(f);
    // Directory by ID.
    out.push(mk(
        "Directory by ID",
        "D i r e c t o r y   b y   I D",
        vec![
            p(Id, 1, 1, 7, Some(1)),
            p(Clp, 1, 9, 7, None),
            p(Title, 1, 18, 30, None),
            p(Artist, 1, 49, 26, None),
            p(Runtime, 1, 76, 5, None),
        ],
    ));
    // Directory by Sound Code: songs without one left out, a song under each code.
    let mut f = mk(
        "Directory by Sound Code",
        "D i r e c t o r y   b y   S o u n d   C o d e",
        vec![
            p(SoundCodes, 1, 1, 1, Some(1)),
            p(Id, 2, 13, 7, None),
            p(Artist, 2, 21, 24, Some(2)),
            p(Title, 2, 46, 24, Some(3)),
            p(Clp, 2, 71, 7, None),
        ],
    );
    f.group_on = 1;
    f.suppress_on = 1;
    out.push(f);
    // Directory by Mood: a page per mood.
    let mut f = mk(
        "Directory by Mood",
        "D i r e c t o r y   b y   M o o d",
        vec![
            p(Mood, 1, 1, 1, Some(1)),
            p(Clp, 1, 6, 7, None),
            p(Id, 1, 15, 7, None),
            p(Artist, 1, 23, 24, Some(2)),
            p(Title, 1, 48, 30, Some(3)),
        ],
    );
    f.page_on = 1;
    f.suppress_on = 1;
    out.push(f);
    // Directory by Dayparting: songs without a restriction left out.
    let mut f = mk(
        "Directory by Dayparting",
        "D i r e c t o r y   b y   D a y p a r t i n g",
        vec![
            p(DaypartGrid, 1, 1, 3, Some(1)),
            p(DaypartGridName, 1, 5, 25, None),
            p(Title, 2, 32, 24, Some(2)),
            p(Artist, 2, 57, 15, Some(3)),
            p(Clp, 2, 73, 7, None),
        ],
    );
    f.group_on = 1;
    f.suppress_on = 1;
    out.push(f);
    // Directory by Run Time.
    out.push(mk(
        "Directory by Run Time",
        "D i r e c t o r y   b y   R u n   T i m e",
        vec![
            p(Runtime, 1, 1, 5, Some(1)),
            p(Title, 1, 7, 24, None),
            p(Artist, 1, 32, 24, None),
            p(Intro2, 1, 57, 3, None),
            p(Intro3, 1, 61, 3, None),
            p(Ending, 1, 65, 4, None),
            p(Id, 1, 70, 7, Some(2)),
        ],
    ));
    // Directory by Total Plays: songs never scheduled left out, most played first.
    let mut f = mk(
        "Directory by Total Plays",
        "D i r e c t o r y   b y   T o t a l   P l a y s",
        vec![
            p(TotalPlays, 1, 1, 6, Some(1)),
            p(Clp, 1, 8, 7, None),
            p(Id, 1, 17, 7, None),
            p(Artist, 1, 25, 24, Some(2)),
            p(Title, 1, 50, 30, Some(3)),
        ],
    );
    f.suppress_on = 1;
    f.descending = true;
    out.push(f);
    // Category Change Report: the current assignment, then up to four earlier ones.
    let mut items = vec![
        p(Category, 1, 1, 1, Some(1)),
        p(Level, 1, 2, 1, Some(2)),
        p(Id, 1, 4, 7, None),
        p(Artist, 1, 12, 22, Some(3)),
        p(Title, 1, 35, 22, Some(4)),
        p(Clp, 1, 58, 7, None),
        p(Entered, 1, 66, 10, None),
        p(CurrentPlays, 1, 76, 5, None),
    ];
    for (k, (c, e, n)) in [
        (Prev1Clp, Prev1Entered, Prev1Plays),
        (Prev2Clp, Prev2Entered, Prev2Plays),
        (Prev3Clp, Prev3Entered, Prev3Plays),
        (Prev4Clp, Prev4Entered, Prev4Plays),
    ]
    .into_iter()
    .enumerate()
    {
        let line = k as u8 + 2;
        items.push(p(c, line, 58, 7, None));
        items.push(p(e, line, 66, 10, None));
        items.push(p(n, line, 76, 5, None));
    }
    let mut f = mk(
        "Category Change Report",
        "C a t e g o r y   C h a n g e   R e p o r t",
        items,
    );
    f.page_on = 1;
    out.push(f);
    // Playlist: songs with a This Week position, in chart order.
    let mut f = mk(
        "Playlist",
        "P l a y l i s t",
        vec![
            p(ThisWeek, 1, 3, 2, Some(1)),
            p(LastWeek, 1, 8, 2, None),
            p(Title, 1, 12, 26, None),
            p(Artist, 1, 39, 25, None),
            p(Label, 1, 65, 16, None),
        ],
    );
    f.header[6] = format!("{:^80}", "@KKKKKKK Playlist")
        .trim_end()
        .to_string();
    f.header[7] = format!("{:^80}", "@M/@D/@Y").trim_end().to_string();
    f.suppress_on = 1;
    out.push(f);
    out
}

/// Standard formats added after milestone 4d, by name: a station that had the first fourteen
/// gets these on its first free rows from 15 (Q-128).
pub const STANDARD_LATER: [&str; 2] = ["Category Change Report", "Playlist"];
