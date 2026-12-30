//! Song and artist notes (SPEC section 19): which print in an hour, rotation,
//! killing by count and date, the notes audit.

use std::collections::{BTreeMap, BTreeSet};

use crate::analysis::Range;
use crate::change::{Change, ChangeSet};
use crate::library::Song;
use crate::logformat::{LogFormats, Which};
use crate::station::StationState;
use crate::time::{Date, DateHour};

pub const SLOTS: usize = 5;
pub const TEXT_MAX: usize = 60;
pub const NOTES_MAX: u32 = 9999;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Status {
    /// The most rested of the song's (or artist's) rotating notes prints.
    #[default]
    Rotate,
    Always,
    Anniversary,
    Hold,
}

impl Status {
    pub const ALL: [Status; 4] = [
        Status::Rotate,
        Status::Always,
        Status::Anniversary,
        Status::Hold,
    ];
    pub fn code(self) -> &'static str {
        match self {
            Status::Rotate => "rotate",
            Status::Always => "always",
            Status::Anniversary => "anniversary",
            Status::Hold => "hold",
        }
    }
    pub fn parse(s: &str) -> Option<Status> {
        Status::ALL.into_iter().find(|x| x.code() == s)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Note {
    pub id: u32,
    pub text: String,
    pub start: Option<Date>,
    /// The first hour the note no longer prints; it is killed then.
    pub kill: Option<DateHour>,
    /// Prints left before the note is killed.
    pub kill_count: Option<u16>,
    pub anniversary: Option<Date>,
    pub status: Status,
    /// The last hour a filed log printed it (rotation).
    pub last_printed: Option<DateHour>,
}

/// The lowest free note number.
pub fn next_id(st: &StationState) -> Option<u32> {
    (1..=NOTES_MAX).find(|n| !st.notes.contains_key(n))
}

/// What printing has done so far in one print run.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Ledger {
    /// Note → (last hour printed in this run, prints in this run).
    printed: BTreeMap<u32, (DateHour, u16)>,
    killed: BTreeSet<u32>,
}

impl Ledger {
    fn last(&self, n: &Note) -> Option<DateHour> {
        self.printed.get(&n.id).map(|p| p.0).or(n.last_printed)
    }

    /// Is the note alive at this hour? Marks it killed if its date or count has run out.
    fn alive(&mut self, n: &Note, at: DateHour) -> bool {
        if self.killed.contains(&n.id) {
            return false;
        }
        let spent = n
            .kill_count
            .is_some_and(|k| k <= self.printed.get(&n.id).map_or(0, |p| p.1));
        if spent || n.kill.is_some_and(|k| k <= at) {
            self.killed.insert(n.id);
            return false;
        }
        true
    }

    fn print(&mut self, n: &Note, at: DateHour) {
        let e = self.printed.entry(n.id).or_insert((at, 0));
        e.0 = at;
        e.1 += 1;
        if n.kill_count.is_some_and(|k| e.1 >= k) {
            self.killed.insert(n.id);
        }
    }
}

/// The text of the notes in `ids` that print at `at`, in slot order, one rotating note at most
///. `before`/`after`: the anniversary window in days.
fn print_set(
    st: &StationState,
    ledger: &mut Ledger,
    ids: &[u32],
    at: DateHour,
    (before, after): (u8, u8),
) -> Vec<String> {
    let notes: Vec<&Note> = ids
        .iter()
        .filter_map(|i| st.notes.get(i))
        .filter(|n| n.status != Status::Hold && n.start.is_none_or(|s| s <= at.date))
        .collect();
    let notes: Vec<&Note> = notes.into_iter().filter(|n| ledger.alive(n, at)).collect();
    // The most rested rotating note: never printed first, then longest ago, then by number.
    let rotate = notes
        .iter()
        .filter(|n| n.status == Status::Rotate)
        .min_by_key(|n| (ledger.last(n), n.id))
        .map(|n| n.id);
    let mut out = Vec::new();
    for n in notes {
        let text = match n.status {
            Status::Always => Some(n.text.clone()),
            Status::Rotate if Some(n.id) == rotate => Some(n.text.clone()),
            Status::Anniversary => anniversary(n, at.date, before, after),
            _ => None,
        };
        if let Some(t) = text {
            ledger.print(n, at);
            out.push(t);
        }
    }
    out
}

