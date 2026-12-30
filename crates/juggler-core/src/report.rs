//! Read-only views of the station the screens show: the not-scheduled report, the scheduler's
//! summary dates, most-rested candidate order, and time display.

use crate::ids::{CatCode, LevelKey, SongId};
use crate::rules::context::{Abs, Slot, Timeline};
use crate::station::StationState;
use crate::time::{Date, DateHour};
use crate::{Change, ChangeSet};

/// Station setting keys and their defaults (SPEC section 5, station parameters).
pub mod setting {
    pub const DAYS_BACK: (&str, &str) = ("days_back", "28");
    pub const DAYS_AHEAD: (&str, &str) = ("days_ahead", "27");
    pub const SECONDS_UNDER: (&str, &str) = ("seconds_under", "30");
    pub const SECONDS_OVER: (&str, &str) = ("seconds_over", "30");
    pub const ADJUST_EXACT: (&str, &str) = ("adjust_exact_time", "no");
    pub const TIME_STYLE: (&str, &str) = ("time_style", "12h");
    pub const DATE_STYLE: (&str, &str) = ("date_style", "mdy");
    pub const SONG_ID_TYPE: (&str, &str) = ("song_id_type", "numeric");
    /// Packets numbered below this are diggable (Q-65).
    pub const DIGGABLE_LIMIT: (&str, &str) = ("diggable_limit", "2000");
    /// Clock pattern method, `normal` or `combined`.
    pub const PATTERN_METHOD: (&str, &str) = ("pattern_method", "normal");
    /// The address field's label.
    pub const ADDRESS_LABEL: (&str, &str) = ("address_label", "Address");
    /// The standard custom field order, 0 for all fields.
    pub const FIELD_ORDER: (&str, &str) = ("field_order", "0");
}

/// The research window's row and column labels: `research_row_1`…, `research_col_1`….
pub fn research_labels(st: &StationState) -> ([String; 4], [String; 4]) {
    let get = |k: String, d: String| st.settings.get(&k).cloned().unwrap_or(d);
    (
        std::array::from_fn(|i| {
            get(
                format!("research_row_{}", i + 1),
                format!("Research {}", i + 1),
            )
        }),
        std::array::from_fn(|i| {
            get(
                format!("research_col_{}", i + 1),
                format!("Score {}", i + 1),
            )
        }),
    )
}

/// Saved custom field order `n` (1–9): its name and field codes.
pub fn field_order(st: &StationState, n: u8) -> Option<(String, Vec<String>)> {
    let v = st.settings.get(&format!("field_order_{n}"))?;
    let (name, codes) = v.split_once('|')?;
    if name.is_empty() {
        return None;
    }
    Some((
        name.to_string(),
        codes
            .split(',')
            .filter(|c| !c.is_empty())
            .map(str::to_string)
            .collect(),
    ))
}

