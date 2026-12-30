//! What opening a station does on the first use of a day (SPEC section 24).

use crate::change::{Change, ChangeSet};
use crate::station::StationState;
use crate::time::{Date, DateHour};

/// The station setting holding the date it was last used.
pub const LAST_USED: &str = "last_used";
/// More days than this since the last use, and startup asks before rolling.
pub const GAP_DAYS: i32 = 8;

pub fn last_used(st: &StationState) -> Option<Date> {
    st.settings.get(LAST_USED).and_then(|d| Date::parse(d))
}

/// The warning startup shows before rolling, if any.
pub fn gap_warning(st: &StationState, today: Date) -> Option<String> {
    let last = last_used(st)?;
    let days = today.0 as i64 - last.0 as i64;
    if days > GAP_DAYS as i64 {
        Some(format!(
            "This station was last used {last}, {days} days ago. Check that today's date ({today}) is right: \
             schedules older than the log window will be removed. F2 goes on, Esc goes back"
        ))
    } else if days < 0 {
        Some(format!(
            "This station was last used {last}, after today ({today}). Check the computer's date. \
             F2 goes on, Esc goes back"
        ))
    } else {
        None
    }
}

/// The first open of a day: roll the log window, make the future moves that are due, and record
/// today (Q-118). Empty when the station was already used today. Also how many songs moved.
pub fn startup(st: &StationState, today: Date) -> (ChangeSet, usize) {
    let mut cs = ChangeSet::default();
    if last_used(st) == Some(today) {
        return (cs, 0);
    }
    let back = crate::report::days_setting(st, crate::report::setting::DAYS_BACK);
    let first = today.add_days(-back);
    for at in st.log.range(..DateHour::new(first, 0)).map(|(at, _)| *at) {
        cs.push(Change::RemoveHour(at));
    }
    for slot in st
        .audits
        .range(..(DateHour::new(first, 0), 0))
        .map(|(s, _)| *s)
    {
        cs.push(Change::RemoveAudit(slot));
    }
    for &(date, key) in st.snapshots.keys().filter(|(d, _)| *d < first) {
        cs.push(Change::RemoveSnapshot { date, key });
    }
    for &(cat, date) in st.kick_records.iter().filter(|(_, d)| *d < first) {
        cs.push(Change::ClearKickRecord { cat, date });
    }
    for &(key, date) in st.shuffle_records.iter().filter(|(_, d)| *d < first) {
        cs.push(Change::ClearShuffleRecord { key, date });
    }
    // Future moves against the station as it will be after the roll.
    let mut rolled = st.clone();
    rolled.apply(&cs);
    let moved = future_moves(&rolled, today, &mut cs);
    cs.push(Change::PutSetting {
        key: LAST_USED.into(),
        value: today.to_string(),
    });
    (cs, moved)
}

/// Make every future move that is due (Q-120): its date on or before the first date not
/// yet fully scheduled, or its plays, counted in the log since it became the next move, used up.
/// The song goes to the bottom of its new stack. Returns how many songs moved.
pub fn future_moves(st: &StationState, today: Date, cs: &mut ChangeSet) -> usize {
    use std::collections::BTreeMap;
    let (first, last, _) = crate::report::scheduler_summary(st, today);
    let horizon = first.unwrap_or(last.add_days(1));
    let movers: Vec<&crate::library::Song> = st
        .library
        .values()
        .filter(|s| !s.future_moves.is_empty())
        .collect();
    if movers.is_empty() {
        return 0;
    }
    // Each mover's plays by date.
    let mut plays: BTreeMap<crate::ids::SongId, Vec<Date>> = BTreeMap::new();
    for s in &movers {
        plays.insert(s.id, Vec::new());
    }
    for (at, h) in &st.log {
        for e in &h.entries {
            if let Some((id, _)) = e.song
                && let Some(v) = plays.get_mut(&id)
            {
                v.push(at.date);
            }
        }
    }
    let mut stacks: BTreeMap<crate::ids::LevelKey, Vec<crate::ids::SongId>> = BTreeMap::new();
    let mut moved = 0;
    for s in movers {
        let mut song = s.clone();
        let mut any = false;
        while let Some(m) = song.future_moves.first() {
            let by_date = m.date.is_some_and(|d| d <= horizon);
            let by_plays = m.plays.is_some_and(|n| {
                plays[&song.id].iter().filter(|d| **d >= m.since).count() >= n as usize
            });
            if !by_date && !by_plays {
                break;
            }
            let m = song.future_moves.remove(0);
            let from = song.key();
            song.category = m.cat;
            song.level = m.level;
            song.packet = m.packet;
            song.drop_alternate_if_own();
            if let Some(next) = song.future_moves.first_mut() {
                next.since = today;
            }
            if from != song.key() {
                let old = stacks
                    .entry(from)
                    .or_insert_with(|| st.stacks.get(&from).cloned().unwrap_or_default());
                old.retain(|x| *x != song.id);
                let new = stacks
                    .entry(song.key())
                    .or_insert_with(|| st.stacks.get(&song.key()).cloned().unwrap_or_default());
                new.retain(|x| *x != song.id);
                new.push(song.id);
            }
            any = true;
        }
        if any {
            song.last_edited = Some(today);
            cs.push(Change::PutSong(Box::new(song)));
            moved += 1;
        }
    }
    for (key, songs) in stacks {
        cs.push(Change::SetStack { key, songs });
    }
    moved
}
