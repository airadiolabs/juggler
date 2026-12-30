use std::collections::{BTreeMap, BTreeSet};

use crate::clock::{Assignment, Breaknote, Clock, Grids};
use crate::daypart::{DaypartGrid, StationDayparts};
use crate::engine::Audit;
use crate::ids::{CatCode, ClockCode, LevelKey, SongId};
use crate::library::Song;
use crate::log::GeneratedHour;
use crate::policy::Policy;
use crate::rotation::{Kick, NoRepeat, Recycle, ShuffleSetting};
use crate::rules::Slot;
use crate::time::{Date, DateHour, Weekday};
use crate::{Change, ChangeSet};

/// Longest call letters, in characters. Q-40 default.
pub const CALL_LETTERS_MAX: usize = 8;
/// Longest slogan, in characters (SPEC section 5, station parameters).
pub const SLOGAN_MAX: usize = 24;

/// Station identity shown in headers.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StationInfo {
    pub call_letters: String,
    pub slogan: String,
}

impl StationInfo {
    /// Trim to the field limits, counting characters, not bytes.
    pub fn clamped(mut self) -> Self {
        self.call_letters = self.call_letters.chars().take(CALL_LETTERS_MAX).collect();
        self.slogan = self.slogan.chars().take(SLOGAN_MAX).collect();
        self
    }
}

/// A finished scheduling run (SPEC section 5, run record). Times are supplied by the caller;
/// the engine never reads a clock.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RunRecord {
    pub from: DateHour,
    pub to: DateHour,
    pub kick: bool,
    pub shuffle: bool,
    pub seed: u64,
    pub scheduled: u32,
    pub unscheduled: u32,
    pub started: String,
    pub ended: String,
}

/// The in-memory working set of one station file. The UI and the engine read only this.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StationState {
    pub info: StationInfo,
    pub settings: BTreeMap<String, String>,
    pub library: BTreeMap<SongId, Song>,
    pub policy: Policy,
    pub breaknotes: BTreeMap<u32, Breaknote>,
    pub clocks: BTreeMap<ClockCode, Clock>,
    /// Clock assignment grid 1.
    pub assignment: Assignment,
    /// Grids 2–9, names, rotation and dated overrides.
    pub grids: Grids,
    pub no_repeat: NoRepeat,
    pub recycle: Recycle,
    pub kicks: BTreeMap<(CatCode, Weekday), Kick>,
    /// Q-18: shuffles are set per category and level.
    pub shuffles: BTreeMap<LevelKey, ShuffleSetting>,
    pub log: BTreeMap<DateHour, GeneratedHour>,
    /// For each category/level, its songs in scheduling order; the top is most rested.
    pub stacks: BTreeMap<LevelKey, Vec<SongId>>,
    /// Stack order as it stood before a date was first scheduled, per category/level (Q-44).
    pub snapshots: BTreeMap<(Date, LevelKey), Vec<SongId>>,
    /// Packet play counts as they stood with each snapshot (Q-63).
    pub snapshot_plays: BTreeMap<(Date, LevelKey), Vec<(SongId, u8)>>,
    /// Current plays of packeted songs whose target is above 1 and not yet reached.
    pub packet_plays: BTreeMap<SongId, u8>,
    pub kick_records: BTreeSet<(CatCode, Date)>,
    pub shuffle_records: BTreeSet<(LevelKey, Date)>,
    pub runs: Vec<RunRecord>,
    pub daypart_grids: BTreeMap<u8, DaypartGrid>,
    pub dayparts: StationDayparts,
    /// The latest audit record of each automatically scheduled position.
    pub audits: BTreeMap<Slot, Audit>,
    /// Saved browse lists and requests, by name.
    pub browse_lists: BTreeMap<String, crate::browse::List>,
    pub browse_requests: BTreeMap<String, crate::browse::Request>,
    /// The work sheet, formats 1–3 and the format assignment grid.
    pub log_formats: crate::logformat::LogFormats,
    /// Song and artist notes by number.
    pub notes: BTreeMap<u32, crate::notes::Note>,
    /// Artist notes by exact artist name.
    pub artist_notes: BTreeMap<String, Vec<u32>>,
    pub themes: BTreeMap<u16, crate::themes::Theme>,
    /// Report formats 1–100.
    pub report_formats: BTreeMap<u8, crate::directory::ReportFormat>,
    /// Users of a shared station, by the name's key (SPEC section 34).
    pub users: BTreeMap<String, crate::users::User>,
}

