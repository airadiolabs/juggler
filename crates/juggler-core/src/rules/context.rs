//! What a rule sees: the working log with projected air times, the play history indexes, and
//! the position being filled.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasherDefault, Hasher};

use crate::clock::ClockPos;
use crate::daypart::{REGION_ALL, REGION_BLANK, RegionRule, shares_region};
use crate::ids::{CatCode, LevelKey, SongId};
use crate::library::Song;
use crate::log::{GeneratedHour, Placed};
use crate::policy::PolicySet;
use crate::rules::{MediaSettings, QuotaFrame, RuleSettings, SegueAcross};
use crate::station::StationState;
use crate::time::{Date, DateHour};

/// A position in the log. Ordering is air order.
pub type Slot = (DateHour, u8);

/// Seconds since 1970-01-01 00:00 station time.
pub type Abs = i64;

pub fn hour_start(at: DateHour) -> Abs {
    at.date.0 as i64 * 86_400 + at.hour as i64 * 3600
}

/// A small, fast, deterministic hasher for the timeline's lookups, which run for every song
/// tested. The keys are not attacker-controlled, so a keyed hash buys nothing here.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct FxHasher(u64);

impl Hasher for FxHasher {
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut b = [0u8; 8];
            b[..chunk.len()].copy_from_slice(chunk);
            self.write_u64(u64::from_le_bytes(b));
        }
    }
    fn write_u8(&mut self, n: u8) {
        self.write_u64(n as u64);
    }
    fn write_u16(&mut self, n: u16) {
        self.write_u64(n as u64);
    }
    fn write_u32(&mut self, n: u32) {
        self.write_u64(n as u64);
    }
    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

type Map<K, V> = HashMap<K, V, BuildHasherDefault<FxHasher>>;

/// The working log and everything derived from it. The engine and the manual scheduler change
/// the log through it so the air times and indexes stay current; rules only read it. It owns
/// its data, so a screen can keep one between keys; the station state is passed in.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Timeline {
    pub log: BTreeMap<DateHour, GeneratedHour>,
    /// Per hour, per entry: (start, end) in seconds from the top of the hour.
    times: Map<DateHour, Vec<(u32, u32)>>,
    by_song: Map<SongId, Vec<Slot>>,
    by_artist: Map<String, Vec<Slot>>,
    by_title: Map<String, Vec<Slot>>,
    by_album: Map<String, Vec<Slot>>,
    by_group: Map<char, Vec<Slot>>,
    avg_level: Map<LevelKey, u32>,
    avg_cat: Map<CatCode, u32>,
    /// The whole library's average, for special positions.
    avg_all: u32,
    /// Number of dayparts a song with this daypart grid can play in.
    playable: Map<Option<u8>, usize>,
}

const DEFAULT_AVERAGE: u32 = 210; // 3:30, the starting average

fn insert_sorted(v: &mut Vec<Slot>, s: Slot) {
    let i = v.partition_point(|x| *x < s);
    if v.get(i) != Some(&s) {
        v.insert(i, s);
    }
}

fn remove_sorted(v: &mut Vec<Slot>, s: Slot) {
    if let Ok(i) = v.binary_search(&s) {
        v.remove(i);
    }
}

impl Timeline {
    pub fn new(st: &StationState) -> Timeline {
        Timeline::with_log(st, st.log.clone())
    }

    /// A timeline over part of the log: the hours from `from` to `to`. The manual scheduler
    /// uses this so opening a day does not copy a year of log.
    pub fn around(st: &StationState, from: Date, to: Date) -> Timeline {
        let log = st
            .log
            .range(DateHour::new(from, 0)..=DateHour::new(to, 23))
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        Timeline::with_log(st, log)
    }

