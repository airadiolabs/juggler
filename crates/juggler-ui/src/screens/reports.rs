//! Reports (SPEC section 27): the 100 report formats with an input each, making
//! them on screen or as files, the format designer; and Utilities → Print setup.

use std::sync::Arc;

use juggler_core::directory::{self, FORMATS_MAX, Input, Item, LINES, Placed, ReportFormat, WIDTH};
use juggler_core::{CatCode, Change, ChangeSet, ClockCode, LevelKey, SongId, StationState};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, JobId, JobUpdate, Nav, Rect, Screen};
use crate::screens::browse::{BrowseRequest, pick_list, picked_list};
use crate::screens::printlog::{PunctFor, PunctScreen, draw_mockup, mockup};
use crate::screens::report::{FILE_AS, Report, file_job, file_prompt, filed};
use crate::theme::{Role, Style};
use crate::widgets::{BODY, CURSOR, Field, Form, Kind, ListState, PANEL, draw_list, fit, panel};

pub fn open(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(Reports::new()))
}

/// Report format `n`, or a blank one named for its row.
pub(crate) fn format_of(st: &StationState, n: u8) -> ReportFormat {
    st.report_formats
        .get(&n)
        .cloned()
        .unwrap_or_else(|| ReportFormat::blank(&format!("Report {n}")))
}

pub(crate) fn commit_format(cx: &mut Ctx, n: u8, f: ReportFormat) -> bool {
    if let Err(e) = f.check() {
        cx.say(e);
        return false;
    }
    cx.commit(ChangeSet::one(Change::PutReportFormat {
        n,
        format: Some(Box::new(f)),
    }));
    true
}

const PICK_INPUT: u32 = 1;
const PICK_PART: u32 = 2;
const COPY_TO: u32 = 3;
const DELETE: u32 = 4;
const SONG_IDS: u32 = 5;
const MAKE: u32 = 6;

/// The F5 choices for an input, before the categories.
const INPUT_CHOICES: [&str; 4] = [
    "* All songs",
    "! The format's categories/levels",
    "Type a list of song IDs (F3)",
    "A saved browse list (Alt-G)",
];

#[derive(Debug)]
pub struct Reports {
    /// Each row's input, kept while the screen is open. // Q-130 default
    inputs: Vec<Option<Input>>,
    list: ListState,
    job: Option<JobId>,
}

#[derive(Debug)]
struct Wrote(Result<String, String>);

impl Reports {
    fn new() -> Reports {
        Reports {
            inputs: vec![None; FORMATS_MAX as usize],
            list: ListState::default(),
            job: None,
        }
    }

    fn n(&self) -> u8 {
        self.list.cursor as u8 + 1
    }

    fn input_text(i: &Option<Input>) -> String {
        match i {
            None => String::new(),
            Some(Input::Category(c)) => c.to_string(),
            Some(Input::Selected) => "!".into(),
            Some(Input::All) => "*".into(),
            Some(Input::List(v)) => format!("{} songs", v.len()),
        }
    }

    /// Rows with a format and an input: (number, format, input).
    fn ready(&self, st: &StationState) -> Vec<(u8, ReportFormat, Input)> {
        self.inputs
            .iter()
            .enumerate()
            .filter_map(|(i, input)| {
                let n = i as u8 + 1;
                Some((n, st.report_formats.get(&n)?.clone(), input.clone()?))
            })
            .collect()
    }

    fn set(&mut self, cx: &mut Ctx, input: Input) {
        if !cx.st().report_formats.contains_key(&self.n()) {
            cx.say("No format on this row: F4 makes one");
            return;
        }
        self.inputs[self.list.cursor] = Some(input);
    }
}

fn song_ids() -> Nav {
    Nav::Prompt {
        label: "Song IDs, separated by spaces or commas".into(),
        value: String::new(),
        max: 200,
        id: SONG_IDS,
    }
}

