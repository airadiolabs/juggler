//! Log formats (SPEC section 18): the work sheet and formats 1–3, each a song
//! design, a breaknote design, punctuation, a header and footer and layout parameters; the
//! format assignment grid; automation file names.

use crate::analysis::Range;
use crate::clock::ClockPos;
use crate::log::Placed;
use crate::logrows::{self, Row};
use crate::report::{format_date, get_setting, setting};
use crate::rules::context::Timeline;
use crate::station::StationState;
use crate::time::{Date, Runtime};

/// The widest line a format draws (Q-94).
pub const WIDTH: usize = 250;
pub const LINES: u8 = 5;
pub const PUNCT_MAX: usize = 50;

macro_rules! items {
    ($name:ident { $($v:ident = $code:literal, $abbr:literal, $label:literal, $num:literal;)* }) => {
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
        )]
        pub enum $name { $($v),* }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$v),*];
            pub fn code(self) -> &'static str { match self { $($name::$v => $code),* } }
            /// Two letters shown in the design mockup.
            pub fn abbr(self) -> &'static str { match self { $($name::$v => $abbr),* } }
            pub fn label(self) -> &'static str { match self { $($name::$v => $label),* } }
            /// Numbers and times right-align in their width.
            pub fn numeric(self) -> bool { match self { $($name::$v => $num),* } }
            pub fn parse(s: &str) -> Option<$name> {
                $name::ALL.iter().copied().find(|i| i.code() == s)
            }
        }
    };
}

items!(SongItem {
    Id = "id", "ID", "Song ID", false;
    AutomationId = "automation_id", "AU", "Automation ID (address, else ID)", false;
    Address = "address", "AD", "Address", false;
    Title = "title", "TI", "Title", false;
    Artist1 = "artist1", "A1", "Artist 1", false;
    Artist2 = "artist2", "A2", "Artist 2", false;
    Album = "album", "AL", "Album", false;
    Category = "category", "CA", "Category", false;
    Level = "level", "LV", "Level", true;
    Packet = "packet", "PK", "Packet", true;
    Runtime = "runtime", "RT", "Runtime", true;
    Intro1 = "intro1", "I1", "Intro 1", true;
    Intro2 = "intro2", "I2", "Intro 2", true;
    Intro3 = "intro3", "I3", "Intro 3", true;
    Ending = "ending", "EN", "Ending", false;
    Energy = "energy", "NR", "Energy", true;
    Mood = "mood", "MO", "Mood", true;
    Tempo = "tempo", "TM", "Tempo", false;
    Texture = "texture", "TX", "Texture", false;
    Bpm = "bpm", "BP", "BPM", true;
    SoundCodes = "sound", "SC", "Sound codes", false;
    Roles = "roles", "RO", "Roles", false;
    ArtistGroups = "groups", "GR", "Artist groups", false;
    Opener = "opener", "OP", "Opener", false;
    Era = "era", "ER", "Era", false;
    Type = "type", "TY", "Type", false;
    Pattern = "pattern", "PA", "Pattern", false;
    Media = "media", "ME", "Media", false;
    Content = "content", "CO", "Content (Y)", false;
    Date = "date", "DT", "LOG: date", false;
    AirHour = "air_hour", "AH", "LOG: air time hour", true;
    AirMinSec = "air_min_sec", "AM", "LOG: air time min/sec", true;
    ExactMinSec = "exact_min_sec", "XM", "LOG: exact time min/sec", true;
    OverallPosition = "position", "OP", "LOG: overall position", true;
    MusicPosition = "music_position", "MP", "LOG: music position", true;
    Requested = "requested", "RQ", "LOG: requested category/level", false;
    Note = "note", "HD", "LOG: highest rule dropped / edit", false;
    Notes = "notes", "NT", "NOTES: song & artist notes", false;
    ExtraArtists = "artists", "XA", "Additional artists", false;
    Composers = "composers", "CM", "Composers", false;
    Publishers = "publishers", "PU", "Publishers", false;
    Arrangers = "arrangers", "AN", "Arrangers", false;
    Licence = "licence", "LI", "Licence", false;
    Label = "label", "LB", "Label", false;
    Record = "record", "RN", "Record number", false;
    Promoter = "promoter", "PR", "Promoter", false;
    Country = "country", "CY", "Country", false;
    ThisWeek = "this_week", "TW", "CHART: this week", true;
    LastWeek = "last_week", "LW", "CHART: last week", true;
    WeeksOn = "weeks_on", "WO", "CHART: weeks on", true;
    WeeksAtPeak = "weeks_at_peak", "WP", "CHART: weeks at peak", true;
    PeakPosition = "peak_position", "PP", "CHART: peak position", true;
    PeakMonth = "peak_month", "PM", "CHART: peak month", true;
    PeakYear = "peak_year", "PY", "CHART: peak year", true;
    YearEndRank = "year_end_rank", "YE", "CHART: year-end rank", true;
    ChartNote = "chart_note", "CN", "CHART: chart note", false;
    Rotation = "rotation", "RO", "CHART: rotation", false;
    ChartDebut = "chart_debut", "DD", "CHART: debut date", false;
});