impl StationState {
    /// Apply a change set to the in-memory state, exactly as the store applies it on disk.
    pub fn apply(&mut self, set: &ChangeSet) {
        for change in &set.changes {
            self.apply_one(change);
        }
    }

    fn apply_one(&mut self, change: &Change) {
        match change {
            Change::SetStationInfo(info) => self.info = info.clone().clamped(),
            Change::PutSetting { key, value } => {
                self.settings.insert(key.clone(), value.clone());
            }
            Change::PutSong(song) => {
                self.library.insert(song.id, (**song).clone());
            }
            Change::PutCategory(c) => {
                self.policy.categories.insert(c.code, c.clone());
            }
            Change::SetDepth { policy, key, depth } => {
                let set = self.policy.set_mut(*policy);
                match depth {
                    Some(d) => {
                        set.depth.insert(*key, *d);
                    }
                    None => {
                        set.depth.remove(key);
                    }
                }
            }
            Change::SetProportion { policy, cat, prop } => {
                let set = self.policy.set_mut(*policy);
                match prop {
                    Some(p) => {
                        set.proportions.insert(*cat, *p);
                    }
                    None => {
                        set.proportions.remove(cat);
                    }
                }
            }
            Change::SetDayparted {
                policy,
                cat,
                handling,
            } => {
                let set = self.policy.set_mut(*policy);
                if *handling == Default::default() {
                    set.dayparted.remove(cat);
                } else {
                    set.dayparted.insert(*cat, *handling);
                }
            }
            Change::SetPolicyName { policy, name } => {
                self.policy.set_mut(*policy).name =
                    name.chars().take(crate::policy::POLICY_NAME_MAX).collect();
            }
            Change::SetPolicyGrid(g) => self.policy.grid = *g,
            Change::SetPacketPlays { song, plays } => {
                if *plays == 0 {
                    self.packet_plays.remove(song);
                } else {
                    self.packet_plays.insert(*song, *plays);
                }
            }
            Change::PutBreaknote(b) => {
                self.breaknotes.insert(b.id, b.clone());
            }
            Change::PutClock(c) => {
                // One rule set per position, always (as the store reads them back).
                let mut c = c.clone();
                c.rules.resize(c.positions.len(), Default::default());
                self.clocks.insert(c.code, c);
            }
            Change::SetAssignment {
                grid,
                day,
                hour,
                clock,
            } => {
                let g = if *grid <= 1 {
                    &mut self.assignment
                } else {
                    self.grids.more.entry(*grid).or_default()
                };
                match clock {
                    Some(c) => {
                        g.cells.insert((*day, *hour), *c);
                    }
                    None => {
                        g.cells.remove(&(*day, *hour));
                    }
                }
            }
            Change::SetGridName { grid, name } => {
                if let Some(n) = self.grids.names.get_mut((grid.clamp(&1, &9) - 1) as usize) {
                    *n = name.chars().take(crate::clock::CLOCK_NAME_MAX).collect();
                }
            }
            Change::SetRotation { days, anchor } => {
                self.grids.rotation = if days.is_empty() {
                    vec![1]
                } else {
                    days.clone()
                };
                self.grids.anchor = *anchor;
            }
            Change::SetGridDate { date, grid } => match grid {
                Some(g) => {
                    self.grids.dates.insert(*date, *g);
                }
                None => {
                    self.grids.dates.remove(date);
                }
            },
            Change::SetNoRepeat(n) => self.no_repeat = *n,
            Change::SetRecycle(r) => self.recycle = (**r).clone(),
            Change::PutBrowseList { name, list } => match list {
                Some(l) => {
                    self.browse_lists.insert(name.clone(), l.clone());
                }
                None => {
                    self.browse_lists.remove(name);
                }
            },
            Change::SetLogFormat { n, format } => {
                self.log_formats.sets[(*n).min(3) as usize] = (**format).clone();
            }
            Change::SetLogGrid(g) => self.log_formats.grid = *g,
            Change::PutNote(n) => {
                self.notes.insert(n.id, (**n).clone());
            }
            Change::PutTheme(t) => {
                self.themes.insert(t.id, t.clone());
            }
            Change::DeleteTheme(t) => {
                self.themes.remove(t);
            }
            Change::SetSpecial { policy, which, set } => {
                *self.policy.set_mut(*policy).special.get_mut(*which) = (**set).clone();
            }
            Change::DeleteNote(n) => {
                self.notes.remove(n);
            }
            Change::SetArtistNotes { artist, notes } => {
                if notes.is_empty() {
                    self.artist_notes.remove(artist);
                } else {
                    self.artist_notes.insert(artist.clone(), notes.clone());
                }
            }
            Change::PutUser { name, user } => match user {
                Some(u) => {
                    self.users.insert(name.clone(), u.clone());
                }
                None => {
                    self.users.remove(name);
                }
            },
            Change::PutReportFormat { n, format } => match format {
                Some(f) => {
                    self.report_formats.insert(*n, (**f).clone());
                }
                None => {
                    self.report_formats.remove(n);
                }
            },
            Change::PutBrowseRequest { name, request } => match request {
                Some(r) => {
                    self.browse_requests.insert(name.clone(), r.clone());
                }
                None => {
                    self.browse_requests.remove(name);
                }
            },
            Change::SetKick { cat, day, kick } => match kick {
                Some(k) => {
                    self.kicks.insert((*cat, *day), *k);
                }
                None => {
                    self.kicks.remove(&(*cat, *day));
                }
            },
            Change::SetShuffle { key, setting } => {
                self.shuffles.insert(*key, *setting);
            }
            Change::PutHour { at, hour } => {
                self.log.insert(*at, hour.clone());
            }
            Change::RemoveHour(at) => {
                self.log.remove(at);
            }
            Change::SetStack { key, songs } => {
                self.stacks.insert(*key, songs.clone());
            }
            Change::PutSnapshot {
                date,
                key,
                songs,
                plays,
            } => {
                self.snapshots.insert((*date, *key), songs.clone());
                if plays.is_empty() {
                    self.snapshot_plays.remove(&(*date, *key));
                } else {
                    self.snapshot_plays.insert((*date, *key), plays.clone());
                }
            }
            Change::RemoveSnapshot { date, key } => {
                self.snapshots.remove(&(*date, *key));
                self.snapshot_plays.remove(&(*date, *key));
            }
            Change::RecordKick { cat, date } => {
                self.kick_records.insert((*cat, *date));
            }
            Change::ClearKickRecord { cat, date } => {
                self.kick_records.remove(&(*cat, *date));
            }
            Change::RecordShuffle { key, date } => {
                self.shuffle_records.insert((*key, *date));
            }
            Change::ClearShuffleRecord { key, date } => {
                self.shuffle_records.remove(&(*key, *date));
            }
            Change::PutRun(r) => self.runs.push(r.clone()),
            Change::PutDaypartGrid(g) => {
                self.daypart_grids.insert(g.id, g.clone());
            }
            Change::SetDayparts(d) => self.dayparts = d.clone(),
            Change::SetRuleSettings { policy, rules } => {
                self.policy.set_mut(*policy).rules = (**rules).clone();
            }
            Change::SetPriority { policy, cat, list } => {
                self.policy
                    .set_mut(*policy)
                    .priorities
                    .insert(*cat, list.clone());
            }
            Change::PutAudit { slot, audit } => {
                self.audits.insert(*slot, (**audit).clone());
            }
            Change::RemoveAudit(slot) => {
                self.audits.remove(slot);
            }
            Change::DeleteSong(id) => {
                self.library.remove(id);
                self.packet_plays.remove(id);
            }
            Change::RemoveCategory(c) => {
                self.policy.categories.remove(c);
                for set in &mut self.policy.sets {
                    set.depth.retain(|k, _| k.cat != *c);
                    set.priorities.remove(c);
                    set.proportions.remove(c);
                    set.dayparted.remove(c);
                }
            }
            Change::RemoveClock(c) => {
                self.clocks.remove(c);
            }
            Change::RemoveBreaknote(n) => {
                self.breaknotes.remove(n);
            }
            Change::RemoveDaypartGrid(g) => {
                self.daypart_grids.remove(g);
            }
        }
    }