    fn with_log(st: &StationState, log: BTreeMap<DateHour, GeneratedHour>) -> Timeline {
        let mut sums: HashMap<LevelKey, (u64, u64)> = HashMap::new();
        let mut cat_sums: HashMap<CatCode, (u64, u64)> = HashMap::new();
        let n_all = st.library.len() as u64;
        let avg_all = st
            .library
            .values()
            .map(|s| s.runtime.0 as u64)
            .sum::<u64>()
            .checked_div(n_all)
            .map_or(DEFAULT_AVERAGE, |a| a as u32);
        for s in st.library.values() {
            let e = sums.entry(s.key()).or_default();
            e.0 += s.runtime.0 as u64;
            e.1 += 1;
            let c = cat_sums.entry(s.category).or_default();
            c.0 += s.runtime.0 as u64;
            c.1 += 1;
        }
        // Averages are computed live from the library (SPEC section 3, time model).
        let avg_level = sums
            .into_iter()
            .map(|(k, (t, n))| (k, (t / n) as u32))
            .collect();
        let avg_cat = cat_sums
            .into_iter()
            .map(|(k, (t, n))| (k, (t / n) as u32))
            .collect();
        let mut tl = Timeline {
            log,
            times: Map::default(),
            by_song: Map::default(),
            by_artist: Map::default(),
            by_title: Map::default(),
            by_album: Map::default(),
            by_group: Map::default(),
            avg_level,
            avg_cat,
            avg_all,
            playable: std::iter::once(None)
                .chain(st.daypart_grids.keys().copied().map(Some))
                .map(|g| {
                    (
                        g,
                        st.dayparts
                            .playable(g.and_then(|g| st.daypart_grids.get(&g)))
                            .len(),
                    )
                })
                .collect(),
        };
        let hours: Vec<DateHour> = tl.log.keys().copied().collect();
        for at in hours {
            tl.retime(st, at);
            let entries = tl.log[&at].entries.clone();
            for (i, e) in entries.iter().enumerate() {
                if let Some((id, _)) = e.song {
                    tl.index(st, id, (at, i as u8), true);
                }
            }
        }
        tl
    }

    fn index(&mut self, st: &StationState, id: SongId, slot: Slot, add: bool) {
        let Some(song) = st.library.get(&id) else {
            return;
        };
        let op = if add { insert_sorted } else { remove_sorted };
        op(self.by_song.entry(id).or_default(), slot);
        op(
            self.by_artist.entry(song.artist1.clone()).or_default(),
            slot,
        );
        if let Some(a2) = song.artist2.as_deref() {
            op(self.by_artist.entry(a2.to_string()).or_default(), slot);
        }
        op(self.by_title.entry(song.title.clone()).or_default(), slot);
        if let Some(a) = song.album.as_deref().filter(|a| !a.is_empty()) {
            op(self.by_album.entry(a.to_string()).or_default(), slot);
        }
        for g in song.artist_groups.chars() {
            op(self.by_group.entry(g).or_default(), slot);
        }
    }

    /// The runtime an entry occupies: the song's, or the requested level's average for an
    /// empty music position, or the breaknote's.
    pub fn entry_runtime(&self, st: &StationState, pos: ClockPos, song: Option<SongId>) -> u32 {
        if let Some(s) = song.and_then(|id| st.library.get(&id)) {
            return s.runtime.0;
        }
        match pos {
            ClockPos::Breaknote(n) => st.breaknotes.get(&n).map(|b| b.runtime.0).unwrap_or(0),
            ClockPos::Music { cat, level } => level
                .and_then(|l| self.avg_level.get(&LevelKey::new(cat, l)))
                .or_else(|| self.avg_cat.get(&cat))
                .copied()
                .unwrap_or(DEFAULT_AVERAGE),
            ClockPos::Theme(_)
            | ClockPos::Twofer
            | ClockPos::Float
            | ClockPos::Timing
            | ClockPos::Artist => self.avg_all,
        }
    }

