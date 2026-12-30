//! The manual scheduler (SPEC section 8): one date, all 24 hours in one list, edited by keyboard.
//!
//! Loading a day keeps a copy as the original; O, Alt-O and Ctrl-O return a position, an hour
//! or the day to it, and F2 saves and makes the current state the new original.
//! Edits change the working log at once; a hand-placed song goes to the bottom of its stack,
//! a removed song stays where it is, and moves and swaps do not touch stacks (Q-12).

use std::collections::{BTreeMap, BTreeSet};

use juggler_core::clock::ClockPos;
use juggler_core::engine::{test_song, test_songs};
use juggler_core::library::Song;
use juggler_core::log::{Entry, GeneratedHour, Placed};
use juggler_core::report::{format_time, most_rested};
use juggler_core::rules::context::{Dir, Neighbour, Timeline, hour_start};
use juggler_core::rules::{Cx, RuleId, RuleRef, Slot, policy_number};
use juggler_core::{
    CatCode, Change, ChangeSet, Date, DateHour, LevelKey, Runtime, SongId, StationState,
};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, JobId, JobUpdate, Nav, Rect, Screen};
use crate::screens::manualtools::{self, MsParams};
use crate::screens::report::{FILE_AS, Report, file_job, file_prompt, filed};
use crate::screens::{centered, history, library};
use crate::theme::{Role, Style};
use crate::widgets::{
    BODY, BRIGHT, CURSOR, DIM, HEADER, LABEL, ListState, PANEL, PANEL_BRIGHT, WARN, dialog,
    draw_list, fit,
};
use juggler_core::find::{self, Graph, QChar, QValue};

pub fn open_today(cx: &mut Ctx) -> Nav {
    let today = cx.env.today;
    Nav::Push(open(cx, today))
}

/// The manual scheduler on `date`, on its first position that broke a rule or is empty.
pub fn open_at_violation(cx: &mut Ctx, date: Date) -> Box<dyn Screen> {
    let st = cx.snapshot();
    let mut m = Manual::new(&st, date);
    m.list.cursor = 0;
    m.jump(&st, Action::NextViolation);
    Box::new(m)
}

pub fn open(cx: &mut Ctx, date: Date) -> Box<dyn Screen> {
    Box::new(Manual::new(cx.st(), date))
}

/// Days of log around the date that rules look at while editing.
const BEFORE: i32 = 60;
const AFTER: i32 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Music,
    All,
    Breaknotes,
}

/// What the schedule list is showing (SPEC section 17).
#[derive(Debug)]
enum Mode {
    List,
    /// Four hours side by side; `first` is the left column's hour, `fmt` the format 1–8.
    FourHour {
        first: u8,
        fmt: u8,
    },
    /// Another date, read only, beside the schedule.
    Split(Split),
    /// The New ID column; what has been typed so far.
    Reconcile {
        input: String,
    },
}

#[derive(Debug)]
struct Split {
    date: Date,
    list: ListState,
    pan: usize,
    view: View,
    cols: u8,
    /// The date and hour being typed in the upper right; F2 or Enter loads it.
    typing: Option<String>,
    /// A schedule has been loaded into the right side.
    loaded: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Hour(DateHour),
    Entry(Slot),
    NoClock(DateHour),
}

#[derive(Debug)]
struct Cands {
    slot: Slot,
    title: String,
    songs: Vec<SongId>,
    /// Per song: (unbreakable failures, breakable failures)
    fails: Vec<(usize, usize)>,
    hidden: BTreeSet<SongId>,
    list: ListState,
    saved: GeneratedHour,
}

impl Cands {
    fn visible(&self) -> Vec<usize> {
        (0..self.songs.len())
            .filter(|i| !self.hidden.contains(&self.songs[*i]))
            .collect()
    }
    fn current(&self) -> Option<SongId> {
        self.visible().get(self.list.cursor).map(|i| self.songs[*i])
    }
}

pub struct Manual {
    date: Date,
    original: BTreeMap<DateHour, GeneratedHour>,
    orig_stacks: BTreeMap<LevelKey, Vec<SongId>>,
    stacks: BTreeMap<LevelKey, Vec<SongId>>,
    tl: Timeline,
    view: View,
    cols: u8,
    list: ListState,
    testbar: bool,
    bar: Vec<(String, bool)>,
    swap_from: Option<Slot>,
    carrying: Option<Slot>,
    cands: Option<Cands>,
    dirty: bool,
    mode: Mode,
    /// Parameters in use: saved, or changed for this visit (SPEC section 30).
    params: MsParams,
    /// The other data column: the column set while a graph shows, and back (G).
    alt_cols: u8,
    /// The scale of the graph showing.
    scale: find::Scale,
    /// D: every song of non-diggable packets in candidate windows.
    dig: bool,
    /// The characteristic the Q filter is asking a value for.
    q: Option<QChar>,
    job: Option<JobId>,
}

impl std::fmt::Debug for Manual {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let day: Vec<_> = self
            .tl
            .log
            .range(DateHour::new(self.date, 0)..=DateHour::new(self.date, 23))
            .collect();
        write!(
            f,
            "Manual({}, {:?}, {}, {:?}, {:?}, {:?})",
            self.date, self.view, self.cols, self.list.cursor, day, self.stacks
        )
    }
}

const GO_TO: u32 = 1;
const OTHER: u32 = 2;
const FIND: u32 = 3;
const DELETE_POS: u32 = 4;
const BREAKNOTE: u32 = 5;
const LEAVE: u32 = 6;
const THEME_PICK: u32 = 8;
const Q_CHAR: u32 = 9;
const Q_VALUE: u32 = 10;
const Q_TIMES: u32 = 11;
const FIND_OPTS: u32 = 12;
const EMERGENCY: u32 = 13;

/// F5's find commands for a music position: label and the action it runs.
const FIND_OPTIONS: [(&str, Action); 8] = [
    ("K  Most rested songs of the level", Action::Rested),
    ("N  The level's stack order", Action::StackOrder),
    ("S  Another category and level", Action::OtherLevel),
    ("C  Criteria", Action::Find),
    ("Q  Filter on a characteristic", Action::QFilter),
    ("Alt-G  A saved browse list", Action::GetList),
    ("T  Theme songs", Action::ThemeSongs),
    ("2  Twofer songs", Action::TwoferSongs),
];

/// The lines of one day's list: an hour marker, then the entries the view shows.
fn day_lines(log: &BTreeMap<DateHour, GeneratedHour>, date: Date, view: View) -> Vec<Line> {
    let mut out = Vec::new();
    for h in 0..24 {
        let at = DateHour::new(date, h);
        match log.get(&at) {
            None => out.push(Line::NoClock(at)),
            Some(hour) => {
                out.push(Line::Hour(at));
                for (i, e) in hour.entries.iter().enumerate() {
                    let show = matches!(
                        (view, e.pos),
                        (View::All, _)
                            | (View::Music, ClockPos::Music { .. })
                            | (View::Music, ClockPos::Theme(_))
                            | (View::Music, ClockPos::Twofer)
                            | (View::Breaknotes, ClockPos::Breaknote(_))
                    );
                    if show {
                        out.push(Line::Entry((at, i as u8)));
                    }
                }
            }
        }
    }
    out
}

/// Move among hour markers: previous, next, or this hour's top.
fn jump_in(lines: &[Line], here: usize, a: Action) -> usize {
    let hour_rows: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| matches!(l, Line::Hour(_) | Line::NoClock(_)))
        .map(|(i, _)| i)
        .collect();
    let current_top = hour_rows.iter().copied().rfind(|i| *i <= here).unwrap_or(0);
    match a {
        Action::PrevHour => hour_rows
            .iter()
            .copied()
            .rfind(|i| *i < current_top)
            .unwrap_or(0),
        Action::NextHour => hour_rows
            .iter()
            .copied()
            .find(|i| *i > here)
            .unwrap_or(here),
        Action::HourTop => current_top,
        _ => here,
    }
}

impl Manual {
    fn new(st: &StationState, date: Date) -> Manual {
        let mut tl = Timeline::around(st, date.add_days(-BEFORE), date.add_days(AFTER));
        // An hour is generated the first time it is opened for editing; it is kept
        // only if the day is saved.
        for h in 0..24 {
            let at = DateHour::new(date, h);
            if tl.log.contains_key(&at) {
                continue;
            }
            // The clock the grids give the hour, with its position rules (Q-83) and daylight
            // saving (Q-108).
            if let Some(hour) = st.generate_hour(at) {
                tl.generate(st, at, hour);
            }
        }
        let original = tl
            .log
            .range(DateHour::new(date, 0)..=DateHour::new(date, 23))
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        let params = MsParams::load(st);
        let cols = params.cols();
        let mut m = Manual {
            date,
            original,
            orig_stacks: st.stacks.clone(),
            stacks: st.stacks.clone(),
            tl,
            view: [View::Music, View::All, View::Breaknotes][params.content().min(2)],
            cols,
            list: ListState::default(),
            testbar: false,
            bar: Vec::new(),
            swap_from: None,
            carrying: None,
            cands: None,
            dirty: false,
            mode: Mode::List,
            alt_cols: if cols > 10 {
                params.cols().min(4)
            } else {
                10 + params.graph()
            },
            scale: find::Scale::default(),
            dig: params.packets(),
            q: None,
            job: None,
            params,
        };
        if m.cols < 10 && m.alt_cols < 10 {
            m.alt_cols = 10 + m.params.graph();
        }
        if m.cols > 10 && m.alt_cols > 10 {
            m.alt_cols = 1;
        }
        m.rescale(st);
        m.list.cursor = m
            .lines(st)
            .iter()
            .position(|l| matches!(l, Line::Entry(_)))
            .unwrap_or(0);
        m
    }

    fn lines(&self, _st: &StationState) -> Vec<Line> {
        day_lines(&self.tl.log, self.date, self.view)
    }

    fn cursor_line(&self, st: &StationState) -> Option<Line> {
        self.lines(st).get(self.list.cursor).copied()
    }

    fn cursor_slot(&self, st: &StationState) -> Option<Slot> {
        match self.cursor_line(st)? {
            Line::Entry(s) => Some(s),
            _ => None,
        }
    }

    fn cursor_hour(&self, st: &StationState) -> DateHour {
        match self.cursor_line(st) {
            Some(Line::Entry((at, _)) | Line::Hour(at) | Line::NoClock(at)) => at,
            None => DateHour::new(self.date, 0),
        }
    }

    fn entry(&self, slot: Slot) -> Option<Entry> {
        self.tl
            .log
            .get(&slot.0)?
            .entries
            .get(slot.1 as usize)
            .copied()
    }

    fn set_hour(&mut self, st: &StationState, at: DateHour, h: GeneratedHour) {
        self.tl.replace_hour(st, at, Some(h));
        self.dirty = true;
    }

    fn move_to_slot(&mut self, st: &StationState, slot: Slot) {
        if let Some(i) = self.lines(st).iter().position(|l| *l == Line::Entry(slot)) {
            self.list.cursor = i;
        }
    }

