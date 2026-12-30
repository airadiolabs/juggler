//! Working across stations (SPEC section 33): copying songs, clocks and scheduled hours from one
//! station's state into another's. Pure: each function reads both states and returns the change
//! set for the target and a report.

use std::collections::{BTreeMap, BTreeSet};

use crate::clock::ClockPos;
use crate::ids::{LevelKey, SongId};
use crate::log::Placed;
use crate::report::RepeatPeriod;
use crate::station::StationState;
use crate::time::{Date, DateHour};
use crate::{Change, ChangeSet};

/// What to do when a song's ID is already taken in the target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Conflict {
    #[default]
    Skip,
    Overwrite,
    NextNumber,
}

/// What a copied song becomes in the other station: the Copy into column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyInto {
    pub id: SongId,
    pub cat: crate::ids::CatCode,
    pub level: u8,
    pub packet: Option<u16>,
}

impl CopyInto {
    /// The song as it is in its own station.
    pub fn of(s: &crate::library::Song) -> CopyInto {
        CopyInto {
            id: s.id,
            cat: s.category,
            level: s.level,
            packet: s.packet,
        }
    }
}

/// Copy songs from `src` into `dst` (Q-150). `into` puts them all in one category
/// and level.
pub fn copy_songs(
    src: &StationState,
    dst: &StationState,
    ids: &[SongId],
    into: Option<LevelKey>,
    conflict: Conflict,
    today: Date,
) -> (ChangeSet, Vec<String>) {
    let rows: Vec<(SongId, Option<CopyInto>)> = ids
        .iter()
        .map(|id| {
            let c = src.library.get(id).map(|s| {
                let mut c = CopyInto::of(s);
                if let Some(k) = into {
                    c.cat = k.cat;
                    c.level = k.level;
                }
                c
            });
            (*id, c)
        })
        .collect();
    copy_songs_into(src, dst, &rows, conflict, today)
}

/// Copy songs from `src` into `dst`, each with the ID, category, level and packet it takes
/// there; none keeps the song's own.
pub fn copy_songs_into(
    src: &StationState,
    dst: &StationState,
    rows: &[(SongId, Option<CopyInto>)],
    conflict: Conflict,
    today: Date,
) -> (ChangeSet, Vec<String>) {
    let mut cs = ChangeSet::default();
    let mut report = Vec::new();
    let mut taken: BTreeSet<SongId> = dst.library.keys().copied().collect();
    let mut next = dst
        .library
        .keys()
        .filter(|id| id.is_numeric())
        .filter_map(|id| id.as_str().parse::<u64>().ok())
        .max()
        .unwrap_or(0)
        + 1;
    let mut stacks: BTreeMap<LevelKey, Vec<SongId>> = BTreeMap::new();
    let mut on_top: BTreeMap<LevelKey, usize> = BTreeMap::new();
    let stack = |stacks: &mut BTreeMap<LevelKey, Vec<SongId>>, k: LevelKey| -> Vec<SongId> {
        stacks
            .remove(&k)
            .unwrap_or_else(|| dst.stacks.get(&k).cloned().unwrap_or_default())
    };
    for (id, into) in rows {
        let Some(orig) = src.library.get(id) else {
            report.push(format!("Not copied  {id:<8} not in the library"));
            continue;
        };
        let mut s = orig.clone();
        if let Some(c) = into {
            s.id = c.id;
            s.category = c.cat;
            s.level = c.level;
            s.packet = c.packet;
        }
        let want = s.id;
        let line = |what: &str, s: &crate::library::Song| {
            format!(
                "{what:<11} {:<8} {}{} {}",
                s.id.to_string(),
                s.category,
                s.level,
                s.title
            )
        };
        if !dst.policy.categories.contains_key(&s.category) {
            report.push(line(
                &format!("Not copied (no category {})", s.category),
                &s,
            ));
            continue;
        }
        let old = dst.library.get(&s.id).filter(|_| taken.contains(&s.id));
        if taken.contains(&s.id) {
            match conflict {
                Conflict::Skip => {
                    report.push(line("Not copied (ID taken)", &s));
                    continue;
                }
                Conflict::Overwrite => {}
                Conflict::NextNumber => {
                    let fresh = loop {
                        let c = SongId::new(&next.to_string()).ok();
                        next += 1;
                        if let Some(c) = c.filter(|c| !taken.contains(c)) {
                            break c;
                        }
                    };
                    s.id = fresh;
                }
            }
        }
        // What belongs to the source station stays there.
        s.notes.clear();
        s.themes.clear();
        s.future_moves.clear();
        s.alternate = None;
        s.history.clear();
        s.entered = None;
        if s.daypart_grid
            .is_some_and(|g| !dst.daypart_grids.contains_key(&g))
        {
            s.daypart_grid = None;
        }
        if let Some(p) = s.packet
            && dst
                .library
                .values()
                .any(|x| x.packet == Some(p) && x.key() != s.key() && x.id != s.id)
        {
            s.packet = None;
        }
        s.last_edited = Some(today);
        let replacing = old.filter(|_| conflict == Conflict::Overwrite && s.id == want);
        match replacing {
            Some(o) => {
                s.date_added = o.date_added;
                for k in o.stack_keys() {
                    let mut v = stack(&mut stacks, k);
                    v.retain(|x| *x != s.id);
                    stacks.insert(k, v);
                }
                let mut v = stack(&mut stacks, s.key());
                v.push(s.id);
                stacks.insert(s.key(), v);
                report.push(line("Overwritten", &s));
            }
            None => {
                s.date_added = Some(today);
                // A new song enters the top of its stack, in the order copied (Q-11).
                let n = on_top.entry(s.key()).or_insert(0);
                let mut v = stack(&mut stacks, s.key());
                v.insert((*n).min(v.len()), s.id);
                *n += 1;
                stacks.insert(s.key(), v);
                report.push(line("Song copied", &s));
            }
        }
        taken.insert(s.id);
        cs.push(Change::PutSong(Box::new(s)));
    }
    for (key, songs) in stacks {
        cs.push(Change::SetStack { key, songs });
    }
    (cs, report)
}

