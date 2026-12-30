//! The scheduling engine (SPEC section 6). [`schedule`] reads a state snapshot and returns the
//! changes a run makes; it never reads the clock, the disk or a global.

use std::collections::{BTreeMap, BTreeSet};

use crate::clock::ClockPos;
use crate::clock::{PosRules, Status};
use crate::ids::{CatCode, LevelKey, SongId};
use crate::log::Placed;
use crate::policy::{Dayparted, PolicySet, Proportion};
use crate::rng::SeededRng;
use crate::rotation::{SHUFFLE_PERCENT, shuffle_count};
use crate::rules::choose::Candidate;
use crate::rules::context::Timeline;
use crate::rules::{self, Cx, PriorityList, RuleId, RuleRef, Slot, Verdict, choose};
use crate::stack::{self, Item};
use crate::station::StationState;
use crate::themes::Scheduler;
use crate::time::{Date, DateHour};
use crate::{Change, ChangeSet};

/// Rules the twofer scheduler drops: they exist to keep an artist apart.
const TWOFER_IGNORES: [RuleId; 7] = [
    RuleId::ArtistSeparation,
    RuleId::ArtistGroupSeparation,
    RuleId::SpecialArtist,
    RuleId::YesterdayArtist,
    RuleId::PriorDayArtist,
    RuleId::Role,
    RuleId::SoundCode,
];

/// The longest run the day scheduler accepts.
pub const MAX_RUN_HOURS: u32 = 7 * 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Range {
    pub from: DateHour,
    pub to: DateHour,
}

impl Range {
    pub fn new(from: DateHour, to: DateHour) -> Result<Range, String> {
        let n = from.hours_through(to);
        if n == 0 {
            return Err(format!("{to} is before {from}"));
        }
        if n > MAX_RUN_HOURS {
            return Err(format!(
                "a run covers at most 7 days; {from} to {to} is {n} hours"
            ));
        }
        Ok(Range { from, to })
    }