    /// The category and level a music position asks for.
    fn request(&self, slot: Slot) -> Option<LevelKey> {
        let ClockPos::Music { cat, level } = self.entry(slot)?.pos else {
            return None;
        };
        // Q-06: a blank level means level 1.
        Some(LevelKey::new(cat, level.unwrap_or(1)))
    }

    /// Run `f` with `slot` emptied in the working log, then put it back.
    fn with_empty<R>(
        &mut self,
        st: &StationState,
        slot: Slot,
        f: impl FnOnce(&Timeline) -> R,
    ) -> R {
        let saved = self.tl.log.get(&slot.0).cloned();
        if let Some(mut h) = saved.clone() {
            h.entries[slot.1 as usize].song = None;
            self.tl.replace_hour(st, slot.0, Some(h));
        }
        let r = f(&self.tl);
        if let Some(h) = saved {
            self.tl.replace_hour(st, slot.0, Some(h));
        }
        r
    }

    // -------------------------------------------------------------- test bar

    fn refresh_bar(&mut self, st: &StationState) {
        self.bar.clear();
        if !self.testbar && self.cands.is_none() {
            return;
        }
        let (slot, song) = match &self.cands {
            Some(c) => (c.slot, c.current()),
            None => match self.cursor_slot(st) {
                Some(s) => (s, self.entry(s).and_then(|e| e.song.map(|x| x.0))),
                None => return,
            },
        };
        let Some(song) = song.and_then(|id| st.library.get(&id)) else {
            self.bar.push(("No song to test here".into(), false));
            return;
        };
        let cat = match self.entry(slot).map(|e| e.pos) {
            Some(ClockPos::Music { cat, .. }) => cat,
            _ => song.category,
        };
        self.bar = self.with_empty(st, slot, |tl| test_bar(st, tl, slot, cat, song));
    }

    // -------------------------------------------------------------- candidates

    fn open_cands(
        &mut self,
        st: &StationState,
        slot: Slot,
        key: LevelKey,
        title: String,
        songs: Vec<SongId>,
        rested: bool,
    ) {
        self.open_cands_trim(st, slot, key, title, songs, rested, false);
    }

    /// [`Self::open_cands`]; `trim` shows only the most rested song of each non-diggable packet,
    /// unless D or the parameters say otherwise.
    #[allow(clippy::too_many_arguments)]
    fn open_cands_trim(
        &mut self,
        st: &StationState,
        slot: Slot,
        key: LevelKey,
        title: String,
        songs: Vec<SongId>,
        rested: bool,
        trim: bool,
    ) {
        let trim = trim && !self.dig;
        let cat = match self.entry(slot).map(|e| e.pos) {
            Some(ClockPos::Music { cat, .. }) => cat,
            _ => key.cat,
        };
        let (songs, fails) = self.with_empty(st, slot, |tl| {
            let songs = if rested {
                most_rested(tl, slot, &songs)
            } else {
                songs
            };
            let songs = if trim {
                let limit = juggler_core::report::get_setting(
                    st,
                    juggler_core::report::setting::DIGGABLE_LIMIT,
                )
                .parse()
                .unwrap_or(juggler_core::stack::DIGGABLE_LIMIT);
                find::trim_packets(st, &songs, limit)
            } else {
                songs
            };
            // One rule context for the whole list: what the position's rules share is worked
            // out once.
            let known: Vec<&juggler_core::library::Song> =
                songs.iter().filter_map(|id| st.library.get(id)).collect();
            let mut tested = test_songs(st, tl, slot, cat, known.iter().copied()).into_iter();
            let fails = songs
                .iter()
                .map(|id| {
                    let f = if st.library.contains_key(id) {
                        tested.next().unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    (
                        f.iter().filter(|x| x.1).count(),
                        f.iter().filter(|x| !x.1).count(),
                    )
                })
                .collect();
            (songs, fails)
        });
        let saved = self.tl.log[&slot.0].clone();
        self.cands = Some(Cands {
            slot,
            title,
            songs,
            fails,
            hidden: BTreeSet::new(),
            list: ListState::default(),
            saved,
        });
        self.preview(st);
    }

    /// Show the highlighted candidate in the schedule line, among its neighbours.
    fn preview(&mut self, st: &StationState) {
        let Some(c) = &self.cands else { return };
        let (slot, saved, cur) = (c.slot, c.saved.clone(), c.current());
        let mut h = saved;
        h.entries[slot.1 as usize].song = cur.map(|id| (id, Placed::Manual));
        self.tl.replace_hour(st, slot.0, Some(h));
    }

    fn cands_key(&mut self, cx: &mut Ctx, a: Option<Action>) -> Nav {
        let st = cx.st();
        let Some(c) = self.cands.as_mut() else {
            return Nav::Stay;
        };
        match a {
            Some(Action::Back) => {
                let (slot, saved) = (c.slot, c.saved.clone());
                self.cands = None;
                self.tl.replace_hour(st, slot.0, Some(saved));
            }
            Some(Action::Open) => {
                let (slot, cur, mut h) = (c.slot, c.current(), c.saved.clone());
                self.cands = None;
                if let Some(id) = cur {
                    h.entries[slot.1 as usize].song = Some((id, Placed::Manual));
                    h.entries[slot.1 as usize].dropped = None;
                    self.set_hour(st, slot.0, h);
                    // A hand-placed song goes back in its stack as if scheduled: by its
                    // percentage back, with its packet (Q-12, Q-66).
                    // An alternate song goes back in both its stacks.
                    if let Some(s) = st.library.get(&id) {
                        for k in s.stack_keys() {
                            let stack = self.stacks.entry(k).or_default();
                            juggler_core::stack::played(stack, &st.library, id);
                        }
                    }
                } else {
                    self.tl.replace_hour(st, slot.0, Some(h));
                }
            }
            Some(Action::Delete) => {
                if let Some(id) = c.current() {
                    c.hidden.insert(id);
                    let n = c.visible().len();
                    c.list.clamp(n);
                }
                self.preview(st);
            }
            Some(Action::TestBar) => {}
            Some(a) => {
                let n = c.visible().len();
                c.list.act(a, n);
                self.preview(st);
            }
            None => {}
        }
        Nav::Stay
    }

    // -------------------------------------------------------------- saving

    fn changes(&self, st: &StationState) -> ChangeSet {
        let mut cs = ChangeSet::default();
        for (at, h) in self
            .tl
            .log
            .range(DateHour::new(self.date, 0)..=DateHour::new(self.date, 23))
        {
            if st.log.get(at) != Some(h) {
                cs.push(Change::PutHour {
                    at: *at,
                    hour: h.clone(),
                });
            }
        }
        for (key, songs) in &self.stacks {
            if st.stacks.get(key) != Some(songs) {
                cs.push(Change::SetStack {
                    key: *key,
                    songs: songs.clone(),
                });
            }
        }
        cs
    }

    fn save(&mut self, cx: &mut Ctx) {
        let cs = self.changes(cx.st());
        let n = cs.changes.len();
        cx.commit(cs);
        self.original = self
            .tl
            .log
            .range(DateHour::new(self.date, 0)..=DateHour::new(self.date, 23))
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        self.orig_stacks = self.stacks.clone();
        self.dirty = false;
        cx.say(if n == 0 {
            "Nothing to save".to_string()
        } else {
            format!("Saved {}", self.date)
        });
    }

    fn restore_hour(&mut self, st: &StationState, at: DateHour) {
        match self.original.get(&at).cloned() {
            Some(h) => self.tl.replace_hour(st, at, Some(h)),
            None => self.tl.replace_hour(st, at, None),
        }
    }

    // -------------------------------------------------------------- editing

    fn edit(&mut self, cx: &mut Ctx, a: Action) -> Nav {
        let st = cx.st();
        let slot = self.cursor_slot(st);
        let at = self.cursor_hour(st);
        match a {
            Action::Unschedule => {
                if let Some(s) = slot
                    && let Some(mut h) = self.tl.log.get(&s.0).cloned()
                {
                    h.entries[s.1 as usize].song = None;
                    h.entries[s.1 as usize].dropped = None;
                    self.set_hour(st, s.0, h);
                }
            }
            Action::Delete if slot.is_some() => {
                return Nav::Confirm {
                    text: "Remove this position from the hour?".into(),
                    id: DELETE_POS,
                };
            }
            Action::Insert => {
                let Some(mut h) = self.tl.log.get(&at).cloned() else {
                    return Nav::Stay;
                };
                let i = slot.map(|s| s.1 as usize).unwrap_or(0);
                let pos = h
                    .entries
                    .iter()
                    .skip(i)
                    .chain(h.entries.iter())
                    .find(|e| matches!(e.pos, ClockPos::Music { .. }))
                    .map(|e| e.pos);
                let Some(pos) = pos.or_else(|| {
                    st.policy.categories.keys().next().map(|c| ClockPos::Music {
                        cat: *c,
                        level: Some(1),
                    })
                }) else {
                    return Nav::Stay;
                };
                if h.entries.len() >= juggler_core::clock::CLOCK_POSITIONS_MAX {
                    cx.say("An hour holds at most 99 positions");
                    return Nav::Stay;
                }
                h.entries.insert(
                    i,
                    Entry {
                        rules: Default::default(),
                        pos,
                        song: None,
                        dropped: None,
                    },
                );
                self.set_hour(st, at, h);
                self.move_to_slot(st, (at, i as u8));
            }
            Action::Breaknote => {
                // By text, as the breaknotes window lists them (Q-141).
                let items = breaknotes_by_text(st)
                    .into_iter()
                    .map(|b| format!("#{} {} ({})", b.id, b.text, b.runtime))
                    .collect::<Vec<_>>();
                if items.is_empty() {
                    cx.say("No breaknotes yet");
                    return Nav::Stay;
                }
                let on_note = matches!(
                    slot.and_then(|s| self.entry(s)).map(|e| e.pos),
                    Some(ClockPos::Breaknote(_))
                );
                return Nav::Pick {
                    title: if on_note {
                        "Replace this breaknote with".into()
                    } else {
                        "Insert a breaknote".into()
                    },
                    items,
                    cursor: 0,
                    id: BREAKNOTE,
                };
            }
            Action::Swap => match (self.swap_from, slot) {
                (None, Some(s)) => {
                    self.swap_from = Some(s);
                    cx.say("J again on the other item swaps them");
                }
                (Some(f), Some(t)) if f != t => {
                    self.swap_from = None;
                    let (Some(mut ef), Some(mut et)) = (self.entry(f), self.entry(t)) else {
                        return Nav::Stay;
                    };
                    for e in [&mut ef, &mut et] {
                        if let Some(s) = e.song.as_mut() {
                            s.1 = Placed::Swapped;
                        }
                        e.dropped = None;
                    }
                    self.put_entry(st, f, et);
                    self.put_entry(st, t, ef);
                }
                _ => self.swap_from = None,
            },
            Action::Carry => match (self.carrying, slot) {
                (None, Some(s)) => {
                    self.carrying = Some(s);
                    cx.say("Carrying: arrows move it, Enter drops");
                }
                _ => self.carrying = None,
            },
            Action::Restore => {
                // Position: back to the original entry, if the hour still has the same shape.
                if let Some(s) = slot {
                    let same_shape = self.original.get(&s.0).map(|h| h.entries.len())
                        == self.tl.log.get(&s.0).map(|h| h.entries.len());
                    if same_shape
                        && let Some(orig) = self.original.get(&s.0).map(|h| h.entries[s.1 as usize])
                    {
                        self.put_entry(st, s, orig);
                    } else {
                        self.restore_hour(st, s.0);
                    }
                }
            }
            Action::RestoreHour => self.restore_hour(st, at),
            Action::RestoreDay => {
                for h in 0..24 {
                    self.restore_hour(st, DateHour::new(self.date, h));
                }
                self.stacks = self.orig_stacks.clone();
                self.dirty = false;
            }
            _ => {}
        }
        Nav::Stay
    }

    /// The song in the nearest earlier position that is not a breaknote (Q-103).
    fn preceding_song(&self, slot: Slot) -> Option<SongId> {
        let (mut at, mut i) = slot;
        loop {
            if i == 0 {
                let prev = self.tl.log.range(..at).next_back()?;
                at = *prev.0;
                i = prev.1.entries.len() as u8;
                continue;
            }
            i -= 1;
            let e = self.tl.log.get(&at)?.entries.get(i as usize).copied()?;
            if e.pos.is_music() {
                return e.song.map(|(id, _)| id);
            }
        }
    }

    fn put_entry(&mut self, st: &StationState, slot: Slot, e: Entry) {
        if let Some(mut h) = self.tl.log.get(&slot.0).cloned() {
            h.entries[slot.1 as usize] = e;
            self.set_hour(st, slot.0, h);
        }
    }

    /// Carry the picked-up item one line: it is lifted out and inserted at the new place, and
    /// the items between shift (Q-34).
    fn carry_to(&mut self, st: &StationState, to: Slot) {
        let Some(from) = self.carrying else { return };
        if from == to {
            return;
        }
        let Some(mut e) = self.entry(from) else {
            return;
        };
        if let Some(s) = e.song.as_mut() {
            s.1 = Placed::Moved;
        }
        e.dropped = None;
        if from.0 == to.0 {
            let mut h = self.tl.log[&from.0].clone();
            h.entries.remove(from.1 as usize);
            h.entries.insert(to.1 as usize, e);
            self.set_hour(st, from.0, h);
        } else {
            let mut hf = self.tl.log[&from.0].clone();
            hf.entries.remove(from.1 as usize);
            let mut ht = self.tl.log[&to.0].clone();
            ht.entries.insert((to.1 as usize).min(ht.entries.len()), e);
            self.set_hour(st, from.0, hf);
            self.set_hour(st, to.0, ht);
        }
        self.carrying = Some(to);
        self.move_to_slot(st, to);
    }

    fn jump(&mut self, st: &StationState, a: Action) {
        let lines = self.lines(st);
        let here = self.list.cursor;
        let hour_rows: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| matches!(l, Line::Hour(_) | Line::NoClock(_)))
            .map(|(i, _)| i)
            .collect();
        let current_top = hour_rows.iter().copied().rfind(|i| *i <= here).unwrap_or(0);
        self.list.cursor = match a {
            Action::PrevHour => hour_rows
                .iter()
                .copied()
                .rfind(|i| *i < current_top)
                .unwrap_or(0),
            Action::NextHour => hour_rows
                .iter()
                .copied()
                .find(|i| *i > here)
                .unwrap_or(here),
            Action::HourTop => current_top,
            Action::NextViolation => {
                // Next position that broke a rule or is empty; Q-35: no wrap at the end of the day.
                let found = lines
                    .iter()
                    .enumerate()
                    .skip(here + 1)
                    .find(|(_, l)| match l {
                        Line::Entry(s) => self.entry(*s).is_some_and(|e| {
                            e.pos.is_music() && (e.song.is_none() || e.dropped.is_some())
                        }),
                        _ => false,
                    });
                found.map(|(i, _)| i).unwrap_or(here)
            }
            _ => here,
        };
    }
}