pub fn get_setting<'a>(st: &'a StationState, (key, default): (&str, &'a str)) -> &'a str {
    st.settings.get(key).map(String::as_str).unwrap_or(default)
}

pub fn days_setting(st: &StationState, s: (&str, &str)) -> i32 {
    get_setting(st, s)
        .parse()
        .unwrap_or_else(|_| s.1.parse().unwrap_or(0))
}

/// One cell of the not-scheduled report: blank fully scheduled, 1–9 that many empty
/// positions, `#` ten or more, `*` generated and entirely empty, `N` never generated.
pub fn not_scheduled_cell(st: &StationState, at: DateHour) -> char {
    let Some(h) = st.log.get(&at) else { return 'N' };
    let music: Vec<_> = h.entries.iter().filter(|e| e.pos.is_music()).collect();
    let empty = music.iter().filter(|e| e.song.is_none()).count();
    match empty {
        0 => ' ',
        n if n == music.len() => '*',
        n @ 1..=9 => (b'0' + n as u8) as char,
        _ => '#',
    }
}

/// The first date from `today` with an empty or ungenerated hour that has a clock, the last
/// date the station may schedule, and how many dates lie between them.
pub fn scheduler_summary(st: &StationState, today: Date) -> (Option<Date>, Date, i32) {
    let last = today.add_days(days_setting(st, setting::DAYS_AHEAD));
    let mut first = None;
    let mut d = today;
    while d <= last && first.is_none() {
        for h in 0..24 {
            let at = DateHour::new(d, h);
            let has_clock = st.assignment.get(d.weekday(), h).is_some() || st.log.contains_key(&at);
            if has_clock && matches!(not_scheduled_cell(st, at), 'N' | '*' | '#' | '1'..='9') {
                first = Some(d);
                break;
            }
        }
        d = d.add_days(1);
    }
    let available = first.map(|f| last.0 - f.0 + 1).unwrap_or(0);
    (first, last, available)
}

/// Candidates in most-rested order for a position: the largest gap to the song's
/// nearest play, looking backward and forward; the song played nearest the position comes
/// last. Q-31 default: never-played songs first; ties keep the given (stack) order.
pub fn most_rested(tl: &Timeline, slot: Slot, songs: &[SongId]) -> Vec<SongId> {
    let at = tl.time(slot).0;
    let gap = |id: &SongId| -> Option<Abs> {
        tl.plays_of(*id)
            .iter()
            .filter(|p| **p != slot)
            .map(|p| (tl.time(*p).0 - at).abs())
            .min()
    };
    let mut keyed: Vec<(usize, Option<Abs>, SongId)> = songs
        .iter()
        .enumerate()
        .map(|(i, id)| (i, gap(id), *id))
        .collect();
    keyed.sort_by(|a, b| match (a.1, b.1) {
        (None, None) => a.0.cmp(&b.0),
        (None, Some(_)) => std::cmp::Ordering::Less,
        (Some(_), None) => std::cmp::Ordering::Greater,
        (Some(x), Some(y)) => y.cmp(&x).then(a.0.cmp(&b.0)),
    });
    keyed.into_iter().map(|k| k.2).collect()
}

/// Every change that deleting a song makes: its positions in every stored schedule become
/// unscheduled, its history goes with them, and it leaves its stack and the snapshots.
pub fn delete_song(st: &StationState, id: SongId) -> ChangeSet {
    delete_songs(st, &[id].into_iter().collect())
}

/// [`delete_song`] for many songs at once, in one pass over the log.
pub fn delete_songs(st: &StationState, ids: &std::collections::BTreeSet<SongId>) -> ChangeSet {
    let mut cs = ChangeSet::default();
    let gone = |e: &crate::log::Entry| e.song.is_some_and(|s| ids.contains(&s.0));
    for (at, h) in &st.log {
        if h.entries.iter().any(gone) {
            let mut h2 = h.clone();
            for e in &mut h2.entries {
                if gone(e) {
                    e.song = None;
                    e.dropped = None;
                }
            }
            cs.push(Change::PutHour { at: *at, hour: h2 });
        }
    }
    for (key, stack) in &st.stacks {
        if stack.iter().any(|s| ids.contains(s)) {
            cs.push(Change::SetStack {
                key: *key,
                songs: stack.iter().copied().filter(|s| !ids.contains(s)).collect(),
            });
        }
    }
    for ((date, key), songs) in &st.snapshots {
        if songs.iter().any(|s| ids.contains(s)) {
            cs.push(Change::PutSnapshot {
                date: *date,
                key: *key,
                songs: songs.iter().copied().filter(|s| !ids.contains(s)).collect(),
                plays: st
                    .snapshot_plays
                    .get(&(*date, *key))
                    .map(|v| {
                        v.iter()
                            .copied()
                            .filter(|(s, _)| !ids.contains(s))
                            .collect()
                    })
                    .unwrap_or_default(),
            });
        }
    }
    for id in ids {
        cs.push(Change::DeleteSong(*id));
    }
    cs
}

/// Record category moves in a change set before it is committed (Q-138). Every
/// song put keeps the entry date and earlier assignments it has now; one whose category, level or
/// packet changes enters its new assignment `today`, and the old one, with its plays counted from
/// the log since it was entered, goes to the front of its history. A new song enters on its date
/// added.
pub fn track_moves(st: &StationState, mut cs: ChangeSet, today: Date) -> ChangeSet {
    use crate::library::{Assignment, HISTORY_MAX, Song};
    let clp = |s: &Song| (s.category, s.level, s.packet);
    // The song as it stands before each change, counting earlier puts in the same set.
    let mut now: std::collections::BTreeMap<SongId, Song> = std::collections::BTreeMap::new();
    let mut moved: Vec<(usize, Song)> = Vec::new();
    for (i, c) in cs.changes.iter_mut().enumerate() {
        let Change::PutSong(s) = c else {
            if let Change::DeleteSong(id) = c {
                now.remove(id);
            }
            continue;
        };
        let before = now.get(&s.id).or_else(|| st.library.get(&s.id)).cloned();
        match &before {
            None => {
                if s.entered.is_none() {
                    s.entered = Some(s.date_added.unwrap_or(today));
                }
            }
            Some(o) => {
                s.entered = o.entered.or(o.date_added);
                s.history = o.history.clone();
                if clp(o) != clp(s) {
                    moved.push((i, o.clone()));
                    s.entered = Some(today);
                }
            }
        }
        now.insert(s.id, (**s).clone());
    }
    if moved.is_empty() {
        return cs;
    }
    // One pass over the log for the plays of every moved song.
    let ids: std::collections::BTreeSet<SongId> = moved.iter().map(|(_, o)| o.id).collect();
    let mut dates: std::collections::BTreeMap<SongId, Vec<Date>> = Default::default();
    for (at, h) in &st.log {
        for e in &h.entries {
            if let Some((id, _)) = e.song
                && ids.contains(&id)
            {
                dates.entry(id).or_default().push(at.date);
            }
        }
    }
    for (i, o) in moved {
        let since = o.entered.or(o.date_added);
        let plays = dates
            .get(&o.id)
            .map(|v| v.iter().filter(|d| since.is_none_or(|s| **d >= s)).count())
            .unwrap_or(0) as u32;
        if let Change::PutSong(s) = &mut cs.changes[i] {
            s.history.insert(
                0,
                Assignment {
                    cat: o.category,
                    level: o.level,
                    packet: o.packet,
                    entered: since,
                    plays,
                },
            );
            s.history.truncate(HISTORY_MAX);
        }
    }
    cs
}

/// The unused numbers between the lowest and the highest numbers-only song ID, as ranges, then
/// everything above the highest.
pub fn available_ids(st: &StationState) -> Vec<String> {
    let mut used: Vec<u64> = st
        .library
        .keys()
        .filter(|id| id.is_numeric())
        .filter_map(|id| id.as_str().parse().ok())
        .collect();
    // IDs order as text; the report counts.
    used.sort_unstable();
    let Some(&max) = used.iter().max() else {
        return vec!["above 0".into()];
    };
    let mut out = Vec::new();
    let mut prev = None::<u64>;
    for &n in &used {
        if let Some(p) = prev
            && n > p + 1
        {
            out.push(if n == p + 2 {
                (p + 1).to_string()
            } else {
                format!("{}–{}", p + 1, n - 1)
            });
        }
        prev = Some(n);
    }
    out.push(format!("above {max}"));
    out
}

/// Every change that makes policy `to` a copy of policy `from`: search depth, proportions,
/// dayparted song handling, rule settings and priority lists. The name stays.
pub fn copy_policy(st: &StationState, from: u8, to: u8) -> ChangeSet {
    let mut cs = ChangeSet::default();
    if from == to {
        return cs;
    }
    let (src, dst) = (st.policy.set(from), st.policy.set(to));
    let keys: std::collections::BTreeSet<LevelKey> =
        src.depth.keys().chain(dst.depth.keys()).copied().collect();
    for key in keys {
        let depth = src.depth.get(&key).copied();
        if dst.depth.get(&key).copied() != depth {
            cs.push(Change::SetDepth {
                policy: to,
                key,
                depth,
            });
        }
    }
    let cats: std::collections::BTreeSet<CatCode> = st
        .policy
        .categories
        .keys()
        .chain(src.priorities.keys())
        .chain(dst.priorities.keys())
        .chain(src.proportions.keys())
        .chain(dst.proportions.keys())
        .copied()
        .collect();
    for cat in cats {
        let prop = src.proportions.get(&cat).copied();
        if dst.proportions.get(&cat).copied() != prop {
            cs.push(Change::SetProportion {
                policy: to,
                cat,
                prop,
            });
        }
        let handling = src.dayparted.get(&cat).copied().unwrap_or_default();
        if dst.dayparted.get(&cat).copied().unwrap_or_default() != handling {
            cs.push(Change::SetDayparted {
                policy: to,
                cat,
                handling,
            });
        }
        let list = src.priorities.get(&cat).cloned().unwrap_or_default();
        if dst.priorities.get(&cat).cloned().unwrap_or_default() != list {
            cs.push(Change::SetPriority {
                policy: to,
                cat,
                list,
            });
        }
    }
    if src.rules != dst.rules {
        cs.push(Change::SetRuleSettings {
            policy: to,
            rules: Box::new(src.rules.clone()),
        });
    }
    cs
}

/// Format seconds after midnight in the station's time style: 24-hour `13:05`, or 12-hour with
/// the classic M/A/N/P suffix (midnight, a.m., noon, p.m.) as in `1:05P`.
pub fn format_time(st: &StationState, secs: u32) -> String {
    let (h, m) = ((secs / 3600) % 24, (secs / 60) % 60);
    if get_setting(st, setting::TIME_STYLE) == "24h" {
        return format!("{h:02}:{m:02}");
    }
    let (h12, suffix) = match h {
        0 if m == 0 => (12, 'M'),
        0 => (12, 'A'),
        1..=11 => (h, 'A'),
        12 if m == 0 => (12, 'N'),
        12 => (12, 'P'),
        _ => (h - 12, 'P'),
    };
    format!("{h12}:{m:02}{suffix}")
}

pub fn format_date(st: &StationState, d: Date) -> String {
    let (y, m, day) = d.ymd();
    if get_setting(st, setting::DATE_STYLE) == "dmy" {
        format!("{day:02}/{m:02}/{y:04}")
    } else {
        format!("{m:02}/{day:02}/{y:04}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twelve_hour_suffixes() {
        let mut st = StationState::default();
        assert_eq!(format_time(&st, 0), "12:00M");
        assert_eq!(format_time(&st, 65 * 60), "1:05A");
        assert_eq!(format_time(&st, 12 * 3600), "12:00N");
        assert_eq!(format_time(&st, 13 * 3600 + 5 * 60), "1:05P");
        st.settings.insert("time_style".into(), "24h".into());
        assert_eq!(format_time(&st, 13 * 3600 + 5 * 60), "13:05");
    }
}

/// One Repeat period: the source hours from `from` through `to`, copied starting at
/// `target`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RepeatPeriod {
    pub from: DateHour,
    pub to: DateHour,
    pub target: DateHour,
}

/// Repeat hours (SPEC section 16; Q-86): each source hour's songs, in order, go into the
/// target hour's first empty music positions, with no rules tested. A target hour is
/// generated from its clock when needed. With `update_stacks`, each copied song moves back in
/// its stack as a hand placement does (Q-12, Q-66).
pub fn repeat_hours(st: &StationState, periods: &[RepeatPeriod], update_stacks: bool) -> ChangeSet {
    // The same station is both source and target (SPEC section 33).
    crate::transfer::copy_hours(
        st,
        st,
        &crate::transfer::HourCopy {
            periods: periods.to_vec(),
            events: false,
            update: update_stacks,
            exclude: Default::default(),
        },
    )
    .0
}

/// Give a song an alternate assignment, change it, or take it away (SPEC section 26): the
/// changes to the song and to the stacks. It goes to the bottom of its alternate's stack.
pub fn set_alternate(
    st: &StationState,
    id: SongId,
    alt: Option<crate::library::Alternate>,
    today: Date,
) -> Result<ChangeSet, String> {
    let song = st.library.get(&id).ok_or(format!("No song {id}"))?;
    if let Some(a) = alt {
        if !st.policy.categories.contains_key(&a.cat) {
            return Err(format!("No category {}", a.cat));
        }
        if !(1..=3).contains(&a.level) {
            return Err("The alternate level is 1–3".into());
        }
        if a.key() == song.key() {
            return Err("The alternate is the song's own category and level".into());
        }
        if !st.daypart_grids.contains_key(&a.grid) {
            return Err(format!("No daypart grid {}", a.grid));
        }
        // Q-125: no packets with alternates.
        if song.packet.is_some() {
            return Err("A packeted song cannot take an alternate".into());
        }
    }
    let mut cs = ChangeSet::default();
    let old = song.alternate.map(|a| a.key());
    let new = alt.map(|a| a.key());
    if old != new {
        if let Some(k) = old {
            let songs = st.stacks.get(&k).cloned().unwrap_or_default();
            cs.push(Change::SetStack {
                key: k,
                songs: songs.into_iter().filter(|s| *s != id).collect(),
            });
        }
        if let Some(k) = new {
            let mut songs: Vec<SongId> = st
                .stacks
                .get(&k)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|s| *s != id)
                .collect();
            songs.push(id);
            cs.push(Change::SetStack { key: k, songs });
        }
    }
    let mut s2 = song.clone();
    s2.alternate = alt;
    s2.last_edited = Some(today);
    cs.changes.insert(0, Change::PutSong(Box::new(s2)));
    Ok(cs)
}