fn slug(name: &str) -> String {
    let s: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let mut out = String::new();
    for part in s.split('-').filter(|p| !p.is_empty()) {
        if !out.is_empty() {
            out.push('-');
        }
        out.push_str(part);
    }
    out
}

impl Screen for Reports {
    fn section(&self) -> Section {
        Section::Reports
    }
    fn title(&self) -> String {
        "Reports".into()
    }
    fn status(&self, _: &StationState) -> String {
        if self.job.is_some() {
            return "Writing…".into();
        }
        "Input: a category, ! or *; F3 song IDs, Alt-G list, F5 choose. F9 make  F4 edit  Alt-C copy  F6 delete"
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        let rows = FORMATS_MAX as usize;
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Export) if self.job.is_none() => {
                if self.ready(cx.st()).is_empty() {
                    cx.say("Give a format an input first: a category, ! or *");
                    return Nav::Stay;
                }
                Nav::Pick {
                    title: "Make the reports".into(),
                    items: vec![
                        "View on screen".into(),
                        "File in reports/ beside the station".into(),
                    ],
                    cursor: 0,
                    id: MAKE,
                }
            }
            Some(Action::Formats) | Some(Action::Open) => Nav::Pick {
                title: format!("Edit {}", format_of(cx.st(), self.n()).name),
                items: vec![
                    "Format".into(),
                    "Header".into(),
                    "Filter".into(),
                    "Categories/levels".into(),
                    "Parameters/name".into(),
                ],
                cursor: 0,
                id: PICK_PART,
            },
            Some(Action::CopyFormats) => {
                if !cx.st().report_formats.contains_key(&self.n()) {
                    cx.say("No format on this row to copy");
                    return Nav::Stay;
                }
                Nav::Pick {
                    title: format!("Copy {} onto", format_of(cx.st(), self.n()).name),
                    items: (1..=FORMATS_MAX)
                        .map(|n| {
                            let name = cx
                                .st()
                                .report_formats
                                .get(&n)
                                .map(|f| f.name.as_str())
                                .unwrap_or("");
                            format!("{n:>3} {name}")
                        })
                        .collect(),
                    cursor: 0,
                    id: COPY_TO,
                }
            }
            Some(Action::ClearDesign) => {
                if !cx.st().report_formats.contains_key(&self.n()) {
                    return Nav::Stay;
                }
                Nav::Confirm {
                    text: format!("Delete {}?", format_of(cx.st(), self.n()).name),
                    id: DELETE,
                }
            }
            Some(Action::Delete) => {
                self.inputs[self.list.cursor] = None;
                Nav::Stay
            }
            Some(Action::TypeList) => song_ids(),
            Some(Action::GetList) => pick_list(cx),
            Some(Action::PickList) => {
                let mut items: Vec<String> = INPUT_CHOICES.iter().map(|s| s.to_string()).collect();
                for c in cx.st().policy.categories.values().collect::<Vec<_>>() {
                    items.push(format!("{} {}", c.code, c.name));
                }
                Nav::Pick {
                    title: "Input".into(),
                    items,
                    cursor: 0,
                    id: PICK_INPUT,
                }
            }
            Some(a) => {
                self.list.act(a, rows);
                Nav::Stay
            }
            None => {
                match k.text {
                    Some('!') => self.set(cx, Input::Selected),
                    Some('*') => self.set(cx, Input::All),
                    Some(' ') => self.inputs[self.list.cursor] = None,
                    Some(c) if c.is_ascii_alphanumeric() => {
                        match CatCode::new(c.to_ascii_uppercase()) {
                            Ok(code) if cx.st().policy.categories.contains_key(&code) => {
                                self.set(cx, Input::Category(code))
                            }
                            _ => cx.say(format!("No category {}", c.to_ascii_uppercase())),
                        }
                    }
                    _ => {}
                }
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        let n = self.n();
        match (id, a) {
            (PICK_PART, Answer::Picked(p)) => {
                let f = format_of(cx.st(), n);
                match p {
                    0 => Nav::Push(Box::new(Design::new(n, &f))),
                    1 => Nav::Push(Box::new(Header::new(n, &f))),
                    2 => Nav::Push(Box::new(BrowseRequest::for_report(n, &f.filter))),
                    3 => Nav::Push(Box::new(Levels::new(cx.st(), n, &f))),
                    _ => Nav::Push(Box::new(Params::new(n, &f))),
                }
            }
            (COPY_TO, Answer::Picked(i)) => {
                let to = i as u8 + 1;
                if to == n {
                    cx.say("Pick a different row to copy onto");
                    return Nav::Stay;
                }
                let f = format_of(cx.st(), n);
                if commit_format(cx, to, f) {
                    cx.say(format!("Copied onto row {to}"));
                    self.list = ListState::at(i);
                }
                Nav::Stay
            }
            (DELETE, Answer::Yes) => {
                cx.commit(ChangeSet::one(Change::PutReportFormat { n, format: None }));
                self.inputs[self.list.cursor] = None;
                cx.say("Format deleted");
                Nav::Stay
            }
            (SONG_IDS, Answer::Text(t)) => {
                let mut ids = Vec::new();
                for w in t.split(|c: char| c == ',' || c.is_whitespace()) {
                    if w.is_empty() {
                        continue;
                    }
                    match SongId::new(w) {
                        Ok(id) if cx.st().library.contains_key(&id) => ids.push(id),
                        _ => {
                            cx.say(format!("No song {w}"));
                            return Nav::Stay;
                        }
                    }
                }
                if !ids.is_empty() {
                    self.set(cx, Input::List(ids));
                }
                Nav::Stay
            }
            (PICK_INPUT, Answer::Picked(i)) => {
                match i {
                    0 => self.set(cx, Input::All),
                    1 => self.set(cx, Input::Selected),
                    2 => return song_ids(),
                    3 => return pick_list(cx),
                    _ => {
                        if let Some(c) = cx
                            .st()
                            .policy
                            .categories
                            .values()
                            .collect::<Vec<_>>()
                            .get(i - 4)
                        {
                            let code = c.code;
                            self.set(cx, Input::Category(code));
                        }
                    }
                }
                Nav::Stay
            }
            (MAKE, Answer::Picked(how)) => {
                let st = cx.snapshot();
                let today = cx.env.today;
                let ready = self.ready(&st);
                if how == 0 {
                    let mut lines = Vec::new();
                    for (_, f, input) in &ready {
                        if !lines.is_empty() {
                            lines.push(String::new());
                        }
                        let text = directory::render(&st, f, input, today);
                        lines.extend(text.lines().map(|l| l.replace('\u{c}', "")));
                    }
                    let title = match ready.as_slice() {
                        [(_, f, _)] => f.name.clone(),
                        _ => "Reports".into(),
                    };
                    return Nav::Push(Report::boxed(title, lines));
                }
                let dir = cx.env.dir.join("reports");
                self.job = Some(cx.spawn(Box::new(move |post| {
                    let mut r = std::fs::create_dir_all(&dir)
                        .map_err(|e| format!("{}: {e}", dir.display()));
                    let mut written = 0;
                    for (_, f, input) in &ready {
                        if r.is_err() {
                            break;
                        }
                        let path = dir.join(format!("{}-{today}.txt", slug(&f.name)));
                        let text = directory::render(&st, f, input, today);
                        r = std::fs::write(&path, text)
                            .map_err(|e| format!("{}: {e}", path.display()));
                        written += 1;
                    }
                    let r = r.map(|_| format!("Filed {written} reports in {}", dir.display()));
                    post(JobUpdate::Done(Arc::new(Wrote(r))));
                })));
                Nav::Stay
            }
            (id, a) => {
                if let Some(l) = picked_list(cx, id, a) {
                    self.set(cx, Input::List(l.songs));
                }
                Nav::Stay
            }
        }
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        if self.job == Some(id)
            && let JobUpdate::Done(any) = u
            && let Some(Wrote(r)) = any.downcast_ref::<Wrote>()
        {
            self.job = None;
            match r {
                Ok(m) | Err(m) => cx.say(m.clone()),
            }
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let st = d.st;
        let a = d.area;
        // The counter above the headings, then three
        // coloured columns: the input on teal, the filter mark on grey, the name on blue.
        let iw = 16;
        let nx = iw + 2;
        let teal = Style::new(Role::ListBg, Role::Body);
        let grey = Style::new(Role::ListBg, Role::CursorBg);
        let blue = Style::new(Role::White, Role::PanelBg);
        let label = Style::new(Role::White, Role::ListBg);
        let counter = self.list.counter(FORMATS_MAX as usize);
        d.cv.fill(a.x, a.y, a.w, 2, label);
        d.cv.text(
            (a.x + a.w).saturating_sub(counter.chars().count() + 8),
            a.y,
            &counter,
            label,
        );
        d.cv.text(a.x, a.y + 1, "Input", label);
        d.cv.text(a.x + iw, a.y + 1, "Filter", label);
        d.cv.text(
            a.x + nx + (a.w - nx).saturating_sub(11) / 2,
            a.y + 1,
            "Report name",
            label,
        );
        let body = a.h.saturating_sub(2);
        d.cv.fill(a.x, a.y + 2, iw, body, teal);
        d.cv.fill(a.x + iw, a.y + 2, 2, body, grey);
        d.cv.fill(a.x + nx, a.y + 2, a.w - nx, body, blue);
        for (line, i) in self.list.visible(FORMATS_MAX as usize, body).enumerate() {
            let y = a.y + 2 + line;
            let n = i as u8 + 1;
            let (name, filter) = match st.report_formats.get(&n) {
                Some(f) => (f.name.as_str(), if f.has_filter() { "#" } else { " " }),
                None => ("", " "),
            };
            let on = i == self.list.cursor;
            let pick = |s: Style| if on { CURSOR } else { s };
            d.cv.text_max(
                a.x,
                y,
                &Reports::input_text(&self.inputs[i]),
                pick(teal),
                iw,
            );
            d.cv.text(a.x + iw, y, filter, pick(grey));
            if on {
                d.cv.fill(a.x, y, a.w, 1, CURSOR);
                d.cv.text_max(a.x, y, &Reports::input_text(&self.inputs[i]), CURSOR, iw);
                d.cv.text(a.x + iw, y, filter, CURSOR);
            }
            d.cv.text_max(a.x + nx, y, name, pick(blue), a.w - nx);
        }
    }
}

// ------------------------------------------------------------------ format design

/// Items with line, column, length and sort. A blank length is the item's
/// longest value.
#[derive(Debug)]
pub struct Design {
    n: u8,
    /// [line, column, length, sort] per item, in [`Item::ALL`] order.
    rows: Vec<[String; 4]>,
    punct: Vec<juggler_core::logformat::Punct>,
    list: ListState,
    col: usize,
    pan: usize,
}

const CLEAR: u32 = 10;

impl Design {
    fn new(n: u8, f: &ReportFormat) -> Design {
        let rows = Item::ALL
            .iter()
            .map(|i| match f.items.iter().find(|p| p.item == *i) {
                Some(p) => [
                    p.line.to_string(),
                    p.col.to_string(),
                    p.len.to_string(),
                    p.sort.map(|s| s.to_string()).unwrap_or_default(),
                ],
                None => Default::default(),
            })
            .collect();
        Design {
            n,
            rows,
            punct: f.punct.clone(),
            list: ListState::default(),
            col: 0,
            pan: 0,
        }
    }