/// The test bar's sections for `song` at `slot` (SPEC section 8). Each line is flagged if its
/// rule is on the priority list for this position and fails.
pub fn test_bar(
    st: &StationState,
    tl: &Timeline,
    slot: Slot,
    cat: CatCode,
    song: &Song,
) -> Vec<(String, bool)> {
    let fails: Vec<RuleRef> = test_song(st, tl, slot, cat, song)
        .into_iter()
        .map(|f| f.0)
        .collect();
    let flag = |id: RuleId| fails.iter().any(|r| r.rule == id);
    let cx = Cx::new(st, tl, slot, cat);
    let start = cx.start();
    let gap = |secs: i64| -> String {
        let s = secs.abs();
        let (d, h, m) = (s / 86_400, s % 86_400 / 3600, s % 3600 / 60);
        if d > 0 {
            format!("{d}d {h}:{m:02}")
        } else {
            format!("{h}:{m:02}")
        }
    };
    let mut out = Vec::new();
    let grid = song.daypart_grid.and_then(|g| st.daypart_grids.get(&g));
    out.push((
        format!(
            "Dayparting   {}",
            grid.map(|g| format!("{} {}", g.id, g.name))
                .unwrap_or_else(|| "none".into())
        ),
        flag(RuleId::DaypartRestriction),
    ));
    let plays = tl.plays_of(song.id);
    let nearest = plays
        .iter()
        .filter(|p| **p != slot)
        .min_by_key(|p| (tl.time(**p).0 - start).abs());
    out.push((
        match nearest {
            Some(p) => {
                let d = tl.time(*p).0 - start;
                format!(
                    "Closest play {} {}",
                    gap(d),
                    if d < 0 { "before" } else { "after" }
                )
            }
            None => "Closest play never played".into(),
        },
        flag(RuleId::MinSeparation),
    ));
    let yesterday = slot.0.date.add_days(-1);
    let tod = start - hour_start(DateHour::new(slot.0.date, 0));
    let y = plays
        .iter()
        .filter(|p| p.0.date == yesterday)
        .map(|p| tl.time(*p).0 - hour_start(DateHour::new(yesterday, 0)) - tod)
        .min_by_key(|d| d.abs());
    out.push((
        match y {
            Some(d) => format!(
                "Yesterday    {} {}",
                gap(d),
                if d < 0 {
                    "earlier in the day"
                } else {
                    "later in the day"
                }
            ),
            None => "Yesterday    not played".into(),
        },
        flag(RuleId::YesterdaySong),
    ));
    let before: Vec<&Slot> = plays.iter().filter(|p| **p < slot).collect();
    let last5 = |f: &dyn Fn(&Slot) -> Option<u8>| -> String {
        before
            .iter()
            .rev()
            .filter_map(|p| f(p))
            .take(5)
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let dp = &st.dayparts;
    out.push((
        format!(
            "Daypart rot. this {}; last five: {}",
            dp.get(slot.0.date.weekday(), slot.0.hour),
            last5(&|p| Some(dp.get(p.0.date.weekday(), p.0.hour)))
        ),
        flag(RuleId::DaypartRotation),
    ));
    let d0 = dp.get(slot.0.date.weekday(), slot.0.hour);
    out.push((
        format!(
            "Hour rot.    this {}; last five: {}",
            dp.ordinal(slot.0.date.weekday(), slot.0.hour)
                .map(|h| h.to_string())
                .unwrap_or_else(|| "-".into()),
            last5(&|p| (dp.get(p.0.date.weekday(), p.0.hour) == d0)
                .then(|| dp.ordinal(p.0.date.weekday(), p.0.hour))
                .flatten())
        ),
        flag(RuleId::HourRotation),
    ));
    let artist_plays = tl.plays_of_artist(&song.artist1);
    let prev = artist_plays.iter().rfind(|p| **p < slot);
    let next = artist_plays.iter().find(|p| **p > slot);
    let end = start + song.runtime.0 as i64;
    out.push((
        format!(
            "Artist       prev {}  next {}",
            prev.map(|p| gap(start - tl.time(*p).1))
                .unwrap_or_else(|| "-".into()),
            next.map(|p| gap(tl.time(*p).0 - end))
                .unwrap_or_else(|| "-".into())
        ),
        flag(RuleId::ArtistSeparation)
            || flag(RuleId::ArtistGroupSeparation)
            || flag(RuleId::TitleSeparation),
    ));
    let seg = |n: Option<&Neighbour>| match n {
        Some(Neighbour::Song(s, _)) => format!(
            "{}{}",
            s.energy
                .map(|e| e.to_string())
                .unwrap_or_else(|| "-".into()),
            s.tempo
                .as_deref()
                .map(|t| format!("/{t}"))
                .unwrap_or_default()
        ),
        Some(Neighbour::Empty(_)) => "?".into(),
        None => "|".into(),
    };
    let back = cx.neighbours(Dir::Back, 1, true);
    let fwd = cx.neighbours(Dir::Forward, 1, true);
    out.push((
        format!(
            "Segue        {} > {}{} > {}",
            seg(back.first()),
            song.energy
                .map(|e| e.to_string())
                .unwrap_or_else(|| "-".into()),
            song.tempo
                .as_deref()
                .map(|t| format!("/{t}"))
                .unwrap_or_default(),
            seg(fwd.first())
        ),
        flag(RuleId::Energy) || flag(RuleId::Tempo) || flag(RuleId::SoundCode),
    ));
    let total: u32 = tl
        .log
        .get(&slot.0)
        .map(|h| {
            h.entries
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    if i == slot.1 as usize {
                        song.runtime.0
                    } else {
                        tl.entry_runtime(st, e.pos, e.song.map(|s| s.0))
                    }
                })
                .sum()
        })
        .unwrap_or(0);
    out.push((format!("Hour total   {}", Runtime(total)), false));
    out
}

