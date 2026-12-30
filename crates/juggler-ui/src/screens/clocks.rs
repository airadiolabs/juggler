//! Clocks: the clock list and editor, breaknotes, clock assignments.

use juggler_core::clock::{
    Breaknote, Clock, ClockPos, PosRules, Status, encode_position, parse_position,
};
use juggler_core::rules::context::Timeline;
use juggler_core::{Change, ChangeSet, ClockCode, Runtime, StationState, Weekday};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, Nav, Rect, Screen};
use crate::screens::centered;
use crate::widgets::{
    BODY, DIM, Field, Form, Grid, Kind, ListState, PANEL, dialog, draw_list, fit,
};

pub fn clocks(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(Clocks {
        list: ListState::default(),
    }))
}
/// Add clocks: the new clock's code, then its editor.
pub fn add(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(AddClock {
        form: Form::new(vec![Field::new("New clock code", Kind::Upper(2), "")]),
    }))
}

#[derive(Debug)]
pub struct AddClock {
    form: Form,
}

impl Screen for AddClock {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Add a clock".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Two characters; F2 opens the new clock".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match ClockCode::parse(&self.form.get(0)) {
                Ok(c) if cx.st().clocks.contains_key(&c) => {
                    cx.say(format!("Clock {c} exists; Edit/delete clocks opens it"));
                    Nav::Stay
                }
                Ok(c) => Nav::Replace(Box::new(ClockEditor::new(Clock {
                    rules: Vec::new(),
                    artists: Vec::new(),
                    policy: None,
                    code: c,
                    name: String::new(),
                    positions: Vec::new(),
                    floating: Default::default(),
                    edited: None,
                }))),
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = crate::screens::centered(d.area, 40, 5);
        let top = crate::widgets::dialog(&mut d.cv, r, Some("Add a clock"));
        self.form.draw(&mut d.cv, r.x + 2, top + 1, 18);
    }
}

pub fn breaknotes(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(Breaknotes {
        list: ListState::default(),
    }))
}
pub fn assignment(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(Assignment {
        grid: grid_cells(cx.st(), 1),
        no: 1,
    }))
}

/// Clock assignment grid `n` (1–9) of the station.
fn stored_grid(st: &StationState, n: u8) -> Option<&juggler_core::clock::Assignment> {
    if n <= 1 {
        Some(&st.assignment)
    } else {
        st.grids.more.get(&n)
    }
}

fn grid_cells(st: &StationState, n: u8) -> Grid {
    // The screen draws the hours itself and rules a line between the days.
    let mut grid = Grid::week(2);
    grid.upper = false;
    grid.col_labels = vec![String::new(); 24];
    grid.spaced = true;
    if let Some(a) = stored_grid(st, n) {
        for day in Weekday::ALL {
            for h in 0..24u8 {
                if let Some(c) = a.get(day, h) {
                    grid.cells[day.index()][h as usize] = c.to_string();
                }
            }
        }
    }
    grid
}

/// Total projected time of a clock: song positions at their category/level's average runtime
///, breaknotes at their own.
pub fn clock_total(st: &StationState, tl: &Timeline, positions: &[ClockPos]) -> u32 {
    positions
        .iter()
        .map(|p| tl.entry_runtime(st, *p, None))
        .sum()
}

// ------------------------------------------------------------------ clock list

#[derive(Debug)]
pub struct Clocks {
    list: ListState,
}

const NEW_CLOCK: u32 = 1;
const DROP_CLOCK: u32 = 2;