impl SongItem {
    /// The additional information field this item is, as an index into `EXTRA_FIELDS`.
    pub fn extra(self) -> Option<usize> {
        match self {
            SongItem::ExtraArtists => Some(0),
            SongItem::Composers => Some(1),
            SongItem::Publishers => Some(2),
            SongItem::Arrangers => Some(3),
            SongItem::Licence => Some(4),
            SongItem::Label => Some(5),
            SongItem::Record => Some(6),
            SongItem::Promoter => Some(7),
            SongItem::Country => Some(8),
            _ => None,
        }
    }
}

items!(BreakItem {
    Text = "text", "TI", "Text", false;
    Runtime = "runtime", "RT", "Runtime", true;
    Stopset = "stopset", "SS", "Stopset (Yes/No)", false;
    AirHour = "air_hour", "AH", "LOG: air time hour", true;
    AirMinSec = "air_min_sec", "LT", "LOG: air time min/sec", true;
    ClockExact = "clock_exact", "CX", "LOG: clock exact time", true;
    ExactMinSec = "exact_min_sec", "XM", "LOG: exact time min/sec", true;
    Gap = "gap", "GP", "LOG: gap time", true;
    AirSweep = "air_sweep", "SW", "LOG: air sweep time", true;
    ExactSweep = "exact_sweep", "XS", "LOG: exact sweep time", true;
    OverallPosition = "position", "OP", "LOG: overall position", true;
});

/// An item placed on a design line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Placement<I> {
    pub item: I,
    /// 1–5
    pub line: u8,
    /// From 1.
    pub col: u16,
    pub len: u16,
}

/// A character printed at a fixed place, `count` times in a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Punct {
    pub ch: char,
    pub line: u8,
    pub col: u16,
    pub count: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LogFormat {
    pub name: String,
    pub song: Vec<Placement<SongItem>>,
    pub song_punct: Vec<Punct>,
    pub brk: Vec<Placement<BreakItem>>,
    pub brk_punct: Vec<Punct>,
    pub header: [String; 8],
    pub footer: String,
    pub after_song: u8,
    pub after_break: u8,
    pub after_header: u8,
    /// 0: no paging.
    pub page_lines: u16,
    pub unscheduled: bool,
    pub crlf: bool,
    /// Artist notes on the log: 0 none, 1 artist 1, 2 artists 1 and 2.
    pub artist_notes: u8,
    /// Anniversary notes print this many days before and after.
    pub anniv_before: u8,
    pub anniv_after: u8,
}

impl LogFormat {
    pub fn blank(name: &str) -> LogFormat {
        LogFormat {
            name: name.into(),
            song: Vec::new(),
            song_punct: Vec::new(),
            brk: Vec::new(),
            brk_punct: Vec::new(),
            header: Default::default(),
            footer: String::new(),
            after_song: 0,
            after_break: 0,
            after_header: 0,
            page_lines: 0,
            unscheduled: false,
            crlf: false,
            artist_notes: 0,
            anniv_before: 0,
            anniv_after: 0,
        }
    }

    /// One `key=value` line per setting, item and punctuation mark.
    pub fn encode(&self) -> String {
        let mut o = format!("name={}\n", self.name);
        for p in &self.song {
            o.push_str(&format!(
                "song={},{},{},{}\n",
                p.item.code(),
                p.line,
                p.col,
                p.len
            ));
        }
        for p in &self.brk {
            o.push_str(&format!(
                "break={},{},{},{}\n",
                p.item.code(),
                p.line,
                p.col,
                p.len
            ));
        }
        for (k, v) in [
            ("song_punct", &self.song_punct),
            ("break_punct", &self.brk_punct),
        ] {
            for p in v {
                o.push_str(&format!(
                    "{k}={},{},{},{}\n",
                    p.ch as u32, p.line, p.col, p.count
                ));
            }
        }
        for (i, h) in self.header.iter().enumerate() {
            if !h.is_empty() {
                o.push_str(&format!("header{}={h}\n", i + 1));
            }
        }
        if !self.footer.is_empty() {
            o.push_str(&format!("footer={}\n", self.footer));
        }
        o.push_str(&format!(
            "artist_notes={}\nanniv_before={}\nanniv_after={}\n",
            self.artist_notes, self.anniv_before, self.anniv_after
        ));
        o.push_str(&format!(
            "after_song={}\nafter_break={}\nafter_header={}\npage_lines={}\nunscheduled={}\ncrlf={}\n",
            self.after_song,
            self.after_break,
            self.after_header,
            self.page_lines,
            if self.unscheduled { "yes" } else { "no" },
            if self.crlf { "yes" } else { "no" }
        ));
        o
    }