impl Screen for Manual {
    fn editing(&self) -> Option<Date> {
        self.dirty.then_some(self.date)
    }
    fn section(&self) -> Section {
        if self.cands.is_some() {
            return Section::Candidates;
        }
        match self.mode {
            Mode::List => Section::ManualScheduler,
            Mode::FourHour { .. } => Section::FourHour,
            Mode::Split(_) => Section::SplitView,
            Mode::Reconcile { .. } => Section::Reconcile,
        }
    }
    fn title(&self) -> String {
        match self.mode {
            Mode::Split(_) => return "Manual scheduler split screen".into(),
            Mode::FourHour { fmt, .. } => {
                return format!("4-hour mode, {}", FOUR_FORMATS[(fmt - 1) as usize]);
            }
            _ => {}
        }
        format!(
            "Manual scheduler for {} {}",
            self.date.weekday().label(),
            self.date
        )
    }
    fn status(&self, _: &StationState) -> String {
        // The air time is on its own line at the foot; the hint says which mode is on.
        let mut s = String::new();
        match &self.mode {
            Mode::FourHour { .. } => {
                s.push_str("F8 another format, J … J swaps, Enter the song, Esc the normal screen")
            }
            Mode::Split(sp) if sp.typing.is_some() => {
                s.push_str("Show which date and hour: F2 or Enter loads it, Esc returns")
            }
            Mode::Split(_) => s.push_str("The right side is read only. Left/Right pan it"),
            Mode::Reconcile { .. } => {
                s.push_str("   reconcile: type an ID, Tab places it; 0 empties")
            }
            Mode::List => {}
        }
        if self.dirty {
            s.push_str("   unsaved");
        }
        if self.carrying.is_some() {
            s.push_str("   carrying");
        }
        if self.swap_from.is_some() {
            s.push_str("   swap: J on the other item");
        }
        s
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        let nav = if self.cands.is_some() {
            if a == Some(Action::TestBar) {
                self.testbar = !self.testbar;
            }
            self.cands_key(cx, a)
        } else {
            match self.mode {
                Mode::List => self.schedule_key(cx, a),
                Mode::FourHour { .. } => self.four_key(cx, a),
                Mode::Split(_) => self.split_key(cx, a, k),
                Mode::Reconcile { .. } => self.recon_key(cx, a, k),
            }
        };
        let st = cx.snapshot();
        self.refresh_bar(&st);
        nav
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        let st = cx.snapshot();
        if let Some(id_song) = self
            .cursor_slot(&st)
            .and_then(|s| self.entry(s))
            .and_then(|e| e.song)
            .map(|x| x.0)
            && let Some(nav) = crate::screens::notes::picked_artist(&st, id_song, id, &a)
        {
            return nav;
        }
        let nav = match (id, a) {
            (THEME_PICK, Answer::Picked(i)) => {
                if let (Some(t), Some(s)) = (
                    crate::screens::themes::picked_theme(&st, i),
                    self.cursor_slot(&st),
                ) {
                    let songs: Vec<SongId> = st
                        .library
                        .values()
                        .filter(|x| x.themes.contains(&t))
                        .map(|x| x.id)
                        .collect();
                    let songs =
                        self.special_filter(&st, s, juggler_core::themes::Scheduler::Theme, songs);
                    if songs.is_empty() {
                        cx.say("No songs have that theme");
                    } else {
                        let key = self.request(s).unwrap_or(st.library[&songs[0]].key());
                        let name = st
                            .themes
                            .get(&t)
                            .map(|x| x.name.clone())
                            .unwrap_or_default();
                        self.open_cands(
                            &st,
                            s,
                            key,
                            format!("Theme {name}, most rested"),
                            songs,
                            true,
                        );
                    }
                }
                Nav::Stay
            }
            (LEAVE, Answer::Picked(0)) => {
                self.save(cx);
                Nav::Pop
            }
            (LEAVE, Answer::Picked(_)) => Nav::Pop,
            (DELETE_POS, Answer::Yes) => {
                if let Some(s) = self.cursor_slot(&st)
                    && let Some(mut h) = self.tl.log.get(&s.0).cloned()
                {
                    h.entries.remove(s.1 as usize);
                    self.set_hour(&st, s.0, h);
                    let n = self.lines(&st).len();
                    self.list.clamp(n);
                }
                Nav::Stay
            }
            (BREAKNOTE, Answer::Picked(i)) => {
                let at = self.cursor_hour(&st);
                let replace = self.cursor_slot(&st).filter(|s| {
                    matches!(self.entry(*s).map(|e| e.pos), Some(ClockPos::Breaknote(_)))
                });
                if let (Some(n), Some(s)) = (breaknotes_by_text(&st).get(i).map(|b| b.id), replace)
                    && let Some(mut h) = self.tl.log.get(&s.0).cloned()
                {
                    h.entries[s.1 as usize].pos = ClockPos::Breaknote(n);
                    self.set_hour(&st, s.0, h);
                } else if let (Some(n), Some(mut h)) = (
                    breaknotes_by_text(&st).get(i).map(|b| b.id),
                    self.tl.log.get(&at).cloned(),
                ) {
                    let pos = self.cursor_slot(&st).map(|s| s.1 as usize).unwrap_or(0);
                    h.entries.insert(
                        pos,
                        Entry {
                            rules: Default::default(),
                            pos: ClockPos::Breaknote(n),
                            song: None,
                            dropped: None,
                        },
                    );
                    self.set_hour(&st, at, h);
                    if self.view == View::Music {
                        self.view = View::All;
                    }
                }
                Nav::Stay
            }
            (GO_TO, Answer::Text(t)) => {
                let target = DateHour::parse(t.trim(), 0).or_else(|| {
                    t.trim()
                        .parse::<u8>()
                        .ok()
                        .filter(|h| *h < 24)
                        .map(|h| DateHour::new(self.date, h))
                });
                match target {
                    Some(dh) if dh.date == self.date => {
                        if let Some(i) = self
                            .lines(&st)
                            .iter()
                            .position(|l| matches!(l, Line::Hour(a) | Line::NoClock(a) if *a == dh))
                        {
                            self.list.cursor = i;
                        }
                    }
                    Some(dh) => {
                        if self.dirty {
                            cx.say("Save (F2) or restore the day (Ctrl-O) before going to another date");
                        } else {
                            *self = Manual::new(&st, dh.date);
                            if let Some(i) = self.lines(&st).iter().position(
                                |l| matches!(l, Line::Hour(a) | Line::NoClock(a) if *a == dh),
                            ) {
                                self.list.cursor = i;
                            }
                        }
                    }
                    None => cx.say("YYYY-MM-DD, YYYY-MM-DD:HH, or an hour 0–23"),
                }
                Nav::Stay
            }
            (OTHER, Answer::Text(t)) => {
                let key = CatCode::parse(t.trim().get(..1).unwrap_or(""))
                    .ok()
                    .zip(t.trim().get(1..).and_then(|l| l.parse::<u8>().ok()))
                    .map(|(c, l)| LevelKey::new(c, l));
                match (key, self.cursor_slot(&st)) {
                    (Some(k), Some(s))
                        if matches!(self.entry(s).map(|e| e.pos), Some(ClockPos::Music { .. })) =>
                    {
                        let songs = self.stacks.get(&k).cloned().unwrap_or_default();
                        self.open_cands_trim(
                            &st,
                            s,
                            k,
                            format!("Candidates from {k}, most rested"),
                            songs,
                            true,
                            true,
                        );
                    }
                    (None, _) => cx.say("A category and level, like G1"),
                    _ => {}
                }
                Nav::Stay
            }
            (manualtools::CRITERIA, Answer::Text(t)) => {
                if let (Some(c), Some(s)) = (manualtools::parse_criteria(&t), self.music_slot(&st))
                {
                    let songs = find::criteria(&st, &c, &self.params.criteria());
                    if songs.is_empty() {
                        cx.say("No songs match");
                    } else {
                        let key = self.request(s).unwrap_or(st.library[&songs[0]].key());
                        let category = matches!(c, find::Criteria::Category(..));
                        self.open_cands_trim(
                            &st,
                            s,
                            key,
                            "Criteria, most rested".into(),
                            songs,
                            true,
                            category,
                        );
                    }
                }
                Nav::Stay
            }
            (manualtools::PARAMS, Answer::Text(t)) => {
                let before = self.params.clone();
                self.params = MsParams::parse(&t);
                if self.params.packets() != before.packets() {
                    self.dig = self.params.packets();
                }
                Nav::Stay
            }
            (Q_CHAR, Answer::Picked(i)) => match QChar::ALL.get(i) {
                Some(q) => self.q_values(cx, &st, *q),
                None => Nav::Stay,
            },
            (Q_VALUE, Answer::Picked(i)) => {
                let (Some(q), Some(s)) = (self.q, self.music_slot(&st)) else {
                    return Nav::Stay;
                };
                if q == QChar::Runtime {
                    match find::RUNTIME_RANGES.get(i) {
                        Some((what, lo, hi)) => {
                            self.q_open(cx, &st, s, q, QValue::Runtime(*lo, *hi), what.to_string())
                        }
                        None => {
                            return Nav::Prompt {
                                label: "Runtimes from and to, like 2:30-2:45".into(),
                                value: String::new(),
                                max: 11,
                                id: Q_TIMES,
                            };
                        }
                    }
                } else if let Some(v) = find::q_values(&st, &self.q_songs(&st, s), q).get(i) {
                    self.q_open(cx, &st, s, q, QValue::Code(v.clone()), v.clone());
                }
                Nav::Stay
            }
            (Q_TIMES, Answer::Text(t)) => {
                let range = t.split_once('-').and_then(|(a, b)| {
                    Some((Runtime::parse(a.trim())?.0, Runtime::parse(b.trim())?.0))
                });
                match (range, self.music_slot(&st)) {
                    (Some((lo, hi)), Some(s)) if lo <= hi => self.q_open(
                        cx,
                        &st,
                        s,
                        QChar::Runtime,
                        QValue::Runtime(lo, hi),
                        t.trim().to_string(),
                    ),
                    _ => cx.say("From and to as m:ss-m:ss"),
                }
                Nav::Stay
            }
            (FIND_OPTS, Answer::Picked(i)) => match FIND_OPTIONS.get(i) {
                Some((_, a)) => return self.schedule_key(cx, Some(*a)),
                None => Nav::Stay,
            },
            (EMERGENCY, Answer::Picked(0)) => Nav::Push(Report::boxed(
                format!("Emergency log {}", self.date),
                self.emergency(&st),
            )),
            (EMERGENCY, Answer::Picked(_)) => file_prompt("emergency log", self.date),
            (FILE_AS, Answer::Text(path)) => {
                let lines = self.emergency(&st);
                self.job = Some(file_job(cx, path, lines));
                Nav::Stay
            }
            (id, a @ Answer::Picked(_))
                if crate::screens::browse::picked_list(cx, id, a.clone()).is_some() =>
            {
                let l = crate::screens::browse::picked_list(cx, id, a).expect("checked");
                if self.params.history() == "browse list"
                    && self.cands.is_none()
                    && self.music_slot(&st).is_none()
                {
                    return Nav::Stay;
                }
                if let Some(s) = self.music_slot(&st) {
                    let songs: Vec<SongId> = l
                        .songs
                        .into_iter()
                        .filter(|id| st.library.contains_key(id))
                        .collect();
                    if songs.is_empty() {
                        cx.say("No songs on that list");
                    } else {
                        let key = self.request(s).unwrap_or(st.library[&songs[0]].key());
                        self.open_cands(
                            &st,
                            s,
                            key,
                            "Browse list, most rested".into(),
                            songs,
                            true,
                        );
                    }
                }
                Nav::Stay
            }
            (FIND, Answer::Text(t)) => {
                let q = t.trim().to_lowercase();
                if let Some(s) = self.cursor_slot(&st).filter(|s| {
                    matches!(self.entry(*s).map(|e| e.pos), Some(ClockPos::Music { .. }))
                }) {
                    let songs: Vec<SongId> = st
                        .library
                        .values()
                        .filter(|x| {
                            x.id.as_str().to_lowercase() == q
                                || x.title.to_lowercase().contains(&q)
                                || x.artist1.to_lowercase().contains(&q)
                        })
                        .map(|x| x.id)
                        .collect();
                    if songs.is_empty() {
                        cx.say("No songs match");
                    } else {
                        let key = self
                            .request(s)
                            .unwrap_or(LevelKey::new(st.library[&songs[0]].category, 1));
                        self.open_cands(
                            &st,
                            s,
                            key,
                            format!("Songs matching \"{}\", most rested", t.trim()),
                            songs,
                            true,
                        );
                    }
                }
                Nav::Stay
            }
            _ => Nav::Stay,
        };
        self.refresh_bar(&st);
        nav
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        filed(cx, &mut self.job, id, u);
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        match &self.mode {
            Mode::FourHour { first, fmt } if self.cands.is_none() => {
                return self.draw_four(d, *first, *fmt);
            }
            Mode::Split(sp) if self.cands.is_none() => return self.draw_split(d, sp),
            Mode::Reconcile { input } if self.cands.is_none() => {
                return self.draw_recon(d, input);
            }
            _ => {}
        }
        let st = d.st;
        let a = d.area;
        let cand_w = if self.cands.is_some() {
            54.min(a.w / 2)
        } else {
            0
        };
        let bar_h = if self.bar.is_empty() {
            0
        } else {
            self.bar.len() + 1
        };
        // A line between the schedule and the candidates.
        let gap = usize::from(cand_w > 0);
        // The foot: the air time, then the keys on two lines.
        let foot = 3;
        let sched = Rect {
            x: a.x,
            y: a.y,
            w: a.w - cand_w - gap,
            h: a.h - bar_h - foot,
        };
        let fy = a.y + a.h - foot;
        d.cv.text_max(a.x + 6, fy, &self.air_line(st), LABEL, a.w - 7);
        crate::screens::draw_key_lines(d, self.section(), a.x + 1, fy + 1, a.w - 2, 2);
        if gap > 0 {
            for y in a.y..a.y + a.h {
                d.cv.put(a.x + sched.w, y, '│', Style::new(Role::White, Role::ListBg));
            }
        }
        let lines = self.lines(st);
        let header = format!(
            " #|Mu ID     CLPack Title                   Artist                {}",
            if self.cols > 10 {
                Graph::ALL[(self.cols - 11) as usize].label()
            } else {
                [
                    "Tmp Md Sound Grp",
                    "En Grid",
                    "Intros   End  Time",
                    "Dropped / edit",
                ][(self.cols - 1) as usize]
            }
        );
        let preview_slot = self.cands.as_ref().map(|c| c.slot);
        draw_list(&mut d.cv, sched, &header, &self.list, lines.len(), &|i| {
            self.line_text(st, lines[i], preview_slot)
        });
        if let Some(c) = &self.cands {
            let r = Rect {
                x: a.x + a.w - cand_w,
                y: a.y,
                w: cand_w,
                h: a.h,
            };
            let vis = c.visible();
            draw_list(&mut d.cv, r, &c.title, &c.list, vis.len(), &|i| {
                let k = vis[i];
                let (u, b) = c.fails[k];
                let mark = if u > 0 {
                    '!'
                } else if b > 0 {
                    '*'
                } else {
                    ' '
                };
                let s = st.library.get(&c.songs[k]);
                let text = s
                    .map(|s| {
                        format!(
                            "{mark}{:<8}{:<22}{}",
                            s.id.to_string(),
                            fit(&s.title, 21),
                            s.artist1
                        )
                    })
                    .unwrap_or_default();
                (
                    text,
                    if u > 0 {
                        WARN
                    } else if b > 0 {
                        DIM
                    } else {
                        BODY
                    },
                )
            });
        }
        if bar_h > 0 {
            let y = a.y + a.h - bar_h;
            let w = a.w - cand_w - gap;
            // A yellow band names the block; the rules sit on blue beneath it.
            d.cv.fill(a.x, y, w, bar_h, PANEL);
            let band = Style::new(Role::White, Role::FieldBg);
            d.cv.fill(a.x, y, w, 1, band);
            d.cv.text(
                a.x + 1,
                y,
                &fit(
                    "Test bar (! fails an unbreakable rule, * a breakable one)",
                    w - 2,
                ),
                band,
            );
            for (i, (text, flagged)) in self.bar.iter().enumerate() {
                let style = if *flagged {
                    Style::new(Role::Warning, Role::PanelBg)
                } else {
                    PANEL_BRIGHT
                };
                d.cv.text_max(a.x + 2, y + 1 + i, text, style, w - 4);
            }
        }
    }
}

