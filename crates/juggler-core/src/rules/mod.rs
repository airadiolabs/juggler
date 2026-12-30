//! Rules (SPEC section 7). Each rule is one implementation of [`Rule`] and one entry in
//! [`REGISTRY`]; the priority lists, settings, audit trail and test bar all read the registry.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::ids::{CatCode, LevelKey};

pub mod choose;
mod clockrules;
mod codes;
pub mod context;
mod daypart;
mod history;
mod rotation;
mod runtime;
mod segue;
mod separation;
mod timing;

pub use choose::{Choice, choose, choose_iterative};
pub use clockrules::{pattern_ok, policy_at, policy_number, repeats};
pub use context::{Cx, Neighbour, Slot};
pub use daypart::restricted as restricted_here;
pub use history::play_windows;
pub use timing::overdue;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum RuleId {
    DaypartRestriction,
    MinSeparation,
    YesterdaySong,
    DaypartRotation,
    HourRotation,
    ArtistSeparation,
    TitleSeparation,
    ArtistGroupSeparation,
    Energy,
    Tempo,
    SoundCode,
    // Milestone 2b (SPEC section 15).
    MaxSeparationOverride,
    PlayWindow,
    YesterdayTitle,
    YesterdayArtist,
    PriorDaySong,
    PriorDayTitle,
    PriorDayArtist,
    AmPmDrive,
    AlbumSeparation,
    SpecialArtist,
    Mood,
    Texture,
    Bpm,
    Role,
    Type,
    Era,
    ContentQuota,
    Media,
    // Milestone 2c (SPEC section 16).
    ClockOpener,
    ClockSoundCodes,
    ClockMood,
    ClockPattern,
    ClockArtist,
    FallbackPoint,
    // Milestone 3c (SPEC section 21).
    RuntimeTesting,
    // Milestone 4b (SPEC section 25).
    PerfectHarmony,
    ReasonableHarmony,
    /// Automatic while no-repeat is on; never on a list.
    NoRepeat,
}

/// One entry on a priority list: a rule, which settings slot (normal or Preferred), and for
/// the rotation rules the N in "N other".
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct RuleRef {
    pub rule: RuleId,
    pub preferred: bool,
    pub n: u8,
}

impl RuleRef {
    pub fn new(rule: RuleId) -> RuleRef {
        RuleRef {
            rule,
            preferred: false,
            n: 0,
        }
    }
    pub fn preferred(rule: RuleId) -> RuleRef {
        RuleRef {
            rule,
            preferred: true,
            n: 0,
        }
    }
    pub fn other(rule: RuleId, n: u8) -> RuleRef {
        RuleRef {
            rule,
            preferred: false,
            n,
        }
    }
    /// Slot index into two-slot settings: 0 normal, 1 Preferred.
    pub fn slot(self) -> usize {
        self.preferred as usize
    }

    /// Text form used in setup files and the store: `artist`, `artist*` (Preferred),
    /// `daypart_rotation:3`.
    pub fn parse(s: &str) -> Result<RuleRef, String> {
        let s = s.trim();
        let (body, preferred) = match s.strip_suffix('*') {
            Some(b) => (b, true),
            None => (s, false),
        };
        let (name, n) = match body.split_once(':') {
            Some((a, b)) => (
                a,
                b.parse::<u8>()
                    .map_err(|_| format!("rule `{s}`: N must be a number"))?,
            ),
            None => (body, 0),
        };
        let info = REGISTRY
            .iter()
            .find(|r| r.code == name)
            .ok_or_else(|| format!("unknown rule `{name}`"))?;
        if preferred && !info.preferred {
            return Err(format!("rule `{name}` has no Preferred variant"));
        }
        if info.takes_n && !(1..=info.max_n).contains(&n) {
            return Err(format!(
                "rule `{name}` needs an N of 1–{}, as in `{name}:2`",
                info.max_n
            ));
        }
        if !info.takes_n && n != 0 {
            return Err(format!("rule `{name}` takes no N"));
        }
        Ok(RuleRef {
            rule: info.id,
            preferred,
            n,
        })
    }
}

impl fmt::Display for RuleRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(info(self.rule).code)?;
        if self.n > 0 {
            write!(f, ":{}", self.n)?;
        }
        if self.preferred {
            f.write_str("*")?;
        }
        Ok(())
    }
}

