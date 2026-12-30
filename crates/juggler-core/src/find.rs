//! Finding candidates in the manual scheduler (SPEC section 30): the criteria command, the Q
//! filter, non-diggable packets in candidate windows and the flow graph scales.

use std::collections::{BTreeMap, BTreeSet};

use crate::ids::{CatCode, LevelKey, SongId};
use crate::library::Song;
use crate::search::{artist_matches, glob, title_matches};
use crate::station::StationState;

/// One criteria search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Criteria {
    /// An ID, `*` wildcards allowed.
    Id(String),
    Category(CatCode, Option<u8>),
    /// A packet number, or every packeted song.
    Packet(Option<u16>),
    Title(String),
    Artist(String),
}

/// The songs a criteria search finds. Title and artist searches look only at `within`'s levels
/// when it names any.
pub fn criteria(st: &StationState, c: &Criteria, within: &BTreeSet<LevelKey>) -> Vec<SongId> {
    let inside = |s: &Song| within.is_empty() || within.contains(&s.key());
    st.library
        .values()
        .filter(|s| match c {
            Criteria::Id(p) => glob(p, s.id.as_str()),
            Criteria::Category(cat, level) => {
                s.category == *cat && level.is_none_or(|l| s.level == l)
            }
            Criteria::Packet(None) => s.packet.is_some(),
            Criteria::Packet(Some(p)) => s.packet == Some(*p),
            Criteria::Title(q) => inside(s) && title_matches(q, &s.title),
            Criteria::Artist(q) => {
                inside(s)
                    && (artist_matches(q, &s.artist1)
                        || s.artist2.as_deref().is_some_and(|a| artist_matches(q, a)))
            }
        })
        .map(|s| s.id)
        .collect()
}

/// The characteristics the Q filter works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum QChar {
    Mood,
    Tempo,
    Sound,
    Runtime,
    Type,
    Role,
    Opener,
    ArtistGroup,
}

impl QChar {
    pub const ALL: [QChar; 8] = [
        QChar::Mood,
        QChar::Tempo,
        QChar::Sound,
        QChar::Runtime,
        QChar::Type,
        QChar::Role,
        QChar::Opener,
        QChar::ArtistGroup,
    ];

    pub fn label(self) -> &'static str {
        match self {
            QChar::Mood => "Mood",
            QChar::Tempo => "Tempo",
            QChar::Sound => "Sound code",
            QChar::Runtime => "Runtime",
            QChar::Type => "Type",
            QChar::Role => "Role",
            QChar::Opener => "Opener",
            QChar::ArtistGroup => "Artist group",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            QChar::Mood => "mood",
            QChar::Tempo => "tempo",
            QChar::Sound => "sound",
            QChar::Runtime => "runtime",
            QChar::Type => "type",
            QChar::Role => "role",
            QChar::Opener => "opener",
            QChar::ArtistGroup => "group",
        }
    }

    pub fn parse(s: &str) -> Option<QChar> {
        QChar::ALL.iter().copied().find(|q| q.code() == s)
    }

    /// The codes a song has for this characteristic; none for runtime and opener, which match
    /// otherwise.
    fn codes(self, s: &Song) -> Vec<String> {
        let one = |v: &Option<String>| v.iter().cloned().collect::<Vec<_>>();
        let each = |v: &str| v.chars().map(String::from).collect::<Vec<_>>();
        match self {
            QChar::Mood => s.mood.iter().map(|m| m.to_string()).collect(),
            QChar::Tempo => one(&s.tempo),
            QChar::Sound => each(&s.sound_codes),
            QChar::Type => one(&s.kind),
            QChar::Role => each(&s.roles),
            QChar::ArtistGroup => each(&s.artist_groups),
            QChar::Runtime | QChar::Opener => Vec::new(),
        }
    }
}

/// The runtime filter's ranges in seconds, inclusive.
pub const RUNTIME_RANGES: [(&str, u32, u32); 4] = [
    ("2:45 or less", 0, 165),
    ("2:30 to 3:45", 150, 225),
    ("3:30 to 4:45", 210, 285),
    ("4:30 or more", 270, u32::MAX),
];

/// What the Q filter keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QValue {
    Code(String),
    /// Runtime from–to, in seconds, inclusive.
    Runtime(u32, u32),
    /// Any opener code.
    AnyOpener,
}

/// The codes the songs carry for a characteristic, sorted, for the value list.
pub fn q_values(st: &StationState, songs: &[SongId], q: QChar) -> Vec<String> {
    let mut v: BTreeSet<String> = BTreeSet::new();
    for s in songs.iter().filter_map(|id| st.library.get(id)) {
        v.extend(q.codes(s));
    }
    v.into_iter().collect()
}