impl Manual {
    /// The line above the keys: the air time of the item under the cursor and the
    /// total time of its hour.
    fn air_line(&self, st: &StationState) -> String {
        let at = self.cursor_hour(st);
        let total: u32 = self
            .tl
            .log
            .get(&at)
            .map(|h| {
                h.entries
                    .iter()
                    .map(|e| self.tl.entry_runtime(st, e.pos, e.song.map(|s| s.0)))
                    .sum()
            })
            .unwrap_or(0);
        let air = match self.cursor_slot(st) {
            Some(s) => format_time(
                st,
                (self.tl.time(s).0 - hour_start(DateHour::new(self.date, 0))) as u32,
            ),
            None => format_time(st, at.hour as u32 * 3600),
        };
        format!(
            "Air time of this item is {air}   Total time in hour is {}",
            Runtime(total)
        )
    }

    fn schedule_key(&mut self, cx: &mut Ctx, a: Option<Action>) -> Nav {
        let st = cx.snapshot();
        let n = self.lines(&st).len();
        let Some(a) = a else { return Nav::Stay };
        match a {
            Action::Back => {
                if self.dirty {
                    Nav::Push(Box::new(LeaveDay { id: LEAVE }))
                } else {
                    Nav::Pop
                }
            }
            Action::Commit => {
                self.save(cx);
                Nav::Stay
            }
            Action::Open => {
                if self.carrying.take().is_some() {
                    return Nav::Stay;
                }
                let e = self.cursor_slot(&st).and_then(|s| self.entry(s));
                match (e.and_then(|e| e.song), e.map(|e| e.pos)) {
                    (Some((id, _)), _) => Nav::Push(library::card_readonly(&st, id)),
                    (None, Some(ClockPos::Breaknote(n))) => {
                        Nav::Push(manualtools::breaknote_view(&st, n))
                    }
                    _ => Nav::Stay,
                }
            }
            Action::History => match self
                .cursor_slot(&st)
                .and_then(|s| self.entry(s))
                .and_then(|e| e.song)
                .and_then(|(id, _)| st.library.get(&id))
            {
                Some(s) => self.history_of(cx, &st, s),
                None => Nav::Stay,
            },
            Action::TestBar => {
                self.testbar = !self.testbar;
                Nav::Stay
            }
            Action::ThemeSongs => {
                if !self
                    .cursor_slot(&st)
                    .and_then(|s| self.entry(s))
                    .is_some_and(|e| e.pos.is_music())
                {
                    return Nav::Stay;
                }
                if st.themes.is_empty() {
                    cx.say("No themes yet");
                    return Nav::Stay;
                }
                crate::screens::themes::pick_theme(&st, "Songs with which theme", THEME_PICK)
            }
            Action::TwoferSongs => {
                // Songs by the artists of the song in the preceding position.
                let Some(s) = self.cursor_slot(&st) else {
                    return Nav::Stay;
                };
                let Some(prev) = self.preceding_song(s).and_then(|id| st.library.get(&id)) else {
                    cx.say("No song in the preceding position");
                    return Nav::Stay;
                };
                let artists: Vec<&str> = std::iter::once(prev.artist1.as_str())
                    .chain(prev.artist2.as_deref())
                    .collect();
                let songs: Vec<SongId> = st
                    .library
                    .values()
                    .filter(|x| x.id != prev.id && artists.iter().any(|a| x.has_artist(a)))
                    .map(|x| x.id)
                    .collect();
                let songs =
                    self.special_filter(&st, s, juggler_core::themes::Scheduler::Twofer, songs);
                if songs.is_empty() {
                    cx.say(format!("No other songs by {}", artists.join(" or ")));
                    return Nav::Stay;
                }
                let key = self.request(s).unwrap_or(st.library[&songs[0]].key());
                let title = format!("Twofer on {}, most rested", artists.join(" / "));
                self.open_cands(&st, s, key, title, songs, true);
                Nav::Stay
            }
            Action::SongNotes | Action::ArtistNotes => {
                match self
                    .cursor_slot(&st)
                    .and_then(|s| self.entry(s))
                    .and_then(|e| e.song)
                {
                    Some((id, _)) if a == Action::SongNotes => crate::screens::notes::for_song(id),
                    Some((id, _)) => crate::screens::notes::for_artist_of(&st, id),
                    None => Nav::Stay,
                }
            }
            Action::Cycle => {
                let slot = self.cursor_slot(&st);
                self.view = match self.view {
                    View::Music => View::All,
                    View::All => View::Breaknotes,
                    View::Breaknotes => View::Music,
                };
                if let Some(s) = slot {
                    self.move_to_slot(&st, s);
                }
                self.list.clamp(self.lines(&st).len());
                Nav::Stay
            }
            Action::Columns => {
                self.cols = if self.cols > 10 {
                    11 + (self.cols - 11 + 1) % 6
                } else {
                    self.cols % 4 + 1
                };
                self.rescale(&st);
                Nav::Stay
            }
            Action::Columns1
            | Action::Columns2
            | Action::Columns3
            | Action::Columns4
            | Action::Columns5
            | Action::Columns6 => {
                let n = match a {
                    Action::Columns1 => 1,
                    Action::Columns2 => 2,
                    Action::Columns3 => 3,
                    Action::Columns4 => 4,
                    Action::Columns5 => 5,
                    _ => 6,
                };
                if self.cols > 10 {
                    self.cols = 10 + n;
                } else if n <= 4 {
                    self.cols = n;
                }
                self.rescale(&st);
                Nav::Stay
            }
            Action::Graphs => {
                std::mem::swap(&mut self.cols, &mut self.alt_cols);
                self.rescale(&st);
                Nav::Stay
            }
            Action::Diggable => {
                self.dig = !self.dig;
                cx.say(if self.dig {
                    "All non-diggable packets now shown whole"
                } else {
                    "Non-diggable packets show their most rested song"
                });
                Nav::Stay
            }
            Action::ManualParams => Nav::Push(manualtools::params_form(&st)),
            Action::Export if self.job.is_none() => Nav::Pick {
                title: "Emergency log".into(),
                items: vec!["View on screen".into(), "File as text".into()],
                cursor: 0,
                id: EMERGENCY,
            },
            Action::PickList => {
                match self
                    .cursor_slot(&st)
                    .and_then(|s| self.entry(s))
                    .map(|e| e.pos)
                {
                    Some(ClockPos::Breaknote(_)) => self.edit(cx, Action::Breaknote),
                    Some(p) if p.is_music() => Nav::Pick {
                        title: "Find a song".into(),
                        items: FIND_OPTIONS.iter().map(|o| o.0.to_string()).collect(),
                        cursor: 0,
                        id: FIND_OPTS,
                    },
                    _ => Nav::Stay,
                }
            }
            Action::GetList => {
                if self.music_slot(&st).is_none() {
                    return Nav::Stay;
                }
                crate::screens::browse::pick_list(cx)
            }
            Action::QFilter => {
                if self.music_slot(&st).is_none() {
                    return Nav::Stay;
                }
                match self.params.q() {
                    Some(q) => self.q_values(cx, &st, q),
                    None => Nav::Pick {
                        title: "Filter on".into(),
                        items: QChar::ALL.iter().map(|q| q.label().to_string()).collect(),
                        cursor: 0,
                        id: Q_CHAR,
                    },
                }
            }
            Action::FourHour => {
                let h = self.cursor_hour(&st).hour;
                self.mode = Mode::FourHour {
                    first: h.saturating_sub(1).min(20),
                    fmt: self.params.four(),
                };
                Nav::Stay
            }
            Action::Split => {
                // The same hour a day earlier is suggested.
                let back = DateHour::new(self.date.add_days(-1), self.cursor_hour(&st).hour);
                let (view, cols) = (self.view, self.cols);
                self.mode = Mode::Split(Split {
                    date: back.date,
                    list: ListState::default(),
                    pan: 0,
                    view,
                    cols: if cols > 10 { 1 } else { cols },
                    typing: Some(back.to_string()),
                    loaded: false,
                });
                Nav::Stay
            }
            Action::Reconcile => {
                self.view = View::All;
                self.list.clamp(self.lines(&st).len());
                self.mode = Mode::Reconcile {
                    input: String::new(),
                };
                Nav::Stay
            }
            Action::GoTo => Nav::Prompt {
                label: "Go to date or hour".into(),
                value: String::new(),
                max: 13,
                id: GO_TO,
            },
            Action::PrevHour | Action::NextHour | Action::HourTop | Action::NextViolation => {
                self.jump(&st, a);
                Nav::Stay
            }
            Action::Rested | Action::StackOrder => {
                let Some(s) = self.cursor_slot(&st) else {
                    return Nav::Stay;
                };
                let Some(key) = self.request(s) else {
                    cx.say("Not a music position with a level");
                    return Nav::Stay;
                };
                // Only the songs assigned to this level in this hour (SPEC section 26).
                let songs: Vec<_> = self
                    .stacks
                    .get(&key)
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|id| {
                        st.library
                            .get(id)
                            .is_some_and(|x| x.key_at(&st, s.0) == key)
                    })
                    .collect();
                let rested = a == Action::Rested;
                let title = if rested {
                    format!("{key}, most rested")
                } else {
                    format!("{key}, stack order")
                };
                // K shows a non-diggable packet's most rested song only; N is the stack itself.
                self.open_cands_trim(&st, s, key, title, songs, rested, rested);
                Nav::Stay
            }
            Action::OtherLevel => Nav::Prompt {
                label: "Category and level".into(),
                value: String::new(),
                max: 2,
                id: OTHER,
            },
            Action::Find => {
                if self.music_slot(&st).is_none() {
                    return Nav::Stay;
                }
                Nav::Push(manualtools::criteria_form())
            }
            Action::Unschedule
            | Action::Delete
            | Action::Insert
            | Action::Breaknote
            | Action::Swap
            | Action::Carry
            | Action::Restore
            | Action::RestoreHour
            | Action::RestoreDay => self.edit(cx, a),
            nav => {
                let before = self.cursor_slot(&st);
                self.list.act(nav, n);
                if self.carrying.is_some()
                    && let Some(to) = self.cursor_slot(&st)
                    && Some(to) != before
                {
                    self.carry_to(&st, to);
                }
                Nav::Stay
            }
        }
    }

    fn line_text(&self, st: &StationState, l: Line, preview: Option<Slot>) -> (String, Style) {
        let (marked, hl) = match l {
            Line::Entry(slot) => (
                self.swap_from == Some(slot) || self.carrying == Some(slot),
                preview == Some(slot),
            ),
            _ => (false, false),
        };
        let graph = (self.cols > 10).then(|| (Graph::ALL[(self.cols - 11) as usize], &self.scale));
        render_line(st, &self.tl.log, self.cols, l, marked, hl, graph)
    }
}