/// Copy clocks from `src` into `dst`, with the breaknotes they name that `dst` lacks.
pub fn copy_clocks(
    src: &StationState,
    dst: &StationState,
    codes: &[crate::ids::ClockCode],
    overwrite: bool,
) -> (ChangeSet, Vec<String>) {
    let mut cs = ChangeSet::default();
    let mut report = Vec::new();
    let mut notes_added = BTreeSet::new();
    for code in codes {
        let Some(c) = src.clocks.get(code) else {
            continue;
        };
        if dst.clocks.contains_key(code) && !overwrite {
            report.push(format!("Not copied  {code} {} (code taken)", c.name));
            continue;
        }
        let mut cats: BTreeSet<crate::ids::CatCode> = BTreeSet::new();
        for (i, p) in c.positions.iter().enumerate() {
            if let ClockPos::Music { cat, .. } = p {
                cats.insert(*cat);
            }
            if let Some((fc, ..)) = c.rules_at(i).fallback {
                cats.insert(fc);
            }
        }
        if let Some(missing) = cats.iter().find(|k| !dst.policy.categories.contains_key(k)) {
            report.push(format!(
                "Not copied  {code} {} (no category {missing})",
                c.name
            ));
            continue;
        }
        for p in &c.positions {
            if let ClockPos::Breaknote(n) = p
                && !dst.breaknotes.contains_key(n)
                && let Some(b) = src.breaknotes.get(n)
                && notes_added.insert(*n)
            {
                cs.push(Change::PutBreaknote(b.clone()));
                report.push(format!("Breaknote   #{n} {}", b.text));
            }
        }
        cs.push(Change::PutClock(c.clone()));
        report.push(format!("Clock copied {code} {}", c.name));
    }
    (cs, report)
}

/// How scheduled hours are copied (Q-151).
#[derive(Clone, Debug, Default)]
pub struct HourCopy {
    pub periods: Vec<RepeatPeriod>,
    /// Breaknotes too: the n-th replaces the n-th.
    pub events: bool,
    /// Copied songs move back in their stacks as if scheduled.
    pub update: bool,
    /// Songs of these source levels are not copied.
    pub exclude: BTreeSet<LevelKey>,
}