/// The anniversary text when `d` is within the window around the note's month and day.
fn anniversary(n: &Note, d: Date, before: u8, after: u8) -> Option<String> {
    let a = n.anniversary?;
    if before == 0 && after == 0 {
        return None;
    }
    let (ay, am, ad) = a.ymd();
    let (y, _, _) = d.ymd();
    // This year's, last year's or next year's date, whichever window holds `d`.
    for yy in [y - 1, y, y + 1] {
        // February 29 falls on the 28th in other years.
        let Some(this) = Date::from_ymd(yy, am, ad).or_else(|| Date::from_ymd(yy, am, ad - 1))
        else {
            continue;
        };
        if d.0 >= this.0 - before as i32 && d.0 <= this.0 + after as i32 {
            return Some(format!(
                "{} {am}/{ad}/{:02} ({})",
                n.text,
                ay.rem_euclid(100),
                yy - ay
            ));
        }
    }
    None
}

/// The note lines for a song at an hour: its own, then its artists' as the format allows.
pub(crate) fn lines(
    st: &StationState,
    ledger: &mut Ledger,
    song: &Song,
    at: DateHour,
    artists: u8,
    window: (u8, u8),
) -> Vec<String> {
    let mut out = print_set(st, ledger, &song.notes, at, window);
    let names: Vec<&String> = match artists {
        0 => Vec::new(),
        1 => vec![&song.artist1],
        _ => std::iter::once(&song.artist1)
            .chain(song.artist2.as_ref())
            .collect(),
    };
    for a in names {
        if let Some(ids) = st.artist_notes.get(a) {
            out.extend(print_set(st, ledger, ids, at, window));
        }
    }
    out
}

/// Kill notes: off every song and artist, then deleted.
pub fn kill(st: &StationState, ids: &BTreeSet<u32>) -> ChangeSet {
    let mut cs = ChangeSet::default();
    if ids.is_empty() {
        return cs;
    }
    for s in st.library.values() {
        if s.notes.iter().any(|n| ids.contains(n)) {
            let mut s2 = s.clone();
            s2.notes.retain(|n| !ids.contains(n));
            cs.push(Change::PutSong(Box::new(s2)));
        }
    }
    for (artist, notes) in &st.artist_notes {
        if notes.iter().any(|n| ids.contains(n)) {
            cs.push(Change::SetArtistNotes {
                artist: artist.clone(),
                notes: notes.iter().copied().filter(|n| !ids.contains(n)).collect(),
            });
        }
    }
    for n in ids {
        cs.push(Change::DeleteNote(*n));
    }
    cs
}

/// The notes audit: kill notes with a kill date before today or a count of 0.
pub fn audit(st: &StationState, today: Date) -> ChangeSet {
    let ids: BTreeSet<u32> = st
        .notes
        .values()
        .filter(|n| n.kill.is_some_and(|k| k.date < today) || n.kill_count == Some(0))
        .map(|n| n.id)
        .collect();
    kill(st, &ids)
}

/// File a log (SPEC section 19): the text, and the changes printing makes to the notes, one
/// change set: stamps and counts for printed notes, kills for the spent ones.
pub fn print_log(
    st: &StationState,
    formats: &LogFormats,
    range: &Range,
    which: Which,
) -> (String, ChangeSet) {
    let mut ledger = Ledger::default();
    let text = crate::logformat::render_with(st, formats, range, which, true, &mut ledger);
    let mut cs = ChangeSet::default();
    if which == Which::Worksheet {
        return (text, cs);
    }
    for (id, (at, count)) in &ledger.printed {
        if ledger.killed.contains(id) {
            continue;
        }
        if let Some(n) = st.notes.get(id) {
            let mut n2 = n.clone();
            n2.last_printed = Some(*at);
            n2.kill_count = n.kill_count.map(|k| k.saturating_sub(*count));
            cs.push(Change::PutNote(Box::new(n2)));
        }
    }
    let killed = kill(st, &ledger.killed);
    cs.changes.extend(killed.changes);
    (text, cs)
}