    /// Recompute the projected air times of one hour.
    fn retime(&mut self, st: &StationState, at: DateHour) {
        let Some(h) = self.log.get(&at) else {
            self.times.remove(&at);
            return;
        };
        let mut t = 0u32;
        let mut v = Vec::with_capacity(h.entries.len());
        for e in &h.entries {
            // An empty Add position is not on the air until it is added (Q-82).
            let d = if e.song.is_none() && matches!(e.rules.status, crate::clock::Status::Add(_)) {
                0
            } else {
                self.entry_runtime(st, e.pos, e.song.map(|s| s.0))
            };
            v.push((t, t + d));
            t += d;
        }
        self.times.insert(at, v);
    }

    /// Generate an hour from a clock if it is not generated yet.
    pub fn generate(&mut self, st: &StationState, at: DateHour, hour: GeneratedHour) {
        self.replace_hour(st, at, Some(hour));
    }

    pub fn place(&mut self, st: &StationState, slot: Slot, id: SongId, placed: Placed) {
        let (at, i) = slot;
        if let Some(old) = self.log.get(&at).and_then(|h| h.entries[i as usize].song) {
            self.index(st, old.0, slot, false);
        }
        if let Some(h) = self.log.get_mut(&at) {
            h.entries[i as usize].song = Some((id, placed));
        }
        self.index(st, id, slot, true);
        self.retime(st, at);
    }

    /// Replace (or remove) a whole hour, keeping the indexes right. Used for manual edits that
    /// insert, delete or move positions.
    pub fn replace_hour(&mut self, st: &StationState, at: DateHour, hour: Option<GeneratedHour>) {
        if let Some(old) = self.log.remove(&at) {
            for (i, e) in old.entries.iter().enumerate() {
                if let Some((id, _)) = e.song {
                    self.index(st, id, (at, i as u8), false);
                }
            }
        }
        if let Some(h) = hour {
            for (i, e) in h.entries.iter().enumerate() {
                if let Some((id, _)) = e.song {
                    self.index(st, id, (at, i as u8), true);
                }
            }
            self.log.insert(at, h);
        }
        self.retime(st, at);
    }

    pub fn song_id_at(&self, slot: Slot) -> Option<SongId> {
        Some(self.log.get(&slot.0)?.entries.get(slot.1 as usize)?.song?.0)
    }

    /// (start, end) of a slot in absolute seconds.
    pub fn time(&self, slot: Slot) -> (Abs, Abs) {
        let base = hour_start(slot.0);
        match self.times.get(&slot.0).and_then(|v| v.get(slot.1 as usize)) {
            Some(&(s, e)) => (base + s as i64, base + e as i64),
            None => (base, base),
        }
    }

    pub fn plays_of(&self, id: SongId) -> &[Slot] {
        self.by_song.get(&id).map(Vec::as_slice).unwrap_or(&[])
    }
    pub fn plays_of_artist(&self, name: &str) -> &[Slot] {
        self.by_artist.get(name).map(Vec::as_slice).unwrap_or(&[])
    }
    pub fn plays_of_title(&self, title: &str) -> &[Slot] {
        self.by_title.get(title).map(Vec::as_slice).unwrap_or(&[])
    }
    pub fn plays_of_album(&self, album: &str) -> &[Slot] {
        self.by_album.get(album).map(Vec::as_slice).unwrap_or(&[])
    }
    pub fn plays_of_group(&self, g: char) -> &[Slot] {
        self.by_group.get(&g).map(Vec::as_slice).unwrap_or(&[])
    }

    /// How many dayparts a song can play in, given its daypart grid.
    pub fn playable_dayparts(&self, grid: Option<u8>) -> usize {
        self.playable
            .get(&grid)
            .or_else(|| self.playable.get(&None))
            .copied()
            .unwrap_or(0)
    }
}

/// A neighbouring music position.
#[derive(Clone, Copy, Debug)]
pub enum Neighbour<'a> {
    Song(&'a Song, Slot),
    Empty(Slot),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Dir {
    Back,
    Forward,
}

/// How many neighbouring positions each side are walked once per position and shared by every
/// candidate tested there.
const CACHED: usize = 24;
/// How many songs the far walk collects.
const FAR: usize = 100;

/// Songs found by the far walk, and whether it reached the end of the generated log.
type FarSongs<'a> = (Vec<(&'a Song, Slot)>, bool);