    fn items(&self) -> Result<Vec<Placed>, String> {
        let mut out = Vec::new();
        for (i, v) in self.rows.iter().enumerate() {
            if v.iter().all(|x| x.is_empty()) {
                continue;
            }
            let item = Item::ALL[i];
            let n = |x: &str| x.parse::<u16>().ok();
            let len = if v[2].is_empty() {
                Some(item.max())
            } else {
                n(&v[2])
            };
            match (n(&v[0]), n(&v[1]), len) {
                (Some(line), Some(col), Some(len)) => out.push(Placed {
                    item,
                    line: line as u8,
                    col,
                    len,
                    sort: v[3].parse().ok(),
                }),
                _ => return Err(format!("{}: line and column", item.label())),
            }
        }
        Ok(out)
    }
}

impl Screen for Design {
    fn section(&self) -> Section {
        Section::LogDesign
    }
    fn title(&self) -> String {
        format!("Report {} format", self.n)
    }
    fn status(&self, _: &StationState) -> String {
        "Line 1–5, column, length (blank: all), sort 1–9. F2 saves, F6 clears, F7 punctuation"
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        let n = self.rows.len();
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.items() {
                Ok(items) => {
                    let mut f = format_of(cx.st(), self.n);
                    f.items = items;
                    if commit_format(cx, self.n, f) {
                        cx.say("Format saved");
                        return Nav::Pop;
                    }
                    Nav::Stay
                }
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(Action::ClearDesign) => Nav::Confirm {
                text: "Clear every item of this format?".into(),
                id: CLEAR,
            },
            Some(Action::Punctuation) => match self.items() {
                Ok(items) => Nav::Push(Box::new(PunctScreen::new(
                    PunctFor::Report(self.n),
                    &format_of(cx.st(), self.n).punct,
                    items
                        .iter()
                        .map(|p| (p.line, p.col, p.len, p.item.abbr()))
                        .collect(),
                ))),
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(Action::NextField) => {
                if self.col < 3 {
                    self.col += 1;
                } else {
                    self.col = 0;
                    self.list.act(Action::Down, n);
                }
                Nav::Stay
            }
            Some(Action::PrevField) => {
                self.col = self.col.saturating_sub(1);
                Nav::Stay
            }
            Some(Action::Left) => {
                self.pan = self.pan.saturating_sub(10);
                Nav::Stay
            }
            Some(Action::Right) => {
                self.pan = (self.pan + 10).min(WIDTH - 10);
                Nav::Stay
            }
            Some(Action::Backspace) => {
                self.rows[self.list.cursor][self.col].pop();
                Nav::Stay
            }
            Some(Action::ClearField) => {
                self.rows[self.list.cursor][self.col].clear();
                Nav::Stay
            }
            Some(Action::Delete) => {
                self.rows[self.list.cursor] = Default::default();
                Nav::Stay
            }
            Some(a) => {
                self.list.act(a, n);
                Nav::Stay
            }
            None => {
                match k.text {
                    Some(' ') => self.rows[self.list.cursor] = Default::default(),
                    Some(c) if c.is_ascii_digit() => {
                        let max = if self.col == 3 { 1 } else { 3 };
                        let cell = &mut self.rows[self.list.cursor][self.col];
                        if cell.len() < max {
                            cell.push(c);
                        }
                    }
                    _ => {}
                }
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, _: &mut Ctx, id: u32, a: Answer) -> Nav {
        if (id, a) == (CLEAR, Answer::Yes) {
            for r in &mut self.rows {
                *r = Default::default();
            }
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let a = d.area;
        let mh = 7.min(a.h / 2);
        // The report's name over its items, heading the format.
        let name = format_of(d.st, self.n).name;
        d.cv.text_max(a.x + 9, a.y, &name, crate::widgets::BRIGHT, a.w - 10);
        let top = Rect {
            y: a.y + 1,
            h: a.h - mh - 1,
            ..a
        };
        let address =
            juggler_core::report::get_setting(d.st, juggler_core::report::setting::ADDRESS_LABEL);
        crate::screens::printlog::draw_value_table(
            d,
            top,
            &["LINE", "COL", "LEN", "SORT"],
            &self.list,
            self.rows.len(),
            self.col,
            &|i| {
                let item = Item::ALL[i];
                let label = if item == Item::Address {
                    address
                } else {
                    item.label()
                };
                (label.to_string(), item.abbr(), self.rows[i].to_vec())
            },
        );
        let places: Vec<(u8, u16, u16, &str)> = self
            .items()
            .unwrap_or_default()
            .into_iter()
            .filter(|p| {
                (1..=LINES).contains(&p.line) && p.col >= 1 && (p.col + p.len - 1) as usize <= WIDTH
            })
            .map(|p| (p.line, p.col, p.len, p.item.abbr()))
            .collect();
        draw_mockup(
            d,
            Rect {
                y: a.y + a.h - mh,
                h: mh,
                ..a
            },
            &mockup(&places, &self.punct),
            self.pan,
        );
    }
}

// ------------------------------------------------------------------ header

#[derive(Debug)]
pub struct Header {
    n: u8,
    lines: [String; directory::HEADER_LINES],
    list: ListState,
}

const EDIT_LINE: u32 = 20;

impl Header {
    fn new(n: u8, f: &ReportFormat) -> Header {
        Header {
            n,
            lines: f.header.clone(),
            list: ListState::default(),
        }
    }
}

impl Screen for Header {
    fn section(&self) -> Section {
        Section::LogLines
    }
    fn title(&self) -> String {
        format!("Report {} header", self.n)
    }
    fn status(&self, _: &StationState) -> String {
        "Enter edits a line. @M @D @Y date, @PP page, @KKKKKKK call letters, @SSS… slogan".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let rows = directory::HEADER_LINES;
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut f = format_of(cx.st(), self.n);
                f.header = self.lines.clone();
                if commit_format(cx, self.n, f) {
                    cx.say("Header saved");
                    return Nav::Pop;
                }
                Nav::Stay
            }
            Some(Action::Open) => Nav::Prompt {
                label: format!("Header line {}", self.list.cursor + 1),
                value: self.lines[self.list.cursor].clone(),
                max: WIDTH,
                id: EDIT_LINE,
            },
            Some(Action::ClearField) | Some(Action::Delete) => {
                self.lines[self.list.cursor].clear();
                Nav::Stay
            }
            Some(a) => {
                self.list.act(a, rows);
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn answer(&mut self, _: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let (EDIT_LINE, Answer::Text(t)) = (id, a) {
            self.lines[self.list.cursor] = t;
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        draw_list(
            &mut d.cv,
            d.area,
            "Line  Text (blank lines above the first used line print nothing)",
            &self.list,
            directory::HEADER_LINES,
            &|i| (format!("{:<6}{}", i + 1, self.lines[i]), BODY),
        );
    }
}

// ------------------------------------------------------------------ categories and levels

/// The `!` input's categories and levels, Y or N each.
#[derive(Debug)]
pub struct Levels {
    n: u8,
    rows: Vec<(LevelKey, String, bool)>,
    list: ListState,
}

impl Levels {
    fn new(st: &StationState, n: u8, f: &ReportFormat) -> Levels {
        let mut rows = Vec::new();
        for c in st.policy.categories.values() {
            for level in 1..=juggler_core::policy::LEVELS {
                let k = LevelKey::new(c.code, level);
                rows.push((k, c.name.clone(), f.levels.contains(&k)));
            }
        }
        Levels {
            n,
            rows,
            list: ListState::default(),
        }
    }
}

impl Screen for Levels {
    fn section(&self) -> Section {
        Section::ReportLevels
    }
    fn title(&self) -> String {
        format!("Report {} categories/levels", self.n)
    }
    fn status(&self, _: &StationState) -> String {
        "Space, Y or N marks a level for the ! input. F2 saves".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        let n = self.rows.len();
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut f = format_of(cx.st(), self.n);
                f.levels = self.rows.iter().filter(|r| r.2).map(|r| r.0).collect();
                if commit_format(cx, self.n, f) {
                    cx.say("Categories/levels saved");
                    return Nav::Pop;
                }
                Nav::Stay
            }
            Some(Action::Toggle) if n > 0 => {
                let r = &mut self.rows[self.list.cursor];
                r.2 = !r.2;
                Nav::Stay
            }
            Some(a) => {
                self.list.act(a, n);
                Nav::Stay
            }
            None => {
                if n > 0 {
                    match k.text.map(|c| c.to_ascii_uppercase()) {
                        Some('Y') => self.rows[self.list.cursor].2 = true,
                        Some('N') => self.rows[self.list.cursor].2 = false,
                        _ => return Nav::Stay,
                    }
                    self.list.act(Action::Down, n);
                }
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        draw_list(
            &mut d.cv,
            d.area,
            "Level  Category              Use",
            &self.list,
            self.rows.len(),
            &|i| {
                let (k, name, on) = &self.rows[i];
                (
                    format!(
                        "{:<6} {} {}",
                        k.to_string(),
                        fit(name, 21),
                        if *on { "Y" } else { "N" }
                    ),
                    BODY,
                )
            },
        );
    }
}

// ------------------------------------------------------------------ parameters

#[derive(Debug)]
pub struct Params {
    n: u8,
    form: Form,
}

impl Params {
    fn new(n: u8, f: &ReportFormat) -> Params {
        let d = |v: u8| v.to_string();
        Params {
            n,
            form: Form::new(vec![
                Field::new("Report name", Kind::Text(directory::NAME_MAX), &f.name),
                Field::new("Lines per page", Kind::Digits(3), &d(f.lines_per_page)),
                Field::new("Lines between songs", Kind::Digits(1), &d(f.between_songs)),
                Field::new("Lines after header", Kind::Digits(1), &d(f.after_header)),
                Field::new(
                    "Page on sort order (0 none)",
                    Kind::Digits(1),
                    &d(f.page_on),
                ),
                Field::new(
                    "Suppress if sort item blank",
                    Kind::Digits(1),
                    &d(f.suppress_on),
                ),
                Field::new("Group under sort order", Kind::Digits(1), &d(f.group_on)),
                Field::new(
                    "Lines between groups",
                    Kind::Digits(1),
                    &d(f.between_groups),
                ),
                Field::new(
                    "Order",
                    Kind::Toggle(vec!["ascending", "descending"]),
                    if f.descending {
                        "descending"
                    } else {
                        "ascending"
                    },
                ),
            ]),
        }
    }
}

impl Screen for Params {
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        format!("Report {} parameters", self.n)
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let num = |i: usize| self.form.get(i).parse::<u16>().unwrap_or(0).min(255) as u8;
                let mut f = format_of(cx.st(), self.n);
                let name = self.form.get(0).trim().to_string();
                if name.is_empty() {
                    cx.say("A format needs a name");
                    return Nav::Stay;
                }
                f.name = name;
                f.lines_per_page = num(1);
                f.between_songs = num(2);
                f.after_header = num(3);
                f.page_on = num(4);
                f.suppress_on = num(5);
                f.group_on = num(6);
                f.between_groups = num(7);
                f.descending = self.form.get(8) == "descending";
                if commit_format(cx, self.n, f) {
                    cx.say("Parameters saved");
                    return Nav::Pop;
                }
                Nav::Stay
            }
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        // The report's name on top, the parameters a line
        // apart in the middle of the screen.
        use crate::widgets::{Slot, SlotLook};
        let a = d.area;
        let mut slots = vec![Slot {
            field: 0,
            label: (3, 1),
            look: SlotLook::Plain,
            value: (15, 1),
            width: directory::NAME_MAX,
        }];
        for k in 1..self.form.fields.len() {
            let y = 1 + 2 * k;
            slots.push(Slot {
                field: k,
                label: (18, y),
                look: SlotLook::Leader(30),
                value: (48, y),
                width: 10,
            });
        }
        self.form.draw_slots(&mut d.cv, a.x, a.y, &slots);
    }
}

// ------------------------------------------------------------------ print setup

pub fn print_setup(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(PrintSetup {
        form: Form::new(vec![
            Field::new(
                "Print",
                Kind::Toggle(vec!["rules", "clocks", "breaknotes", "grids"]),
                "rules",
            ),
            Field::new(
                "Which",
                Kind::Toggle(vec!["assigned", "chosen", "all"]),
                "assigned",
            ),
            Field::new("Chosen policies or clocks", Kind::Upper(60), ""),
        ]),
        job: None,
    }))
}

/// Rules and priority lists, clocks, breaknotes and grids as setup text (Q-129).
#[derive(Debug)]
pub struct PrintSetup {
    form: Form,
    job: Option<JobId>,
}

impl PrintSetup {
    fn text(&self, st: &StationState) -> Result<String, String> {
        use juggler_store::print;
        let which = self.form.get(1);
        let chosen = self.form.get(2);
        let words = || {
            chosen
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|w| !w.is_empty())
        };
        Ok(match self.form.get(0).as_str() {
            "rules" => {
                let ns: Vec<u8> = match which.as_str() {
                    "assigned" => print::assigned_policies(st),
                    "all" => (1..=juggler_core::policy::POLICIES).collect(),
                    _ => words()
                        .map(|w| {
                            w.parse::<u8>()
                                .ok()
                                .filter(|n| (1..=9).contains(n))
                                .ok_or(format!("Policy `{w}`: 1–9"))
                        })
                        .collect::<Result<_, _>>()?,
                };
                print::policies(st, &ns)
            }
            "clocks" => {
                let codes: Vec<ClockCode> = match which.as_str() {
                    "assigned" => print::assigned_clocks(st),
                    "all" => st.clocks.keys().copied().collect(),
                    _ => words()
                        .map(|w| match ClockCode::parse(w) {
                            Ok(c) if st.clocks.contains_key(&c) => Ok(c),
                            _ => Err(format!("No clock {w}")),
                        })
                        .collect::<Result<_, _>>()?,
                };
                print::clocks(st, &codes)
            }
            "breaknotes" => print::breaknotes(st),
            _ => print::grids(st),
        })
    }
}

impl Screen for PrintSetup {
    fn section(&self) -> Section {
        Section::PrintSetup
    }
    fn title(&self) -> String {
        "Print setup".into()
    }
    fn status(&self, _: &StationState) -> String {
        if self.job.is_some() {
            "Writing…".into()
        } else {
            "F9 prints to a text file the setup import can read back".into()
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Export) if self.job.is_none() => match self.text(cx.st()) {
                Ok(_) => file_prompt(&format!("setup {}", self.form.get(0)), cx.env.today),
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
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let (FILE_AS, Answer::Text(path)) = (id, a)
            && let Ok(text) = self.text(cx.st())
        {
            let lines = text.lines().map(str::to_string).collect();
            self.job = Some(file_job(cx, path, lines));
        }
        Nav::Stay
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        filed(cx, &mut self.job, id, u);
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        // A screen-wide panel: its name is already the frame's badge, so it is drawn bare.
        let r = d.area;
        panel(&mut d.cv, r, "Print setup");
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 28);
        let help = [
            "Rules: each policy's rule settings, priority lists and the policy grid.",
            "Which: assigned (in a grid), chosen (typed: 1 3 or AA BB), or all.",
        ];
        for (i, h) in help.iter().enumerate() {
            d.cv.text_max(r.x + 2, r.y + 6 + i, h, PANEL, r.w - 4);
        }
    }
}