impl Screen for Clocks {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::EditList
    }
    fn title(&self) -> String {
        "Clocks".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let codes: Vec<ClockCode> = cx.st().clocks.keys().copied().collect();
        match a {
            Some(Action::Back) | Some(Action::Commit) => Nav::Pop,
            Some(Action::Insert) => Nav::Prompt {
                label: "New clock code (two characters)".into(),
                value: String::new(),
                max: 2,
                id: NEW_CLOCK,
            },
            Some(Action::Open) if !codes.is_empty() => {
                let c = cx.st().clocks[&codes[self.list.cursor]].clone();
                Nav::Push(Box::new(ClockEditor::new(c)))
            }
            Some(Action::Delete) if !codes.is_empty() => {
                let c = codes[self.list.cursor];
                let used = cx
                    .st()
                    .assignment
                    .cells
                    .values()
                    .filter(|x| **x == c)
                    .count();
                Nav::Confirm {
                    text: format!(
                        "Delete clock {c}?{}",
                        if used > 0 {
                            format!("\nIt is assigned to {used} hours, which will have no clock.")
                        } else {
                            String::new()
                        }
                    ),
                    id: DROP_CLOCK,
                }
            }
            Some(a) => {
                self.list.act(a, codes.len());
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        match (id, a) {
            (NEW_CLOCK, Answer::Text(t)) => match ClockCode::parse(&t) {
                Ok(c) if cx.st().clocks.contains_key(&c) => {
                    cx.say(format!("Clock {c} exists"));
                    Nav::Stay
                }
                Ok(c) => Nav::Push(Box::new(ClockEditor::new(Clock {
                    rules: Vec::new(),
                    artists: Vec::new(),
                    policy: None,
                    code: c,
                    name: String::new(),
                    positions: Vec::new(),
                    floating: Default::default(),
                    edited: None,
                }))),
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            (DROP_CLOCK, Answer::Yes) => {
                if let Some(c) = cx.st().clocks.keys().nth(self.list.cursor).copied() {
                    let mut cs = ChangeSet::one(Change::RemoveClock(c));
                    // Take it out of every assignment grid.
                    let st = cx.st();
                    let grids = std::iter::once((1u8, &st.assignment))
                        .chain(st.grids.more.iter().map(|(g, a)| (*g, a)));
                    for (grid, a) in grids {
                        for (&(day, hour), &x) in &a.cells {
                            if x == c {
                                cs.push(Change::SetAssignment {
                                    grid,
                                    day,
                                    hour,
                                    clock: None,
                                });
                            }
                        }
                    }
                    cx.commit(cs);
                }
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        let st = d.st;
        let tl = Timeline::around(st, juggler_core::Date(0), juggler_core::Date(0));
        let clocks: Vec<&Clock> = st.clocks.values().collect();
        // A window of the clocks over the Clocks menu.
        let r = crate::screens::centered(d.area, 76, d.area.h.saturating_sub(2));
        let top = crate::widgets::dialog(&mut d.cv, r, Some("Edit/delete a clock"));
        let inner = Rect {
            x: r.x + 1,
            y: top,
            w: r.w - 2,
            h: r.y + r.h - 1 - top,
        };
        draw_list(
            &mut d.cv,
            inner,
            "Code Clock name                Positions  Total  Hours  Edited",
            &self.list,
            clocks.len(),
            &|i| {
                let c = clocks[i];
                let used = st
                    .assignment
                    .cells
                    .values()
                    .filter(|x| **x == c.code)
                    .count();
                let total = Runtime(clock_total(st, &tl, &c.positions));
                (
                    format!(
                        " {:<3} {:<25} {:>9}  {:>5}  {used:>5}  {}",
                        c.code.to_string(),
                        fit(&c.name, 24),
                        c.positions.len(),
                        total.to_string(),
                        c.edited.map(|d| d.to_string()).unwrap_or_default()
                    ),
                    BODY,
                )
            },
        );
    }
}

// ------------------------------------------------------------------ clock editor

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClockView {
    All,
    Music,
    Breaknotes,
}

#[derive(Debug)]
pub struct ClockEditor {
    clock: Clock,
    /// Row 0 is the name; rows 1… are positions (filtered by the view).
    list: ListState,
    view: ClockView,
    carrying: bool,
}

const EDIT_NAME: u32 = 10;
const EDIT_POS: u32 = 11;
const PICK_TYPE: u32 = 12;
const PICK_NOTE: u32 = 13;
const USE_POLICY: u32 = 14;
const EDIT_RULES: u32 = 15;

impl ClockEditor {
    fn new(mut clock: Clock) -> ClockEditor {
        // Rules stay parallel to positions through every edit.
        clock
            .rules
            .resize(clock.positions.len(), PosRules::default());
        let cursor = if clock.positions.is_empty() { 0 } else { 1 };
        ClockEditor {
            clock,
            list: ListState::at(cursor),
            view: ClockView::All,
            carrying: false,
        }
    }

    /// Indices into the clock's positions shown in the current view.
    fn shown(&self) -> Vec<usize> {
        self.clock
            .positions
            .iter()
            .enumerate()
            .filter(|(_, p)| match self.view {
                ClockView::All => true,
                ClockView::Music => p.is_music(),
                ClockView::Breaknotes => matches!(p, ClockPos::Breaknote(_)),
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Floating positions on the clock: its floating clock requests.
    fn floats(&self) -> usize {
        self.clock
            .positions
            .iter()
            .filter(|p| **p == ClockPos::Float)
            .count()
    }

    /// The position index under the cursor, if a position row.
    fn current(&self) -> Option<usize> {
        self.list
            .cursor
            .checked_sub(1)
            .and_then(|i| self.shown().get(i).copied())
    }

    fn insert_at(&self) -> usize {
        self.current().unwrap_or(self.clock.positions.len())
    }

    /// Put the cursor on position `i`, switching to the full view if it is hidden.
    fn focus_position(&mut self, i: usize) {
        if !self.shown().contains(&i) {
            self.view = ClockView::All;
        }
        if let Some(p) = self.shown().iter().position(|x| *x == i) {
            self.list.cursor = p + 1;
        }
    }
}

impl Screen for ClockEditor {
    fn section(&self) -> Section {
        Section::ClockEditor
    }
    fn title(&self) -> String {
        format!("Clock {}/{}", self.clock.code, self.clock.name)
    }
    fn status(&self, _: &StationState) -> String {
        // The total time is at the foot of the screen.
        let view = match self.view {
            ClockView::All => "all",
            ClockView::Music => "music only",
            ClockView::Breaknotes => "breaknotes only",
        };
        format!(
            "{} positions, view: {view}{}{}  F8 position rules, F3 floating",
            self.clock.positions.len(),
            self.clock
                .policy
                .map(|p| format!("  use policy {p}"))
                .unwrap_or_default(),
            if self.carrying { "  carrying" } else { "" }
        )
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let rows = self.shown().len() + 1;
        match a {
            Some(Action::ClockAnalysis) => {
                Nav::Push(crate::screens::report::Report::boxed(
                    format!("Clock analysis {}", self.clock.code),
                    juggler_core::policytools::clock_report(cx.st(), &self.clock),
                ))
            }
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                if self.clock.positions.len() > juggler_core::clock::CLOCK_POSITIONS_MAX {
                    cx.say("A clock holds at most 99 positions");
                    return Nav::Stay;
                }
                // A category artist position names its artist (Q-121).
                if let Some(i) = (0..self.clock.positions.len()).find(|i| {
                    self.clock.positions[*i] == ClockPos::Artist
                        && self.clock.rules_at(*i).artist.is_none()
                }) {
                    self.focus_position(i);
                    cx.say("A & position needs an artist: F8 position rules");
                    return Nav::Stay;
                }
                // Floating positions need floating rules that cover them.
                let floats = self.floats();
                if floats > self.clock.floating.total_quota() as usize {
                    cx.say(format!(
                        "{floats} floating positions need a total quota of {floats}: F3 floating rules"
                    ));
                    return Nav::Stay;
                }
                let mut c = self.clock.clone();
                c.edited = Some(cx.env.today);
                cx.commit(ChangeSet::one(Change::PutClock(c)));
                Nav::Pop
            }
            Some(Action::Open) if self.list.cursor == 0 => Nav::Prompt {
                label: "Clock name".into(),
                value: self.clock.name.clone(),
                max: juggler_core::clock::CLOCK_NAME_MAX,
                id: EDIT_NAME,
            },
            Some(Action::Open) if self.carrying => {
                self.carrying = false;
                Nav::Stay
            }
            Some(Action::Open) => match self.current() {
                Some(i) => Nav::Prompt {
                    label: "Position: A1, A (by proportion), A* (search levels), #3, * floating, # timing, & artist; rules in {…}"
                        .into(),
                    value: encode_position(self.clock.positions[i], &self.clock.rules_at(i)),
                    max: 80,
                    id: EDIT_POS,
                },
                None => Nav::Stay,
            },
            Some(Action::PositionRules) => match self.current() {
                Some(i) => Nav::Push(Box::new(PosRulesForm::new(cx.st(), &self.clock, i))),
                None => Nav::Stay,
            },
            Some(Action::FloatingRules) => Nav::Push(Box::new(
                crate::screens::floating::FloatScreen::new(
                    cx.st(),
                    self.clock.code,
                    &self.clock.floating,
                    self.floats(),
                ),
            )),
            Some(Action::UsePolicy) => Nav::Prompt {
                label: "Use policy for this clock, 1–9 (blank: the policy grid)".into(),
                value: self.clock.policy.map(|p| p.to_string()).unwrap_or_default(),
                max: 1,
                id: USE_POLICY,
            },
            Some(Action::Insert) => Nav::Pick {
                title: "Insert".into(),
                items: vec!["Music position".into(), "Breaknote".into()],
                cursor: 0,
                id: PICK_TYPE,
            },
            Some(Action::Delete) => {
                if let Some(i) = self.current() {
                    self.clock.positions.remove(i);
                    self.clock.rules.remove(i);
                    self.list.clamp(self.shown().len() + 1);
                }
                Nav::Stay
            }
            // F5 in the category field lists position types; on a breaknote it lists breaknotes.
            Some(Action::PickList) => match self.current().map(|i| self.clock.positions[i]) {
                Some(ClockPos::Breaknote(_)) => {
                    let items = cx
                        .st()
                        .breaknotes
                        .values()
                        .map(|b| format!("#{} {}", b.id, b.text))
                        .collect();
                    Nav::Pick {
                        title: "Breaknotes".into(),
                        items,
                        cursor: 0,
                        id: PICK_NOTE,
                    }
                }
                _ => Nav::Pick {
                    title: "Insert".into(),
                    items: vec!["Music position".into(), "Breaknote".into()],
                    cursor: 0,
                    id: PICK_TYPE,
                },
            },
            Some(Action::Cycle) => {
                self.view = match self.view {
                    ClockView::All => ClockView::Music,
                    ClockView::Music => ClockView::Breaknotes,
                    ClockView::Breaknotes => ClockView::All,
                };
                self.list = ListState::at(1);
                Nav::Stay
            }
            Some(Action::WhereUsed) => {
                let used: Vec<String> = cx
                    .st()
                    .assignment
                    .cells
                    .iter()
                    .filter(|(_, c)| **c == self.clock.code)
                    .map(|((d, h), _)| format!("{} {h}", d.short()))
                    .collect();
                cx.say(if used.is_empty() {
                    "Not assigned anywhere".to_string()
                } else {
                    format!("Assigned: {}", used.join(", "))
                });
                Nav::Stay
            }
            Some(Action::Carry) => {
                self.carrying = self.current().is_some() && !self.carrying;
                Nav::Stay
            }
            Some(a) => {
                let from = self.current();
                self.list.act(a, rows);
                if self.carrying && self.view == ClockView::All {
                    if let (Some(f), Some(t)) = (from, self.current())
                        && f != t
                    {
                        let p = self.clock.positions.remove(f);
                        self.clock.positions.insert(t, p);
                        let r = self.clock.rules.remove(f);
                        self.clock.rules.insert(t, r);
                    } else if self.list.cursor == 0 {
                        self.list.cursor = 1;
                    }
                }
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        match (id, a) {
            (EDIT_NAME, Answer::Text(t)) => self.clock.name = t,
            (crate::screens::floating::FLOAT_RULES, Answer::Text(t)) => {
                match juggler_core::floating::FloatRules::parse(&t) {
                    Ok(f) => {
                        self.clock.floating = f;
                        cx.say("Floating rules kept; F2 saves the clock");
                    }
                    Err(e) => cx.say(e),
                }
            }
            (EDIT_RULES, Answer::Text(t)) => {
                // From the position rules form: the rules, then the clock artist's name.
                let (rules, artist) = t.split_once('\u{1f}').unwrap_or((&t, ""));
                if let (Some(i), Ok(mut r)) = (self.current(), PosRules::parse(rules)) {
                    r.search_levels = self.clock.rules_at(i).search_levels || r.search_levels;
                    r.artist = if artist.is_empty() {
                        None
                    } else {
                        let at = match self.clock.artists.iter().position(|a| a == artist) {
                            Some(at) => at,
                            None => {
                                self.clock.artists.push(artist.to_string());
                                self.clock.artists.len() - 1
                            }
                        };
                        Some(at as u16)
                    };
                    self.clock.rules[i] = r;
                }
            }
            (USE_POLICY, Answer::Text(t)) => match t.trim() {
                "" => self.clock.policy = None,
                v => match v.parse::<u8>() {
                    Ok(n) if (1..=9).contains(&n) => self.clock.policy = Some(n),
                    _ => cx.say("A policy is 1–9"),
                },
            },
            (EDIT_POS, Answer::Text(t)) => match parse_position(&t) {
                Ok((p, r)) => {
                    if let Err(e) =
                        check(cx.st(), p).and_then(|_| check_rules(cx.st(), &self.clock, &r))
                    {
                        cx.say(e);
                    } else if let Some(i) = self.current() {
                        self.clock.positions[i] = p;
                        self.clock.rules[i] = r;
                    }
                }
                Err(e) => cx.say(e),
            },
            (PICK_TYPE, Answer::Picked(0)) => {
                let cat = cx.st().policy.categories.keys().next().copied();
                match cat {
                    Some(c) => {
                        let at = self.insert_at();
                        self.clock.positions.insert(
                            at,
                            ClockPos::Music {
                                cat: c,
                                level: Some(1),
                            },
                        );
                        self.clock.rules.insert(at, PosRules::default());
                        self.focus_position(at);
                        return Nav::Prompt {
                            label: "Position: A1, A (level by proportion), A* (search levels); rules in {…}".into(),
                            value: format!("{c}1"),
                            max: 80,
                            id: EDIT_POS,
                        };
                    }
                    None => cx.say("Add a category first"),
                }
            }
            (PICK_TYPE, Answer::Picked(_)) => {
                let items = cx
                    .st()
                    .breaknotes
                    .values()
                    .map(|b| format!("#{} {}", b.id, b.text))
                    .collect::<Vec<_>>();
                if items.is_empty() {
                    cx.say("Add a breaknote first");
                    return Nav::Stay;
                }
                let at = self.insert_at();
                let first = *cx.st().breaknotes.keys().next().unwrap();
                self.clock.positions.insert(at, ClockPos::Breaknote(first));
                self.clock.rules.insert(at, PosRules::default());
                self.focus_position(at);
                return Nav::Pick {
                    title: "Breaknotes".into(),
                    items,
                    cursor: 0,
                    id: PICK_NOTE,
                };
            }
            (PICK_NOTE, Answer::Picked(i)) => {
                if let (Some(n), Some(at)) =
                    (cx.st().breaknotes.keys().nth(i).copied(), self.current())
                {
                    self.clock.positions[at] = ClockPos::Breaknote(n);
                }
            }
            _ => {}
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let st = d.st;
        let tl = Timeline::around(st, juggler_core::Date(0), juggler_core::Date(0));
        let shown = self.shown();
        let mut music_no = vec![0; self.clock.positions.len()];
        let mut m = 0;
        for (i, p) in self.clock.positions.iter().enumerate() {
            if p.is_music() {
                m += 1;
                music_no[i] = m;
            }
        }
        // Position and music number, category, level and
        // its name, the item number, the runtime and the breaknote, event, theme or artist;
        // the clock's total time at the foot.
        let a = d.area;
        let total = Runtime(clock_total(st, &tl, &self.clock.positions));
        d.cv.text(
            a.x + 1,
            a.y + a.h - 1,
            &format!("Total time {total}"),
            crate::widgets::LABEL,
        );
        draw_list(
            &mut d.cv,
            Rect { h: a.h - 1, ..a },
            " #|Mu C L Category name    Item #  Runtime Breaknote/event/theme/artist",
            &self.list,
            shown.len() + 1,
            &|row| {
                if row == 0 {
                    return (format!("   Clock name: {}", self.clock.name), PANEL);
                }
                let i = shown[row - 1];
                let p = self.clock.positions[i];
                let rt = Runtime(tl.entry_runtime(st, p, None));
                let mark = if self.carrying && row == self.list.cursor {
                    '»'
                } else {
                    ' '
                };
                match p {
                    ClockPos::Music { cat, level } => {
                        let name = st
                            .policy
                            .categories
                            .get(&cat)
                            .map(|c| c.name.as_str())
                            .unwrap_or("?");
                        let r = self.clock.rules_at(i);
                        let lvl = if r.search_levels {
                            "*".to_string()
                        } else {
                            level.map(|l| l.to_string()).unwrap_or_else(|| "-".into())
                        };
                        let mut no_search = r;
                        no_search.search_levels = false;
                        (
                            format!(
                                "{mark}{:>2}|{:>2} {cat} {lvl:<1} {:<16}        {:>6}  {}",
                                i + 1,
                                music_no[i],
                                fit(name, 16),
                                rt.to_string(),
                                no_search.encode()
                            ),
                            BODY,
                        )
                    }
                    ClockPos::Theme(_)
                    | ClockPos::Twofer
                    | ClockPos::Float
                    | ClockPos::Timing
                    | ClockPos::Artist => {
                        let name = match p {
                            ClockPos::Theme(Some(t)) => st
                                .themes
                                .get(&t)
                                .map(|x| format!("Theme: {}", x.name))
                                .unwrap_or_else(|| "Theme ?".into()),
                            ClockPos::Theme(None) => "Rolling theme".into(),
                            ClockPos::Float => "Floating".into(),
                            ClockPos::Timing => "Timing".into(),
                            ClockPos::Artist => self
                                .clock
                                .rules_at(i)
                                .artist
                                .and_then(|a| self.clock.artists.get(a as usize))
                                .map(|a| format!("Artist: {a}"))
                                .unwrap_or_else(|| "Artist ? (F8 names it)".into()),
                            _ => "Twofer".into(),
                        };
                        (
                            format!(
                                "{mark}{:>2}|{:>2} {:<3} {:<16}        {:>6}  {name} {}",
                                i + 1,
                                music_no[i],
                                p.to_string(),
                                "",
                                rt.to_string(),
                                self.clock.rules_at(i).encode()
                            ),
                            BODY,
                        )
                    }
                    ClockPos::Breaknote(n) => {
                        let b = st.breaknotes.get(&n);
                        let text = b.map(|b| b.text.as_str()).unwrap_or("?");
                        // A stopset shows "--" where a song shows its music number.
                        let stop = if b.is_some_and(|b| b.stopset) {
                            "--"
                        } else {
                            "  "
                        };
                        (
                            format!(
                                "{mark}{:>2}|{stop} b 1 {:<16} {n:>6} {:>6}  {text} {}",
                                i + 1,
                                "Breaknote",
                                rt.to_string(),
                                self.clock.rules_at(i).encode()
                            ),
                            DIM,
                        )
                    }
                }
            },
        );
    }
}

/// Position rules refer to things that exist.
fn check_rules(st: &StationState, clock: &Clock, r: &PosRules) -> Result<(), String> {
    if let Some((c, ..)) = r.fallback
        && !st.policy.categories.contains_key(&c)
    {
        return Err(format!("No category {c} to fall back to"));
    }
    if r.artist.is_some_and(|a| a as usize >= clock.artists.len()) {
        return Err("Set a clock artist with F8, by name".into());
    }
    Ok(())
}

/// The rules of one clock position, field by field.
#[derive(Debug)]
pub struct PosRulesForm {
    form: Form,
    music: bool,
}

const STATUSES: [&str; 5] = ["Normal", "Drop", "Add", "Unscheduled", "Fixed"];

impl PosRulesForm {
    fn new(_st: &StationState, clock: &Clock, i: usize) -> PosRulesForm {
        let r = clock.rules_at(i);
        // Theme, twofer, floating, timing and artist positions are music positions too.
        let music = clock.positions[i].is_music();
        let not = |b: bool| if b { "!" } else { "" };
        let opener = r
            .opener
            .map(|(n, c)| format!("{}{}", not(n), c as char))
            .unwrap_or_default();
        let sound = r
            .sound
            .map(|(n, c)| {
                let codes: String = c.iter().filter(|b| **b != 0).map(|b| *b as char).collect();
                format!("{}{codes}", not(n))
            })
            .unwrap_or_default();
        let mood = r
            .mood
            .map(|(lo, hi)| match (lo, hi) {
                (a, b) if a == b => a.to_string(),
                (a, 5) => format!("{a}+"),
                (a, b) => format!("{a}{b}"),
            })
            .unwrap_or_default();
        let pattern = r
            .pattern
            .map(|(p, f)| match f {
                Some(f) => format!("{p}/{f}"),
                None => p.to_string(),
            })
            .unwrap_or_default();
        let (status, order) = match r.status {
            Status::Normal => ("Normal", String::new()),
            Status::Drop(o) => ("Drop", o.to_string()),
            Status::Add(o) => ("Add", o.to_string()),
            Status::Unscheduled => ("Unscheduled", String::new()),
            Status::Fixed => ("Fixed", String::new()),
        };
        let fallback = r
            .fallback
            .map(|(c, l, search)| match (l, search) {
                (_, true) => format!("{c}*"),
                (Some(l), _) => format!("{c}{l}"),
                (None, _) => c.to_string(),
            })
            .unwrap_or_default();
        let artist = r
            .artist
            .and_then(|a| clock.artists.get(a as usize).cloned())
            .unwrap_or_default();
        let exact = r
            .exact
            .map(|t| format!("{}:{:02}", t / 60, t % 60))
            .unwrap_or_default();
        PosRulesForm {
            music,
            form: Form::new(vec![
                Field::new("Exact time M:SS", Kind::Text(5), &exact),
                Field::new("Opener (O, !O, *, !*)", Kind::Text(2), &opener),
                Field::new("Sound codes (BM, !BM)", Kind::Text(3), &sound),
                Field::new("Mood (5, 3+, 13)", Kind::Text(2), &mood),
                Field::new("Pattern (3 or 3/2)", Kind::Text(3), &pattern),
                Field::new("Status", Kind::Toggle(STATUSES.to_vec()), status),
                Field::new("  order 1–9", Kind::Digits(1), &order),
                Field::new("Fallback (S1, S, S*)", Kind::Text(2), &fallback),
                Field::new("Clock artist", Kind::Text(40), &artist),
            ]),
        }
    }

    /// The rules as their text form, then the artist's name.
    fn read(&self, st: &StationState) -> Result<String, String> {
        let mut parts = Vec::new();
        let f = |i: usize| self.form.get(i).trim().to_string();
        if !f(0).is_empty() {
            parts.push(format!("at={}", f(0)));
        }
        if !self.music && (1..=4).chain(7..=8).any(|i| !f(i).is_empty()) {
            return Err("A breaknote takes only an exact time and a status".into());
        }
        if !f(1).is_empty() {
            parts.push(format!("op={}", f(1)));
        }
        if !f(2).is_empty() {
            parts.push(format!("sc={}", f(2)));
        }
        if !f(3).is_empty() {
            parts.push(format!("mo={}", f(3)));
        }
        if !f(4).is_empty() {
            parts.push(format!("pa={}", f(4)));
        }
        match self.form.get(5).as_str() {
            "Drop" | "Add" => {
                let o = f(6);
                if o.is_empty() {
                    return Err("Drop and Add need an order 1–9".into());
                }
                parts.push(format!("st={}{o}", self.form.get(5).to_lowercase()));
            }
            "Unscheduled" => parts.push("st=unsch".into()),
            "Fixed" => parts.push("st=fixed".into()),
            _ => {}
        }
        if !f(7).is_empty() {
            parts.push(format!("fb={}", f(7)));
        }
        let text = parts.join(";");
        let r = PosRules::parse(&text)?;
        if let Some((c, ..)) = r.fallback
            && !st.policy.categories.contains_key(&c)
        {
            return Err(format!("No category {c} to fall back to"));
        }
        let artist = f(8);
        if !artist.is_empty() && !st.library.values().any(|s| s.has_artist(&artist)) {
            return Err(format!("No song has the artist `{artist}`"));
        }
        Ok(format!("{text}\u{1f}{artist}"))
    }
}

impl Screen for PosRulesForm {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Position rules".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read(cx.st()) {
                Ok(t) => Nav::Answer(EDIT_RULES, Answer::Text(t)),
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(Action::PickList) => Nav::Stay,
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 74, 14);
        dialog(&mut d.cv, r, Some("Position rules"));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 26);
        d.cv.text(
            r.x + 2,
            r.y + 12,
            "Put the clock rules on the priority list to use them.",
            BODY,
        );
    }
}

fn check(st: &StationState, p: ClockPos) -> Result<(), String> {
    match p {
        // Q-06: a blank level means level 1, so any category may leave it blank.
        ClockPos::Music { cat, .. } => {
            if !st.policy.categories.contains_key(&cat) {
                return Err(format!("No category {cat}"));
            }
            Ok(())
        }
        ClockPos::Breaknote(n) => {
            if st.breaknotes.contains_key(&n) {
                Ok(())
            } else {
                Err(format!("No breaknote #{n}"))
            }
        }
        ClockPos::Theme(Some(t)) if !st.themes.contains_key(&t) => Err(format!("No theme {t}")),
        ClockPos::Theme(_)
        | ClockPos::Twofer
        | ClockPos::Float
        | ClockPos::Timing
        | ClockPos::Artist => Ok(()),
    }
}

// ------------------------------------------------------------------ breaknotes

#[derive(Debug)]
pub struct Breaknotes {
    list: ListState,
}

const DROP_NOTE: u32 = 20;

impl Screen for Breaknotes {
    fn section(&self) -> Section {
        Section::EditList
    }
    fn title(&self) -> String {
        "Breaknotes".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let ids: Vec<u32> = cx.st().breaknotes.keys().copied().collect();
        match a {
            Some(Action::Back) | Some(Action::Commit) => Nav::Pop,
            Some(Action::Insert) => {
                let id = ids.last().map(|n| n + 1).unwrap_or(1);
                Nav::Push(Box::new(BreaknoteForm::new(Breaknote {
                    id,
                    text: String::new(),
                    runtime: Runtime(0),
                    stopset: false,
                })))
            }
            Some(Action::Open) if !ids.is_empty() => Nav::Push(Box::new(BreaknoteForm::new(
                cx.st().breaknotes[&ids[self.list.cursor]].clone(),
            ))),
            Some(Action::Delete) if !ids.is_empty() => {
                let n = ids[self.list.cursor];
                let used: Vec<String> = cx
                    .st()
                    .clocks
                    .values()
                    .filter(|c| c.positions.contains(&ClockPos::Breaknote(n)))
                    .map(|c| c.code.to_string())
                    .collect();
                if used.is_empty() {
                    Nav::Confirm {
                        text: format!("Delete breaknote #{n}?"),
                        id: DROP_NOTE,
                    }
                } else {
                    cx.say(format!(
                        "Breaknote #{n} is used by clocks {}",
                        used.join(", ")
                    ));
                    Nav::Stay
                }
            }
            Some(a) => {
                self.list.act(a, ids.len());
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if id == DROP_NOTE
            && a == Answer::Yes
            && let Some(n) = cx.st().breaknotes.keys().nth(self.list.cursor).copied()
        {
            cx.commit(ChangeSet::one(Change::RemoveBreaknote(n)));
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let notes: Vec<&Breaknote> = d.st.breaknotes.values().collect();
        draw_list(
            &mut d.cv,
            d.area,
            "    #  Runtime  Stopset  Text",
            &self.list,
            notes.len(),
            &|i| {
                let b = notes[i];
                (
                    format!(
                        "{:>5}  {:>7}  {:<7}  {}",
                        b.id,
                        b.runtime.to_string(),
                        if b.stopset { "yes" } else { "no" },
                        b.text
                    ),
                    BODY,
                )
            },
        );
    }
}

#[derive(Debug)]
pub struct BreaknoteForm {
    id: u32,
    form: Form,
}

impl BreaknoteForm {
    fn new(b: Breaknote) -> BreaknoteForm {
        BreaknoteForm {
            id: b.id,
            form: Form::new(vec![
                Field::new("Number", Kind::Fixed, &b.id.to_string()),
                Field::new(
                    "Text",
                    Kind::Text(juggler_core::clock::BREAKNOTE_TEXT_MAX),
                    &b.text,
                ),
                Field::new("Runtime m:ss", Kind::Text(5), &b.runtime.to_string()),
                Field::new(
                    "Stopset",
                    Kind::Toggle(vec!["no", "yes"]),
                    if b.stopset { "yes" } else { "no" },
                ),
            ]),
        }
    }
}

impl Screen for BreaknoteForm {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        format!("Breaknote #{}", self.id)
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match Runtime::parse(&self.form.get(2)) {
                Some(runtime) => {
                    cx.commit(ChangeSet::one(Change::PutBreaknote(Breaknote {
                        id: self.id,
                        text: self.form.get(1),
                        runtime,
                        stopset: self.form.get(3) == "yes",
                    })));
                    Nav::Pop
                }
                None => {
                    self.form.focus_on(2);
                    cx.say("Runtime is m:ss");
                    Nav::Stay
                }
            },
            Some(Action::PickList) => Nav::Stay,
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 96, 8);
        dialog(&mut d.cv, r, Some(&self.title()));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 14);
    }
}

// ------------------------------------------------------------------ assignment

#[derive(Debug)]
pub struct Assignment {
    grid: Grid,
    /// Which of the nine grids is shown.
    no: u8,
}

const PICK_CLOCK: u32 = 30;
const GRID_NAME: u32 = 31;
const COPY_GRID: u32 = 32;

impl Assignment {
    /// The changes that make grid `to` hold the cells shown, or an error at a bad cell.
    fn changes(&mut self, st: &StationState, to: u8) -> Result<ChangeSet, String> {
        let mut cs = ChangeSet::default();
        for day in Weekday::ALL {
            for h in 0..24u8 {
                let v = &self.grid.cells[day.index()][h as usize];
                let clock = if v.is_empty() {
                    None
                } else {
                    match ClockCode::parse(v) {
                        Ok(c) if st.clocks.contains_key(&c) => Some(c),
                        _ => {
                            self.grid.r = day.index();
                            self.grid.c = h as usize;
                            return Err(format!("No clock `{v}` ({} {h})", day.short()));
                        }
                    }
                };
                if stored_grid(st, to).and_then(|g| g.get(day, h)) != clock {
                    cs.push(Change::SetAssignment {
                        grid: to,
                        day,
                        hour: h,
                        clock,
                    });
                }
            }
        }
        Ok(cs)
    }
}

impl Screen for Assignment {
    fn section(&self) -> Section {
        Section::AssignmentGrid
    }
    fn title(&self) -> String {
        "Clock assignments".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Type a clock code; F5 picks one; Enter opens it; PgUp/PgDn other grids; Alt-N names".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.changes(cx.st(), self.no) {
                Ok(cs) => {
                    cx.commit(cs);
                    Nav::Pop
                }
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(a @ (Action::PageUp | Action::PageDown)) => {
                match self.changes(cx.st(), self.no) {
                    Ok(cs) if cs.is_empty() => {}
                    Ok(_) => {
                        cx.say("Save this grid first (F2), or leave with Esc");
                        return Nav::Stay;
                    }
                    Err(e) => {
                        cx.say(e);
                        return Nav::Stay;
                    }
                }
                self.no = if a == Action::PageDown {
                    self.no % 9 + 1
                } else {
                    (self.no + 7) % 9 + 1
                };
                let (r, c) = (self.grid.r, self.grid.c);
                self.grid = grid_cells(cx.st(), self.no);
                (self.grid.r, self.grid.c) = (r, c);
                Nav::Stay
            }
            Some(Action::GridName) => Nav::Prompt {
                label: format!("Name of grid {}", self.no),
                value: cx.st().grids.names[(self.no - 1) as usize].clone(),
                max: juggler_core::clock::CLOCK_NAME_MAX,
                id: GRID_NAME,
            },
            Some(Action::CopyGrid) => Nav::Prompt {
                label: format!("Copy grid {} as shown to grid (1–9)", self.no),
                value: String::new(),
                max: 1,
                id: COPY_GRID,
            },
            Some(Action::PickList) => {
                let items = cx
                    .st()
                    .clocks
                    .values()
                    .map(|c| format!("{} {}", c.code, c.name))
                    .collect();
                Nav::Pick {
                    title: "Clocks".into(),
                    items,
                    cursor: 0,
                    id: PICK_CLOCK,
                }
            }
            Some(Action::Open) => {
                let v = self.grid.get(self.grid.r, self.grid.c).to_string();
                match ClockCode::parse(&v)
                    .ok()
                    .and_then(|c| cx.st().clocks.get(&c))
                {
                    Some(c) => Nav::Push(Box::new(ClockEditor::new(c.clone()))),
                    None => Nav::Stay,
                }
            }
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        match (id, a) {
            (PICK_CLOCK, Answer::Picked(i)) => {
                if let Some(c) = cx.st().clocks.keys().nth(i) {
                    self.grid.cells[self.grid.r][self.grid.c] = c.to_string();
                }
            }
            (GRID_NAME, Answer::Text(t)) => cx.commit(ChangeSet::one(Change::SetGridName {
                grid: self.no,
                name: t.trim().to_string(),
            })),
            (COPY_GRID, Answer::Text(t)) => match t.trim().parse::<u8>() {
                Ok(n) if (1..=9).contains(&n) && n != self.no => match self.changes(cx.st(), n) {
                    Ok(cs) => {
                        cx.commit(cs);
                        cx.say(format!("Copied to grid {n}"));
                    }
                    Err(e) => cx.say(e),
                },
                _ => cx.say("Another grid, 1–9"),
            },
            _ => {}
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        // The grid's name, the hours, and a clock code in
        // each hour of the week, ruled.
        let a = d.area;
        let (x, lw, cw) = (a.x, 5, 3);
        let name = &d.st.grids.names[(self.no - 1) as usize];
        d.cv.text(
            a.x + 5,
            a.y,
            &format!("Clock assignment grid {}     Grid name {name}", self.no),
            crate::widgets::LABEL,
        );
        self.grid.draw(&mut d.cv, x, a.y + 3, lw, cw, &|_, _| PANEL);
        for r in 0..=7 {
            d.cv.text(
                x + lw - 1,
                a.y + 3 + 2 * r,
                &"─".repeat(24 * cw + 1),
                crate::widgets::BODY,
            );
        }
        crate::screens::draw_hour_heads(d, x + lw, a.y + 1, cw);
    }
}

// ------------------------------------------------------------------ grid rotation and dates

pub fn grid_schedule(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(GridSchedule {
        list: ListState::default(),
    }))
}

/// Which grid each date uses: the rotation from its anchor date, and dated
/// overrides (Q-83).
#[derive(Debug)]
pub struct GridSchedule {
    list: ListState,
}

const EDIT_ROTATION: u32 = 40;
const EDIT_ANCHOR: u32 = 41;
const ADD_DATE: u32 = 42;

impl GridSchedule {
    fn rows(st: &StationState) -> Vec<(String, Option<juggler_core::Date>)> {
        let g = &st.grids;
        let rot: Vec<String> = g.rotation.iter().map(|n| n.to_string()).collect();
        let mut rows = vec![
            (format!("Rotation, day by day   {}", rot.join(" ")), None),
            (format!("Day 1 of the rotation  {}", g.anchor), None),
        ];
        for (d, n) in &g.dates {
            rows.push((
                format!(
                    "{d} {}  grid {n} {}",
                    d.weekday().short(),
                    g.names[(*n - 1) as usize]
                ),
                Some(*d),
            ));
        }
        rows
    }
}

impl Screen for GridSchedule {
    fn section(&self) -> Section {
        Section::EditList
    }
    fn title(&self) -> String {
        "Grid rotation and dates".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Enter edits a row; Ins sets the grid for a date; Del takes a date's grid away".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let rows = Self::rows(cx.st());
        match a {
            Some(Action::Back) | Some(Action::Commit) => Nav::Pop,
            Some(Action::Open) if self.list.cursor == 0 => Nav::Prompt {
                label: "Grid for each day of the rotation, 1–9, e.g. 2 2 2 2 2 2 2 3 3 3 3 3 3 3"
                    .into(),
                value: cx
                    .st()
                    .grids
                    .rotation
                    .iter()
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join(" "),
                max: 200,
                id: EDIT_ROTATION,
            },
            Some(Action::Open) if self.list.cursor == 1 => Nav::Prompt {
                label: "Date that is day 1 of the rotation (YYYY-MM-DD)".into(),
                value: cx.st().grids.anchor.to_string(),
                max: 10,
                id: EDIT_ANCHOR,
            },
            Some(Action::Insert) | Some(Action::Open) => Nav::Prompt {
                label: "Date and grid, e.g. 2026-10-10 6".into(),
                value: rows
                    .get(self.list.cursor)
                    .and_then(|r| r.1)
                    .map(|d| format!("{d} "))
                    .unwrap_or_default(),
                max: 14,
                id: ADD_DATE,
            },
            Some(Action::Delete) => {
                if let Some(d) = rows.get(self.list.cursor).and_then(|r| r.1) {
                    cx.commit(ChangeSet::one(Change::SetGridDate {
                        date: d,
                        grid: None,
                    }));
                    self.list.clamp(rows.len() - 1);
                }
                Nav::Stay
            }
            Some(a) => {
                self.list.act(a, rows.len());
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        let Answer::Text(t) = a else { return Nav::Stay };
        match id {
            EDIT_ROTATION => {
                let days: Option<Vec<u8>> = t
                    .split_whitespace()
                    .map(|n| n.parse::<u8>().ok().filter(|n| (1..=9).contains(n)))
                    .collect();
                match days {
                    Some(d) if !d.is_empty() && d.len() <= 99 => {
                        cx.commit(ChangeSet::one(Change::SetRotation {
                            days: d,
                            anchor: cx.st().grids.anchor,
                        }))
                    }
                    _ => cx.say("1 to 99 grid numbers, each 1–9"),
                }
            }
            EDIT_ANCHOR => match juggler_core::Date::parse(t.trim()) {
                Some(d) => cx.commit(ChangeSet::one(Change::SetRotation {
                    days: cx.st().grids.rotation.clone(),
                    anchor: d,
                })),
                None => cx.say("A date is YYYY-MM-DD"),
            },
            ADD_DATE => {
                let mut it = t.split_whitespace();
                match (
                    it.next().and_then(juggler_core::Date::parse),
                    it.next()
                        .and_then(|n| n.parse::<u8>().ok())
                        .filter(|n| (1..=9).contains(n)),
                ) {
                    (Some(date), Some(grid)) => cx.commit(ChangeSet::one(Change::SetGridDate {
                        date,
                        grid: Some(grid),
                    })),
                    _ => cx.say("A date and a grid 1–9, e.g. 2026-10-10 6"),
                }
            }
            _ => {}
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let rows = Self::rows(d.st);
        draw_list(
            &mut d.cv,
            d.area,
            "Which assignment grid each date uses",
            &self.list,
            rows.len(),
            &|i| (rows[i].0.clone(), if i < 2 { PANEL } else { BODY }),
        );
    }
}