pub struct RuleInfo {
    pub id: RuleId,
    pub code: &'static str,
    pub name: &'static str,
    /// Has a Preferred variant (★ in the spec).
    pub preferred: bool,
    /// Daypart and Hour Rotation, Play Window: one list entry per N.
    pub takes_n: bool,
    /// The largest N.
    pub max_n: u8,
    /// Segue rules look at the neighbouring songs.
    pub segue: bool,
    /// Can be put on a priority list (no-repeat is automatic).
    pub listable: bool,
    pub rule: &'static dyn Rule,
}

pub static REGISTRY: &[RuleInfo] = &[
    RuleInfo {
        id: RuleId::DaypartRestriction,
        code: "daypart_restriction",
        name: "Daypart Restriction",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &daypart::DaypartRestriction,
    },
    RuleInfo {
        id: RuleId::MinSeparation,
        code: "min_separation",
        name: "Minimum Separation",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &timing::MinSeparation,
    },
    RuleInfo {
        id: RuleId::YesterdaySong,
        code: "yesterday",
        name: "Yesterday Song",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &history::DayBack(history::Which::Song, history::Day::Yesterday),
    },
    RuleInfo {
        id: RuleId::DaypartRotation,
        code: "daypart_rotation",
        name: "Daypart Rotation",
        preferred: false,
        takes_n: true,
        max_n: 5,
        segue: false,
        listable: true,
        rule: &rotation::DaypartRotation,
    },
    RuleInfo {
        id: RuleId::HourRotation,
        code: "hour_rotation",
        name: "Hour Rotation",
        preferred: false,
        takes_n: true,
        max_n: 5,
        segue: false,
        listable: true,
        rule: &rotation::HourRotation,
    },
    RuleInfo {
        id: RuleId::ArtistSeparation,
        code: "artist",
        name: "Artist Separation",
        preferred: true,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &separation::Artist,
    },
    RuleInfo {
        id: RuleId::TitleSeparation,
        code: "title",
        name: "Title Separation",
        preferred: true,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &separation::Title,
    },
    RuleInfo {
        id: RuleId::ArtistGroupSeparation,
        code: "artist_group",
        name: "Artist Group Separation",
        preferred: true,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &separation::ArtistGroup,
    },
    RuleInfo {
        id: RuleId::Energy,
        code: "energy",
        name: "Energy",
        preferred: true,
        takes_n: false,
        max_n: 0,
        segue: true,
        listable: true,
        rule: &segue::Energy,
    },
    RuleInfo {
        id: RuleId::Tempo,
        code: "tempo",
        name: "Tempo",
        preferred: true,
        takes_n: false,
        max_n: 0,
        segue: true,
        listable: true,
        rule: &segue::Tempo,
    },
    RuleInfo {
        id: RuleId::SoundCode,
        code: "sound_code",
        name: "Sound Code",
        preferred: true,
        takes_n: false,
        max_n: 0,
        segue: true,
        listable: true,
        rule: &segue::SoundCode,
    },
    RuleInfo {
        id: RuleId::MaxSeparationOverride,
        code: "max_separation_override",
        name: "Maximum Separation Override",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &timing::MaxSeparationMarker,
    },
    RuleInfo {
        id: RuleId::PlayWindow,
        code: "play_window",
        name: "Play Window",
        preferred: false,
        takes_n: true,
        max_n: 8,
        segue: false,
        listable: true,
        rule: &history::PlayWindow,
    },
    RuleInfo {
        id: RuleId::YesterdayTitle,
        code: "yesterday_title",
        name: "Yesterday Title",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &history::DayBack(history::Which::Title, history::Day::Yesterday),
    },
    RuleInfo {
        id: RuleId::YesterdayArtist,
        code: "yesterday_artist",
        name: "Yesterday Artist",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &history::DayBack(history::Which::Artist, history::Day::Yesterday),
    },
    RuleInfo {
        id: RuleId::PriorDaySong,
        code: "prior_day",
        name: "Prior Day Song",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &history::DayBack(history::Which::Song, history::Day::Prior),
    },
    RuleInfo {
        id: RuleId::PriorDayTitle,
        code: "prior_day_title",
        name: "Prior Day Title",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &history::DayBack(history::Which::Title, history::Day::Prior),
    },
    RuleInfo {
        id: RuleId::PriorDayArtist,
        code: "prior_day_artist",
        name: "Prior Day Artist",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &history::DayBack(history::Which::Artist, history::Day::Prior),
    },
    RuleInfo {
        id: RuleId::AmPmDrive,
        code: "am_pm_drive",
        name: "AM/PM Drive Protection",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &history::AmPmDrive,
    },
    RuleInfo {
        id: RuleId::AlbumSeparation,
        code: "album",
        name: "Album Separation",
        preferred: true,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &separation::Album,
    },
    RuleInfo {
        id: RuleId::SpecialArtist,
        code: "special_artist",
        name: "Special Artist",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &separation::Special,
    },
    RuleInfo {
        id: RuleId::Mood,
        code: "mood",
        name: "Mood",
        preferred: true,
        takes_n: false,
        max_n: 0,
        segue: true,
        listable: true,
        rule: &segue::Mood,
    },
    RuleInfo {
        id: RuleId::Texture,
        code: "texture",
        name: "Texture",
        preferred: true,
        takes_n: false,
        max_n: 0,
        segue: true,
        listable: true,
        rule: &codes::Texture,
    },
    RuleInfo {
        id: RuleId::Bpm,
        code: "bpm",
        name: "Beats per Minute",
        preferred: true,
        takes_n: false,
        max_n: 0,
        segue: true,
        listable: true,
        rule: &codes::Bpm,
    },
    RuleInfo {
        id: RuleId::Role,
        code: "role",
        name: "Role",
        preferred: true,
        takes_n: false,
        max_n: 0,
        segue: true,
        listable: true,
        rule: &segue::Role,
    },
    RuleInfo {
        id: RuleId::Type,
        code: "type",
        name: "Type",
        preferred: true,
        takes_n: false,
        max_n: 0,
        segue: true,
        listable: true,
        rule: &codes::Sequence(codes::Seq::Type),
    },
    RuleInfo {
        id: RuleId::Era,
        code: "era",
        name: "Era",
        preferred: true,
        takes_n: false,
        max_n: 0,
        segue: true,
        listable: true,
        rule: &codes::Sequence(codes::Seq::Era),
    },
    RuleInfo {
        id: RuleId::ContentQuota,
        code: "content_quota",
        name: "Content Quota",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &codes::ContentQuota,
    },
    RuleInfo {
        id: RuleId::Media,
        code: "media",
        name: "Media Protection",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: true,
        listable: true,
        rule: &codes::Media,
    },
    RuleInfo {
        id: RuleId::ClockOpener,
        code: "clock_opener",
        name: "Clock Opener",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &clockrules::Opener,
    },
    RuleInfo {
        id: RuleId::ClockSoundCodes,
        code: "clock_sound",
        name: "Clock Sound Codes",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &clockrules::SoundCodes,
    },
    RuleInfo {
        id: RuleId::ClockMood,
        code: "clock_mood",
        name: "Clock Mood",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &clockrules::Mood,
    },
    RuleInfo {
        id: RuleId::ClockPattern,
        code: "clock_pattern",
        name: "Clock Pattern",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &clockrules::Pattern,
    },
    RuleInfo {
        id: RuleId::ClockArtist,
        code: "clock_artist",
        name: "Clock Artist",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &clockrules::Artist,
    },
    RuleInfo {
        id: RuleId::FallbackPoint,
        code: "fallback_point",
        name: "Fallback Point",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &clockrules::Marker,
    },
    RuleInfo {
        id: RuleId::RuntimeTesting,
        code: "runtime_testing",
        name: "Runtime Testing",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: true,
        rule: &runtime::RuntimeTesting,
    },
    RuleInfo {
        id: RuleId::PerfectHarmony,
        code: "perfect_harmony",
        name: "Perfect Harmony",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: true,
        listable: true,
        rule: &segue::PerfectHarmony,
    },
    RuleInfo {
        id: RuleId::ReasonableHarmony,
        code: "reasonable_harmony",
        name: "Reasonable Harmony",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: true,
        listable: true,
        rule: &segue::ReasonableHarmony,
    },
    RuleInfo {
        id: RuleId::NoRepeat,
        code: "no_repeat",
        name: "No-Repeat",
        preferred: false,
        takes_n: false,
        max_n: 0,
        segue: false,
        listable: false,
        rule: &clockrules::Marker,
    },
];