/// The position being filled, as rules see it.
pub struct Cx<'t, 'a> {
    pub st: &'a StationState,
    pub tl: &'t Timeline,
    pub slot: Slot,
    /// The category the clock asks for here.
    pub cat: CatCode,
    /// The policy in force at the position; neighbours are judged under it too.
    pub policy: &'a PolicySet,
    /// After the fallback point: the clock's fallback pattern is accepted too.
    pub pattern_fallback: bool,
    /// The average runtime of the songs being tested, for runtime testing.
    pub window_avg: Option<u32>,
    /// The hour's timing plan for runtime testing, worked out once.
    timing: OnceCell<crate::timed::Plan>,
    /// Neighbours are the same for every candidate at a position: walked once, on first use.
    /// Index: direction × across-stopset.
    near: [OnceCell<Vec<Neighbour<'a>>>; 4],
    /// The filled positions of `near`, same index.
    near_songs: [OnceCell<Vec<(&'a Song, Slot)>>; 4],
    /// Songs past `near`, up to [`FAR`] of them, and whether the walk reached the end of the
    /// generated log first. Same for every candidate, so walked once.
    far_songs: [OnceCell<FarSongs<'a>>; 4],
    /// Each song's distinct codes, for the other positions of this hour: sound codes, roles.
    hour_codes: [OnceCell<Vec<char>>; 2],
    /// Content quota counts for the frame: (music positions, content songs, empty others).
    quota: OnceCell<(u32, u32, u32)>,
    /// Region views for daypart rotation and hour rotation.
    views: [OnceCell<Vec<Option<u8>>>; 2],
    /// The history cut-off in seconds, if set.
    cut: OnceCell<Option<i64>>,
    start: OnceCell<Abs>,
}

impl<'t, 'a> Cx<'t, 'a> {
    pub fn new(st: &'a StationState, tl: &'t Timeline, slot: Slot, cat: CatCode) -> Cx<'t, 'a> {
        Cx {
            st,
            tl,
            slot,
            cat,
            policy: crate::rules::policy_at(st, &tl.log, slot.0),
            pattern_fallback: false,
            window_avg: None,
            timing: OnceCell::new(),
            near: Default::default(),
            near_songs: Default::default(),
            far_songs: Default::default(),
            hour_codes: Default::default(),
            quota: OnceCell::new(),
            views: Default::default(),
            cut: OnceCell::new(),
            start: OnceCell::new(),
        }
    }

    fn cached(&self, dir: Dir, across: bool) -> &[Neighbour<'a>] {
        let i = (dir == Dir::Forward) as usize * 2 + across as usize;
        self.near[i].get_or_init(|| self.walk(dir, CACHED, across))
    }

    fn cached_songs(&self, dir: Dir, across: bool) -> &[(&'a Song, Slot)] {
        let i = (dir == Dir::Forward) as usize * 2 + across as usize;
        self.near_songs[i].get_or_init(|| {
            self.cached(dir, across)
                .iter()
                .filter_map(|n| match n {
                    Neighbour::Song(s, slot) => Some((*s, *slot)),
                    Neighbour::Empty(_) => None,
                })
                .collect()
        })
    }

    pub fn st(&self) -> &'a StationState {
        self.st
    }
    /// Rule settings of the position's policy.
    pub fn rules(&self) -> &'a RuleSettings {
        &self.policy.rules
    }
    /// Segue across stopsets is a station setting, kept with policy 1 (Q-62).
    pub fn across(&self) -> SegueAcross {
        self.st.policy.set(1).rules.segue_across_stopsets
    }
    pub fn song_at(&self, slot: Slot) -> Option<&'a Song> {
        self.st.library.get(&self.tl.song_id_at(slot)?)
    }
    pub fn daypart(&self, at: DateHour) -> u8 {
        self.st.dayparts.get(at.date.weekday(), at.hour)
    }
    pub fn at(&self) -> DateHour {
        self.slot.0
    }
    pub fn date(&self) -> Date {
        self.slot.0.date
    }
    /// How many songs in the other positions of this clock hour carry code `c` in the field
    /// `codes` picks (`field` 0 sound codes, 1 roles).
    pub fn hour_songs_with(&self, field: usize, codes: fn(&Song) -> &str, c: char) -> usize {
        let cached = self.hour_codes[field].get_or_init(|| {
            let mut out = Vec::new();
            let Some(h) = self.tl.log.get(&self.slot.0) else {
                return out;
            };
            for (i, e) in h.entries.iter().enumerate() {
                if i == self.slot.1 as usize {
                    continue;
                }
                if let Some(s) = e.song.and_then(|(id, _)| self.st.library.get(&id)) {
                    let start = out.len();
                    for ch in codes(s).chars() {
                        if !out[start..].contains(&ch) {
                            out.push(ch);
                        }
                    }
                }
            }
            out
        });
        cached.iter().filter(|&&x| x == c).count()
    }

    /// The rules of the position being filled.
    pub fn pos_rules(&self) -> crate::clock::PosRules {
        self.tl
            .log
            .get(&self.slot.0)
            .and_then(|h| h.entries.get(self.slot.1 as usize))
            .map(|e| e.rules)
            .unwrap_or_default()
    }

    /// The clock artist of the position, if it has one.
    pub fn clock_artist(&self) -> Option<&'t str> {
        let h = self.tl.log.get(&self.slot.0)?;
        let i = h.entries.get(self.slot.1 as usize)?.rules.artist?;
        h.artists.get(i as usize).map(String::as_str)
    }

    /// The position's daypart region cell.
    pub fn region_here(&self) -> u8 {
        let at = self.slot.0;
        self.st.dayparts.region(at.date.weekday(), at.hour)
    }

    /// A position in a blank region hour skips the rotation rules (Q-77).
    pub fn region_blank(&self) -> bool {
        self.region_here() == REGION_BLANK
    }

    /// Does a play at `slot` count for rotation rule `r` here? Plays in blank hours never
    /// count; a rule that does not look across regions sees only plays sharing the position's
    /// region (Q-77).
    /// Does a play at `viewer` see a play at `target`, for rotation rule `r` (Q-77)? As
    /// [`Cx::sees`], from another position.
    pub fn sees_from(&self, r: RegionRule, viewer: Slot, target: Slot) -> bool {
        let d = &self.st.dayparts;
        let mine = d.region(viewer.0.date.weekday(), viewer.0.hour);
        let theirs = d.region(target.0.date.weekday(), target.0.hour);
        mine != REGION_BLANK
            && theirs != REGION_BLANK
            && (d.across.get(r) || shares_region(theirs, mine))
    }

    pub fn sees(&self, r: RegionRule, slot: Slot) -> bool {
        let d = &self.st.dayparts;
        let theirs = d.region(slot.0.date.weekday(), slot.0.hour);
        theirs != REGION_BLANK && (d.across.get(r) || shares_region(theirs, self.region_here()))
    }

    /// The region views a rotation rule must pass in at this position: one per region the
    /// position belongs to, or a single view of every region when the rule looks across them.
    /// A `*` hour belongs to every region in use, and must satisfy each (Q-77).
    pub fn region_views(&self, r: RegionRule) -> &[Option<u8>] {
        let i = match r {
            RegionRule::DaypartRotation => 0,
            _ => 1,
        };
        self.views[i].get_or_init(|| self.compute_views(r))
    }

    fn compute_views(&self, r: RegionRule) -> Vec<Option<u8>> {
        let d = &self.st.dayparts;
        let here = self.region_here();
        if d.across.get(r) {
            return vec![None];
        }
        if here != REGION_ALL {
            return vec![Some(here)];
        }
        let mut used = [false; 5];
        for row in &d.regions {
            for &c in row {
                if (1..=4).contains(&c) {
                    used[c as usize] = true;
                }
            }
        }
        let v: Vec<Option<u8>> = (1..=4u8).filter(|c| used[*c as usize]).map(Some).collect();
        if v.is_empty() { vec![None] } else { v }
    }

    /// Does a play at `slot` belong to a region view (None: every region)? Blank never does.
    pub fn in_view(&self, view: Option<u8>, slot: Slot) -> bool {
        let theirs = self.st.dayparts.region(slot.0.date.weekday(), slot.0.hour);
        theirs != REGION_BLANK && view.is_none_or(|v| theirs == v || theirs == REGION_ALL)
    }

    /// Is a play at absolute time `t` beyond the rotation history cut-off? Daypart rotation,
    /// hour rotation and play window ignore such plays, in either direction so a song judges
    /// another the same way it is judged (Q-78).
    pub fn beyond_cutoff(&self, t: Abs) -> bool {
        let cut = *self.cut.get_or_init(|| {
            self.rules()
                .history_cutoff
                .get(&self.cat)
                .filter(|d| **d > 0)
                .map(|d| *d as i64 * 86_400)
        });
        cut.is_some_and(|c| (t - self.start()).abs() > c)
    }

    /// Media protection is a station setting, kept with policy 1 (Q-74).
    pub fn media(&self) -> Option<&'a MediaSettings> {
        self.st.policy.set(1).rules.media.as_ref()
    }

