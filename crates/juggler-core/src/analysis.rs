//! The analyses (SPEC section 17): plays over a date/hour range, projected turnovers, category
//! exposure and library statistics. Pure functions over the station state.

use std::collections::{BTreeMap, BTreeSet};

use crate::browse::{TEMPO_SCALE, tempo_index};
use crate::clock::ClockPos;
use crate::ids::{CatCode, LevelKey, SongId};
use crate::library::Song;
use crate::policy::Proportion;
use crate::rules::context::{Timeline, hour_start};
use crate::stack::diggable;
use crate::station::StationState;
use crate::time::{Date, DateHour};

// ---------------------------------------------------------------- ranges

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Span {
    /// Every hour from the first to the last.
    Wrap,
    /// The from–to hours on each date.
    Block,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Range {
    pub from: DateHour,
    pub to: DateHour,
    pub span: Span,
}

impl Range {
    /// Whole dates, wrapped.
    pub fn days(from: Date, to: Date) -> Range {
        Range {
            from: DateHour::new(from, 0),
            to: DateHour::new(to, 23),
            span: Span::Wrap,
        }
    }

    pub fn contains(&self, at: DateHour) -> bool {
        match self.span {
            Span::Wrap => at >= self.from && at <= self.to,
            Span::Block => {
                at.date >= self.from.date
                    && at.date <= self.to.date
                    && at.hour >= self.from.hour.min(self.to.hour)
                    && at.hour <= self.from.hour.max(self.to.hour)
            }
        }
    }

    pub fn hours(&self) -> Vec<DateHour> {
        let mut out = Vec::new();
        let mut d = self.from.date;
        while d <= self.to.date {
            for h in 0..24 {
                let at = DateHour::new(d, h);
                if self.contains(at) {
                    out.push(at);
                }
            }
            d = d.add_days(1);
        }
        out
    }

    pub fn text(&self) -> String {
        format!(
            "{} {:02}:00 to {} {:02}:59 ({})",
            self.from.date,
            self.from.hour,
            self.to.date,
            self.to.hour,
            match self.span {
                Span::Wrap => "wrap",
                Span::Block => "block",
            }
        )
    }
}

/// Every scheduled song in the range: (date-hour, position, song).
pub fn plays(st: &StationState, range: &Range) -> Vec<(DateHour, u8, SongId)> {
    let mut out = Vec::new();
    for (at, h) in st.log.range(range.from..=DateHour::new(range.to.date, 23)) {
        if !range.contains(*at) {
            continue;
        }
        for (i, e) in h.entries.iter().enumerate() {
            if let Some((id, _)) = e.song {
                out.push((*at, i as u8, id));
            }
        }
    }
    out
}

// ---------------------------------------------------------------- clock requests

/// The policy number a projected hour runs under: the clock's use-policy, else the grid's.
fn projected_policy(st: &StationState, at: DateHour) -> u8 {
    st.clock_at(at)
        .and_then(|c| st.clocks.get(&c))
        .and_then(|c| c.policy)
        .unwrap_or_else(|| st.policy.number_at(at))
}

/// Songs, less packeted songs, plus packets, per level of a category.
fn level_items(st: &StationState, cat: CatCode) -> [usize; 3] {
    let mut items = [0usize; 3];
    let mut packets: [BTreeSet<u16>; 3] = Default::default();
    for s in st.library.values().filter(|s| s.category == cat) {
        let l = (s.level as usize).clamp(1, 3) - 1;
        match s.packet {
            Some(p) => {
                packets[l].insert(p);
            }
            None => items[l] += 1,
        }
    }
    for l in 0..3 {
        items[l] += packets[l].len();
    }
    items
}

/// Is a category recycled into this hour (requests ignored, Q-92)?
fn recycled_at(st: &StationState, cat: CatCode, at: DateHour) -> bool {
    st.recycle.on
        && st.recycle.cats.contains(&cat)
        && at.hour >= st.recycle.into.0
        && at.hour <= st.recycle.into.1
}

/// Clock requests per category/level in one hour, from the assigned clock. A blank-level
/// position splits by the scheduler's level shares (Q-92).
pub fn hour_requests(st: &StationState, at: DateHour) -> BTreeMap<LevelKey, f64> {
    let mut out = BTreeMap::new();
    let Some(clock) = st.clock_at(at).and_then(|c| st.clocks.get(&c)) else {
        return out;
    };
    let policy = projected_policy(st, at);
    for pos in &clock.positions {
        let ClockPos::Music { cat, level } = *pos else {
            continue;
        };
        if recycled_at(st, cat, at) {
            continue;
        }
        match level {
            Some(l) => *out.entry(LevelKey::new(cat, l)).or_insert(0.0) += 1.0,
            None => {
                let items = level_items(st, cat);
                let open = [items[0] > 0, items[1] > 0, items[2] > 0];
                let shares =
                    Proportion::shares(st.policy.set(policy).proportions.get(&cat), items, open);
                let total: u64 = shares.iter().sum();
                if total == 0 {
                    continue;
                }
                for (i, s) in shares.iter().enumerate() {
                    if *s > 0 {
                        *out.entry(LevelKey::new(cat, i as u8 + 1)).or_insert(0.0) +=
                            *s as f64 / total as f64;
                    }
                }
            }
        }
    }
    out
}

/// Clock requests per category/level over a range.
pub fn requests(st: &StationState, range: &Range) -> BTreeMap<LevelKey, f64> {
    let mut out = BTreeMap::new();
    for at in range.hours() {
        for (k, n) in hour_requests(st, at) {
            *out.entry(k).or_insert(0.0) += n;
        }
    }
    out
}

/// Each category/level's share of all clock requests in the range.
pub fn exposure(st: &StationState, range: &Range) -> BTreeMap<LevelKey, f64> {
    let r = requests(st, range);
    let total: f64 = r.values().sum();
    if total == 0.0 {
        return BTreeMap::new();
    }
    r.into_iter().map(|(k, n)| (k, n / total)).collect()
}

// ---------------------------------------------------------------- projected turnovers

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Turnover {
    pub key: LevelKey,
    pub recycled: bool,
    pub songs: u32,
    pub in_packets: u32,
    pub packets: u32,
    /// 0–1.
    pub dayparted: f64,
    /// Clock requests over the range.
    pub requests: f64,
    /// Hours in the range.
    pub hours: u32,
}

impl Turnover {
    /// Songs outside packets plus packets: the song positions of the level.
    pub fn positions(&self) -> u32 {
        self.songs - self.in_packets + self.packets
    }
    pub fn effective(&self) -> f64 {
        self.positions() as f64 * (1.0 - self.dayparted)
    }
    pub fn per_hour(&self) -> f64 {
        if self.hours == 0 {
            0.0
        } else {
            self.requests / self.hours as f64
        }
    }
    pub fn per_day(&self) -> f64 {
        self.per_hour() * 24.0
    }
    /// Effective songs ÷ requests per hour, in minutes; none without requests.
    pub fn turnover_minutes(&self) -> Option<u32> {
        let ph = self.per_hour();
        (ph > 0.0).then(|| (self.effective() / ph * 60.0).round() as u32)
    }
}

/// Days, hours and minutes.
pub fn dhm(minutes: u32) -> (u32, u32, u32) {
    (minutes / 1440, minutes / 60 % 24, minutes % 60)
}

/// A level's song positions: a song outside packets, or a packet's songs front first.
fn positions_of(st: &StationState, key: LevelKey) -> Vec<Vec<&Song>> {
    let stack = st.stacks.get(&key).cloned().unwrap_or_default();
    let rank: BTreeMap<SongId, usize> = stack.iter().enumerate().map(|(i, s)| (*s, i)).collect();
    let mut songs: Vec<&Song> = st.level_songs(key).collect();
    songs.sort_by_key(|s| (rank.get(&s.id).copied().unwrap_or(usize::MAX), s.id));
    let mut out: Vec<Vec<&Song>> = Vec::new();
    let mut packet_at: BTreeMap<u16, usize> = BTreeMap::new();
    for s in songs {
        match s.packet {
            Some(p) => match packet_at.get(&p) {
                Some(&i) => out[i].push(s),
                None => {
                    packet_at.insert(p, out.len());
                    out.push(vec![s]);
                }
            },
            None => out.push(vec![s]),
        }
    }
    out
}

fn restricted(st: &StationState, s: &Song, at: DateHour) -> bool {
    s.daypart_grid
        .and_then(|g| st.daypart_grids.get(&g))
        .is_some_and(|g| g.restricted[at.date.weekday().index()][at.hour as usize])
}

/// Is a song position (a song, or a packet front first) unavailable in this hour (Q-92)?
fn position_restricted(st: &StationState, pos: &[&Song], at: DateHour, limit: u16) -> bool {
    match pos.first().and_then(|s| s.packet) {
        Some(p) if !diggable(p, limit) => restricted(st, pos[0], at),
        _ => pos.iter().all(|s| restricted(st, s, at)),
    }
}

fn digging_limit(st: &StationState) -> u16 {
    crate::report::get_setting(st, crate::report::setting::DIGGABLE_LIMIT)
        .parse()
        .unwrap_or(crate::stack::DIGGABLE_LIMIT)
}

/// Song positions of a level available in an hour.
pub fn supply(st: &StationState, key: LevelKey, at: DateHour) -> u32 {
    let limit = digging_limit(st);
    positions_of(st, key)
        .iter()
        .filter(|p| !position_restricted(st, p, at, limit))
        .map(|p| p.len() as u32)
        .sum()
}

/// One row per category/level with songs.
pub fn projected(st: &StationState, range: &Range) -> Vec<Turnover> {
    let hours = range.hours();
    let reqs = requests(st, range);
    let limit = digging_limit(st);
    let keys: BTreeSet<LevelKey> = st.library.values().map(|s| s.key()).collect();
    keys.into_iter()
        .map(|key| {
            let songs: Vec<&Song> = st.level_songs(key).collect();
            let in_packets = songs.iter().filter(|s| s.packet.is_some()).count() as u32;
            let packets = songs
                .iter()
                .filter_map(|s| s.packet)
                .collect::<BTreeSet<_>>()
                .len() as u32;
            let positions = positions_of(st, key);
            let mut out_hours = 0u64;
            if !hours.is_empty() {
                for p in &positions {
                    // Songs without a grid are never restricted: skip the hour walk.
                    if p.iter().all(|s| s.daypart_grid.is_none()) {
                        continue;
                    }
                    out_hours += hours
                        .iter()
                        .filter(|at| position_restricted(st, p, **at, limit))
                        .count() as u64;
                }
            }
            let denom = positions.len() as u64 * hours.len() as u64;
            Turnover {
                key,
                recycled: hours.iter().any(|at| recycled_at(st, key.cat, *at)),
                songs: songs.len() as u32,
                in_packets,
                packets,
                dayparted: if denom == 0 {
                    0.0
                } else {
                    out_hours as f64 / denom as f64
                },
                requests: reqs.get(&key).copied().unwrap_or(0.0),
                hours: hours.len() as u32,
            }
        })
        .collect()
}

// ---------------------------------------------------------------- library statistics

/// The BPM ranges of policy 1: each starts at its setting and runs to the next start.
pub fn bpm_ranges(st: &StationState) -> Vec<(u8, u8)> {
    let starts: Vec<u8> = st.policy.set(1).rules.bpm[0]
        .iter()
        .map(|(s, _)| *s)
        .collect();
    starts
        .iter()
        .enumerate()
        .map(|(i, lo)| {
            let hi = starts
                .get(i + 1)
                .map(|n| n.saturating_sub(1))
                .unwrap_or(250);
            (*lo, hi.max(*lo))
        })
        .collect()
}

/// A characteristic the library statistics count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Stat {
    Energy,
    Mood,
    Tempo,
    TempoStart,
    TempoEnd,
    TextureStart,
    TextureEnd,
    Bpm,
    ArtistGroups,
    SoundCodes,
    Roles,
    Opener,
    Type,
    Era,
    Content,
    Media,
}