pub fn info(id: RuleId) -> &'static RuleInfo {
    REGISTRY
        .iter()
        .find(|r| r.id == id)
        .expect("every rule is registered")
}

/// The result of testing one song against one rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Verdict {
    Pass,
    Fail,
    /// The rule does not apply: no settings for this case, or the song lacks the code the rule
    /// reads. Counts as a pass.
    Skip,
}

/// One rule implementation.
pub trait Rule: Sync {
    fn test(&self, cx: &Cx, r: RuleRef, song: &crate::library::Song) -> Verdict;
}

// ------------------------------------------------------------------ settings (policy 1)

/// Energy settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EnergySettings {
    /// Maximum in a row for each value 1–5; None is no limit.
    pub max_in_row: [Option<u8>; 5],
    pub total_min: u8,
    pub total_max: u8,
    pub step_up: u8,
    pub step_down: u8,
}

/// A tempo code: start and end tempo, each S, M or F.
pub type Tempo = [u8; 2];

/// Forbidden transitions, from the earlier song's code to the later song's.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TempoTable {
    pub forbidden: BTreeSet<(Tempo, Tempo)>,
}

/// How far apart two songs must be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Spacing {
    /// Q-48 default: at most this many songs carrying the code back to back.
    InARow(u8),
    /// End of the earlier song to start of the later one, in minutes.
    Minutes(u16),
    /// At least this many other songs between them.
    Positions(u8),
}

