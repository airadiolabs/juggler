//! As-run reconciliation (SPEC section 18, Q-96): what aired replaces what was scheduled, hour
//! by hour, as one change set.

use std::collections::{BTreeMap, BTreeSet};

use crate::change::{Change, ChangeSet};
use crate::clock::{ClockPos, PosRules};
use crate::ids::{LevelKey, SongId};
use crate::log::{Entry, Placed};
use crate::station::StationState;
use crate::time::{Date, DateHour};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SongRef {
    Id(String),
    /// The automation ID.
    Address(String),
}

/// One song that aired.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Play {
    pub date: Date,
    /// Seconds after midnight.
    pub secs: u32,
    pub song: SongRef,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Summary {
    pub hours: usize,
    /// Positions now holding a different song.
    pub placed: usize,
    /// Positions added for extra songs.
    pub added: usize,
    /// Music positions deleted because nothing aired in them.
    pub removed: usize,
    pub unchanged: usize,
}

/// `HH:MM` or `HH:MM:SS`, as seconds after midnight.
pub fn parse_time(s: &str) -> Option<u32> {
    let p: Vec<&str> = s.trim().split(':').collect();
    let n = |x: &str| x.parse::<u32>().ok();
    let (h, m, sec) = match p.as_slice() {
        [h, m] => (n(h)?, n(m)?, 0),
        [h, m, s] => (n(h)?, n(m)?, n(s)?),
        _ => return None,
    };
    (h < 24 && m < 60 && sec < 60).then_some(h * 3600 + m * 60 + sec)
}

/// Plays from CSV with a header naming `date`, `time` and `id` and/or `address`.
pub fn parse_csv(text: &str) -> Result<Vec<Play>, Vec<String>> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let Some(head) = lines.next() else {
        return Ok(Vec::new());
    };
    let cols: Vec<String> = head.split(',').map(|c| c.trim().to_lowercase()).collect();
    let col = |name: &str| cols.iter().position(|c| c == name);
    let (Some(dc), Some(tc)) = (col("date"), col("time")) else {
        return Err(vec!["the header needs date and time columns".into()]);
    };
    let (ic, ac) = (col("id"), col("address"));
    if ic.is_none() && ac.is_none() {
        return Err(vec!["the header needs an id or address column".into()]);
    }
    let mut out = Vec::new();
    let mut errs = Vec::new();
    for (n, line) in lines.enumerate() {
        let f: Vec<&str> = line.split(',').map(str::trim).collect();
        let get = |i: Option<usize>| i.and_then(|i| f.get(i).copied()).unwrap_or("");
        match play(get(Some(dc)), get(Some(tc)), get(ic), get(ac)) {
            Ok(p) => out.push(p),
            Err(e) => errs.push(format!("line {}: {e}", n + 2)),
        }
    }
    if errs.is_empty() { Ok(out) } else { Err(errs) }
}

/// One play from its fields.
pub fn play(date: &str, time: &str, id: &str, address: &str) -> Result<Play, String> {
    let date = Date::parse(date.trim()).ok_or(format!("date `{date}` is not YYYY-MM-DD"))?;
    let secs = parse_time(time).ok_or(format!("time `{time}` is not HH:MM or HH:MM:SS"))?;
    let song = match (id.trim(), address.trim()) {
        ("", "") => return Err("an id or an address is needed".into()),
        ("", a) => SongRef::Address(a.into()),
        (i, _) => SongRef::Id(i.into()),
    };
    Ok(Play { date, secs, song })
}