const FOUR_FORMATS: [&str; 8] = [
    "#1 artist",
    "#2 category-level/title",
    "#3 category-level/mood/title",
    "#4 category-level/energy/title",
    "#5 category-level/tempo/title",
    "#6 category-level/type/title",
    "#7 category-level/era/title",
    "#8 category-level/pattern/title",
];

impl Manual {
    /// The list rows of one hour (marker first) in the current view.
    fn hour_rows(&self, lines: &[Line], h: u8) -> Vec<usize> {
        lines
            .iter()
            .enumerate()
            .filter(|(_, l)| match l {
                Line::Hour(a) | Line::NoClock(a) => a.hour == h,
                Line::Entry((a, _)) => a.hour == h,
            })
            .map(|(i, _)| i)
            .collect()
    }

    // -------------------------------------------------------------- four-hour mode

    fn four_key(&mut self, cx: &mut Ctx, a: Option<Action>) -> Nav {
        let st = cx.snapshot();
        let Some(a) = a else { return Nav::Stay };
        let Mode::FourHour { first, fmt } = self.mode else {
            return Nav::Stay;
        };
        let lines = self.lines(&st);
        let h = self.cursor_hour(&st).hour;
        let rows = self.hour_rows(&lines, h);
        let k = rows
            .iter()
            .position(|r| *r == self.list.cursor)
            .unwrap_or(0);
        let goto = |m: &mut Manual, h2: u8| {
            let r2 = m.hour_rows(&lines, h2);
            if let Some(&row) = r2.get(k.min(r2.len().saturating_sub(1))) {
                m.list.cursor = row;
            }
        };
        let mut fmt2 = fmt;
        let nav = match a {
            Action::Back => {
                self.mode = Mode::List;
                return Nav::Stay;
            }
            Action::Up => {
                if k > 0 {
                    self.list.cursor = rows[k - 1];
                }
                Nav::Stay
            }
            Action::Down => {
                if let Some(&r) = rows.get(k + 1) {
                    self.list.cursor = r;
                }
                Nav::Stay
            }
            Action::PrevHour => {
                goto(self, h.saturating_sub(1));
                Nav::Stay
            }
            Action::NextHour => {
                goto(self, (h + 1).min(23));
                Nav::Stay
            }
            Action::HourTop => {
                self.list.cursor = rows.first().copied().unwrap_or(self.list.cursor);
                Nav::Stay
            }
            Action::Columns => {
                fmt2 = fmt % 8 + 1;
                Nav::Stay
            }
            Action::Columns1
            | Action::Columns2
            | Action::Columns3
            | Action::Columns4
            | Action::Columns5
            | Action::Columns6
            | Action::Columns7
            | Action::Columns8 => {
                fmt2 = [
                    Action::Columns1,
                    Action::Columns2,
                    Action::Columns3,
                    Action::Columns4,
                    Action::Columns5,
                    Action::Columns6,
                    Action::Columns7,
                    Action::Columns8,
                ]
                .iter()
                .position(|x| *x == a)
                .unwrap_or(0) as u8
                    + 1;
                Nav::Stay
            }
            // Editing, saving and the other screens work as in the list.
            a => self.schedule_key(cx, Some(a)),
        };
        // Keep the cursor's hour among the four columns (never across midnight).
        let h = self.cursor_hour(&st).hour;
        let first = if h < first {
            h
        } else if h > first + 3 {
            h - 3
        } else {
            first
        };
        if matches!(self.mode, Mode::FourHour { .. }) {
            self.mode = Mode::FourHour {
                first: first.min(20),
                fmt: fmt2,
            };
        }
        nav
    }

    fn four_text(st: &StationState, e: Entry, fmt: u8) -> String {
        match e.pos {
            ClockPos::Breaknote(n) => {
                let b = st.breaknotes.get(&n);
                format!(
                    "{}{}",
                    if b.is_some_and(|b| b.stopset) {
                        '='
                    } else {
                        ' '
                    },
                    b.map(|b| b.text.as_str()).unwrap_or("?")
                )
            }
            _ => match e.song.and_then(|(id, _)| st.library.get(&id)) {
                None => " *Unscheduled*".into(),
                Some(s) => {
                    let cl = format!("{}{}", s.category.as_char(), s.level);
                    let code = match fmt {
                        3 => s.mood.map(|m| m.to_string()),
                        4 => s.energy.map(|m| m.to_string()),
                        5 => s.tempo.clone(),
                        6 => s.kind.clone(),
                        7 => s.era.clone(),
                        8 => s.pattern.clone(),
                        _ => None,
                    };
                    match fmt {
                        1 => format!(" {}", s.artist1),
                        2 => format!(" {cl} {}", s.title),
                        _ => format!(" {cl} {:<2} {}", code.unwrap_or_default(), s.title),
                    }
                }
            },
        }
    }

    fn draw_four(&self, d: &mut Draw, first: u8, fmt: u8) {
        let st = d.st;
        let a = d.area;
        d.cv.fill(a.x, a.y, a.w, a.h, BODY);
        let lines = self.lines(st);
        let cw = a.w / 4;
        let body = a.h.saturating_sub(2);
        for c in 0..4u8 {
            let h = first + c;
            if h > 23 {
                break;
            }
            let x = a.x + c as usize * cw;
            let at = DateHour::new(self.date, h);
            // Columns ruled apart, each under its date and hour, centred.
            if c > 0 {
                for y in a.y..a.y + a.h {
                    d.cv.put(x - 1, y, '│', Style::new(Role::White, Role::ListBg));
                }
            }
            let dh = format!("{} {}", self.date, format_time(st, h as u32 * 3600));
            d.cv.text(
                x,
                a.y,
                &format!("{:^w$}", fit(dh.trim(), cw - 1).trim_end(), w = cw - 1),
                HEADER,
            );
            let sub = match self.tl.log.get(&at) {
                Some(g) => format!(
                    "Clk {} Pol {} Dpt {}",
                    g.clock,
                    policy_number(st, &self.tl.log, at),
                    st.dayparts.get(at.date.weekday(), at.hour)
                ),
                None => "no clock".into(),
            };
            let rows = self.hour_rows(&lines, h);
            let marker_cursor = rows.first() == Some(&self.list.cursor);
            d.cv.text(
                x,
                a.y + 1,
                &fit(&sub, cw - 1),
                if marker_cursor { CURSOR } else { LABEL },
            );
            let entries: Vec<usize> = rows.iter().skip(1).copied().collect();
            let k = entries.iter().position(|r| *r == self.list.cursor);
            let top = k.map(|k| (k + 1).saturating_sub(body)).unwrap_or(0);
            for (line, row) in entries.iter().skip(top).take(body).enumerate() {
                let Line::Entry(slot) = lines[*row] else {
                    continue;
                };
                let Some(e) = self.entry(slot) else { continue };
                let style = if *row == self.list.cursor {
                    CURSOR
                } else if self.swap_from == Some(slot) {
                    BRIGHT
                } else if matches!(e.pos, ClockPos::Breaknote(_)) {
                    DIM
                } else {
                    BODY
                };
                d.cv.text(
                    x,
                    a.y + 2 + line,
                    &fit(&Self::four_text(st, e, fmt), cw - 1),
                    style,
                );
            }
        }
    }