/// Sound code settings for one code.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SoundSettings {
    pub max_per_hour: Option<u8>,
    pub same: Option<Spacing>,
    /// Up to four other codes this code is protected from (one-way).
    pub protect: Vec<(char, Spacing)>,
}

/// Which segue rules still apply across a stopset breaknote.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SegueAcross {
    pub energy: bool,
    pub tempo: bool,
    /// Affects only the in-a-row part of Sound Code.
    pub sound: bool,
    pub mood: bool,
    pub texture: bool,
    /// Q-70: not in the classic window; a switch like the others.
    pub bpm: bool,
    /// Affects only the in-a-row part of Role.
    pub role: bool,
    pub kind: bool,
    pub era: bool,
    /// Affects only the back-to-back part of Media Protection.
    pub media: bool,
    /// Perfect and Reasonable Harmony (SPEC section 25).
    pub harmony: bool,
}

/// A 9 × 9 code table for Type and Era: forbidden (previous, next) pairs and, where a
/// code meets itself, the most in a row. Codes are 1–9.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CodeTable {
    pub forbidden: BTreeSet<(u8, u8)>,
    pub max_in_row: [Option<u8>; 9],
}

impl CodeTable {
    pub fn is_empty(&self) -> bool {
        self.forbidden.is_empty() && self.max_in_row.iter().all(Option::is_none)
    }
}

/// AM/PM drive protection: letters A–H per hour as bits, for yesterday and today.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AmPm {
    pub yesterday: [u8; 24],
    pub today: [u8; 24],
}

impl AmPm {
    pub fn is_empty(&self) -> bool {
        self.yesterday.iter().chain(&self.today).all(|b| *b == 0)
    }
}

/// The time frame of the content quota.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum QuotaFrame {
    Hour,
    Policy,
    Day,
    /// From this hour through that hour of the date.
    Hours(u8, u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ContentQuota {
    pub min: u8,
    pub max: u8,
    pub frame: QuotaFrame,
}

/// How songs with the same media are kept apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MediaProtect {
    BackToBack,
    /// End to start, in seconds.
    Seconds(u32),
}

/// Media protection, per station (Q-74).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MediaSettings {
    /// How many leading characters of the media code to compare, 1–4.
    pub length: u8,
    pub same: MediaProtect,
    /// Up to five: media starting with this character are protected from each other this way.
    pub exceptions: Vec<(char, MediaProtect)>,
}