    /// Content quota counts over a frame: music positions, content songs placed, and empty
    /// positions other than this one (Q-73). Computed once per position.
    pub fn quota_counts(&self, frame: QuotaFrame) -> (u32, u32, u32) {
        *self.quota.get_or_init(|| {
            let at = self.slot.0;
            let here = crate::rules::policy_number(self.st, &self.tl.log, at);
            let hours: Vec<u8> = match frame {
                QuotaFrame::Hour => vec![at.hour],
                QuotaFrame::Day => (0..24).collect(),
                QuotaFrame::Policy => (0..24)
                    .filter(|h| {
                        crate::rules::policy_number(
                            self.st,
                            &self.tl.log,
                            DateHour::new(at.date, *h),
                        ) == here
                    })
                    .collect(),
                QuotaFrame::Hours(a, b) => (a.min(23)..=b.min(23)).collect(),
            };
            let (mut n, mut c, mut e) = (0, 0, 0);
            for h in hours {
                let dh = DateHour::new(at.date, h);
                let Some(gh) = self.tl.log.get(&dh) else {
                    continue;
                };
                for (i, en) in gh.entries.iter().enumerate() {
                    if !en.pos.is_music() {
                        continue;
                    }
                    n += 1;
                    match en.song.and_then(|(id, _)| self.st.library.get(&id)) {
                        Some(s) if s.content => c += 1,
                        Some(_) => {}
                        None if (dh, i as u8) != self.slot => e += 1,
                        None => {}
                    }
                }
            }
            (n, c, e)
        })
    }