    // -------------------------------------------------------------- split screen

    fn split_key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        let st = cx.snapshot();
        let Mode::Split(sp) = &mut self.mode else {
            return Nav::Stay;
        };
        if let Some(t) = sp.typing.as_mut() {
            match a {
                None => {
                    if let Some(c) = k.text.filter(|c| c.is_ascii_digit() || "-:".contains(*c))
                        && t.chars().count() < 13
                    {
                        t.push(c);
                    }
                }
                Some(Action::Backspace) => {
                    t.pop();
                }
                Some(Action::ClearField) => t.clear(),
                Some(Action::Open | Action::Commit) => match DateHour::parse(t.trim(), 0) {
                    Some(dh) => {
                        let lines = day_lines(&st.log, dh.date, sp.view);
                        let at = lines
                            .iter()
                            .position(|l| matches!(l, Line::Hour(a) | Line::NoClock(a) if *a == dh))
                            .unwrap_or(0);
                        sp.date = dh.date;
                        sp.list = ListState::at(at);
                        sp.typing = None;
                        sp.loaded = true;
                    }
                    None => cx.say("YYYY-MM-DD or YYYY-MM-DD:HH"),
                },
                Some(Action::Back) if !sp.loaded => self.mode = Mode::List,
                Some(Action::Back) => sp.typing = None,
                _ => {}
            }
            return Nav::Stay;
        }
        let Some(a) = a else { return Nav::Stay };
        let lines = day_lines(&st.log, sp.date, sp.view);
        let slot = match lines.get(sp.list.cursor) {
            Some(Line::Entry(s)) => Some(*s),
            _ => None,
        };
        let song = slot
            .and_then(|s| st.log.get(&s.0)?.entries.get(s.1 as usize).copied())
            .and_then(|e| e.song.map(|x| x.0));
        match a {
            Action::Back => self.mode = Mode::List,
            Action::Left | Action::Right => {
                crate::screens::report::pan(&mut sp.pan, a);
            }
            Action::Cycle => {
                sp.view = match sp.view {
                    View::Music => View::All,
                    View::All => View::Breaknotes,
                    View::Breaknotes => View::Music,
                };
                let n = day_lines(&st.log, sp.date, sp.view).len();
                sp.list.clamp(n);
            }
            Action::Columns => sp.cols = sp.cols % 4 + 1,
            Action::Columns1 => sp.cols = 1,
            Action::Columns2 => sp.cols = 2,
            Action::Columns3 => sp.cols = 3,
            Action::Columns4 => sp.cols = 4,
            Action::PrevHour | Action::NextHour | Action::HourTop => {
                sp.list.cursor = jump_in(&lines, sp.list.cursor, a);
            }
            Action::GoTo => {
                let hour = match lines.get(sp.list.cursor) {
                    Some(Line::Entry(s)) => s.0.hour,
                    Some(Line::Hour(at) | Line::NoClock(at)) => at.hour,
                    None => 0,
                };
                sp.typing = Some(DateHour::new(sp.date, hour).to_string());
            }
            Action::Open => {
                if let Some(id) = song {
                    return Nav::Push(library::card_readonly(&st, id));
                }
            }
            Action::History => {
                if let Some(id) = song {
                    return Nav::Push(history::for_song(cx, id));
                }
            }
            a => {
                sp.list.act(a, lines.len());
            }
        }
        Nav::Stay
    }

    fn draw_split(&self, d: &mut Draw, sp: &Split) {
        // This day on the left, the other on the right,
        // each under its date, a rule between them, and the split screen's keys at the foot.
        let st = d.st;
        let a = d.area;
        let foot = 2;
        let lw = a.w / 2;
        let h = a.h - foot;
        let left = Rect { w: lw, h, ..a };
        let right = Rect {
            x: a.x + lw + 1,
            w: a.w - lw - 1,
            h,
            ..a
        };
        let centred = |t: &str, w: usize| format!("{:^w$}", t);
        let lines = self.lines(st);
        let day = |date: Date| format!("{} {}", date.weekday().label(), date);
        draw_list(
            &mut d.cv,
            left,
            &centred(&day(self.date), lw),
            &self.list,
            lines.len(),
            &|i| self.line_text(st, lines[i], None),
        );
        for y in a.y..a.y + h {
            d.cv.put(a.x + lw, y, '│', Style::new(Role::White, Role::ListBg));
        }
        let other = if sp.loaded {
            day_lines(&st.log, sp.date, sp.view)
        } else {
            Vec::new()
        };
        draw_list(
            &mut d.cv,
            right,
            &if sp.typing.is_some() {
                String::new()
            } else {
                centred(&day(sp.date), right.w)
            },
            &sp.list,
            other.len(),
            &|i| {
                let (t, style) = match other[i] {
                    Line::NoClock(at) => (
                        format!(
                            "    Top of hour {:<6}  not scheduled",
                            format_time(st, at.hour as u32 * 3600)
                        ),
                        DIM,
                    ),
                    l => render_line(st, &st.log, sp.cols, l, false, false, None),
                };
                (crate::screens::report::shifted(&t, sp.pan), style)
            },
        );
        if let Some(t) = &sp.typing {
            // The date field in the upper right, the weekday beside it once it reads.
            let x = right.x + (right.w.saturating_sub(18)) / 2;
            let wd = DateHour::parse(t.trim(), 0)
                .map(|dh| dh.date.weekday().label().to_string())
                .unwrap_or_default();
            d.cv.text(x, a.y, &format!("{wd:<4}"), LABEL);
            d.cv.text(x + 4, a.y, &format!("{t:<13}"), CURSOR);
        }
        crate::screens::draw_key_lines(d, Section::SplitView, a.x + 1, a.y + h, a.w - 2, foot);
    }

    // -------------------------------------------------------------- reconciliation

    fn recon_key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        let st = cx.snapshot();
        let Mode::Reconcile { input } = &mut self.mode else {
            return Nav::Stay;
        };
        match a {
            None => {
                if let Some(c) = k
                    .text
                    .filter(|c| c.is_ascii_alphanumeric() || "#-".contains(*c))
                {
                    if input.chars().count() < 12 {
                        input.push(c.to_ascii_uppercase());
                    }
                    // Seven zeros empty the position at once.
                    if input == "0000000" {
                        input.clear();
                        self.edit(cx, Action::Unschedule);
                    }
                }
                Nav::Stay
            }
            Some(Action::Back) => {
                self.mode = Mode::List;
                Nav::Stay
            }
            Some(Action::Backspace) => {
                input.pop();
                Nav::Stay
            }
            Some(Action::ClearField) => {
                input.clear();
                Nav::Stay
            }
            Some(Action::NextField) => {
                let typed = std::mem::take(input);
                self.reconcile(cx, &st, typed.trim());
                let n = self.lines(&st).len();
                self.list.act(Action::Down, n);
                Nav::Stay
            }
            Some(Action::DeletePosition) => self.edit(cx, Action::Delete),
            Some(Action::InsertPosition) => self.edit(cx, Action::Insert),
            Some(a) => {
                input.clear();
                self.schedule_key(cx, Some(a))
            }
        }
    }

    /// Put what was typed in the New ID column into the position under the cursor.
    fn reconcile(&mut self, cx: &mut Ctx, st: &StationState, typed: &str) {
        let Some(slot) = self.cursor_slot(st) else {
            return;
        };
        let Some(e) = self.entry(slot) else { return };
        if typed.is_empty() {
            return;
        }
        match e.pos {
            ClockPos::Music { .. }
            | ClockPos::Theme(_)
            | ClockPos::Twofer
            | ClockPos::Float
            | ClockPos::Timing
            | ClockPos::Artist => {
                let id = SongId::new(typed)
                    .ok()
                    .filter(|i| st.library.contains_key(i));
                match id {
                    Some(id) if !typed.trim_start_matches('0').is_empty() => {
                        let mut ne = e;
                        ne.song = Some((id, Placed::Manual));
                        ne.dropped = None;
                        self.put_entry(st, slot, ne);
                        // A song placed by hand moves in its stack as if scheduled (Q-12).
                        if let Some(s) = st.library.get(&id) {
                            for k in s.stack_keys() {
                                let stack = self.stacks.entry(k).or_default();
                                juggler_core::stack::played(stack, &st.library, id);
                            }
                        }
                    }
                    _ => {
                        self.edit(cx, Action::Unschedule);
                        if !typed.trim_start_matches('0').is_empty() {
                            cx.say(format!("{typed} is not a song: the position is empty"));
                        }
                    }
                }
            }
            ClockPos::Breaknote(_) => {
                let n = typed.trim_start_matches('#').parse::<u32>().ok();
                match n.filter(|n| st.breaknotes.contains_key(n)) {
                    Some(n) => {
                        let mut ne = e;
                        ne.pos = ClockPos::Breaknote(n);
                        self.put_entry(st, slot, ne);
                    }
                    // Q-90: a breaknote line cannot be left empty.
                    None => cx.say(format!("No breaknote {typed}")),
                }
            }
        }
    }

    fn draw_recon(&self, d: &mut Draw, input: &str) {
        let st = d.st;
        let a = d.area;
        let lines = self.lines(st);
        let header = format!(
            "New ID    {}",
            " #|Mu ID     CLPack Title                   Artist"
        );
        draw_list(&mut d.cv, a, &header, &self.list, lines.len(), &|i| {
            let (t, style) = self.line_text(st, lines[i], None);
            let new = if i == self.list.cursor {
                format!("{input:<9}_")
            } else {
                " ".repeat(10)
            };
            (format!("{new}{t}"), style)
        });
    }
}