    pub fn parse(s: &str) -> Result<LogFormat, String> {
        let mut f = LogFormat::blank("");
        let num = |v: &str| {
            v.trim()
                .parse::<u32>()
                .map_err(|_| format!("bad number `{v}`"))
        };
        for line in s.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let four = || -> Result<[String; 4], String> {
                let p: Vec<&str> = v.split(',').collect();
                if p.len() != 4 {
                    return Err(format!("bad entry `{line}`"));
                }
                Ok([p[0].into(), p[1].into(), p[2].into(), p[3].into()])
            };
            match k {
                "name" => f.name = v.into(),
                "song" => {
                    let [i, l, c, n] = four()?;
                    f.song.push(Placement {
                        item: SongItem::parse(&i).ok_or(format!("unknown song item `{i}`"))?,
                        line: num(&l)? as u8,
                        col: num(&c)? as u16,
                        len: num(&n)? as u16,
                    });
                }
                "break" => {
                    let [i, l, c, n] = four()?;
                    f.brk.push(Placement {
                        item: BreakItem::parse(&i)
                            .ok_or(format!("unknown breaknote item `{i}`"))?,
                        line: num(&l)? as u8,
                        col: num(&c)? as u16,
                        len: num(&n)? as u16,
                    });
                }
                "song_punct" | "break_punct" => {
                    let [ch, l, c, n] = four()?;
                    let p = Punct {
                        ch: char::from_u32(num(&ch)?).ok_or("bad character")?,
                        line: num(&l)? as u8,
                        col: num(&c)? as u16,
                        count: num(&n)? as u16,
                    };
                    if k == "song_punct" {
                        f.song_punct.push(p);
                    } else {
                        f.brk_punct.push(p);
                    }
                }
                "footer" => f.footer = v.into(),
                "after_song" => f.after_song = num(v)?.min(9) as u8,
                "after_break" => f.after_break = num(v)?.min(9) as u8,
                "after_header" => f.after_header = num(v)?.min(9) as u8,
                "page_lines" => f.page_lines = num(v)?.min(200) as u16,
                "unscheduled" => f.unscheduled = v == "yes",
                "artist_notes" => f.artist_notes = num(v)?.min(2) as u8,
                "anniv_before" => f.anniv_before = num(v)?.min(9) as u8,
                "anniv_after" => f.anniv_after = num(v)?.min(9) as u8,
                "crlf" => f.crlf = v == "yes",
                h if h.starts_with("header") => {
                    let i: usize = h[6..].parse().map_err(|_| format!("bad key `{h}`"))?;
                    if (1..=8).contains(&i) {
                        f.header[i - 1] = v.into();
                    }
                }
                _ => {}
            }
        }
        Ok(f)
    }

    /// A problem with the design, if any: placements inside 1–5 × 1–250, at most 50 marks.
    pub fn check(&self) -> Result<(), String> {
        let ok = |line: u8, col: u16, len: u16| {
            (1..=LINES).contains(&line) && col >= 1 && len >= 1 && (col + len - 1) as usize <= WIDTH
        };
        for p in &self.song {
            if !ok(p.line, p.col, p.len) {
                return Err(format!("{}: line 1–5, columns 1–{WIDTH}", p.item.label()));
            }
        }
        for p in &self.brk {
            if !ok(p.line, p.col, p.len) {
                return Err(format!("{}: line 1–5, columns 1–{WIDTH}", p.item.label()));
            }
        }
        if self.song_punct.len() > PUNCT_MAX || self.brk_punct.len() > PUNCT_MAX {
            return Err(format!("At most {PUNCT_MAX} punctuation marks"));
        }
        for p in self.song_punct.iter().chain(&self.brk_punct) {
            if !ok(p.line, p.col, p.count) {
                return Err(format!("Mark `{}`: line 1–5, columns 1–{WIDTH}", p.ch));
            }
        }
        if self.page_lines != 0 && !(20..=200).contains(&self.page_lines) {
            return Err("Lines per page: 0, or 20–200".into());
        }
        Ok(())
    }
}