    /// The timing plan at the position for runtime testing: the empty positions of timing
    /// categories (those with runtime testing on their list) are left out (SPEC section 21).
    pub fn runtime_plan(&self) -> crate::timed::Plan {
        *self.timing.get_or_init(|| {
            let policy = self.policy;
            crate::timed::plan(self.st, self.tl, self.slot, |e| match e.pos {
                ClockPos::Music { cat, .. } => policy
                    .priorities
                    .get(&cat)
                    .is_some_and(|l| l.has_rule(crate::rules::RuleId::RuntimeTesting)),
                _ => false,
            })
        })
    }

    /// Projected start of the position.
    pub fn start(&self) -> Abs {
        *self.start.get_or_init(|| self.tl.time(self.slot).0)
    }
    /// End of the position if `song` is placed there.
    pub fn end_with(&self, song: &Song) -> Abs {
        self.start() + song.runtime.0 as i64
    }

    /// The nearest music positions in one direction, looking past breaknotes and across hours
    /// and midnight. The walk stops at a stopset breaknote unless
    /// `across_stopset`, at an hour that is not generated (Q-49 default), or after `max`
    /// positions. Empty positions are returned as such.
    pub fn neighbours(
        &self,
        dir: Dir,
        max: usize,
        across_stopset: bool,
    ) -> Cow<'_, [Neighbour<'a>]> {
        let c = self.cached(dir, across_stopset);
        if max <= c.len() || c.len() < CACHED {
            return Cow::Borrowed(&c[..max.min(c.len())]);
        }
        Cow::Owned(self.walk(dir, max, across_stopset))
    }

    fn walk(&self, dir: Dir, max: usize, across_stopset: bool) -> Vec<Neighbour<'a>> {
        let mut out = Vec::new();
        let (mut at, mut i) = (self.slot.0, self.slot.1 as i32);
        while out.len() < max {
            let Some(h) = self.tl.log.get(&at) else { break };
            i += if dir == Dir::Back { -1 } else { 1 };
            if i < 0 || i as usize >= h.entries.len() {
                at = if dir == Dir::Back {
                    prev_hour(at)
                } else {
                    at.next()
                };
                let Some(h2) = self.tl.log.get(&at) else {
                    break;
                };
                i = if dir == Dir::Back {
                    h2.entries.len() as i32
                } else {
                    -1
                };
                continue;
            }
            let e = h.entries[i as usize];
            match e.pos {
                ClockPos::Breaknote(n) => {
                    if !across_stopset && self.st.breaknotes.get(&n).is_some_and(|b| b.stopset) {
                        break;
                    }
                }
                ClockPos::Music { .. }
                | ClockPos::Theme(_)
                | ClockPos::Twofer
                | ClockPos::Float
                | ClockPos::Timing
                | ClockPos::Artist => {
                    let slot = (at, i as u8);
                    match e.song.and_then(|(id, _)| self.st.library.get(&id)) {
                        Some(s) => out.push(Neighbour::Song(s, slot)),
                        None => out.push(Neighbour::Empty(slot)),
                    }
                }
            }
        }
        out
    }

    /// The songs (filled positions only) in one direction, up to `max`.
    pub fn songs(&self, dir: Dir, max: usize, across_stopset: bool) -> Cow<'_, [(&'a Song, Slot)]> {
        let c = self.cached_songs(dir, across_stopset);
        if max <= c.len() || self.cached(dir, across_stopset).len() < CACHED {
            return Cow::Borrowed(&c[..max.min(c.len())]);
        }
        // Walk on past empty positions until `max` songs are found or the generated log ends,
        // so two songs always see the same songs between them.
        let i = (dir == Dir::Forward) as usize * 2 + across_stopset as usize;
        let (far, ended) = self.far_songs[i].get_or_init(|| {
            let v = self.walk_songs(dir, FAR, across_stopset);
            let ended = v.len() < FAR;
            (v, ended)
        });
        if max <= far.len() || *ended {
            return Cow::Borrowed(&far[..max.min(far.len())]);
        }
        Cow::Owned(self.walk_songs(dir, max, across_stopset))
    }

    fn walk_songs(&self, dir: Dir, max: usize, across_stopset: bool) -> Vec<(&'a Song, Slot)> {
        let mut out = Vec::new();
        let mut n = CACHED * 2;
        loop {
            let all = self.walk(dir, n, across_stopset);
            out.clear();
            out.extend(all.iter().filter_map(|x| match x {
                Neighbour::Song(s, slot) => Some((*s, *slot)),
                Neighbour::Empty(_) => None,
            }));
            if out.len() >= max || all.len() < n {
                out.truncate(max);
                return out;
            }
            n *= 4;
        }
    }
}

fn prev_hour(at: DateHour) -> DateHour {
    if at.hour == 0 {
        DateHour::new(at.date.add_days(-1), 23)
    } else {
        DateHour::new(at.date, at.hour - 1)
    }
}