    /// The clock assigned to an hour: the grid its date uses (Q-83).
    pub fn clock_at(&self, at: DateHour) -> Option<crate::ids::ClockCode> {
        let g = self.grids.grid_for(at.date);
        let grid = if g <= 1 {
            &self.assignment
        } else {
            self.grids.more.get(&g)?
        };
        grid.get(at.date.weekday(), at.hour)
    }

    /// A new generated hour from the clock assigned to it, with daylight saving applied: the
    /// spring hour has no positions, the fall hour its clock's twice, the second copy's exact
    /// times an hour later (Q-108).
    pub fn generate_hour(&self, at: DateHour) -> Option<crate::log::GeneratedHour> {
        let clock = self.clocks.get(&self.clock_at(at)?)?;
        let mut h = crate::log::GeneratedHour::from_clock(clock);
        match crate::dst::shift(self, at) {
            crate::dst::Shift::None => {}
            crate::dst::Shift::Empty => h.entries.clear(),
            crate::dst::Shift::Double => {
                let again: Vec<crate::log::Entry> = h
                    .entries
                    .iter()
                    .map(|e| {
                        let mut e = *e;
                        e.rules.exact = e.rules.exact.map(|t| t.saturating_add(3600));
                        e
                    })
                    .collect();
                h.entries.extend(again);
            }
        }
        Some(h)
    }