/// The songs that have the value, in the order given.
pub fn q_filter(st: &StationState, songs: &[SongId], q: QChar, v: &QValue) -> Vec<SongId> {
    songs
        .iter()
        .copied()
        .filter(|id| {
            let Some(s) = st.library.get(id) else {
                return false;
            };
            match v {
                QValue::Runtime(lo, hi) => (*lo..=*hi).contains(&s.runtime.0),
                QValue::AnyOpener => s.opener.is_some(),
                QValue::Code(c) => q.codes(s).iter().any(|x| x.eq_ignore_ascii_case(c)),
            }
        })
        .collect()
}

/// Where the Q filter looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QSource {
    Level,
    Category,
    LevelNumber,
    All,
}

impl QSource {
    pub const CODES: [&'static str; 4] = ["level", "category", "level number", "all"];

    pub fn parse(s: &str) -> QSource {
        match s {
            "category" => QSource::Category,
            "level number" => QSource::LevelNumber,
            "all" => QSource::All,
            _ => QSource::Level,
        }
    }
}

/// The songs the Q filter looks at for a position requesting `key`.
pub fn q_source(
    st: &StationState,
    key: LevelKey,
    src: QSource,
    within: &BTreeSet<LevelKey>,
) -> Vec<SongId> {
    st.library
        .values()
        .filter(|s| match src {
            QSource::Level => s.key() == key,
            QSource::Category => s.category == key.cat,
            QSource::LevelNumber => s.level == key.level,
            QSource::All => within.is_empty() || within.contains(&s.key()),
        })
        .map(|s| s.id)
        .collect()
}

/// A candidate list with each non-diggable packet cut to its first song, which in a most-rested
/// list is its most rested.
pub fn trim_packets(st: &StationState, songs: &[SongId], limit: u16) -> Vec<SongId> {
    let mut seen = BTreeSet::new();
    songs
        .iter()
        .copied()
        .filter(|id| match st.library.get(id).and_then(|s| s.packet) {
            Some(p) if !crate::stack::diggable(p, limit) => seen.insert(p),
            _ => true,
        })
        .collect()
}

/// The six flow graphs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Graph {
    Mood,
    Energy,
    Tempo,
    Type,
    Era,
    Pattern,
}

impl Graph {
    pub const ALL: [Graph; 6] = [
        Graph::Mood,
        Graph::Energy,
        Graph::Tempo,
        Graph::Type,
        Graph::Era,
        Graph::Pattern,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Graph::Mood => "Mood graph",
            Graph::Energy => "Energy graph",
            Graph::Tempo => "Tempo graph",
            Graph::Type => "Type graph",
            Graph::Era => "Era graph",
            Graph::Pattern => "Pattern graph",
        }
    }

    fn code(self, s: &Song) -> Option<String> {
        match self {
            Graph::Mood => s.mood.map(|m| m.to_string()),
            Graph::Energy => s.energy.map(|e| e.to_string()),
            Graph::Tempo => s.tempo.clone(),
            Graph::Type => s.kind.clone(),
            Graph::Era => s.era.clone(),
            Graph::Pattern => s.pattern.clone(),
        }
    }
}

/// Each code's step on a graph, from 1 (Q-142): moods and energies are their number, tempos
/// their place on the nine-step scale, other codes their place among the library's codes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scale {
    steps: BTreeMap<String, usize>,
    pub top: usize,
}

pub fn scale(st: &StationState, g: Graph) -> Scale {
    let steps: BTreeMap<String, usize> = match g {
        Graph::Mood | Graph::Energy => (1..=5).map(|n| (n.to_string(), n)).collect(),
        Graph::Tempo => crate::browse::TEMPO_SCALE
            .iter()
            .enumerate()
            .map(|(i, t)| (t.to_string(), i + 1))
            .collect(),
        _ => {
            let codes: BTreeSet<String> = st.library.values().filter_map(|s| g.code(s)).collect();
            codes
                .into_iter()
                .enumerate()
                .map(|(i, c)| (c, i + 1))
                .collect()
        }
    };
    let top = steps.values().copied().max().unwrap_or(1);
    Scale { steps, top }
}

/// A song's bar on a graph `width` wide: dashes in proportion to its step, then its code.
pub fn bar(s: &Song, g: Graph, sc: &Scale, width: usize) -> String {
    let Some(code) = g.code(s) else {
        return String::new();
    };
    let step = sc
        .steps
        .get(&code.to_ascii_uppercase())
        .or(sc.steps.get(&code));
    let Some(&step) = step else {
        return code;
    };
    let room = width.saturating_sub(code.chars().count() + 1).max(1);
    let len = (step * room).div_ceil(sc.top.max(1)).max(1);
    format!("{} {code}", "-".repeat(len))
}