/// One line of a day's list. `marked`: picked up or chosen to swap; `hl`: a candidate shown
/// in place.
fn render_line(
    st: &StationState,
    log: &BTreeMap<DateHour, GeneratedHour>,
    cols: u8,
    l: Line,
    marked: bool,
    hl: bool,
    graph: Option<(Graph, &find::Scale)>,
) -> (String, Style) {
    match l {
        Line::NoClock(at) => (
            format!("── {} no clock ──", format_time(st, at.hour as u32 * 3600)),
            DIM,
        ),
        Line::Hour(at) => {
            let h = &log[&at];
            let dp = st.dayparts.get(at.date.weekday(), at.hour);
            (
                format!(
                    "    Top of hour {:<6}  Clock {:<3}  Current policy {}  Current daypart {}",
                    format_time(st, at.hour as u32 * 3600),
                    h.clock,
                    policy_number(st, log, at),
                    dp
                ),
                // The top of an hour: red on a white band.
                Style::new(Role::TitleBg, Role::White),
            )
        }
        Line::Entry(slot) => {
            let h = &log[&slot.0];
            let e = h.entries[slot.1 as usize];
            let mus = h.entries[..=slot.1 as usize]
                .iter()
                .filter(|x| x.pos.is_music())
                .count();
            let mark = if marked { '»' } else { ' ' };
            match e.pos {
                ClockPos::Breaknote(n) => {
                    let b = st.breaknotes.get(&n);
                    let stop = if b.is_some_and(|b| b.stopset) {
                        "  STOPSET"
                    } else {
                        ""
                    };
                    (
                        format!(
                            "{mark}{:>2}|     #{n:<5}  {}{stop}  {}",
                            slot.1 + 1,
                            b.map(|b| b.text.as_str()).unwrap_or("?"),
                            b.map(|b| b.runtime.to_string()).unwrap_or_default()
                        ),
                        // Breaknotes on a green band.
                        Style::new(Role::ListBg, Role::EventBg),
                    )
                }
                pos => {
                    let req = match pos {
                        ClockPos::Music { cat, level } => {
                            format!("{cat}{}", level.map(|l| l.to_string()).unwrap_or_default())
                        }
                        other => other.to_string(),
                    };
                    match e
                        .song
                        .and_then(|(id, p)| st.library.get(&id).map(|s| (s, p)))
                    {
                        None => (
                            format!(
                                "{mark}{:>2}|{:>2} ------- {req:<6} (empty)",
                                slot.1 + 1,
                                mus
                            ),
                            WARN,
                        ),
                        Some((s, placed)) => {
                            let data = match (graph, cols) {
                                (Some((g, sc)), _) => find::bar(s, g, sc, 24),
                                (_, 1) => format!(
                                    "{:<3} {:<2} {:<5} {}",
                                    s.tempo.as_deref().unwrap_or(""),
                                    s.mood.map(|m| m.to_string()).unwrap_or_default(),
                                    s.sound_codes,
                                    s.artist_groups
                                ),
                                (_, 2) => format!(
                                    "{:<2} {}",
                                    s.energy.map(|m| m.to_string()).unwrap_or_default(),
                                    s.daypart_grid.map(|g| g.to_string()).unwrap_or_default()
                                ),
                                (_, 3) => format!(
                                    "{:<8} {:<4} {}",
                                    s.intros
                                        .iter()
                                        .map(|i| i.map(|x| x.to_string()).unwrap_or_default())
                                        .collect::<Vec<_>>()
                                        .join("/"),
                                    s.ending.as_deref().unwrap_or(""),
                                    s.runtime
                                ),
                                _ => match (placed, e.dropped) {
                                    (Placed::Automatic, Some(r)) => format!("dropped {r}"),
                                    (Placed::Automatic, None) => String::new(),
                                    (p, _) => p.code().to_string(),
                                },
                            };
                            let style = if hl {
                                Style::new(Role::ListBg, Role::Bright)
                            } else if e.dropped.is_some() {
                                Style::new(Role::Warning, Role::ListBg)
                            } else {
                                BRIGHT
                            };
                            (
                                format!(
                                    "{mark}{:>2}|{:>2} {:<7}{}{}{:>4} {:<23} {:<21} {data}",
                                    slot.1 + 1,
                                    mus,
                                    s.id.to_string(),
                                    s.category,
                                    s.level,
                                    s.packet.map(|p| p.to_string()).unwrap_or("0".into()),
                                    fit(&s.title, 23),
                                    fit(&s.artist1, 21)
                                ),
                                style,
                            )
                        }
                    }
                }
            }
        }
    }
}

/// The breaknotes by text, as the breaknotes window lists them.
fn breaknotes_by_text(st: &StationState) -> Vec<&juggler_core::clock::Breaknote> {
    let mut v: Vec<_> = st.breaknotes.values().collect();
    v.sort_by(|a, b| {
        a.text
            .to_lowercase()
            .cmp(&b.text.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    v
}

impl Manual {
    /// The graph scale for the graph showing, if one is.
    fn rescale(&mut self, st: &StationState) {
        if self.cols > 10 {
            self.scale = find::scale(st, Graph::ALL[(self.cols - 11) as usize]);
        }
    }

    /// The music position under the cursor.
    fn music_slot(&self, st: &StationState) -> Option<Slot> {
        self.cursor_slot(st)
            .filter(|s| self.entry(*s).is_some_and(|e| e.pos.is_music()))
    }

    /// The songs the Q filter looks at for the position.
    fn q_songs(&self, st: &StationState, s: Slot) -> Vec<SongId> {
        let key = self
            .request(s)
            .unwrap_or(LevelKey::new(CatCode::new('A').expect("a code"), 1));
        find::q_source(st, key, self.params.q_source(), &self.params.criteria())
    }

    /// The value step of the Q filter.
    fn q_values(&mut self, cx: &mut Ctx, st: &StationState, q: QChar) -> Nav {
        let Some(s) = self.music_slot(st) else {
            return Nav::Stay;
        };
        self.q = Some(q);
        match q {
            QChar::Opener => {
                self.q_open(cx, st, s, q, QValue::AnyOpener, "any opener".into());
                Nav::Stay
            }
            QChar::Runtime => {
                let mut items: Vec<String> = find::RUNTIME_RANGES
                    .iter()
                    .map(|r| r.0.to_string())
                    .collect();
                items.push("Specific times".into());
                Nav::Pick {
                    title: "Filter on runtime".into(),
                    items,
                    cursor: 0,
                    id: Q_VALUE,
                }
            }
            _ => {
                let values = find::q_values(st, &self.q_songs(st, s), q);
                if values.is_empty() {
                    cx.say("No matches found");
                    return Nav::Stay;
                }
                Nav::Pick {
                    title: format!("Filter on {}", q.label().to_lowercase()),
                    items: values,
                    cursor: 0,
                    id: Q_VALUE,
                }
            }
        }
    }

    fn q_open(
        &mut self,
        cx: &mut Ctx,
        st: &StationState,
        s: Slot,
        q: QChar,
        v: QValue,
        what: String,
    ) {
        let songs = find::q_filter(st, &self.q_songs(st, s), q, &v);
        if songs.is_empty() {
            cx.say("No matches found");
            return;
        }
        let key = self.request(s).unwrap_or(st.library[&songs[0]].key());
        let title = format!("{}: {what}, most rested", q.label());
        self.open_cands(st, s, key, title, songs, true);
    }

    /// F7, as the parameters say.
    fn history_of(&mut self, cx: &mut Ctx, st: &StationState, s: &Song) -> Nav {
        use juggler_core::histmap::{Display, Selection};
        let by = |pred: &dyn Fn(&Song) -> bool| -> Vec<SongId> {
            st.library
                .values()
                .filter(|x| pred(x))
                .map(|x| x.id)
                .collect()
        };
        let sel = match self.params.history() {
            "title" => Selection::Title(s.title.clone()),
            "artist" => Selection::Artist(s.artist1.clone()),
            "album" => match &s.album {
                Some(a) => Selection::Ids(by(&|x| x.album.as_ref() == Some(a))),
                None => {
                    cx.say("No matches found");
                    return Nav::Stay;
                }
            },
            "artist group" => {
                if s.artist_groups.is_empty() {
                    cx.say("No matches found");
                    return Nav::Stay;
                }
                Selection::Ids(by(&|x| {
                    x.artist_groups.chars().any(|g| s.artist_groups.contains(g))
                }))
            }
            "browse list" => return crate::screens::browse::pick_list(cx),
            _ => return Nav::Push(history::for_song(cx, s.id)),
        };
        Nav::Push(history::for_selection(cx, &sel, Display::Combined))
    }

    /// Songs for T and 2, without the levels the hour's policy sets to N when the parameters
    /// say so.
    fn special_filter(
        &self,
        st: &StationState,
        s: Slot,
        which: juggler_core::themes::Scheduler,
        songs: Vec<SongId>,
    ) -> Vec<SongId> {
        if !self.params.themes() {
            return songs;
        }
        let n = policy_number(st, &self.tl.log, s.0);
        let set = st.policy.set(n).special.get(which);
        songs
            .into_iter()
            .filter(|id| {
                st.library
                    .get(id)
                    .is_some_and(|x| set.groups.contains_key(&x.key_at(st, s.0)))
            })
            .collect()
    }

    /// The emergency log: every hour of the day, songs and breaknotes, each line
    /// as the screen shows it.
    fn emergency(&self, st: &StationState) -> Vec<String> {
        let mut out = Vec::new();
        let graph = (self.cols > 10).then(|| (Graph::ALL[(self.cols - 11) as usize], &self.scale));
        for l in day_lines(&self.tl.log, self.date, View::All) {
            match l {
                Line::Hour(at) | Line::NoClock(at) => {
                    if !out.is_empty() {
                        out.push(String::new());
                    }
                    out.push(format!(
                        "{}  {}  {} {}  {}",
                        st.info.call_letters,
                        st.info.slogan,
                        [
                            "Monday",
                            "Tuesday",
                            "Wednesday",
                            "Thursday",
                            "Friday",
                            "Saturday",
                            "Sunday"
                        ][at.date.weekday().index()],
                        at.date,
                        format_time(st, at.hour as u32 * 3600)
                    ));
                }
                l => out.push(render_line(st, &self.tl.log, self.cols, l, false, false, graph).0),
            }
        }
        out
    }
}

/// Leaving a day with unsaved edits: F2 saves, F3 discards, Esc stays (SPEC section 8).
#[derive(Debug)]
pub struct LeaveDay {
    id: u32,
}

impl LeaveDay {
    /// The same choice for another screen: the answer is Picked(0) to save, Picked(1) to discard.
    pub fn with_id(id: u32) -> LeaveDay {
        LeaveDay { id }
    }
}

impl Screen for LeaveDay {
    fn section(&self) -> Section {
        Section::LeaveDay
    }
    fn title(&self) -> String {
        "Unsaved edits".into()
    }
    fn modal(&self) -> bool {
        true
    }
    fn key(&mut self, _: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        match a {
            Some(Action::Commit) => Nav::Answer(self.id, Answer::Picked(0)),
            Some(Action::Discard) => Nav::Answer(self.id, Answer::Picked(1)),
            Some(Action::Back) => Nav::Pop,
            _ => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 44, 5);
        dialog(&mut d.cv, r, Some("Unsaved edits"));
        d.cv.text(r.x + 2, r.y + 2, "F2 saves, F3 discards, Esc stays", BRIGHT);
        let _ = (CURSOR, HEADER);
    }
}