/// The four designs and the assignment grid.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LogFormats {
    /// 0: the work sheet; 1–3: formats 1–3.
    pub sets: [LogFormat; 4],
    /// Weekday × hour: format 1–3, 0 for no log.
    pub grid: [[u8; 24]; 7],
}

fn place<I: Copy>(item: I, line: u8, col: u16, len: u16) -> Placement<I> {
    Placement {
        item,
        line,
        col,
        len,
    }
}

fn mark(ch: char, line: u8, col: u16, count: u16) -> Punct {
    Punct {
        ch,
        line,
        col,
        count,
    }
}

fn header(lines: &[&str]) -> [String; 8] {
    // Only the lower lines are used.
    let mut h: [String; 8] = Default::default();
    let start = 8 - lines.len();
    for (i, l) in lines.iter().enumerate() {
        h[start + i] = (*l).into();
    }
    h
}

impl Default for LogFormats {
    fn default() -> LogFormats {
        use BreakItem as B;
        use SongItem as S;
        let worksheet = LogFormat {
            song: vec![
                place(S::MusicPosition, 1, 1, 3),
                place(S::Category, 1, 6, 1),
                place(S::Level, 1, 8, 1),
                place(S::Packet, 1, 10, 4),
                place(S::Id, 1, 15, 8),
                place(S::Title, 1, 24, 18),
                place(S::Artist1, 1, 43, 20),
                place(S::ArtistGroups, 1, 64, 2),
                place(S::Roles, 1, 67, 2),
                place(S::Type, 1, 70, 2),
                place(S::Tempo, 1, 73, 2),
                place(S::Mood, 1, 76, 1),
                place(S::SoundCodes, 1, 78, 5),
                place(S::Texture, 1, 84, 2),
                place(S::Opener, 1, 87, 1),
                place(S::Note, 1, 89, 26),
                place(S::AirMinSec, 1, 116, 5),
                place(S::Runtime, 1, 122, 5),
            ],
            song_punct: vec![mark('.', 1, 4, 1)],
            brk: vec![
                place(B::Gap, 1, 1, 6),
                place(B::AirSweep, 1, 8, 5),
                place(B::Text, 1, 24, 40),
                place(B::AirMinSec, 1, 116, 5),
                place(B::Runtime, 1, 122, 5),
            ],
            header: header(&[
                "@H@A @WWWWWWWWW @M/@D/@YYYY            @KKKKKKK          W O R K   S H E E T          Clock: @O",
                "Mus  C L Pack ID       Title              Artist               Gr Ro Ty Tm M SC    Tx O Highest dropped              Time   Dur",
            ]),
            footer: "Total time in hour: @IIII".into(),
            after_header: 1,
            unscheduled: true,
            ..LogFormat::blank("Work sheet")
        };
        let one = LogFormat {
            song: vec![
                place(S::Id, 1, 1, 8),
                place(S::Title, 1, 11, 24),
                place(S::Artist1, 1, 43, 24),
                place(S::Artist2, 2, 43, 24),
                place(S::Intro3, 1, 68, 2),
                place(S::Runtime, 1, 71, 5),
                place(S::Ending, 1, 77, 2),
                place(S::Category, 1, 80, 1),
            ],
            song_punct: vec![mark('/', 1, 70, 1), mark('/', 1, 76, 1)],
            brk: vec![
                place(B::AirMinSec, 1, 1, 5),
                place(B::Text, 1, 8, 50),
                place(B::Runtime, 1, 71, 5),
            ],
            header: header(&[
                "                         *          @KKKKKKK           *",
                "                         * @H @A @WWWWWWWW @M-@D-@YY *",
                "  ID      T I T L E                       A R T I S T              IN/RTIME/E C",
            ]),
            footer:
                "Total time for hour is @IIII                                          @KKKKKKK"
                    .into(),
            after_header: 1,
            page_lines: 60,
            ..LogFormat::blank("Format 1")
        };
        let two = LogFormat {
            song: vec![
                place(S::AirMinSec, 1, 1, 5),
                place(S::Id, 1, 7, 8),
                place(S::Title, 1, 16, 30),
                place(S::Artist1, 1, 47, 25),
                place(S::Runtime, 1, 73, 5),
            ],
            brk: vec![
                place(B::AirMinSec, 1, 1, 5),
                place(B::Text, 1, 16, 40),
                place(B::Runtime, 1, 73, 5),
            ],
            brk_punct: vec![mark('-', 1, 7, 8)],
            header: header(&["@KKKKKKK  @WWWWWWWWW @M/@D/@YYYY  @H@A  clock @O"]),
            footer: "Total @IIII  music @UUUU".into(),
            ..LogFormat::blank("Format 2")
        };
        LogFormats {
            sets: [worksheet, one, two, LogFormat::blank("Format 3")],
            grid: [[1; 24]; 7],
        }
    }
}