impl Stat {
    pub const ALL: [Stat; 16] = [
        Stat::Energy,
        Stat::Mood,
        Stat::Tempo,
        Stat::TempoStart,
        Stat::TempoEnd,
        Stat::TextureStart,
        Stat::TextureEnd,
        Stat::Bpm,
        Stat::ArtistGroups,
        Stat::SoundCodes,
        Stat::Roles,
        Stat::Opener,
        Stat::Type,
        Stat::Era,
        Stat::Content,
        Stat::Media,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Stat::Energy => "Energy",
            Stat::Mood => "Mood",
            Stat::Tempo => "Tempo",
            Stat::TempoStart => "Start tempo",
            Stat::TempoEnd => "End tempo",
            Stat::TextureStart => "Start texture",
            Stat::TextureEnd => "End texture",
            Stat::Bpm => "BPM ranges",
            Stat::ArtistGroups => "Artist groups",
            Stat::SoundCodes => "Sound codes",
            Stat::Roles => "Roles",
            Stat::Opener => "Opener",
            Stat::Type => "Type",
            Stat::Era => "Era",
            Stat::Content => "Content",
            Stat::Media => "Media",
        }
    }

    /// The codes listed, in order; the "no code" row is added separately.
    fn codes(self, st: &StationState) -> Vec<String> {
        let digits = |n: u8| (1..=n).map(|i| i.to_string()).collect::<Vec<_>>();
        let letters = |lower: bool| {
            let mut v: Vec<String> = ('A'..='Z').map(String::from).collect();
            if lower {
                v.extend(('a'..='z').map(String::from));
            }
            v
        };
        let used = |f: fn(&Song) -> Option<&str>| -> Vec<String> {
            st.library
                .values()
                .filter_map(f)
                .map(str::to_string)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        };
        match self {
            Stat::Energy | Stat::Mood | Stat::TextureStart | Stat::TextureEnd => digits(5),
            Stat::Tempo => TEMPO_SCALE.iter().map(|s| s.to_string()).collect(),
            Stat::TempoStart | Stat::TempoEnd => ["S", "M", "F"].map(String::from).to_vec(),
            Stat::Bpm => bpm_ranges(st)
                .iter()
                .map(|(lo, hi)| format!("{lo}-{hi}"))
                .collect(),
            Stat::ArtistGroups | Stat::SoundCodes => letters(true),
            Stat::Roles | Stat::Opener => letters(false),
            Stat::Type => used(|s| s.kind.as_deref()),
            Stat::Era => used(|s| s.era.as_deref()),
            Stat::Content => vec!["Y".into(), "N".into()],
            Stat::Media => used(|s| s.media.as_deref()),
        }
    }

    /// Does a song carry a code? `None`: the song has no code for this characteristic.
    pub fn has(self, s: &Song, code: &str) -> bool {
        let first = |v: &Option<String>, i: usize| {
            v.as_deref()
                .and_then(|t| t.chars().nth(i))
                .is_some_and(|c| c.to_string().eq_ignore_ascii_case(code))
        };
        match self {
            Stat::Energy => s.energy.map(|n| n.to_string()).as_deref() == Some(code),
            Stat::Mood => s.mood.map(|n| n.to_string()).as_deref() == Some(code),
            Stat::Tempo => s
                .tempo
                .as_deref()
                .is_some_and(|t| t.eq_ignore_ascii_case(code)),
            Stat::TempoStart => first(&s.tempo, 0),
            Stat::TempoEnd => first(&s.tempo, 1),
            Stat::TextureStart => first(&s.texture, 0),
            Stat::TextureEnd => first(&s.texture, 1),
            Stat::Bpm => {
                let Some((lo, hi)) = code.split_once('-') else {
                    return false;
                };
                let (lo, hi) = (lo.parse().unwrap_or(0u8), hi.parse().unwrap_or(0u8));
                s.bpm.is_some_and(|b| b >= lo && b <= hi)
            }
            Stat::ArtistGroups => s.artist_groups.contains(code),
            Stat::SoundCodes => s.sound_codes.contains(code),
            Stat::Roles => s.roles.contains(code),
            Stat::Opener => s.opener.as_deref().is_some_and(|o| o.contains(code)),
            Stat::Type => s.kind.as_deref() == Some(code),
            Stat::Era => s.era.as_deref() == Some(code),
            Stat::Content => (s.content && code == "Y") || (!s.content && code == "N"),
            Stat::Media => s.media.as_deref() == Some(code),
        }
    }

    /// Does the song carry any code for this characteristic? Content: always.
    pub fn coded(self, s: &Song) -> bool {
        match self {
            Stat::Energy => s.energy.is_some(),
            Stat::Mood => s.mood.is_some(),
            Stat::Tempo | Stat::TempoStart | Stat::TempoEnd => s.tempo.is_some(),
            Stat::TextureStart | Stat::TextureEnd => s.texture.is_some(),
            Stat::Bpm => s.bpm.is_some(),
            Stat::ArtistGroups => !s.artist_groups.is_empty(),
            Stat::SoundCodes => !s.sound_codes.is_empty(),
            Stat::Roles => !s.roles.is_empty(),
            Stat::Opener => s.opener.is_some(),
            Stat::Type => s.kind.is_some(),
            Stat::Era => s.era.is_some(),
            Stat::Content => true,
            Stat::Media => s.media.is_some(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CodeStat {
    /// Empty for the "no code" row.
    pub code: String,
    pub count: u32,
    /// Share of the library, 0–1.
    pub share: f64,
    /// Share weighted by each category/level's exposure, 0–1.
    pub weighted: f64,
}

/// Count, share and weighted share of each code.
pub fn library_stats(
    st: &StationState,
    stat: Stat,
    exposure: &BTreeMap<LevelKey, f64>,
) -> Vec<CodeStat> {
    let total = st.library.len() as f64;
    let mut per_key: BTreeMap<LevelKey, u32> = BTreeMap::new();
    for s in st.library.values() {
        *per_key.entry(s.key()).or_insert(0) += 1;
    }
    let row = |code: String, pred: &dyn Fn(&Song) -> bool| {
        let mut count = 0;
        let mut by_key: BTreeMap<LevelKey, u32> = BTreeMap::new();
        for s in st.library.values().filter(|s| pred(s)) {
            count += 1;
            *by_key.entry(s.key()).or_insert(0) += 1;
        }
        let weighted = by_key
            .iter()
            .map(|(k, n)| exposure.get(k).copied().unwrap_or(0.0) * *n as f64 / per_key[k] as f64)
            .sum();
        CodeStat {
            code,
            count,
            share: if total == 0.0 {
                0.0
            } else {
                count as f64 / total
            },
            weighted,
        }
    };
    let mut out: Vec<CodeStat> = stat
        .codes(st)
        .into_iter()
        .map(|c| {
            let c2 = c.clone();
            row(c, &move |s: &Song| stat.has(s, &c2))
        })
        .collect();
    if stat != Stat::Content {
        out.push(row(String::new(), &|s: &Song| !stat.coded(s)));
    }
    out
}

/// Songs with a property in each level of each category, and the category's songs.
pub fn distribution(
    st: &StationState,
    pred: impl Fn(&Song) -> bool,
) -> BTreeMap<CatCode, ([u32; 3], u32)> {
    let mut out: BTreeMap<CatCode, ([u32; 3], u32)> = st
        .policy
        .categories
        .keys()
        .map(|c| (*c, ([0; 3], 0)))
        .collect();
    for s in st.library.values() {
        let e = out.entry(s.category).or_insert(([0; 3], 0));
        e.1 += 1;
        if pred(s) {
            e.0[(s.level as usize).clamp(1, 3) - 1] += 1;
        }
    }
    out
}

/// Average runtime in seconds per category/level.
pub fn runtime_averages(st: &StationState) -> BTreeMap<LevelKey, u32> {
    let mut sums: BTreeMap<LevelKey, (u64, u64)> = BTreeMap::new();
    for s in st.library.values() {
        let e = sums.entry(s.key()).or_insert((0, 0));
        e.0 += s.runtime.0 as u64;
        e.1 += 1;
    }
    sums.into_iter()
        .map(|(k, (t, n))| (k, (t / n.max(1)) as u32))
        .collect()
}

// ---------------------------------------------------------------- frequency and dayparts

pub const SCALES: [u32; 7] = [8, 15, 30, 60, 120, 240, 480];

/// The double-line bar for a frequency graph: one tick per play up to 60, then 2, 4, 8 plays a
/// tick; `*` past the scale.
pub fn bar(plays: u32, scale: u32) -> String {
    let per = (scale / 60).max(1);
    let mut s = "=".repeat((plays.min(scale) / per) as usize);
    if plays > scale {
        s.push('*');
    }
    s
}

/// Plays per date of a group of songs in an hour range of each day.
pub fn frequency(
    st: &StationState,
    songs: &[SongId],
    hours: (u8, u8),
    from: Date,
    to: Date,
) -> Vec<(Date, u32)> {
    let set: BTreeSet<SongId> = songs.iter().copied().collect();
    let range = Range {
        from: DateHour::new(from, hours.0),
        to: DateHour::new(to, hours.1),
        span: Span::Block,
    };
    let mut counts: BTreeMap<Date, u32> = BTreeMap::new();
    let mut d = from;
    while d <= to {
        counts.insert(d, 0);
        d = d.add_days(1);
    }
    for (at, _, id) in plays(st, &range) {
        if set.contains(&id) {
            *counts.entry(at.date).or_insert(0) += 1;
        }
    }
    counts.into_iter().collect()
}

/// Plays by weekday (Monday first) and station daypart 1–9.
pub fn daypart_distribution(st: &StationState, songs: &[SongId], range: &Range) -> [[u32; 9]; 7] {
    let set: BTreeSet<SongId> = songs.iter().copied().collect();
    let mut out = [[0u32; 9]; 7];
    for (at, _, id) in plays(st, range) {
        if !set.contains(&id) {
            continue;
        }
        let wd = at.date.weekday().index();
        let dp = st.dayparts.cells[wd][at.hour as usize];
        if (1..=9).contains(&dp) {
            out[wd][dp as usize - 1] += 1;
        }
    }
    out
}

// ---------------------------------------------------------------- most frequently played

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Rank {
    Ids,
    Artist1,
    Artists,
    Albums,
    Titles,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Ranked {
    pub name: String,
    pub plays: u32,
    /// Songs in the library by the artist, from the album or with the title; 1 for an ID.
    pub songs: u32,
    pub id: Option<SongId>,
}

/// Rank the selected songs, or their artists, albums or titles, by plays in the range; items
/// with no plays come last.
pub fn most_played(st: &StationState, songs: &[SongId], rank: Rank, range: &Range) -> Vec<Ranked> {
    let set: BTreeSet<SongId> = songs.iter().copied().collect();
    let mut per_song: BTreeMap<SongId, u32> = set.iter().map(|i| (*i, 0)).collect();
    for (_, _, id) in plays(st, range) {
        if let Some(n) = per_song.get_mut(&id) {
            *n += 1;
        }
    }
    let names = |s: &Song| -> Vec<String> {
        match rank {
            Rank::Ids => vec![s.id.to_string()],
            Rank::Artist1 => vec![s.artist1.clone()],
            Rank::Artists => std::iter::once(s.artist1.clone())
                .chain(s.artist2.clone())
                .collect(),
            Rank::Albums => s.album.clone().into_iter().collect(),
            Rank::Titles => vec![s.title.clone()],
        }
    };
    let mut rows: BTreeMap<String, Ranked> = BTreeMap::new();
    for (id, n) in &per_song {
        let Some(s) = st.library.get(id) else {
            continue;
        };
        for name in names(s) {
            let r = rows.entry(name.clone()).or_insert(Ranked {
                name,
                plays: 0,
                songs: 0,
                id: (rank == Rank::Ids).then_some(*id),
            });
            r.plays += n;
        }
    }
    for r in rows.values_mut() {
        r.songs = match rank {
            Rank::Ids => 1,
            _ => st
                .library
                .values()
                .filter(|s| names(s).contains(&r.name))
                .count() as u32,
        };
    }
    let mut out: Vec<Ranked> = rows.into_values().collect();
    out.sort_by(|a, b| {
        b.plays.cmp(&a.plays).then_with(|| match (a.id, b.id) {
            (Some(x), Some(y)) => x.cmp(&y),
            _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        })
    });
    out
}

// ---------------------------------------------------------------- rotation history

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RotationRow {
    pub id: SongId,
    /// Dayparts of the last five plays, newest first.
    pub dayparts: Vec<u8>,
    pub per_daypart: [u32; 9],
    pub total: u32,
    /// For each daypart, the hour numbers of the last five plays in it, newest first.
    pub hours: [Vec<u8>; 9],
}

/// An hour's number within its daypart on that weekday, from 1.
fn hour_in_daypart(st: &StationState, at: DateHour) -> u8 {
    let row = &st.dayparts.cells[at.date.weekday().index()];
    let dp = row[at.hour as usize];
    row[..=at.hour as usize]
        .iter()
        .filter(|&&x| x == dp)
        .count() as u8
}

/// Per song of a category (or every song), sorted by plays then ID.
pub fn rotation_history(
    st: &StationState,
    cat: Option<CatCode>,
    range: &Range,
) -> Vec<RotationRow> {
    let mut by_song: BTreeMap<SongId, Vec<DateHour>> = st
        .library
        .values()
        .filter(|s| cat.is_none_or(|c| s.category == c))
        .map(|s| (s.id, Vec::new()))
        .collect();
    for (at, _, id) in plays(st, range) {
        if let Some(v) = by_song.get_mut(&id) {
            v.push(at);
        }
    }
    let mut out: Vec<RotationRow> = by_song
        .into_iter()
        .map(|(id, mut ats)| {
            ats.sort();
            let mut row = RotationRow {
                id,
                dayparts: Vec::new(),
                per_daypart: [0; 9],
                total: ats.len() as u32,
                hours: Default::default(),
            };
            for at in ats.iter().rev() {
                let dp = st.dayparts.cells[at.date.weekday().index()][at.hour as usize];
                if !(1..=9).contains(&dp) {
                    continue;
                }
                row.per_daypart[dp as usize - 1] += 1;
                if row.dayparts.len() < 5 {
                    row.dayparts.push(dp);
                }
                let h = &mut row.hours[dp as usize - 1];
                if h.len() < 5 {
                    h.push(hour_in_daypart(st, *at));
                }
            }
            row
        })
        .collect();
    out.sort_by(|a, b| b.total.cmp(&a.total).then(a.id.cmp(&b.id)));
    out
}

/// `21432 4`: up to five numbers newest first (10 and up as A, B, …), padded with 0, and how
/// many differ.
pub fn rot_string(v: &[u8]) -> String {
    let mut s: String = v
        .iter()
        .take(5)
        .map(|&n| match n {
            0..=9 => (b'0' + n) as char,
            _ => (b'A' + n - 10) as char,
        })
        .collect();
    while s.len() < 5 {
        s.push('0');
    }
    let distinct = v.iter().take(5).collect::<BTreeSet<_>>().len();
    format!("{s} {distinct}")
}

// ---------------------------------------------------------------- artist/title analyses

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TimedPlay {
    pub at: DateHour,
    /// Seconds from the top of the hour.
    pub offset: u32,
}

impl TimedPlay {
    fn abs(&self) -> i64 {
        hour_start(self.at) + self.offset as i64
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PlayRow {
    pub name: String,
    pub id: Option<SongId>,
    /// Chronological.
    pub plays: Vec<TimedPlay>,
    /// Shortest gap between two counted plays, seconds.
    pub min_sep: Option<u32>,
    /// With three plays or more, the pair (indexes into `plays`) at the shortest gap.
    pub marks: Option<(usize, usize)>,
}

fn timed_plays(st: &StationState, range: &Range) -> Vec<(TimedPlay, SongId)> {
    let tl = Timeline::new(st);
    plays(st, range)
        .into_iter()
        .map(|(at, i, id)| {
            let (start, _) = tl.time((at, i));
            (
                TimedPlay {
                    at,
                    offset: (start - hour_start(at)).max(0) as u32,
                },
                id,
            )
        })
        .collect()
}

/// Fill min sep and marks. `twofer`: a play within ten minutes of the last counted one does
/// not count.
fn separation(row: &mut PlayRow, twofer: bool) {
    row.plays.sort_by_key(|p| (p.at, p.offset));
    let mut counted: Vec<usize> = Vec::new();
    for (i, p) in row.plays.iter().enumerate() {
        if twofer
            && let Some(&last) = counted.last()
            && p.abs() - row.plays[last].abs() < 600
        {
            continue;
        }
        counted.push(i);
    }
    let mut best: Option<(i64, usize, usize)> = None;
    for w in counted.windows(2) {
        let gap = row.plays[w[1]].abs() - row.plays[w[0]].abs();
        if best.is_none_or(|(g, _, _)| gap < g) {
            best = Some((gap, w[0], w[1]));
        }
    }
    row.min_sep = best.map(|(g, _, _)| g as u32);
    row.marks = best.filter(|_| counted.len() >= 3).map(|(_, a, b)| (a, b));
}

fn alpha(rows: &mut [PlayRow]) {
    rows.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
}

/// Every song played in the range, by title.
pub fn title_analysis(st: &StationState, range: &Range) -> Vec<PlayRow> {
    let mut by: BTreeMap<SongId, Vec<TimedPlay>> = BTreeMap::new();
    for (p, id) in timed_plays(st, range) {
        by.entry(id).or_default().push(p);
    }
    let mut rows: Vec<PlayRow> = by
        .into_iter()
        .filter_map(|(id, plays)| {
            let s = st.library.get(&id)?;
            let mut r = PlayRow {
                name: s.title.clone(),
                id: Some(id),
                plays,
                min_sep: None,
                marks: None,
            };
            separation(&mut r, false);
            Some(r)
        })
        .collect();
    alpha(&mut rows);
    rows
}

/// Every artist played in the range, either slot.
pub fn artist_analysis(st: &StationState, range: &Range) -> Vec<PlayRow> {
    let mut by: BTreeMap<String, Vec<TimedPlay>> = BTreeMap::new();
    for (p, id) in timed_plays(st, range) {
        let Some(s) = st.library.get(&id) else {
            continue;
        };
        for a in std::iter::once(&s.artist1).chain(s.artist2.as_ref()) {
            by.entry(a.clone()).or_default().push(p);
        }
    }
    let mut rows: Vec<PlayRow> = by
        .into_iter()
        .map(|(name, plays)| {
            let mut r = PlayRow {
                name,
                id: None,
                plays,
                min_sep: None,
                marks: None,
            };
            separation(&mut r, true);
            r
        })
        .collect();
    alpha(&mut rows);
    rows
}

/// Each artist with the titles played under it.
pub fn titles_by_artist(st: &StationState, range: &Range) -> Vec<(PlayRow, Vec<PlayRow>)> {
    let titles = title_analysis(st, range);
    artist_analysis(st, range)
        .into_iter()
        .map(|a| {
            let mut ts: Vec<PlayRow> = titles
                .iter()
                .filter(|t| {
                    t.id.and_then(|i| st.library.get(&i))
                        .is_some_and(|s| s.has_artist(&a.name))
                })
                .cloned()
                .collect();
            alpha(&mut ts);
            (a, ts)
        })
        .collect()
}

/// Most plays first, then alphabetical.
pub fn by_frequency(rows: &mut [PlayRow]) {
    rows.sort_by(|a, b| {
        b.plays
            .len()
            .cmp(&a.plays.len())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then(a.id.cmp(&b.id))
    });
}

/// `D:HH:MM`.
pub fn sep_text(secs: u32) -> String {
    let m = secs / 60;
    format!("{}:{:02}:{:02}", m / 1440, m / 60 % 24, m % 60)
}

// ---------------------------------------------------------------- schedule composition

/// The average of tempo codes on the 1–9 scale, rounded to the nearest code.
pub fn tempo_average(codes: &[&str]) -> Option<&'static str> {
    let v: Vec<i64> = codes.iter().filter_map(|c| tempo_index(c)).collect();
    if v.is_empty() {
        return None;
    }
    let n = v.len() as i64;
    let sum: i64 = v.iter().sum();
    let idx = (2 * sum + n) / (2 * n);
    Some(TEMPO_SCALE[(idx.clamp(1, 9) - 1) as usize])
}

/// The songs and total time of one generated hour.
pub fn hour_songs(st: &StationState, at: DateHour) -> Vec<&Song> {
    st.log
        .get(&at)
        .map(|h| {
            h.entries
                .iter()
                .filter_map(|e| e.song.and_then(|(id, _)| st.library.get(&id)))
                .collect()
        })
        .unwrap_or_default()
}