/// The periods a simulcast copies: each marked hour of each date, onto itself.
pub fn simulcast_periods(from: Date, to: Date, hours: &[[bool; 24]; 7]) -> Vec<RepeatPeriod> {
    let mut out = Vec::new();
    let mut d = from;
    while d <= to {
        for h in 0..24u8 {
            if hours[d.weekday().index()][h as usize] {
                let at = DateHour::new(d, h);
                out.push(RepeatPeriod {
                    from: at,
                    to: at,
                    target: at,
                });
            }
        }
        d = d.add_days(1);
    }
    out
}

/// Copy scheduled hours from `src` into `dst`: the target's changes and the
/// source songs the target lacks.
pub fn copy_hours(
    src: &StationState,
    dst: &StationState,
    c: &HourCopy,
) -> (ChangeSet, Vec<SongId>) {
    let mut log = BTreeMap::new();
    let mut stacks: BTreeMap<LevelKey, Vec<SongId>> = BTreeMap::new();
    let mut unmatched: Vec<SongId> = Vec::new();
    for p in &c.periods {
        let (mut from, mut to) = (p.from, p.target);
        while from <= p.to {
            let source = src.log.get(&from);
            let songs: Vec<SongId> = source
                .map(|h| {
                    h.entries
                        .iter()
                        .filter_map(|e| e.song.map(|s| s.0))
                        .filter(|id| {
                            !src.library
                                .get(id)
                                .is_some_and(|s| c.exclude.contains(&s.key()))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let notes: Vec<u32> = source
                .map(|h| {
                    h.entries
                        .iter()
                        .filter_map(|e| match e.pos {
                            ClockPos::Breaknote(n) => Some(n),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            let target = log
                .entry(to)
                .or_insert_with(|| dst.log.get(&to).cloned().or_else(|| dst.generate_hour(to)));
            if let Some(h) = target {
                let mut songs = songs.into_iter().filter(|id| {
                    let ok = dst.library.contains_key(id);
                    if !ok && !unmatched.contains(id) {
                        unmatched.push(*id);
                    }
                    ok
                });
                for e in h.entries.iter_mut() {
                    if !e.pos.is_music() || e.song.is_some() {
                        continue;
                    }
                    let Some(id) = songs.next() else { break };
                    e.song = Some((id, Placed::Manual));
                    e.dropped = None;
                    if c.update
                        && let Some(s) = dst.library.get(&id)
                    {
                        let stack = stacks.entry(s.key()).or_insert_with(|| {
                            dst.stacks.get(&s.key()).cloned().unwrap_or_default()
                        });
                        crate::stack::played(stack, &dst.library, id);
                    }
                }
                // Drain what did not fit, so unmatched ones later in the hour are still listed.
                for _ in songs {}
                if c.events {
                    let mut notes = notes.into_iter();
                    for e in h.entries.iter_mut() {
                        if let ClockPos::Breaknote(_) = e.pos {
                            match notes.next() {
                                Some(n) if dst.breaknotes.contains_key(&n) => {
                                    e.pos = ClockPos::Breaknote(n)
                                }
                                Some(_) => {}
                                None => break,
                            }
                        }
                    }
                }
            }
            from = from.next();
            to = to.next();
        }
    }
    let mut cs = ChangeSet::default();
    for (at, h) in log {
        if let Some(h) = h
            && dst.log.get(&at) != Some(&h)
        {
            cs.push(Change::PutHour { at, hour: h });
        }
    }
    for (key, songs) in stacks {
        cs.push(Change::SetStack { key, songs });
    }
    (cs, unmatched)
}

/// The unmatched IDs report.
pub fn unmatched_report(src: &StationState, dst: &StationState, ids: &[SongId]) -> Vec<String> {
    let mut out = vec![format!(
        "Unmatched IDs in {} {}",
        dst.info.call_letters, dst.info.slogan
    )];
    out.push("ID       Title                                  Artist".into());
    for id in ids {
        let (t, a) = src
            .library
            .get(id)
            .map(|s| (s.title.clone(), s.artist1.clone()))
            .unwrap_or_default();
        out.push(format!("{:<8} {:<38} {a}", id.to_string(), t));
    }
    out
}