    /// Songs of one category/level, by ID.
    pub fn level_songs(&self, key: LevelKey) -> impl Iterator<Item = &Song> {
        self.library.values().filter(move |s| s.key() == key)
    }

    /// Check the invariants `juggler verify` reports. Empty means sound.
    pub fn verify(&self) -> Vec<String> {
        let mut problems = Vec::new();
        // Property 3: every stack is a permutation of its category/level's songs.
        let mut expected: BTreeMap<LevelKey, BTreeSet<SongId>> = BTreeMap::new();
        // A song stands in its own stack and its alternate's (SPEC section 26).
        for s in self.library.values() {
            for k in s.stack_keys() {
                expected.entry(k).or_default().insert(s.id);
            }
        }
        let keys: BTreeSet<LevelKey> = expected.keys().chain(self.stacks.keys()).copied().collect();
        for key in keys {
            let want = expected.get(&key).cloned().unwrap_or_default();
            let stack = self.stacks.get(&key).cloned().unwrap_or_default();
            let have: BTreeSet<SongId> = stack.iter().copied().collect();
            if have.len() != stack.len() {
                problems.push(format!("stack {key} lists a song twice"));
            }
            if have != want {
                problems.push(format!(
                    "stack {key} does not hold exactly the songs of {key}"
                ));
            }
        }
        for s in self.library.values() {
            if !self.policy.categories.contains_key(&s.category) {
                problems.push(format!(
                    "song {} is in unknown category {}",
                    s.id, s.category
                ));
            }
        }
        for (at, h) in &self.log {
            for e in &h.entries {
                if let Some((id, _)) = e.song
                    && !self.library.contains_key(&id)
                {
                    problems.push(format!("{at}: log holds unknown song {id}"));
                }
            }
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_by_characters() {
        let info = StationInfo {
            call_letters: "ÄBCDEFGHIJ".into(),
            slogan: "x".repeat(30),
        }
        .clamped();
        assert_eq!(info.call_letters, "ÄBCDEFGH");
        assert_eq!(info.slogan.chars().count(), SLOGAN_MAX);
    }
}