/// Reconcile the log with what aired. Every problem refuses the whole batch.
pub fn reconcile(st: &StationState, plays: &[Play]) -> Result<(ChangeSet, Summary), Vec<String>> {
    let by_address: BTreeMap<&str, SongId> = st
        .library
        .values()
        .filter_map(|s| s.address.as_deref().map(|a| (a, s.id)))
        .collect();
    let mut errs: Vec<String> = Vec::new();
    let mut hours: BTreeMap<DateHour, Vec<(u32, usize, SongId)>> = BTreeMap::new();
    for (i, p) in plays.iter().enumerate() {
        let at = DateHour::new(p.date, (p.secs / 3600) as u8);
        let id = match &p.song {
            SongRef::Id(s) => SongId::new(s).ok().filter(|i| st.library.contains_key(i)),
            SongRef::Address(a) => by_address.get(a.as_str()).copied(),
        };
        let what = match &p.song {
            SongRef::Id(s) => format!("song {s}"),
            SongRef::Address(a) => format!("address {a}"),
        };
        let mut bad = false;
        if id.is_none() {
            errs.push(format!("play {}: no {what} in the library", i + 1));
            bad = true;
        }
        if !st.log.contains_key(&at) {
            let e = format!("{} hour {}: never generated", at.date, at.hour);
            if !errs.contains(&e) {
                errs.push(e);
            }
            bad = true;
        }
        if let (Some(id), false) = (id, bad) {
            hours.entry(at).or_default().push((p.secs, i, id));
        }
    }
    if !errs.is_empty() {
        return Err(errs);
    }
    let mut cs = ChangeSet::default();
    let mut sum = Summary::default();
    let mut stacks: BTreeMap<LevelKey, Vec<SongId>> = BTreeMap::new();
    let mut played: Vec<SongId> = Vec::new();
    for (at, mut aired) in hours {
        aired.sort();
        sum.hours += 1;
        let old = &st.log[&at];
        let mut h = old.clone();
        let mut entries: Vec<Entry> = Vec::with_capacity(old.entries.len());
        let mut k = 0;
        let mut last_music: Option<usize> = None;
        for e in &old.entries {
            if !e.pos.is_music() {
                entries.push(*e);
                continue;
            }
            let Some(&(_, _, id)) = aired.get(k) else {
                sum.removed += 1;
                continue;
            };
            k += 1;
            let mut e = *e;
            if e.song.map(|s| s.0) == Some(id) {
                sum.unchanged += 1;
            } else {
                e.song = Some((id, Placed::Reconciled));
                e.dropped = None;
                sum.placed += 1;
                played.push(id);
            }
            entries.push(e);
            last_music = Some(entries.len() - 1);
        }
        // Extra songs after the last music position.
        let insert_at = last_music.map(|i| i + 1).unwrap_or(entries.len());
        for (n, &(_, _, id)) in aired[k..].iter().enumerate() {
            let s = &st.library[&id];
            entries.insert(
                insert_at + n,
                Entry {
                    pos: ClockPos::Music {
                        cat: s.category,
                        level: Some(s.level),
                    },
                    rules: PosRules::default(),
                    song: Some((id, Placed::Reconciled)),
                    dropped: None,
                },
            );
            sum.added += 1;
            played.push(id);
        }
        if entries == old.entries {
            continue;
        }
        // Audit records go from the first position that changed (indexes shift after it).
        let first = entries
            .iter()
            .zip(&old.entries)
            .position(|(a, b)| a != b)
            .unwrap_or(entries.len().min(old.entries.len()));
        let same_shape = entries.len() == old.entries.len();
        for (i, was) in old.entries.iter().enumerate().skip(first) {
            let slot = (at, i as u8);
            let changed = !same_shape || entries[i] != *was;
            if changed && st.audits.contains_key(&slot) {
                cs.push(Change::RemoveAudit(slot));
            }
        }
        h.entries = entries;
        cs.push(Change::PutHour { at, hour: h });
    }
    // Aired songs move in their stacks as played; removed songs stay (Q-12).
    for id in played {
        let key = st.library[&id].key();
        let stack = stacks
            .entry(key)
            .or_insert_with(|| st.stacks.get(&key).cloned().unwrap_or_default());
        crate::stack::played(stack, &st.library, id);
    }
    let touched: BTreeSet<LevelKey> = stacks.keys().copied().collect();
    for key in touched {
        let songs = stacks.remove(&key).unwrap_or_default();
        if st.stacks.get(&key) != Some(&songs) {
            cs.push(Change::SetStack { key, songs });
        }
    }
    Ok((cs, sum))
}