    pub fn hours(self) -> impl Iterator<Item = DateHour> {
        let n = self.from.hours_through(self.to);
        std::iter::successors(Some(self.from), |h| Some(h.next())).take(n as usize)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RunOptions {
    pub kick: bool,
    pub shuffle: bool,
}

impl Default for RunOptions {
    fn default() -> Self {
        RunOptions {
            kick: true,
            shuffle: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Counters {
    /// Drop positions deleted, and Add positions switched on, to fit exact times (Q-82).
    pub dropped: u32,
    pub added: u32,
    pub hours_generated: u32,
    pub scheduled: u32,
    pub unscheduled: u32,
    pub kicks: u32,
    pub shuffles: u32,
    pub interrupted: bool,
}

/// Why a position was left empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Unscheduled {
    /// The clock left the level blank and the category has more than one populated level.
    NoLevel,
    /// The level's search depth is blank or 0, or the level has no songs.
    NoDepth,
    /// Every song in the window failed an unbreakable rule.
    Rules,
    /// The hour was already timed to its next target (SPEC section 21).
    Timed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Outcome {
    Placed(SongId),
    Unscheduled(Unscheduled),
}

/// One song tested for a position: every rule it failed, in priority-list order, each marked
/// unbreakable or not.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Tested {
    pub song: SongId,
    pub failures: Vec<(RuleRef, bool)>,
    /// Overdue for maximum separation when tested.
    pub overdue: bool,
}

/// What happened at one position (rule 9): the songs tested in order, the rule that rejected
/// each, the rules dropped, and the outcome.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Audit {
    pub pass: u8,
    pub key: Option<LevelKey>,
    /// The search depth D for the position.
    pub depth: usize,
    pub tested: Vec<Tested>,
    pub dropped: Option<RuleRef>,
    pub outcome: Outcome,
    /// Placed by the maximum separation override.
    pub overridden: bool,
    /// The fallback phase that placed the song, if not the first (SPEC section 16).
    pub fallback: Option<String>,
    /// Songs tested in earlier phases.
    pub earlier: Vec<Tested>,
}

impl Audit {
    fn new(pass: u8) -> Audit {
        Audit {
            pass,
            key: None,
            depth: 0,
            tested: Vec::new(),
            dropped: None,
            outcome: Outcome::Unscheduled(Unscheduled::NoLevel),
            overridden: false,
            fallback: None,
            earlier: Vec::new(),
        }
    }

    /// Compact text form for the store.
    pub fn encode(&self) -> String {
        let key = self
            .key
            .map(|k| k.to_string())
            .unwrap_or_else(|| "-".into());
        let outcome = match self.outcome {
            Outcome::Placed(id) => format!("P:{id}"),
            Outcome::Unscheduled(Unscheduled::NoLevel) => "U:level".into(),
            Outcome::Unscheduled(Unscheduled::NoDepth) => "U:depth".into(),
            Outcome::Unscheduled(Unscheduled::Rules) => "U:rules".into(),
            Outcome::Unscheduled(Unscheduled::Timed) => "U:timed".into(),
        };
        let dropped = self
            .dropped
            .map(|r| r.to_string())
            .unwrap_or_else(|| "-".into());
        let list = |v: &[Tested]| {
            v.iter()
                .map(|t| {
                    let f: Vec<String> = t
                        .failures
                        .iter()
                        .map(|(r, u)| format!("{r}{}", if *u { "!" } else { "" }))
                        .collect();
                    format!(
                        "{}{}={}",
                        if t.overdue { "^" } else { "" },
                        t.song,
                        f.join(",")
                    )
                })
                .collect::<Vec<_>>()
                .join(";")
        };
        format!(
            "{}|{key}|{}|{outcome}|{dropped}|{}|{}|{}|{}",
            self.pass,
            self.depth,
            list(&self.tested),
            if self.overridden { "M" } else { "-" },
            self.fallback.as_deref().unwrap_or("-").replace('|', "/"),
            list(&self.earlier)
        )
    }

    pub fn decode(s: &str) -> Result<Audit, String> {
        let f: Vec<&str> = s.split('|').collect();
        // The seventh field marks a maximum separation override; files written before Q-04
        // was decided carry something else there, which reads as no override.
        if !(6..=9).contains(&f.len()) {
            return Err(format!("audit `{s}`: 6 fields expected"));
        }
        let key = match f[1] {
            "-" => None,
            k => {
                let cat = CatCode::parse(&k[..1])?;
                let level: u8 = k[1..].parse().map_err(|_| format!("audit key `{k}`"))?;
                Some(LevelKey::new(cat, level))
            }
        };
        let outcome = match f[3] {
            "U:level" => Outcome::Unscheduled(Unscheduled::NoLevel),
            "U:depth" => Outcome::Unscheduled(Unscheduled::NoDepth),
            "U:rules" => Outcome::Unscheduled(Unscheduled::Rules),
            "U:timed" => Outcome::Unscheduled(Unscheduled::Timed),
            p => Outcome::Placed(SongId::new(
                p.strip_prefix("P:")
                    .ok_or_else(|| format!("audit outcome `{p}`"))?,
            )?),
        };
        let dropped = match f[4] {
            "-" => None,
            r => Some(RuleRef::parse(r)?),
        };
        let list = |v: &str| -> Result<Vec<Tested>, String> {
            if v.is_empty() {
                return Ok(Vec::new());
            }
            v.split(';')
                .map(|t| {
                    let (id, fs) = t
                        .split_once('=')
                        .ok_or_else(|| format!("audit entry `{t}`"))?;
                    let (id, overdue) = match id.strip_prefix('^') {
                        Some(id) => (id, true),
                        None => (id, false),
                    };
                    let failures = if fs.is_empty() {
                        Vec::new()
                    } else {
                        fs.split(',')
                            .map(|r| match r.strip_suffix('!') {
                                Some(r) => RuleRef::parse(r).map(|r| (r, true)),
                                None => RuleRef::parse(r).map(|r| (r, false)),
                            })
                            .collect::<Result<_, _>>()?
                    };
                    Ok(Tested {
                        song: SongId::new(id)?,
                        failures,
                        overdue,
                    })
                })
                .collect()
        };
        Ok(Audit {
            pass: f[0].parse().map_err(|_| format!("audit pass `{}`", f[0]))?,
            key,
            depth: f[2]
                .parse()
                .map_err(|_| format!("audit depth `{}`", f[2]))?,
            tested: list(f[5])?,
            dropped,
            outcome,
            overridden: f.get(6) == Some(&"M"),
            fallback: f.get(7).filter(|x| **x != "-").map(|x| x.to_string()),
            earlier: match f.get(8) {
                Some(e) => list(e)?,
                None => Vec::new(),
            },
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RunResult {
    pub changes: ChangeSet,
    pub counters: Counters,
    pub audit: Vec<(Slot, Audit)>,
}

/// Run the day scheduler over `range`.
pub fn schedule(
    state: &StationState,
    range: Range,
    options: &RunOptions,
    rng: &mut SeededRng,
) -> RunResult {
    schedule_until(state, range, options, rng, &|| false)
}

/// As [`schedule`], checking `stop` between positions. On a stop, everything placed so far is
/// kept and the stacks match the partial log.
pub fn schedule_until(
    state: &StationState,
    range: Range,
    options: &RunOptions,
    rng: &mut SeededRng,
    stop: &dyn Fn() -> bool,
) -> RunResult {
    schedule_with(state, range, options, rng, &mut |_| !stop())
}

/// Where a run is, reported between positions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Progress {
    pub pass: u8,
    pub at: DateHour,
    pub scheduled: u32,
    pub unscheduled: u32,
}

/// As [`schedule`], calling `hook` between positions; the run stops when it returns false.
/// The day scheduler screen uses it for its status block and for Esc.
pub fn schedule_with(
    state: &StationState,
    range: Range,
    options: &RunOptions,
    rng: &mut SeededRng,
    hook: &mut dyn FnMut(Progress) -> bool,
) -> RunResult {
    let mut w = Work::new(state);
    // 1. Generate every hour in the range that is not generated yet.
    for at in range.hours() {
        if state.log.contains_key(&at) {
            continue;
        }
        // The clock of the grid the date uses (Q-83), with daylight saving (Q-108).
        let Some(hour) = state.generate_hour(at) else {
            continue;
        };
        w.tl.generate(state, at, hour);
        w.plan_exact(at);
        w.touched.insert(at);
        w.counters.hours_generated += 1;
    }
    // 2–3. Passes in ascending order; categories sharing a pass fill together in one walk.
    let mut passes: BTreeMap<u8, BTreeSet<CatCode>> = BTreeMap::new();
    for c in state.policy.categories.values() {
        if let Some(p) = c.pass {
            passes.entry(p).or_default().insert(c.code);
        }
    }
    // The theme and twofer schedulers take passes too; on a shared number they follow the
    // categories, themes before twofers (Q-101).
    let specials: Vec<(u8, Scheduler)> = Scheduler::ALL
        .into_iter()
        .filter_map(|s| crate::themes::pass(state, s).map(|p| (p, s)))
        .collect();
    for (p, _) in &specials {
        passes.entry(*p).or_default();
    }
    'passes: for (&pass, cats) in &passes {
        // Every stack, not just this pass's: a fallback may move another category's stack
        // (Q-80), and a snapshot must come before any move on its date.
        let keys: Vec<LevelKey> = state.stacks.keys().copied().collect();
        let mut day = None;
        for at in range.hours() {
            if day != Some(at.date) {
                day = Some(at.date);
                for &key in &keys {
                    w.snapshot(at.date, key);
                }
            }
            for &cat in cats {
                w.recycle_step(cat, at);
                if options.kick {
                    w.kick_if_due(cat, at);
                }
                if options.shuffle {
                    w.shuffle_if_due(cat, at, rng);
                }
            }
            let n = w.tl.log.get(&at).map(|h| h.entries.len()).unwrap_or(0);
            for i in 0..n {
                let p = Progress {
                    pass,
                    at,
                    scheduled: w.counters.scheduled,
                    unscheduled: w.counters.unscheduled,
                };
                if !hook(p) {
                    w.counters.interrupted = true;
                    break 'passes;
                }
                let e = w.tl.log[&at].entries[i];
                // Add and Unscheduled positions are never filled by a pass (Q-81).
                if let (ClockPos::Music { cat, level }, None) = (e.pos, e.song)
                    && cats.contains(&cat)
                    && !matches!(e.rules.status, Status::Add(_) | Status::Unscheduled)
                {
                    w.fill((at, i as u8), pass, cat, level, rng);
                }
            }
            // Then the hour's floating positions, category by category (Q-105).
            for &cat in cats {
                w.float(at, pass, cat, rng);
            }
        }
        for &cat in cats {
            w.recycle_leave(cat);
        }
        for &(p, which) in &specials {
            if p != pass {
                continue;
            }
            let mut day = None;
            for at in range.hours() {
                if day != Some(at.date) {
                    day = Some(at.date);
                    for &key in &keys {
                        w.snapshot(at.date, key);
                    }
                }
                let n = w.tl.log.get(&at).map(|h| h.entries.len()).unwrap_or(0);
                for i in 0..n {
                    let p = Progress {
                        pass,
                        at,
                        scheduled: w.counters.scheduled,
                        unscheduled: w.counters.unscheduled,
                    };
                    if !hook(p) {
                        w.counters.interrupted = true;
                        break 'passes;
                    }
                    let e = w.tl.log[&at].entries[i];
                    if e.song.is_some()
                        || matches!(e.rules.status, Status::Add(_) | Status::Unscheduled)
                    {
                        continue;
                    }
                    match (which, e.pos) {
                        (Scheduler::Theme, ClockPos::Theme(t)) => {
                            // Rolling themes take the list's themes in turn (Q-102).
                            let t = t.or_else(|| {
                                let list = crate::themes::rolling(state);
                                let t = list.get(w.rolling % list.len().max(1)).copied();
                                w.rolling += 1;
                                t
                            });
                            w.fill_special((at, i as u8), pass, which, t, &[], rng);
                        }
                        // A category artist position belongs to the twofer scheduler (Q-121).
                        (Scheduler::Twofer, ClockPos::Twofer | ClockPos::Artist) => {
                            w.fill_special((at, i as u8), pass, which, None, &[], rng);
                        }
                        (Scheduler::Timing, ClockPos::Timing) => {
                            w.fill_timing((at, i as u8), pass, rng);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    w.finish()
}

struct Work<'a> {
    st: &'a StationState,
    tl: Timeline,
    touched: BTreeSet<DateHour>,
    stacks: BTreeMap<LevelKey, Vec<SongId>>,
    snaps: BTreeMap<(Date, LevelKey), Vec<SongId>>,
    kicks: BTreeSet<(CatCode, Date)>,
    shuffles: BTreeSet<(LevelKey, Date)>,
    once_fired: BTreeMap<LevelKey, Date>,
    counters: Counters,
    audit: Vec<(Slot, Audit)>,
    /// Packet play counts changed by this run; 0 is cleared.
    plays: BTreeMap<SongId, u8>,
    snap_plays: BTreeMap<(Date, LevelKey), Vec<(SongId, u8)>>,
    /// Which levels hold packets. A run never changes which songs a level has.
    packeted: BTreeMap<LevelKey, bool>,
    diggable_limit: u16,
    /// During a recycle into range with "only recycled songs": each level's mini stack.
    recycle_only: BTreeMap<LevelKey, Vec<SongId>>,
    /// Stacks set aside at the start of a recycle into range, by category (Q-85).
    recycle_saved: BTreeMap<CatCode, Vec<(LevelKey, Vec<SongId>)>>,
    /// Rolling theme positions filled so far in this run (Q-102).
    rolling: usize,
    /// Some song has an alternate assignment (SPEC section 26).
    alternates: bool,
}

/// How far back an item moves.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
enum Back {
    Percent(u8),
    /// Q-61 default: uniform from 20% to 100% of the way down.
    Random,
}

/// How many of a category's latest blank-level positions the proportion count looks at (Q-56).
const PROPORTION_LOOKBACK: u32 = 100;

static EMPTY_LIST: PriorityList = PriorityList {
    unbreakable: Vec::new(),
    breakable: Vec::new(),
};

impl<'a> Work<'a> {
    fn new(st: &'a StationState) -> Self {
        Work {
            st,
            tl: Timeline::new(st),
            touched: BTreeSet::new(),
            stacks: BTreeMap::new(),
            snaps: BTreeMap::new(),
            kicks: BTreeSet::new(),
            shuffles: BTreeSet::new(),
            once_fired: BTreeMap::new(),
            counters: Counters::default(),
            audit: Vec::new(),
            plays: BTreeMap::new(),
            snap_plays: BTreeMap::new(),
            packeted: BTreeMap::new(),
            recycle_only: BTreeMap::new(),
            recycle_saved: BTreeMap::new(),
            rolling: 0,
            alternates: st.library.values().any(|s| s.alternate.is_some()),
            diggable_limit: crate::report::get_setting(st, crate::report::setting::DIGGABLE_LIMIT)
                .parse()
                .unwrap_or(stack::DIGGABLE_LIMIT),
        }
    }

    fn stack_ref(&self, key: LevelKey) -> &[SongId] {
        self.stacks
            .get(&key)
            .or_else(|| self.st.stacks.get(&key))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    fn has_packets(&mut self, key: LevelKey) -> bool {
        if let Some(&b) = self.packeted.get(&key) {
            return b;
        }
        let b = stack::has_packets(self.stack_ref(key), &self.st.library);
        self.packeted.insert(key, b);
        b
    }

    /// Stack positions in a level: songs, less packeted songs, plus packets (Q-57).
    fn item_len(&mut self, key: LevelKey) -> usize {
        if self.has_packets(key) {
            stack::item_count(self.stack_ref(key), &self.st.library)
        } else {
            self.stack_len(key)
        }
    }

    fn plays_of(&self, id: SongId) -> u8 {
        self.plays
            .get(&id)
            .or_else(|| self.st.packet_plays.get(&id))
            .copied()
            .unwrap_or(0)
    }

    /// Move the item holding `id` back in its stack.
    fn move_back(&mut self, key: LevelKey, id: SongId, how: Back, rng: &mut SeededRng) {
        let to = |others: usize, rng: &mut SeededRng| match how {
            Back::Percent(p) => stack::back_position(others, p),
            Back::Random => {
                let lo = (others * 20).div_ceil(100);
                lo + rng.below((others - lo + 1) as u64) as usize
            }
        };
        let packets = self.has_packets(key);
        let st = self.st;
        let s = self.stack(key);
        if !packets {
            let Some(i) = s.iter().position(|x| *x == id) else {
                return;
            };
            let t = to(s.len() - 1, rng);
            stack::move_item(s, i, t);
        } else {
            let mut items = stack::items(s, &st.library);
            let Some(i) = items.iter().position(|it| it.contains(id)) else {
                return;
            };
            let t = to(items.len() - 1, rng);
            stack::move_item(&mut items, i, t);
            *s = stack::flatten(&items);
        }
    }

    /// Count a play of a packeted song: on reaching its target it goes to the back of its
    /// packet.
    fn count_packet_play(&mut self, key: LevelKey, id: SongId, target: u8) {
        let plays = self.plays_of(id) + 1;
        if plays < target.max(1) {
            self.plays.insert(id, plays);
            return;
        }
        if self.plays_of(id) != 0 {
            self.plays.insert(id, 0);
        }
        let st = self.st;
        let s = self.stack(key);
        let mut items = stack::items(s, &st.library);
        if let Some(Item::Packet(_, songs)) = items.iter_mut().find(|it| it.contains(id))
            && let Some(i) = songs.iter().position(|x| *x == id)
        {
            let n = songs.len() - 1;
            stack::move_item(songs, i, n);
        }
        *s = stack::flatten(&items);
    }

    fn stack(&mut self, key: LevelKey) -> &mut Vec<SongId> {
        let st = self.st;
        self.stacks
            .entry(key)
            .or_insert_with(|| st.stacks.get(&key).cloned().unwrap_or_default())
    }

    fn stack_len(&self, key: LevelKey) -> usize {
        self.stacks
            .get(&key)
            .or_else(|| self.st.stacks.get(&key))
            .map(|s| s.len())
            .unwrap_or(0)
    }

    /// Q-44 default: a date's snapshot of a stack is taken when its pass first reaches that
    /// date, so it holds the order from before the date was first scheduled, kicks included.
    fn snapshot(&mut self, date: Date, key: LevelKey) {
        if self.st.snapshots.contains_key(&(date, key)) || self.snaps.contains_key(&(date, key)) {
            return;
        }
        let s = self.stack(key).clone();
        let plays: Vec<(SongId, u8)> = s
            .iter()
            .map(|id| (*id, self.plays_of(*id)))
            .filter(|(_, n)| *n > 0)
            .collect();
        if !plays.is_empty() {
            self.snap_plays.insert((date, key), plays);
        }
        self.snaps.insert((date, key), s);
    }

    /// The level a request resolves to. A blank level follows the category's level
    /// proportions under the position's policy; with none set it means level 1 (Q-06, Q-56).
    fn resolve_level(
        &mut self,
        cat: CatCode,
        level: Option<u8>,
        slot: Slot,
        pset: &PolicySet,
    ) -> Option<u8> {
        if let Some(l) = level {
            return Some(l);
        }
        let Some(prop) = pset.proportions.get(&cat) else {
            return Some(1);
        };
        let mut items = [0usize; 3];
        let mut open = [false; 3];
        for l in 1..=3u8 {
            let key = LevelKey::new(cat, l);
            let n = self.item_len(key);
            items[(l - 1) as usize] = n;
            open[(l - 1) as usize] = n > 0 && pset.depth.get(&key).is_some_and(|d| d.songs(n) > 0);
        }
        let shares = Proportion::shares(Some(prop), items, open);
        if shares.iter().filter(|s| **s > 0).count() <= 1 {
            return Some(
                shares
                    .iter()
                    .position(|s| *s > 0)
                    .map_or(1, |i| i as u8 + 1),
            );
        }
        let (counts, placed) = self.level_counts(cat, slot);
        Proportion::pick(shares, counts, placed).or(Some(1))
    }

    /// Placed songs per level among the category's latest blank-level positions before
    /// `slot`, and how many songs that is (Q-56).
    fn level_counts(&self, cat: CatCode, slot: Slot) -> ([u32; 3], u32) {
        let mut counts = [0u32; 3];
        let (mut seen, mut placed) = (0, 0);
        for (at, h) in self.tl.log.range(..=slot.0).rev() {
            let end = if *at == slot.0 {
                slot.1 as usize
            } else {
                h.entries.len()
            };
            for e in h.entries[..end.min(h.entries.len())].iter().rev() {
                // Floating songs of the category count with its blank-level positions.
                let ours = match e.pos {
                    ClockPos::Music {
                        cat: c,
                        level: None,
                    } => c == cat,
                    ClockPos::Float => e
                        .song
                        .and_then(|(id, _)| self.st.library.get(&id))
                        .is_some_and(|s| s.category == cat),
                    _ => false,
                };
                if !ours {
                    continue;
                }
                if let Some((id, _)) = e.song
                    && let Some(s) = self.st.library.get(&id)
                    && (1..=3).contains(&s.level)
                {
                    counts[(s.level - 1) as usize] += 1;
                    placed += 1;
                }
                seen += 1;
                if seen == PROPORTION_LOOKBACK {
                    return (counts, placed);
                }
            }
        }
        (counts, placed)
    }

    fn kick_if_due(&mut self, cat: CatCode, at: DateHour) {
        let Some(k) = self.st.kicks.get(&(cat, at.date.weekday())).copied() else {
            return;
        };
        if k.hour != at.hour
            || self.st.kick_records.contains(&(cat, at.date))
            || self.kicks.contains(&(cat, at.date))
        {
            return;
        }
        // Q-15: a kick fires only in an hour that asks for the category.
        // Q-17: it applies to the level of the first position in the hour that asks for it.
        let first_request = self.tl.log.get(&at).and_then(|h| {
            h.entries.iter().enumerate().find_map(|(i, e)| match e.pos {
                ClockPos::Music { cat: c, level } if c == cat => Some((i, level)),
                _ => None,
            })
        });
        let Some((i, request)) = first_request else {
            return;
        };
        let pset = self.st.policy.at(at);
        let level = self
            .resolve_level(cat, request, (at, i as u8), pset)
            .unwrap_or(1);
        let key = LevelKey::new(cat, level);
        // Q-64: a kick moves items, so a packet moves as one.
        let packets = self.has_packets(key);
        let st = self.st;
        let s = self.stack(key);
        if !packets {
            if !s.is_empty() {
                let n = k.count as usize % s.len();
                s.rotate_left(n);
            }
        } else {
            let mut items = stack::items(s, &st.library);
            if !items.is_empty() {
                let n = k.count as usize % items.len();
                items.rotate_left(n);
            }
            *s = stack::flatten(&items);
        }
        self.kicks.insert((cat, at.date));
        self.counters.kicks += 1;
    }

    /// Q-18: a shuffle is set for one category and level (A1, A2) and reorders only
    /// that stack: the top 75%, rounded down.
    fn shuffle_if_due(&mut self, cat: CatCode, at: DateHour, rng: &mut SeededRng) {
        let st = self.st;
        for (&key, setting) in st
            .shuffles
            .range(LevelKey::new(cat, 0)..=LevelKey::new(cat, u8::MAX))
        {
            let weekly = setting.weekly == Some((at.date.weekday(), at.hour))
                && !st.shuffle_records.contains(&(key, at.date))
                && !self.shuffles.contains(&(key, at.date));
            let once =
                setting.once_pending() == Some(at.hour) && !self.once_fired.contains_key(&key);
            for fire in [weekly, once] {
                if !fire {
                    continue;
                }
                // Q-64: a shuffle reorders items, keeping each packet together.
                let packets = self.has_packets(key);
                let s = self.stack(key);
                if !packets {
                    let n = shuffle_count(s.len(), SHUFFLE_PERCENT);
                    rng.shuffle(&mut s[..n]);
                } else {
                    let mut items = stack::items(s, &st.library);
                    let n = shuffle_count(items.len(), SHUFFLE_PERCENT);
                    rng.shuffle(&mut items[..n]);
                    *s = stack::flatten(&items);
                }
                self.counters.shuffles += 1;
            }
            if weekly {
                self.shuffles.insert((key, at.date));
            }
            if once {
                self.once_fired.insert(key, at.date);
            }
        }
    }

    /// Test one song at a position: every rule it fails, in list order.
    fn test_one(
        &self,
        cx: &Cx,
        song: &crate::library::Song,
        list: &PriorityList,
        marker: Option<usize>,
    ) -> (Tested, Candidate) {
        let overdue = marker.is_some() && rules::overdue(cx, song);
        let mut t = Tested {
            song: song.id,
            failures: Vec::new(),
            overdue,
        };
        let mut c = Candidate {
            overdue_below: if overdue { marker } else { None },
            ..Candidate::default()
        };
        // No-repeat is an automatic unbreakable rule.
        if self.st.no_repeat.on && rules::repeats(cx, song) {
            t.failures.push((RuleRef::new(RuleId::NoRepeat), true));
            c.unbreakable = true;
        }
        for &r in &list.unbreakable {
            if rules::info(r.rule).rule.test(cx, r, song) == Verdict::Fail {
                t.failures.push((r, true));
                c.unbreakable = true;
            }
        }
        for (idx, &r) in list.breakable.iter().enumerate() {
            if rules::info(r.rule).rule.test(cx, r, song) == Verdict::Fail {
                t.failures.push((r, false));
                c.failed.push(idx);
            }
        }
        (t, c)
    }

    /// The window's average runtime, when runtime testing is on the list.
    fn window_avg(&self, window: &[SongId], list: &PriorityList) -> Option<u32> {
        if !list.has_rule(RuleId::RuntimeTesting) {
            return None;
        }
        let (sum, n) = window
            .iter()
            .filter_map(|id| self.st.library.get(id))
            .fold((0u64, 0u64), |(s, n), x| (s + x.runtime.0 as u64, n + 1));
        sum.checked_div(n).map(|a| a as u32)
    }

    /// Test songs of a window in order until one passes every rule.
    fn evaluate(
        &self,
        window: &[SongId],
        slot: Slot,
        cat: CatCode,
        list: &PriorityList,
        pattern_fallback: bool,
    ) -> (Vec<Tested>, Vec<Candidate>) {
        let mut cx = Cx::new(self.st, &self.tl, slot, cat);
        cx.pattern_fallback = pattern_fallback;
        cx.window_avg = self.window_avg(window, list);
        let marker = list.max_sep_marker();
        let mut tested = Vec::with_capacity(window.len());
        let mut cands = Vec::with_capacity(window.len());
        for &id in window {
            // As assigned in this hour: an alternate song is judged in its alternate (SPEC 26).
            let Some(song) = self.st.library.get(&id).map(|s| s.as_at(self.st, slot.0)) else {
                continue;
            };
            let (t, c) = self.test_one(&cx, &song, list, marker);
            let passed = c.clean();
            tested.push(t);
            cands.push(c);
            if passed {
                break;
            }
        }
        (tested, cands)
    }

    /// Floating: each song of the window at each valid position in turn, until a
    /// song–position pair passes every rule.
    #[allow(clippy::type_complexity)]
    fn evaluate_pairs(
        &self,
        window: &[SongId],
        slots: &[Slot],
        cat: CatCode,
        list: &PriorityList,
        pattern_fallback: bool,
    ) -> (Vec<(SongId, Slot)>, Vec<Tested>, Vec<Candidate>) {
        let avg = self.window_avg(window, list);
        let cxs: Vec<Cx> = slots
            .iter()
            .map(|s| {
                let mut cx = Cx::new(self.st, &self.tl, *s, cat);
                cx.pattern_fallback = pattern_fallback;
                cx.window_avg = avg;
                cx
            })
            .collect();
        let marker = list.max_sep_marker();
        let (mut pairs, mut tested, mut cands) = (Vec::new(), Vec::new(), Vec::new());
        for &id in window {
            let Some(base) = self.st.library.get(&id) else {
                continue;
            };
            for cx in &cxs {
                let song = base.as_at(self.st, cx.slot.0);
                let (t, c) = self.test_one(cx, &song, list, marker);
                let passed = c.clean();
                pairs.push((id, cx.slot));
                tested.push(t);
                cands.push(c);
                if passed {
                    return (pairs, tested, cands);
                }
            }
        }
        (pairs, tested, cands)
    }

    /// The window for one level: the first `d` items in stack order. While Daypart
    /// Restriction is on the list, an item it restricts here is skipped and does not count
    /// toward D. Q-04: restricted songs stay out even when the rule is
    /// dropped. Skipped items are returned for dayparted song handling; diggable packets never
    /// move. During "only recycled songs", the window comes from those songs (Q-85).
    fn window_for(
        &mut self,
        key: LevelKey,
        d: usize,
        slot: Slot,
        dr_on: bool,
    ) -> (Vec<SongId>, Vec<SongId>) {
        let st = self.st;
        let restricted = |id: &SongId| {
            dr_on
                && st
                    .library
                    .get(id)
                    .is_some_and(|s| rules::restricted_here(st, s, slot.0))
        };
        // Only the songs assigned to this level in this hour (SPEC section 26; Q-124): an
        // alternate song not in force here is passed over, not counted toward the depth.
        let alternates = self.alternates;
        let elsewhere = |id: &SongId| {
            alternates
                && st
                    .library
                    .get(id)
                    .is_some_and(|s| s.key_at(st, slot.0) != key)
        };
        let mut window: Vec<SongId> = Vec::with_capacity(d);
        let mut skipped: Vec<SongId> = Vec::new();
        if let Some(only) = self.recycle_only.get(&key) {
            window.extend(
                only.iter()
                    .filter(|id| !restricted(id) && !elsewhere(id))
                    .take(d),
            );
            return (window, skipped);
        }
        if !self.has_packets(key) {
            let stack = self.stack_ref(key);
            if dr_on || alternates {
                for id in stack {
                    if window.len() == d {
                        break;
                    }
                    if elsewhere(id) {
                        continue;
                    }
                    if restricted(id) {
                        skipped.push(*id);
                    } else {
                        window.push(*id);
                    }
                }
            } else {
                window.extend_from_slice(&stack[..d.min(stack.len())]);
            }
        } else {
            let items = stack::items(self.stack_ref(key), &st.library);
            let mut taken = 0;
            for it in &items {
                if taken == d {
                    break;
                }
                match it {
                    Item::Song(id) if elsewhere(id) => {}
                    Item::Song(id) => {
                        if restricted(id) {
                            skipped.push(*id);
                        } else {
                            window.push(*id);
                            taken += 1;
                        }
                    }
                    // A diggable packet offers every song it may play here, in packet order;
                    // a non-diggable one only its front song (Q-58).
                    Item::Packet(n, songs) if stack::diggable(*n, self.diggable_limit) => {
                        let before = window.len();
                        window.extend(songs.iter().filter(|id| !restricted(id) && !elsewhere(id)));
                        if window.len() > before {
                            taken += 1;
                        }
                    }
                    Item::Packet(_, songs) if elsewhere(&songs[0]) => {}
                    Item::Packet(_, songs) => {
                        if restricted(&songs[0]) {
                            skipped.push(songs[0]);
                        } else {
                            window.push(songs[0]);
                            taken += 1;
                        }
                    }
                }
            }
        }
        (window, skipped)
    }

    /// Recycle (Q-85): entering a recycled category's into range sets its stacks
    /// aside and puts the songs it played in the from range at the top; leaving restores them.
    fn recycle_step(&mut self, cat: CatCode, at: DateHour) {
        let r = &self.st.recycle;
        let inside = r.into_hour(cat, at.hour);
        if !inside {
            self.recycle_leave(cat);
            return;
        }
        if self.recycle_saved.contains_key(&cat) {
            return;
        }
        let from_date = r.from_date(at.date);
        let mut played: Vec<SongId> = Vec::new();
        for h in r.from.0..=r.from.1.min(23) {
            let dh = DateHour::new(from_date, h);
            if let Some(gh) = self.tl.log.get(&dh) {
                for e in &gh.entries {
                    if let Some((id, _)) = e.song
                        && self.st.library.get(&id).is_some_and(|s| s.category == cat)
                        && !played.contains(&id)
                    {
                        played.push(id);
                    }
                }
            }
        }
        let keys: Vec<LevelKey> = (1..=3).map(|l| LevelKey::new(cat, l)).collect();
        let mut saved = Vec::new();
        for key in keys {
            let mine: Vec<SongId> = played
                .iter()
                .copied()
                .filter(|id| self.st.library.get(id).is_some_and(|s| s.key() == key))
                .collect();
            let s = self.stack(key);
            saved.push((key, s.clone()));
            let rest: Vec<SongId> = s.iter().copied().filter(|id| !mine.contains(id)).collect();
            *s = mine.iter().copied().chain(rest).collect();
            if !self.st.recycle.dig_past {
                self.recycle_only.insert(key, mine);
            }
        }
        self.recycle_saved.insert(cat, saved);
    }

    fn recycle_leave(&mut self, cat: CatCode) {
        let Some(saved) = self.recycle_saved.remove(&cat) else {
            return;
        };
        for (key, stack) in saved {
            self.recycle_only.remove(&key);
            if self.st.recycle.restore {
                *self.stack(key) = stack;
            }
        }
    }

    /// Plan a newly generated hour to its exact-time markers (Q-07, Q-82), before any
    /// pass fills it: while a marker would start too late, delete the Drop position before it
    /// with the lowest order (the later one on a tie); while it would start too early, switch
    /// on the Add position before it with the lowest order (the earlier one on a tie), which
    /// the passes then fill. Empty positions count at their level's average runtime (Q-07).
    /// No placed song ever moves afterwards, so every rule holds as it was tested.
    fn plan_exact(&mut self, at: DateHour) {
        let st = self.st;
        let num = |s| {
            crate::report::get_setting(st, s)
                .parse::<i64>()
                .unwrap_or(30)
        };
        let under = num(crate::report::setting::SECONDS_UNDER);
        let over = num(crate::report::setting::SECONDS_OVER);
        let mut m = 0;
        while let Some(h) = self.tl.log.get(&at) {
            if m >= h.entries.len() {
                break;
            }
            let Some(exact) = h.entries[m].rules.exact else {
                m += 1;
                continue;
            };
            let start = self.tl.time((at, m as u8)).0 - rules::context::hour_start(at);
            let exact = exact as i64;
            let mut h2 = h.clone();
            if start > exact + over {
                let drop = h.entries[..m]
                    .iter()
                    .enumerate()
                    .filter_map(|(j, e)| match e.rules.status {
                        Status::Drop(o) => Some((o, std::cmp::Reverse(j), j)),
                        _ => None,
                    })
                    .min()
                    .map(|x| x.2);
                let Some(j) = drop else {
                    m += 1;
                    continue;
                };
                h2.entries.remove(j);
                self.counters.dropped += 1;
                m -= 1;
            } else if start + under < exact {
                let add = h.entries[..m]
                    .iter()
                    .enumerate()
                    .filter_map(|(j, e)| match e.rules.status {
                        Status::Add(o) => Some((o, j)),
                        _ => None,
                    })
                    .min()
                    .map(|x| x.1);
                let Some(j) = add else {
                    m += 1;
                    continue;
                };
                h2.entries[j].rules.status = Status::Normal;
                self.counters.added += 1;
            } else {
                m += 1;
                continue;
            }
            self.tl.replace_hour(st, at, Some(h2));
        }
    }

    /// The search depth of a level under a policy.
    fn depth_of(&mut self, pset: &PolicySet, key: LevelKey) -> usize {
        let depth = pset.depth.get(&key).copied();
        let len = if self.recycle_only.contains_key(&key) {
            self.recycle_only[&key].len()
        } else {
            self.item_len(key)
        };
        depth.map(|d| d.songs(len)).unwrap_or(0).min(len)
    }

    /// The phases of a position (SPEC section 16, Q-80): the levels each phase draws from, a
    /// label for the audit, and whether the fallback pattern is accepted.
    fn phases(
        &mut self,
        cat: CatCode,
        level: Option<u8>,
        rules: PosRules,
        slot: Slot,
        pset: &PolicySet,
        marker: bool,
    ) -> Vec<(Vec<LevelKey>, String, bool)> {
        let levels_of = |w: &mut Self, c: CatCode| -> Vec<LevelKey> {
            (1..=3)
                .map(|l| LevelKey::new(c, l))
                .filter(|k| w.depth_of(pset, *k) > 0)
                .collect()
        };
        let search = |w: &mut Self, c: CatCode, out: &mut Vec<(Vec<LevelKey>, String, bool)>| {
            let all = levels_of(w, c);
            if marker {
                for k in &all {
                    out.push((vec![*k], format!("level {}", k.level), false));
                }
            }
            if !all.is_empty() {
                out.push((all, format!("{c} levels combined"), false));
            }
        };
        let mut out = Vec::new();
        if rules.search_levels {
            search(self, cat, &mut out);
            return out;
        }
        let Some(l) = self.resolve_level(cat, level, slot, pset) else {
            return out;
        };
        out.push((vec![LevelKey::new(cat, l)], String::new(), false));
        if !marker {
            return out;
        }
        if let Some((fc, fl, fsearch)) = rules.fallback {
            if fsearch {
                let all = levels_of(self, fc);
                if !all.is_empty() {
                    out.push((all, format!("fallback {fc} levels"), false));
                }
            } else if let Some(fl) = self.resolve_level(fc, fl, slot, pset) {
                let k = LevelKey::new(fc, fl);
                out.push((vec![k], format!("fallback {k}"), false));
            }
        } else if let Some((_, Some(f))) = rules.pattern {
            out.push((
                vec![LevelKey::new(cat, l)],
                format!("fallback pattern {f}"),
                true,
            ));
        }
        out
    }

    fn fill(&mut self, slot: Slot, pass: u8, cat: CatCode, level: Option<u8>, rng: &mut SeededRng) {
        let st = self.st;
        // Every decision at a position follows the policy in force there (Q-62).
        let pset = rules::policy_at(st, &self.tl.log, slot.0);
        let rules = self.tl.log[&slot.0].entries[slot.1 as usize].rules;
        let mut audit = Audit::new(pass);
        let list = pset.priorities.get(&cat).unwrap_or(&EMPTY_LIST);
        // Runtime testing: once the hour is timed, its timing positions stay empty.
        if list.has_rule(RuleId::RuntimeTesting) {
            let plan = Cx::new(st, &self.tl, slot, cat).runtime_plan();
            if plan.open() <= crate::timed::tolerance(st).0 {
                audit.outcome = Outcome::Unscheduled(Unscheduled::Timed);
                self.counters.unscheduled += 1;
                self.audit.push((slot, audit));
                return;
            }
        }
        let marker = list.fallback_marker();
        let phases = self.phases(cat, level, rules, slot, pset, marker.is_some());
        if phases.is_empty() {
            self.counters.unscheduled += 1;
            self.audit.push((slot, audit));
            return;
        }
        let dr_on = list.has_rule(RuleId::DaypartRestriction);
        let last = phases.len() - 1;
        let mut chosen = None;
        for (i, (keys, label, pattern_fb)) in phases.into_iter().enumerate() {
            let mut window = Vec::new();
            let mut skipped = Vec::new();
            let mut depth = 0;
            for &k in &keys {
                let d = self.depth_of(pset, k);
                depth += d;
                if d == 0 {
                    continue;
                }
                let (w, sk) = self.window_for(k, d, slot, dr_on);
                window.extend(w);
                skipped.extend(sk.into_iter().map(|id| (k, id)));
            }
            let (tested, cands) = self.evaluate(&window, slot, cat, list, pattern_fb);
            let choice = choose(&cands);
            // A phase fails when it places nothing, or only by dropping a rule above the
            // fallback point (Q-80). The last phase keeps what it finds.
            let ok = choice.index.is_some()
                && marker.is_none_or(|m| choice.dropped.is_none_or(|d| d > m));
            if ok || i == last {
                audit.key = keys.first().copied();
                audit.depth = depth;
                audit.tested = tested;
                audit.dropped = choice.dropped.map(|i| list.breakable[i]);
                audit.overridden = choice.overridden;
                audit.fallback = (!label.is_empty()).then_some(label);
                chosen = Some((window, skipped, choice, depth));
                break;
            }
            audit.earlier.extend(tested);
        }
        let Some((window, skipped, choice, depth)) = chosen else {
            return;
        };
        if depth == 0 {
            audit.outcome = Outcome::Unscheduled(Unscheduled::NoDepth);
            self.counters.unscheduled += 1;
            self.audit.push((slot, audit));
            return;
        }
        self.move_skipped(pset, skipped, rng);
        let Some(pick) = choice.index else {
            audit.outcome = Outcome::Unscheduled(Unscheduled::Rules);
            self.counters.unscheduled += 1;
            self.audit.push((slot, audit));
            return;
        };
        self.place_song(slot, window[pick], audit, rng);
    }

    /// Place a song from its own stack: count a packet play, move it back by its percentage
    /// back (a packet moves as one; Q-59), and record the audit.
    fn place_song(&mut self, slot: Slot, id: SongId, mut audit: Audit, rng: &mut SeededRng) {
        let st = self.st;
        let song = &st.library[&id];
        let key = song.key();
        audit.key = Some(song.key_at(st, slot.0));
        if song.packet.is_some() {
            self.count_packet_play(key, id, song.packet_target);
        }
        // Back in every stack the song stands in, its alternate's too.
        for k in song.stack_keys() {
            self.move_back(k, id, Back::Percent(song.percent_back), rng);
        }
        if let Some(only) = self.recycle_only.get_mut(&key) {
            only.retain(|x| *x != id);
        }
        self.tl.place(st, slot, id, Placed::Automatic);
        if let Some(h) = self.tl.log.get_mut(&slot.0) {
            h.entries[slot.1 as usize].dropped = audit.dropped;
        }
        self.touched.insert(slot.0);
        self.counters.scheduled += 1;
        audit.outcome = Outcome::Placed(id);
        self.audit.push((slot, audit));
    }

    /// Dayparted song handling for items the window skipped: they move first, top down,
    /// whether or not the position gets a song (Q-60).
    fn move_skipped(
        &mut self,
        pset: &PolicySet,
        skipped: Vec<(LevelKey, SongId)>,
        rng: &mut SeededRng,
    ) {
        for (key, id) in skipped {
            let handling = pset.dayparted.get(&key.cat).copied().unwrap_or_default();
            let how = match handling {
                Dayparted::StayAtTop => continue,
                Dayparted::RandomBack => Back::Random,
                _ => Back::Percent(self.st.library.get(&id).map_or(100, |s| s.percent_back)),
            };
            self.move_back(key, id, how, rng);
        }
    }

    fn unscheduled(&mut self, slot: Slot, mut audit: Audit, why: Unscheduled) {
        audit.outcome = Outcome::Unscheduled(why);
        self.counters.unscheduled += 1;
        self.audit.push((slot, audit));
    }

    /// The floating positions of one hour for one category (SPEC section 21):
    /// validate, order, then test song by song at every valid position, until the quota is
    /// met or nothing more can be placed.
    fn float(&mut self, at: DateHour, pass: u8, cat: CatCode, rng: &mut SeededRng) {
        let st = self.st;
        let Some(rules) = crate::floating::rules_for(st, &self.tl, at) else {
            return;
        };
        let Some(fc) = rules.cats.get(&cat).filter(|f| f.quota > 0) else {
            return;
        };
        let pset = rules::policy_at(st, &self.tl.log, at);
        let list = pset.priorities.get(&cat).unwrap_or(&EMPTY_LIST);
        let marker = list.fallback_marker();
        let dr_on = list.has_rule(RuleId::DaypartRestriction);
        loop {
            let Some(h) = self.tl.log.get(&at) else {
                return;
            };
            let mut have = 0;
            let mut empty = Vec::new();
            for (i, e) in h.entries.iter().enumerate() {
                if e.pos != ClockPos::Float {
                    continue;
                }
                match e.song {
                    Some((id, _)) => {
                        if st
                            .library
                            .get(&id)
                            .is_some_and(|s| s.key_at(st, at).cat == cat)
                        {
                            have += 1;
                        }
                    }
                    None if crate::timed::fillable(e) => empty.push((at, i as u8)),
                    None => {}
                }
            }
            // A fall-back hour runs its clock twice, quotas included (Q-108).
            let quota =
                fc.quota as usize * (crate::dst::hour_length(st, at) / 3600).max(1) as usize;
            if have >= quota || empty.is_empty() {
                return;
            }
            let (mut valid, dropped) = crate::floating::validate(st, &self.tl, &empty, cat, rules);
            if valid.is_empty() {
                return;
            }
            // Q-105: random order comes from the run's generator.
            if fc.random {
                rng.shuffle(&mut valid);
            }
            let mut audit = Audit::new(pass);
            let words: Vec<&str> = dropped.iter().map(|r| r.word()).collect();
            let mut label = if words.is_empty() {
                "floating".to_string()
            } else {
                format!("floating, {} dropped", words.join(", "))
            };
            let first = valid[0];
            let Some(level) = self.resolve_level(cat, None, first, pset) else {
                return;
            };
            let key = LevelKey::new(cat, level);
            let depth = self.depth_of(pset, key);
            audit.key = Some(key);
            audit.depth = depth;
            if depth == 0 {
                audit.fallback = Some(label);
                self.unscheduled(first, audit, Unscheduled::NoDepth);
                return;
            }
            let (window, skipped) = self.window_for(key, depth, first, dr_on);
            // The pattern fallback applies to floating positions too.
            let fb = marker.is_some()
                && valid.iter().any(|s| {
                    self.tl.log[&s.0].entries[s.1 as usize]
                        .rules
                        .pattern
                        .is_some_and(|p| p.1.is_some())
                });
            let last = fb as usize;
            let mut chosen = None;
            for phase in 0..=last {
                let (pairs, tested, cands) =
                    self.evaluate_pairs(&window, &valid, cat, list, phase == 1);
                let choice = choose(&cands);
                let ok = choice.index.is_some()
                    && marker.is_none_or(|m| choice.dropped.is_none_or(|d| d > m));
                if ok || phase == last {
                    if phase == 1 {
                        label.push_str(", fallback pattern");
                    }
                    chosen = Some((pairs, tested, choice));
                    break;
                }
                audit.earlier.extend(tested);
            }
            let Some((pairs, tested, choice)) = chosen else {
                return;
            };
            audit.fallback = Some(label);
            self.move_skipped(pset, skipped.into_iter().map(|id| (key, id)).collect(), rng);
            let Some(pick) = choice.index else {
                audit.tested = tested;
                self.unscheduled(first, audit, Unscheduled::Rules);
                return;
            };
            let (id, slot) = pairs[pick];
            for ((_, s), t) in pairs.iter().zip(tested) {
                if *s == slot {
                    audit.tested.push(t);
                } else {
                    audit.earlier.push(t);
                }
            }
            audit.dropped = choice.dropped.map(|i| list.breakable[i]);
            audit.overridden = choice.overridden;
            self.place_song(slot, id, audit, rng);
        }
    }

    /// A timing position (SPEC section 21): the songs of the timing groups whose
    /// runtime times the hour to its next target, as at a theme position.
    fn fill_timing(&mut self, slot: Slot, pass: u8, rng: &mut SeededRng) {
        let st = self.st;
        let plan = crate::timed::plan(st, &self.tl, slot, |e| e.pos == ClockPos::Timing);
        let (under, over) = crate::timed::tolerance(st);
        if plan.open() <= under {
            self.unscheduled(slot, Audit::new(pass), Unscheduled::Timed);
            return;
        }
        let ranges = crate::timed::acceptable(plan.open(), plan.k.max(1), under, over);
        self.fill_special(slot, pass, Scheduler::Timing, None, &ranges, rng);
    }

    /// The song in the nearest earlier position that is not a breaknote (Q-103).
    fn preceding_song(&self, slot: Slot) -> Option<SongId> {
        let (mut at, mut i) = slot;
        loop {
            if i == 0 {
                let prev = self.tl.log.range(..at).next_back()?;
                at = *prev.0;
                i = prev.1.entries.len() as u8;
                if at.date != slot.0.date && at.date.add_days(1) != slot.0.date {
                    return None;
                }
                continue;
            }
            i -= 1;
            let e = self.tl.log.get(&at)?.entries.get(i as usize).copied()?;
            if e.pos.is_music() {
                return e.song.map(|(id, _)| id);
            }
        }
    }

    /// Test a window under `rules_from` (`None`: each song's own category's settings). With
    /// several categories each is tested with its own context and the results merged in window
    /// order; the first clean song stays the first clean song.
    fn evaluate_special(
        &self,
        window: &[SongId],
        slot: Slot,
        rules_from: Option<CatCode>,
        list: &PriorityList,
    ) -> (Vec<SongId>, Vec<Tested>, Vec<Candidate>) {
        if let Some(c) = rules_from {
            let (t, k) = self.evaluate(window, slot, c, list, false);
            return (window[..t.len()].to_vec(), t, k);
        }
        let mut by_cat: BTreeMap<CatCode, Vec<usize>> = BTreeMap::new();
        for (i, id) in window.iter().enumerate() {
            if let Some(s) = self.st.library.get(id) {
                by_cat
                    .entry(s.key_at(self.st, slot.0).cat)
                    .or_default()
                    .push(i);
            }
        }
        let mut found: BTreeMap<usize, (Tested, Candidate)> = BTreeMap::new();
        for (c, idx) in by_cat {
            let sub: Vec<SongId> = idx.iter().map(|i| window[*i]).collect();
            let (t, k) = self.evaluate(&sub, slot, c, list, false);
            for (j, (t, k)) in t.into_iter().zip(k).enumerate() {
                found.insert(idx[j], (t, k));
            }
        }
        // Up to the first clean song in window order.
        let mut ids = Vec::new();
        let mut tested = Vec::new();
        let mut cands = Vec::new();
        for (i, (t, k)) in found {
            let clean = k.clean();
            ids.push(window[i]);
            tested.push(t);
            cands.push(k);
            if clean {
                break;
            }
        }
        (ids, tested, cands)
    }

    /// A theme or twofer position (SPEC section 20): the qualifying songs group by group, most
    /// rested, with the fallback point deciding when the next group comes in, then all groups.
    fn fill_special(
        &mut self,
        slot: Slot,
        pass: u8,
        which: Scheduler,
        theme: Option<u16>,
        runtimes: &[(i64, i64)],
        rng: &mut SeededRng,
    ) {
        let st = self.st;
        let pset = rules::policy_at(st, &self.tl.log, slot.0);
        let set = pset.special.get(which);
        let mut audit = Audit::new(pass);
        let entry = self.tl.log[&slot.0].entries[slot.1 as usize];
        // A category artist position names its artist; a twofer repeats the previous song's.
        let named: Option<String> = (entry.pos == ClockPos::Artist)
            .then(|| {
                entry
                    .rules
                    .artist
                    .and_then(|a| self.tl.log[&slot.0].artists.get(a as usize).cloned())
            })
            .flatten();
        let previous = match which {
            Scheduler::Twofer if entry.pos == ClockPos::Twofer => self.preceding_song(slot),
            _ => None,
        };
        let artists: Vec<&str> = match &named {
            Some(a) => vec![a.as_str()],
            None => previous
                .and_then(|p| st.library.get(&p))
                .map(|s| {
                    std::iter::once(s.artist1.as_str())
                        .chain(s.artist2.as_deref())
                        .collect()
                })
                .unwrap_or_default(),
        };
        let qualifies = |s: &crate::library::Song| match which {
            Scheduler::Theme => theme.is_some_and(|t| s.themes.contains(&t)),
            Scheduler::Twofer => Some(s.id) != previous && artists.iter().any(|a| s.has_artist(a)),
            Scheduler::Timing => runtimes
                .iter()
                .any(|(lo, hi)| (*lo..=*hi).contains(&(s.runtime.0 as i64))),
        };
        let mut groups: BTreeMap<u8, Vec<SongId>> = BTreeMap::new();
        for s in st.library.values() {
            if let Some(&g) = set.groups.get(&s.key_at(st, slot.0))
                && qualifies(s)
            {
                groups.entry(g).or_default().push(s.id);
            }
        }
        let mut list = set
            .list_from
            .and_then(|c| pset.priorities.get(&c))
            .cloned()
            .unwrap_or_default();
        if which == Scheduler::Twofer {
            list.unbreakable
                .retain(|r| !TWOFER_IGNORES.contains(&r.rule));
            list.breakable.retain(|r| !TWOFER_IGNORES.contains(&r.rule));
        }
        let all: Vec<SongId> = groups.values().flatten().copied().collect();
        if all.is_empty() {
            audit.outcome = Outcome::Unscheduled(Unscheduled::NoDepth);
            self.counters.unscheduled += 1;
            self.audit.push((slot, audit));
            return;
        }
        let marker = list.fallback_marker();
        let mut phases: Vec<(Vec<SongId>, String)> = Vec::new();
        if marker.is_some() {
            for (g, songs) in &groups {
                phases.push((songs.clone(), format!("group {g}")));
            }
        }
        phases.push((all, "all groups".into()));
        let last = phases.len() - 1;
        let mut chosen = None;
        for (i, (songs, label)) in phases.into_iter().enumerate() {
            let window = crate::report::most_rested(&self.tl, slot, &songs);
            let (ids, tested, cands) = self.evaluate_special(&window, slot, set.rules_from, &list);
            let choice = choose(&cands);
            let ok = choice.index.is_some()
                && marker.is_none_or(|m| choice.dropped.is_none_or(|d| d > m));
            if ok || i == last {
                audit.depth = window.len();
                audit.tested = tested;
                audit.dropped = choice.dropped.map(|d| list.breakable[d]);
                audit.fallback = Some(label);
                chosen = choice.index.map(|k| ids[k]);
                break;
            }
            audit.earlier.extend(tested);
        }
        let Some(id) = chosen else {
            audit.outcome = Outcome::Unscheduled(Unscheduled::Rules);
            self.counters.unscheduled += 1;
            self.audit.push((slot, audit));
            return;
        };
        let song = &st.library[&id];
        audit.key = Some(song.key_at(st, slot.0));
        // Packets are ignored; the song moves back by its percentage back, in every
        // stack it stands in.
        for k in song.stack_keys() {
            self.move_back(k, id, Back::Percent(song.percent_back), rng);
        }
        self.tl.place(st, slot, id, Placed::Automatic);
        if let Some(h) = self.tl.log.get_mut(&slot.0) {
            h.entries[slot.1 as usize].dropped = audit.dropped;
        }
        self.touched.insert(slot.0);
        self.counters.scheduled += 1;
        audit.outcome = Outcome::Placed(id);
        self.audit.push((slot, audit));
    }

    fn finish(mut self) -> RunResult {
        let mut cs = ChangeSet::default();
        for ((date, key), songs) in std::mem::take(&mut self.snaps) {
            let plays = self.snap_plays.remove(&(date, key)).unwrap_or_default();
            cs.push(Change::PutSnapshot {
                date,
                key,
                songs,
                plays,
            });
        }
        for (&song, &plays) in &self.plays {
            if self.st.packet_plays.get(&song).copied().unwrap_or(0) != plays {
                cs.push(Change::SetPacketPlays { song, plays });
            }
        }
        for (cat, date) in &self.kicks {
            cs.push(Change::RecordKick {
                cat: *cat,
                date: *date,
            });
        }
        for (key, date) in &self.shuffles {
            cs.push(Change::RecordShuffle {
                key: *key,
                date: *date,
            });
        }
        for (key, date) in &self.once_fired {
            let mut setting = self.st.shuffles[key];
            setting.once_fired = Some(*date);
            cs.push(Change::SetShuffle { key: *key, setting });
        }
        for (key, songs) in std::mem::take(&mut self.stacks) {
            let unchanged = match self.st.stacks.get(&key) {
                Some(old) => *old == songs,
                None => songs.is_empty(),
            };
            if !unchanged {
                cs.push(Change::SetStack { key, songs });
            }
        }
        for at in &self.touched {
            cs.push(Change::PutHour {
                at: *at,
                hour: self.tl.log[at].clone(),
            });
        }
        for (slot, a) in &self.audit {
            cs.push(Change::PutAudit {
                slot: *slot,
                audit: Box::new(a.clone()),
            });
        }
        RunResult {
            changes: cs,
            counters: self.counters,
            audit: self.audit,
        }
    }
}

/// Every rule a song fails at a position, in priority-list order, marked unbreakable or not.
/// This is what the test bar and the candidate lists show.
pub fn test_song(
    st: &StationState,
    tl: &Timeline,
    slot: Slot,
    cat: CatCode,
    song: &crate::library::Song,
) -> Vec<(RuleRef, bool)> {
    test_songs(st, tl, slot, cat, [song])
        .pop()
        .unwrap_or_default()
}

/// [`test_song`] for many songs at one position. What is the same for every candidate (the
/// neighbours, the walks past empty positions, region views, quota counts) is worked out once,
/// as the scheduler does; a candidate list must use this.
pub fn test_songs<'s>(
    st: &StationState,
    tl: &Timeline,
    slot: Slot,
    cat: CatCode,
    songs: impl IntoIterator<Item = &'s crate::library::Song>,
) -> Vec<Vec<(RuleRef, bool)>> {
    let cx = Cx::new(st, tl, slot, cat);
    let list = cx.policy.priorities.get(&cat).unwrap_or(&EMPTY_LIST);
    songs
        .into_iter()
        .map(|song| {
            // As assigned in this hour (SPEC section 26).
            let song = song.as_at(st, slot.0);
            list.all()
                .filter(|(r, _)| rules::info(r.rule).rule.test(&cx, *r, &song) == Verdict::Fail)
                .collect()
        })
        .collect()
}

/// Which categories the unscheduler removes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Which {
    /// Every category with this pass number or a later one.
    FromPass(u8),
    Category(CatCode),
}

/// Remove scheduled songs for the chosen categories in `from..=to` and put their stacks back
/// as they stood before `from` was first scheduled (SPEC section 6, unscheduler).
pub fn unschedule(
    st: &StationState,
    from: Date,
    to: Date,
    which: Which,
) -> Result<ChangeSet, String> {
    if to < from {
        return Err(format!("{to} is before {from}"));
    }
    let cats: BTreeSet<CatCode> = match which {
        Which::Category(c) => {
            if !st.policy.categories.contains_key(&c) {
                return Err(format!("no category {c}"));
            }
            [c].into()
        }
        Which::FromPass(n) => st
            .policy
            .categories
            .values()
            .filter(|c| c.pass.is_some_and(|p| p >= n))
            .map(|c| c.code)
            .collect(),
    };
    let in_range = |d: Date| d >= from && d <= to;
    // Special positions go when their scheduler's pass is in "from pass n" (Q-104).
    let special_from = |s: Scheduler| match which {
        Which::FromPass(n) => crate::themes::pass(st, s).is_some_and(|p| p >= n),
        Which::Category(_) => false,
    };
    let (themes_go, twofers_go, timing_go) = (
        special_from(Scheduler::Theme),
        special_from(Scheduler::Twofer),
        special_from(Scheduler::Timing),
    );
    let mut cs = ChangeSet::default();
    // Log: hand-placed songs go too (Q-13). Hours left with no song return to ungenerated, so
    // a re-run uses the clocks assigned now.
    for (at, h) in st.log.range(DateHour::new(from, 0)..=DateHour::new(to, 23)) {
        let mut h2 = h.clone();
        for (i, e) in h2.entries.iter_mut().enumerate() {
            let goes = match e.pos {
                ClockPos::Music { cat, .. } => cats.contains(&cat),
                ClockPos::Theme(_) => themes_go,
                ClockPos::Twofer | ClockPos::Artist => twofers_go,
                ClockPos::Timing => timing_go,
                // A floating song goes with its category (Q-109).
                ClockPos::Float => e
                    .song
                    .and_then(|(id, _)| st.library.get(&id))
                    .is_some_and(|s| cats.contains(&s.key_at(st, *at).cat)),
                ClockPos::Breaknote(_) => false,
            };
            if goes {
                e.song = None;
                e.dropped = None;
                if st.audits.contains_key(&(*at, i as u8)) {
                    cs.push(Change::RemoveAudit((*at, i as u8)));
                }
            }
        }
        if !h2.has_songs() {
            for i in 0..h2.entries.len() {
                let slot = (*at, i as u8);
                if st.audits.contains_key(&slot) && !cs.changes.contains(&Change::RemoveAudit(slot))
                {
                    cs.push(Change::RemoveAudit(slot));
                }
            }
            cs.push(Change::RemoveHour(*at));
        } else if h2 != *h {
            cs.push(Change::PutHour { at: *at, hour: h2 });
        }
    }
    // Stacks and packet play counts: back to the earliest snapshot in the range (Q-63).
    // Categories with no pass order move only as fallbacks inside scheduled positions, so they
    // go back too (Q-80).
    let restore: BTreeSet<CatCode> = cats
        .iter()
        .copied()
        .chain(
            st.policy
                .categories
                .values()
                .filter(|c| c.pass.is_none())
                .map(|c| c.code),
        )
        .collect();
    let mut restored: BTreeSet<LevelKey> = BTreeSet::new();
    for ((date, key), songs) in &st.snapshots {
        if in_range(*date) && restore.contains(&key.cat) {
            if restored.insert(*key) {
                cs.push(Change::SetStack {
                    key: *key,
                    songs: songs.clone(),
                });
                let then: BTreeMap<SongId, u8> = st
                    .snapshot_plays
                    .get(&(*date, *key))
                    .map(|v| v.iter().copied().collect())
                    .unwrap_or_default();
                for id in songs {
                    let now = st.packet_plays.get(id).copied().unwrap_or(0);
                    let was = then.get(id).copied().unwrap_or(0);
                    if now != was {
                        cs.push(Change::SetPacketPlays {
                            song: *id,
                            plays: was,
                        });
                    }
                }
            }
            cs.push(Change::RemoveSnapshot {
                date: *date,
                key: *key,
            });
        }
    }
    for &(cat, date) in &st.kick_records {
        if in_range(date) && cats.contains(&cat) {
            cs.push(Change::ClearKickRecord { cat, date });
        }
    }
    for &(key, date) in &st.shuffle_records {
        if in_range(date) && cats.contains(&key.cat) {
            cs.push(Change::ClearShuffleRecord { key, date });
        }
    }
    for (key, s) in &st.shuffles {
        if s.once_fired
            .is_some_and(|d| in_range(d) && cats.contains(&key.cat))
        {
            let mut s2 = *s;
            s2.once_fired = None;
            cs.push(Change::SetShuffle {
                key: *key,
                setting: s2,
            });
        }
    }
    Ok(cs)
}

/// An audit record presented as rounds (SPEC section 8, audit trail; Q-37):
/// each song's least important failure first, then "search depth reached", then the retests
/// after each drop, then the result. A song whose recorded failure is still in force is not
/// retested, and a song that failed an unbreakable rule never is.
pub fn audit_rounds(a: &Audit, list: &PriorityList) -> Vec<String> {
    let mut out = Vec::new();
    let n = list.breakable.len();
    let index = |r: RuleRef| list.breakable.iter().position(|b| *b == r);
    'rounds: {
        let tested = &a.tested;
        let mut level = n;
        let in_force = |t: &Tested, level: usize| -> Option<RuleRef> {
            if let Some((r, _)) = t.failures.iter().find(|f| f.1) {
                return Some(*r);
            }
            t.failures
                .iter()
                .filter_map(|f| index(f.0).filter(|&i| i < level).map(|i| (i, f.0)))
                .max()
                .map(|x| x.1)
        };
        let fmt = |t: &Tested, level: usize| {
            let id = t.song.to_string();
            match in_force(t, level) {
                Some(r) if t.failures.iter().any(|f| f.1 && f.0 == r) => {
                    format!("{id:<7} fails {r} (unbreakable)")
                }
                Some(r) => format!("{id:<7} fails {r}"),
                None => format!("{id:<7} passes"),
            }
        };
        // First round: an overdue song is held only to the rules above the maximum separation
        // override marker.
        let marker = list.max_sep_marker();
        let first = |t: &Tested| match marker {
            Some(m) if t.overdue => in_force(t, m),
            _ => in_force(t, level),
        };
        for t in tested {
            if t.overdue && first(t).is_none() && in_force(t, level).is_some() {
                out.push(format!(
                    "  {:<7} passes: overdue, rules below the override dropped",
                    t.song.to_string()
                ));
            } else {
                out.push(format!("  {}", fmt(t, level)));
            }
        }
        if tested.iter().any(|t| first(t).is_none()) {
            break 'rounds;
        }
        out.push("  search depth reached".into());
        loop {
            let next = tested
                .iter()
                .filter(|t| !t.failures.iter().any(|f| f.1))
                .filter_map(|t| in_force(t, level).and_then(index))
                .max();
            let Some(l) = next else { break };
            let prev = level;
            level = l;
            out.push(format!("  drop {} and below", list.breakable[l]));
            let mut any = false;
            for t in tested.iter().filter(|t| !t.failures.iter().any(|f| f.1)) {
                // Retest only songs whose recorded failure was just dropped.
                if in_force(t, prev)
                    .and_then(index)
                    .is_some_and(|i| i >= level)
                {
                    out.push(format!("    {}", fmt(t, level)));
                    any |= in_force(t, level).is_none();
                }
            }
            if any {
                break;
            }
        }
    }
    out.push(match a.outcome {
        Outcome::Placed(id) => match a.dropped {
            Some(r) if a.overridden => format!(
                "  scheduled {id} by the maximum separation override; highest rule dropped: {r}"
            ),
            Some(r) => format!("  scheduled {id}; highest rule dropped: {r}"),
            None => format!("  scheduled {id}"),
        },
        Outcome::Unscheduled(Unscheduled::NoLevel) => {
            "  unscheduled: no level to schedule from".into()
        }
        Outcome::Unscheduled(Unscheduled::NoDepth) => {
            "  unscheduled: the level has no search depth".into()
        }
        Outcome::Unscheduled(Unscheduled::Timed) => {
            "  left empty: the hour was already timed to its next target".into()
        }
        Outcome::Unscheduled(Unscheduled::Rules) => {
            "  unscheduled: every song failed an unbreakable rule".into()
        }
    });
    out
}

#[cfg(test)]
mod audit_tests {
    use super::*;

    /// SPEC section 6 audit fixture: A fails an unbreakable rule; B fails breakable
    /// rules ranked 5 and 2; C ranked 5, 3 and 2; D ranked 2. B is scheduled, the rule ranked 2
    /// is dropped, and A is never retested.
    #[test]
    fn rounds_for_the_audit_fixture() {
        use crate::rules::RuleId::*;
        let r = |id| RuleRef::new(id);
        let list = PriorityList {
            unbreakable: vec![r(DaypartRestriction)],
            breakable: vec![
                r(MinSeparation),
                r(YesterdaySong),
                r(ArtistSeparation),
                r(TitleSeparation),
                r(Energy),
            ],
        };
        // Ranks 2, 3, 5 are list positions 2, 3, 5: YesterdaySong, ArtistSeparation, Energy.
        let t = |id: &str, f: Vec<(RuleRef, bool)>| Tested {
            song: SongId::new(id).unwrap(),
            failures: f,
            overdue: false,
        };
        let a = Audit {
            pass: 1,
            key: None,
            depth: 4,
            tested: vec![
                t("1", vec![(r(DaypartRestriction), true)]),
                t("2", vec![(r(YesterdaySong), false), (r(Energy), false)]),
                t(
                    "3",
                    vec![
                        (r(YesterdaySong), false),
                        (r(ArtistSeparation), false),
                        (r(Energy), false),
                    ],
                ),
                t("4", vec![(r(YesterdaySong), false)]),
            ],
            dropped: Some(r(YesterdaySong)),
            outcome: Outcome::Placed(SongId::new("2").unwrap()),
            overridden: false,
            fallback: None,
            earlier: Vec::new(),
        };
        let text = audit_rounds(&a, &list).join("\n");
        assert_eq!(
            text.matches("1       fails").count(),
            1,
            "A is never retested:\n{text}"
        );
        assert!(text.contains("drop energy and below"), "{text}");
        assert!(text.contains("drop artist and below"), "{text}");
        assert!(text.contains("drop yesterday and below"), "{text}");
        assert!(
            text.ends_with("scheduled 2; highest rule dropped: yesterday"),
            "{text}"
        );
        let cands: Vec<crate::rules::choose::Candidate> = a
            .tested
            .iter()
            .map(|t| crate::rules::choose::Candidate {
                unbreakable: t.failures.iter().any(|f| f.1),
                failed: t
                    .failures
                    .iter()
                    .filter(|f| !f.1)
                    .filter_map(|f| list.breakable.iter().position(|b| *b == f.0))
                    .collect(),
                overdue_below: None,
            })
            .collect();
        assert_eq!(choose(&cands).index, Some(1));
        assert_eq!(Audit::decode(&a.encode()).unwrap(), a);
    }
}