/// Every rule's settings for policy 1. Durations are seconds. Two-slot arrays are
/// `[normal, Preferred]`.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RuleSettings {
    pub min_separation: BTreeMap<LevelKey, u32>,
    pub yesterday: BTreeMap<CatCode, u32>,
    pub artist: [BTreeMap<CatCode, u32>; 2],
    pub title: [BTreeMap<CatCode, u32>; 2],
    pub artist_group: [BTreeMap<char, u32>; 2],
    pub energy: [Option<EnergySettings>; 2],
    pub tempo: [Option<TempoTable>; 2],
    pub sound: [BTreeMap<char, SoundSettings>; 2],
    pub segue_across_stopsets: SegueAcross,
    // Milestone 2b (SPEC section 15).
    /// Per level, seconds.
    pub max_separation: BTreeMap<LevelKey, u32>,
    /// Per category: seconds before and after.
    pub play_window: BTreeMap<CatCode, (u32, u32)>,
    /// Per category, days.
    pub history_cutoff: BTreeMap<CatCode, u16>,
    pub yesterday_title: BTreeMap<CatCode, u32>,
    pub yesterday_artist: BTreeMap<CatCode, u32>,
    /// Prior day song, title, artist.
    pub prior_day: [BTreeMap<CatCode, u32>; 3],
    /// For each weekday of a position (Weekday::index), its prior day, if the rules run then.
    pub prior_days: [Option<crate::time::Weekday>; 7],
    pub am_pm: AmPm,
    pub album: [BTreeMap<CatCode, u32>; 2],
    /// Artist name to separation in seconds.
    pub special_artist: BTreeMap<String, u32>,
    pub mood: [Option<EnergySettings>; 2],
    /// Forbidden (previous end, next start) texture pairs, 1–5.
    pub texture: [BTreeSet<(u8, u8)>; 2],
    /// BPM ranges: (lowest BPM of the range, maximum percent difference), ascending.
    pub bpm: [Vec<(u8, u8)>; 2],
    pub role: [BTreeMap<char, SoundSettings>; 2],
    pub kind: [CodeTable; 2],
    pub era: [CodeTable; 2],
    pub content: Option<ContentQuota>,
    /// Station-wide; read from policy 1 (Q-74).
    pub media: Option<MediaSettings>,
}

pub const MIN_SEPARATION_MAX: u32 = 45 * 86_400;
pub const YESTERDAY_MAX: u32 = 7 * 3600 + 59 * 60;
pub const SEPARATION_MAX: u32 = 24 * 3600;
pub const MAX_SEPARATION_MAX: u32 = 45 * 86_400;
pub const SPECIAL_ARTIST_MAX: u32 = 45 * 86_400;
pub const PLAY_WINDOW_MAX: u32 = 23 * 3600 + 59 * 60;

/// Per category: unbreakable rules (unordered), then breakable rules, most important first.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PriorityList {
    pub unbreakable: Vec<RuleRef>,
    pub breakable: Vec<RuleRef>,
}

impl PriorityList {
    pub fn contains(&self, r: RuleRef) -> bool {
        self.unbreakable.contains(&r) || self.breakable.contains(&r)
    }
    pub fn has_rule(&self, id: RuleId) -> bool {
        self.unbreakable
            .iter()
            .chain(&self.breakable)
            .any(|r| r.rule == id)
    }
    /// Index of the maximum separation override marker in the breakable list: rules at or
    /// after it are below it.
    pub fn max_sep_marker(&self) -> Option<usize> {
        self.breakable
            .iter()
            .position(|r| r.rule == RuleId::MaxSeparationOverride)
    }
    /// Index of the fallback point marker in the breakable list.
    pub fn fallback_marker(&self) -> Option<usize> {
        self.breakable
            .iter()
            .position(|r| r.rule == RuleId::FallbackPoint)
    }
    /// Every entry, unbreakable first: the order rules are tested in.
    pub fn all(&self) -> impl Iterator<Item = (RuleRef, bool)> + '_ {
        self.unbreakable
            .iter()
            .map(|r| (*r, true))
            .chain(self.breakable.iter().map(|r| (*r, false)))
    }
    /// Check: a rule appears at most once (SPEC section 5).
    pub fn validate(&self) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for (r, _) in self.all() {
            if !seen.insert(r) {
                return Err(format!("rule {r} is on the list twice"));
            }
        }
        for (marker, name) in [
            (RuleId::MaxSeparationOverride, "maximum separation override"),
            (RuleId::FallbackPoint, "fallback point"),
        ] {
            if self.unbreakable.iter().any(|r| r.rule == marker) {
                return Err(format!("the {name} marker goes among the breakable rules"));
            }
        }
        Ok(())
    }
}