/// Which design prints an hour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Which {
    /// The format assignment grid.
    Grid,
    Worksheet,
    /// 1–3
    Format(u8),
}

// ---------------------------------------------------------------- values

fn min_sec(s: u32) -> String {
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn signed(s: i64) -> String {
    format!(
        "{}{}",
        if s < 0 { '-' } else { '+' },
        min_sec(s.unsigned_abs() as u32)
    )
}

fn hour_text(st: &StationState, h: u8) -> String {
    if get_setting(st, setting::TIME_STYLE) == "24h" {
        format!("{h:02}")
    } else {
        format!(
            "{:>2}",
            match h % 12 {
                0 => 12,
                x => x,
            }
        )
    }
}

fn song_value(st: &StationState, item: SongItem, r: &Row) -> String {
    let opt = |v: &Option<String>| v.clone().unwrap_or_default();
    let num = |v: Option<u16>| v.map(|n| n.to_string()).unwrap_or_default();
    let s = r.entry.song.and_then(|(id, _)| st.library.get(&id));
    match item {
        SongItem::Date => return format_date(st, r.at.date),
        SongItem::AirHour => return hour_text(st, r.at.hour),
        SongItem::AirMinSec => return min_sec(r.air),
        SongItem::ExactMinSec => return min_sec(r.exact_air),
        SongItem::OverallPosition => return (r.index + 1).to_string(),
        SongItem::MusicPosition => return r.music.map(|m| m.to_string()).unwrap_or_default(),
        SongItem::Requested => {
            return match r.entry.pos {
                ClockPos::Music { cat, level } => {
                    format!("{cat}{}", level.map(|l| l.to_string()).unwrap_or_default())
                }
                ClockPos::Theme(_)
                | ClockPos::Twofer
                | ClockPos::Float
                | ClockPos::Timing
                | ClockPos::Artist => r.entry.pos.to_string(),
                ClockPos::Breaknote(_) => String::new(),
            };
        }
        SongItem::Note => {
            return match r.entry.song {
                Some((_, Placed::Automatic)) => {
                    r.entry.dropped.map(|d| d.to_string()).unwrap_or_default()
                }
                Some((_, p)) => p.code().to_string(),
                None => String::new(),
            };
        }
        _ => {}
    }
    let Some(s) = s else {
        return String::new();
    };
    if let Some(i) = item.extra() {
        return s.extra.get(i).to_string();
    }
    match item {
        SongItem::Id => s.id.to_string(),
        SongItem::AutomationId => s.address.clone().unwrap_or_else(|| s.id.to_string()),
        SongItem::Address => opt(&s.address),
        SongItem::ThisWeek => s.chart.get(0),
        SongItem::LastWeek => s.chart.get(1),
        SongItem::WeeksOn => s.chart.get(2),
        SongItem::WeeksAtPeak => s.chart.get(3),
        SongItem::PeakPosition => s.chart.get(4),
        SongItem::PeakMonth => s.chart.get(5),
        SongItem::PeakYear => s.chart.get(6),
        SongItem::YearEndRank => s.chart.get(7),
        SongItem::ChartNote => s.chart.get(8),
        SongItem::Rotation => s.chart.get(9),
        SongItem::ChartDebut => s.chart.get(10),
        SongItem::Title => s.title.clone(),
        SongItem::Artist1 => s.artist1.clone(),
        SongItem::Artist2 => opt(&s.artist2),
        SongItem::Album => opt(&s.album),
        SongItem::Category => s.category.to_string(),
        SongItem::Level => s.level.to_string(),
        SongItem::Packet => num(s.packet),
        SongItem::Runtime => s.runtime.to_string(),
        SongItem::Intro1 => num(s.intros[0]),
        SongItem::Intro2 => num(s.intros[1]),
        SongItem::Intro3 => num(s.intros[2]),
        SongItem::Ending => opt(&s.ending),
        SongItem::Energy => s.energy.map(|n| n.to_string()).unwrap_or_default(),
        SongItem::Mood => s.mood.map(|n| n.to_string()).unwrap_or_default(),
        SongItem::Tempo => opt(&s.tempo),
        SongItem::Texture => opt(&s.texture),
        SongItem::Bpm => s.bpm.map(|n| n.to_string()).unwrap_or_default(),
        SongItem::SoundCodes => s.sound_codes.clone(),
        SongItem::Roles => s.roles.clone(),
        SongItem::ArtistGroups => s.artist_groups.clone(),
        SongItem::Opener => opt(&s.opener),
        SongItem::Era => opt(&s.era),
        SongItem::Type => opt(&s.kind),
        SongItem::Pattern => opt(&s.pattern),
        SongItem::Media => opt(&s.media),
        SongItem::Content => if s.content { "Y" } else { "" }.into(),
        _ => String::new(),
    }
}

fn break_value(st: &StationState, item: BreakItem, r: &Row) -> String {
    let ClockPos::Breaknote(n) = r.entry.pos else {
        return String::new();
    };
    let b = st.breaknotes.get(&n);
    match item {
        BreakItem::Text => b.map(|b| b.text.clone()).unwrap_or_default(),
        BreakItem::Runtime => Runtime(r.runtime).to_string(),
        BreakItem::Stopset => if b.is_some_and(|b| b.stopset) {
            "Yes"
        } else {
            "No"
        }
        .into(),
        BreakItem::AirHour => hour_text(st, r.at.hour),
        BreakItem::AirMinSec => min_sec(r.air),
        BreakItem::ClockExact => r
            .entry
            .rules
            .exact
            .map(|x| min_sec(x as u32))
            .unwrap_or_default(),
        BreakItem::ExactMinSec => min_sec(r.exact_air),
        BreakItem::Gap => r.gap.map(signed).unwrap_or_default(),
        BreakItem::AirSweep => r.air_sweep.map(min_sec).unwrap_or_default(),
        BreakItem::ExactSweep => r.exact_sweep.map(min_sec).unwrap_or_default(),
        BreakItem::OverallPosition => (r.index + 1).to_string(),
    }
}

/// Write `v` into `buf` at 1-based `col`, `len` wide.
fn put(buf: &mut [char], col: u16, len: u16, v: &str, right: bool) {
    let len = len as usize;
    let v: Vec<char> = v.chars().take(len).collect();
    let start = (col as usize).saturating_sub(1) + if right { len - v.len() } else { 0 };
    for (i, c) in v.into_iter().enumerate() {
        if let Some(cell) = buf.get_mut(start + i) {
            *cell = c;
        }
    }
}

/// Draw a design's lines for one row. A line whose items are all empty is left out.
fn draw<I: Copy>(
    places: &[Placement<I>],
    punct: &[Punct],
    value: impl Fn(I) -> (String, bool),
) -> Vec<(u8, String)> {
    let mut out = Vec::new();
    for line in 1..=LINES {
        let mut buf = vec![' '; WIDTH];
        let mut any = false;
        for p in places.iter().filter(|p| p.line == line) {
            let (v, right) = value(p.item);
            if !v.is_empty() {
                any = true;
                put(&mut buf, p.col, p.len, &v, right);
            }
        }
        if !any {
            continue;
        }
        for m in punct.iter().filter(|m| m.line == line) {
            for k in 0..m.count {
                if let Some(c) = buf.get_mut((m.col + k) as usize - 1) {
                    *c = m.ch;
                }
            }
        }
        out.push((
            line,
            buf.into_iter().collect::<String>().trim_end().to_string(),
        ));
    }
    out
}

/// Expand `@X…` variables. `pad`: header use, every variable as wide as written; file names
/// keep values as they are, except call letters padded with `_`.
fn expand(text: &str, pad: bool, var: impl Fn(char, usize) -> Option<String>) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '@'
            && let Some(&c) = chars.get(i + 1)
            && c.is_ascii_uppercase()
        {
            let run = chars[i + 1..].iter().take_while(|x| **x == c).count();
            let width = run + 1;
            if let Some(v) = var(c, width) {
                let v: String = v.chars().take(width).collect();
                if c == 'Y' {
                    out.push_str(&v);
                } else if pad {
                    let right = matches!(c, 'I' | 'U');
                    if right {
                        out.push_str(&format!("{v:>width$}"));
                    } else {
                        out.push_str(&format!("{v:<width$}"));
                    }
                } else if c == 'K' {
                    out.push_str(&format!("{v:_<width$}"));
                } else {
                    out.push_str(&v);
                }
                i += width;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// What the `@` variables print for one date, and for one hour of it.
struct Vars {
    call: String,
    slogan: String,
    h24: bool,
    date: Date,
    hour: u8,
    clock: Option<String>,
    clock_name: Option<String>,
    total: u32,
    music: u32,
    /// File names: weekday in capitals.
    upper: bool,
}

impl Vars {
    fn new(st: &StationState, date: Date) -> Vars {
        Vars {
            call: st.info.call_letters.clone(),
            slogan: st.info.slogan.clone(),
            h24: get_setting(st, setting::TIME_STYLE) == "24h",
            date,
            hour: 0,
            clock: None,
            clock_name: None,
            total: 0,
            music: 0,
            upper: false,
        }
    }

    fn get(&self, c: char, width: usize) -> Option<String> {
        let (y, m, d) = self.date.ymd();
        Some(match c {
            'M' => format!("{m:02}"),
            'D' => format!("{d:02}"),
            'Y' if width >= 4 => format!("{y:04}"),
            'Y' => format!("{:02}", y % 100),
            'K' => self.call.clone(),
            'S' => self.slogan.clone(),
            'W' => {
                let w = [
                    "Monday",
                    "Tuesday",
                    "Wednesday",
                    "Thursday",
                    "Friday",
                    "Saturday",
                    "Sunday",
                ][self.date.weekday().index()];
                if self.upper {
                    w.to_uppercase()
                } else {
                    w.into()
                }
            }
            'H' => {
                if self.h24 {
                    format!("{:02}", self.hour)
                } else {
                    format!(
                        "{:>2}",
                        match self.hour % 12 {
                            0 => 12,
                            x => x,
                        }
                    )
                }
            }
            'A' => match self.hour {
                0 => "MM",
                12 => "NM",
                h if h < 12 => "AM",
                _ => "PM",
            }
            .into(),
            'O' => self.clock.clone()?,
            'C' => self.clock_name.clone()?,
            'I' => Runtime(self.total).to_string(),
            'U' => Runtime(self.music).to_string(),
            _ => return None,
        })
    }
}

/// An automation file name from its template (Q-95).
pub fn file_name(st: &StationState, template: &str, d: Date) -> String {
    let mut v = Vars::new(st, d);
    v.upper = true;
    expand(template, false, |c, w| match c {
        'M' | 'D' | 'Y' | 'K' | 'W' => v.get(c, w),
        _ => None,
    })
}

/// Draw the log for a range. `paging` off: no page breaks (automation files). Notes
/// are drawn as printing would draw them, but nothing is recorded (Q-99).
pub fn render(
    st: &StationState,
    formats: &LogFormats,
    range: &Range,
    which: Which,
    paging: bool,
) -> String {
    render_with(
        st,
        formats,
        range,
        which,
        paging,
        &mut crate::notes::Ledger::default(),
    )
}

/// [`render`], keeping what notes printed in `ledger`.
pub(crate) fn render_with(
    st: &StationState,
    formats: &LogFormats,
    range: &Range,
    which: Which,
    paging: bool,
    ledger: &mut crate::notes::Ledger,
) -> String {
    let tl = Timeline::around(st, range.from.date, range.to.date);
    let mut out = String::new();
    for at in range.hours() {
        if !tl.log.contains_key(&at) {
            continue;
        }
        let n = match which {
            Which::Grid => formats.grid[at.date.weekday().index()][at.hour as usize],
            Which::Worksheet => 0,
            Which::Format(n) => n.clamp(1, 3),
        };
        if which == Which::Grid && n == 0 {
            continue;
        }
        let f = &formats.sets[n.min(3) as usize];
        let eol = if f.crlf { "\r\n" } else { "\n" };
        let rows = logrows::hour(st, &tl, at);
        let mut v = Vars::new(st, at.date);
        v.hour = at.hour;
        v.clock = tl.log.get(&at).map(|h| h.clock.to_string());
        v.clock_name = tl
            .log
            .get(&at)
            .and_then(|h| st.clocks.get(&h.clock))
            .map(|c| c.name.clone());
        v.total = rows.iter().map(|r| r.runtime).sum();
        v.music = rows
            .iter()
            .filter(|r| r.entry.song.is_some())
            .map(|r| r.runtime)
            .sum();
        let var = |c: char, w: usize| v.get(c, w);
        let mut head: Vec<String> = f
            .header
            .iter()
            .skip_while(|l| l.trim().is_empty())
            .map(|l| expand(l, true, var).trim_end().to_string())
            .collect();
        head.extend((0..f.after_header).map(|_| String::new()));
        let foot: Vec<String> = if f.footer.trim().is_empty() {
            Vec::new()
        } else {
            vec![expand(&f.footer, true, var).trim_end().to_string()]
        };
        // One block of lines per position.
        let mut blocks: Vec<Vec<String>> = Vec::new();
        for r in &rows {
            let mut b = match r.entry.pos {
                ClockPos::Breaknote(_) => {
                    let mut b: Vec<String> = draw(&f.brk, &f.brk_punct, |i| {
                        (break_value(st, i, r), i.numeric())
                    })
                    .into_iter()
                    .map(|(_, l)| l)
                    .collect();
                    b.extend((0..f.after_break).map(|_| String::new()));
                    b
                }
                pos => {
                    let placed = r
                        .entry
                        .song
                        .is_some_and(|(id, _)| st.library.contains_key(&id));
                    let mut b = if placed {
                        song_lines(st, f, r, ledger)
                    } else if f.unscheduled {
                        vec![match pos {
                            ClockPos::Music {
                                cat,
                                level: Some(l),
                            } => {
                                format!("* Unscheduled Song * (Category {cat}, Level {l})")
                            }
                            ClockPos::Music { cat, level: None } => {
                                format!("* Unscheduled Song * (Category {cat})")
                            }
                            ClockPos::Theme(Some(t)) => format!("* Unscheduled Song * (Theme {t})"),
                            ClockPos::Theme(None) => "* Unscheduled Song * (Rolling theme)".into(),
                            _ => "* Unscheduled Song * (Twofer)".into(),
                        }]
                    } else {
                        Vec::new()
                    };
                    if !b.is_empty() {
                        b.extend((0..f.after_song).map(|_| String::new()));
                    }
                    b
                }
            };
            if !b.is_empty() {
                blocks.push(std::mem::take(&mut b));
            }
        }
        let page = |out: &mut String, body: &[Vec<String>]| {
            for l in head.iter().chain(body.iter().flatten()).chain(foot.iter()) {
                out.push_str(l);
                out.push_str(eol);
            }
        };
        if paging && f.page_lines > 0 {
            let room = (f.page_lines as usize)
                .saturating_sub(head.len() + foot.len())
                .max(1);
            let mut chunk: Vec<Vec<String>> = Vec::new();
            let mut used = 0;
            for b in blocks {
                if used + b.len() > room && !chunk.is_empty() {
                    page(&mut out, &chunk);
                    out.push('\u{c}');
                    out.push_str(eol);
                    chunk.clear();
                    used = 0;
                }
                used += b.len();
                chunk.push(b);
            }
            page(&mut out, &chunk);
            out.push('\u{c}');
            out.push_str(eol);
        } else {
            page(&mut out, &blocks);
        }
    }
    out
}

/// A song's lines: its design, with its notes, each on a line of its own, below the line the
/// notes item is placed on.
fn song_lines(
    st: &StationState,
    f: &LogFormat,
    r: &Row,
    ledger: &mut crate::notes::Ledger,
) -> Vec<String> {
    let plain: Vec<Placement<SongItem>> = f
        .song
        .iter()
        .copied()
        .filter(|p| p.item != SongItem::Notes)
        .collect();
    let mut lines = draw(&plain, &f.song_punct, |i| {
        (song_value(st, i, r), i.numeric())
    });
    let Some(p) = f.song.iter().find(|p| p.item == SongItem::Notes) else {
        return lines.into_iter().map(|(_, l)| l).collect();
    };
    let Some(song) = r.entry.song.and_then(|(id, _)| st.library.get(&id)) else {
        return lines.into_iter().map(|(_, l)| l).collect();
    };
    let texts = crate::notes::lines(
        st,
        ledger,
        song,
        r.at,
        f.artist_notes,
        (f.anniv_before, f.anniv_after),
    );
    let at = lines
        .iter()
        .position(|(l, _)| *l > p.line)
        .unwrap_or(lines.len());
    let notes: Vec<(u8, String)> = texts
        .into_iter()
        .map(|t| {
            let mut buf = vec![' '; WIDTH];
            put(&mut buf, p.col, p.len, &t, false);
            (
                p.line,
                buf.into_iter().collect::<String>().trim_end().to_string(),
            )
        })
        .collect();
    lines.splice(at..at, notes);
    lines.into_iter().map(|(_, l)| l).collect()
}

/// The automation file for one date: the hours of `range` on that date, without page breaks.
pub fn automation(st: &StationState, formats: &LogFormats, d: Date, which: Which) -> String {
    render(st, formats, &Range::days(d, d), which, false)
}
