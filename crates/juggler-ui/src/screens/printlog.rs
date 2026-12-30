//! Print the log (SPEC section 18): logs and the work sheet as text, automation
//! files, the format assignment grid and the format designer.

use std::sync::Arc;

use juggler_core::analysis::{Range, Span};
use juggler_core::logformat::{
    self, BreakItem, LINES, LogFormat, Placement, Punct, SongItem, WIDTH, Which,
};
use juggler_core::{Change, ChangeSet, Date, DateHour, StationState};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, JobId, JobUpdate, Nav, Rect, Screen};
use crate::screens::centered;
use crate::screens::report::{FILE_AS, file_job, file_prompt, filed};
use crate::theme::{Role, Style};
use crate::widgets::{
    BODY, BRIGHT, CURSOR, FIELD, Field, Form, Grid, Kind, LABEL, ListState, PANEL, dialog, dotted,
    draw_list, fit,
};

pub fn open(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(PrintLog::new(cx)))
}

const AUTOMATION_FILE: &str = "automation_file";
const AUTOMATION_FORMAT: &str = "automation_format";

const COPY_FROM: u32 = 3;
const COPY_TO: u32 = 4;

fn format_names(st: &StationState) -> Vec<String> {
    st.log_formats
        .sets
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let n = if i == 0 {
                "Work sheet".to_string()
            } else {
                format!("Format {i}")
            };
            if f.name.is_empty() || f.name == n {
                n
            } else {
                format!("{n}: {}", f.name)
            }
        })
        .collect()
}

fn commit_format(cx: &mut Ctx, n: u8, f: LogFormat) -> bool {
    if let Err(e) = f.check() {
        cx.say(e);
        return false;
    }
    cx.commit(ChangeSet::one(Change::SetLogFormat {
        n,
        format: Box::new(f),
    }));
    true
}

// ------------------------------------------------------------------ print the log

#[derive(Debug)]
pub struct PrintLog {
    form: Form,
    job: Option<JobId>,
    copy_from: u8,
}

#[derive(Debug)]
struct Wrote(Result<String, String>);

impl PrintLog {
    fn new(cx: &mut Ctx) -> PrintLog {
        let st = cx.st();
        let last = st
            .log
            .iter()
            .rev()
            .find(|(_, h)| h.has_songs())
            .map(|(at, _)| at.date)
            .unwrap_or(cx.env.today);
        let which = st
            .settings
            .get(AUTOMATION_FORMAT)
            .cloned()
            .unwrap_or_else(|| "grid".into());
        let which = match which.as_str() {
            "worksheet" | "1" | "2" | "3" => which,
            _ => "grid".into(),
        };
        PrintLog {
            form: Form::new(vec![
                Field::new("From date", Kind::Text(10), &last.to_string()),
                Field::new("From hour", Kind::Digits(2), "0"),
                Field::new("To date", Kind::Text(10), &last.to_string()),
                Field::new("To hour", Kind::Digits(2), "23"),
                Field::new("Range", Kind::Toggle(vec!["wrap", "block"]), "wrap"),
                Field::new(
                    "Format",
                    Kind::Toggle(vec!["grid", "worksheet", "1", "2", "3"]),
                    &which,
                ),
                Field::new(
                    "Automation file name",
                    Kind::Text(80),
                    st.settings
                        .get(AUTOMATION_FILE)
                        .map(String::as_str)
                        .unwrap_or(""),
                ),
            ]),
            job: None,
            copy_from: 0,
        }
    }

    fn range(&self) -> Result<Range, String> {
        let date = |i| Date::parse(&self.form.get(i)).ok_or("Dates are YYYY-MM-DD");
        let hour = |i| {
            self.form
                .get(i)
                .parse::<u8>()
                .ok()
                .filter(|h| *h < 24)
                .ok_or("Hours are 0–23")
        };
        let r = Range {
            from: DateHour::new(date(0)?, hour(1)?),
            to: DateHour::new(date(2)?, hour(3)?),
            span: if self.form.get(4) == "block" {
                Span::Block
            } else {
                Span::Wrap
            },
        };
        if r.to < r.from {
            return Err("To comes before From".into());
        }
        if r.to.date.0 - r.from.date.0 > 99 {
            return Err("At most 100 days at a time".into());
        }
        Ok(r)
    }

    fn which(&self) -> Which {
        match self.form.get(5).as_str() {
            "worksheet" => Which::Worksheet,
            "1" => Which::Format(1),
            "2" => Which::Format(2),
            "3" => Which::Format(3),
            _ => Which::Grid,
        }
    }

    /// Keep the automation settings as typed (the API uses them too).
    fn save_settings(&self, cx: &mut Ctx) {
        let mut cs = ChangeSet::default();
        for (key, value) in [
            (AUTOMATION_FILE, self.form.get(6).trim().to_string()),
            (AUTOMATION_FORMAT, self.form.get(5)),
        ] {
            if cx.st().settings.get(key) != Some(&value) {
                cs.push(Change::PutSetting {
                    key: key.into(),
                    value,
                });
            }
        }
        cx.commit(cs);
    }
}

impl Screen for PrintLog {
    fn section(&self) -> Section {
        Section::PrintLog
    }
    fn title(&self) -> String {
        "Print the log".into()
    }
    fn status(&self, _: &StationState) -> String {
        if self.job.is_some() {
            "Writing…".into()
        } else if self.form.focus == 5 {
            "Format: grid uses the format assignment; work sheet, 1, 2 or 3 force one".into()
        } else if self.form.focus == 6 {
            "Automation file: @M @D @Y or @YYYY, @KKKKKKK call letters, @WWW weekday; \
             relative names go next to the station file. Blank: F9 prints to a text file"
                .into()
        } else if self.form.get(6).trim().is_empty() {
            "F9 prints to a file  F3 assignment  F4 formats  Alt-C copy a format".into()
        } else {
            "F9 writes automation files  F3 assignment  F4 formats  Alt-C copy a format".into()
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Export) if self.job.is_none() => {
                let range = match self.range() {
                    Ok(r) => r,
                    Err(e) => {
                        cx.say(e);
                        return Nav::Stay;
                    }
                };
                self.save_settings(cx);
                let template = self.form.get(6).trim().to_string();
                let which = self.which();
                if template.is_empty() || which == Which::Worksheet {
                    return file_prompt("log", cx.env.today);
                }
                // One automation file per date, without page breaks.
                let st = cx.snapshot();
                let dir = cx.env.dir.clone();
                self.job = Some(cx.spawn(Box::new(move |post| {
                    let mut written = 0;
                    let mut result = Ok(());
                    let mut d = range.from.date;
                    while d <= range.to.date {
                        let day = Range {
                            from: DateHour::new(
                                d,
                                if d == range.from.date {
                                    range.from.hour
                                } else {
                                    0
                                },
                            ),
                            to: DateHour::new(
                                d,
                                if d == range.to.date {
                                    range.to.hour
                                } else {
                                    23
                                },
                            ),
                            span: Span::Wrap,
                        };
                        let day = if range.span == Span::Block {
                            Range {
                                from: DateHour::new(d, range.from.hour),
                                to: DateHour::new(d, range.to.hour),
                                span: Span::Block,
                            }
                        } else {
                            day
                        };
                        let text = logformat::render(&st, &st.log_formats, &day, which, false);
                        if !text.is_empty() {
                            let path = dir.join(logformat::file_name(&st, &template, d));
                            if let Some(p) = path.parent() {
                                let _ = std::fs::create_dir_all(p);
                            }
                            if let Err(e) = std::fs::write(&path, text) {
                                result = Err(format!("{}: {e}", path.display()));
                                break;
                            }
                            written += 1;
                        }
                        d = d.add_days(1);
                    }
                    let r = result.map(|_| format!("Wrote {written} automation files"));
                    post(JobUpdate::Done(Arc::new(Wrote(r))));
                })));
                Nav::Stay
            }
            Some(Action::LogGrid) => Nav::Push(Box::new(LogGridScreen::new(cx.st()))),
            Some(Action::Formats) => Nav::Push(Box::new(crate::screens::menu::Menu::of(
                &crate::screens::menu::LOG_FORMATS,
            ))),
            Some(Action::CopyFormats) => Nav::Pick {
                title: "Copy which format".into(),
                items: format_names(cx.st()),
                cursor: 1,
                id: COPY_FROM,
            },
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        match (id, a) {
            (FILE_AS, Answer::Text(path)) => {
                if let Ok(r) = self.range() {
                    // Filing a log is printing it: notes rotate, count down and are killed
                    // (SPEC section 19).
                    let st = cx.st();
                    let (text, cs) =
                        juggler_core::notes::print_log(st, &st.log_formats, &r, self.which());
                    cx.commit(cs);
                    let lines = text.lines().map(str::to_string).collect();
                    self.job = Some(file_job(cx, path, lines));
                }
                Nav::Stay
            }
            (COPY_FROM, Answer::Picked(i)) => {
                self.copy_from = i as u8;
                Nav::Pick {
                    title: format!("Copy {} onto", format_names(cx.st())[i]),
                    items: format_names(cx.st()),
                    cursor: 0,
                    id: COPY_TO,
                }
            }
            (COPY_TO, Answer::Picked(i)) => {
                let from = self.copy_from as usize;
                if i == from {
                    cx.say("Pick a different format to copy onto");
                    return Nav::Stay;
                }
                let mut f = cx.st().log_formats.sets[from].clone();
                f.name = cx.st().log_formats.sets[i].name.clone();
                if commit_format(cx, i as u8, f) {
                    cx.say(format!("Copied onto {}", format_names(cx.st())[i]));
                }
                Nav::Stay
            }
            _ => Nav::Stay,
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
            return Nav::Stay;
        }
        filed(cx, &mut self.job, id, u);
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        // The log window on top, the days that have a log;
        // under it the range to print on the left and the keys on the right.
        use crate::widgets::{BODY, LABEL, Slot, SlotLook};
        let a = d.area;
        let st = d.st;
        let days: Vec<Date> = st
            .log
            .iter()
            .filter(|(_, h)| h.has_songs())
            .map(|(at, _)| at.date)
            .collect();
        let mid = a.x + a.w / 2;
        let q = a.w / 4;
        let centre = |d: &mut Draw, cx: usize, y: usize, t: &str, s| {
            d.cv.text(cx.saturating_sub(t.chars().count() / 2), y, t, s);
        };
        centre(d, mid, a.y + 1, "LOG WINDOW", LABEL);
        centre(d, a.x + q + 2, a.y + 2, "From", LABEL);
        centre(d, a.x + 3 * q - 2, a.y + 2, "To", LABEL);
        let day = |d: Option<&Date>| {
            d.map(|d| format!("{} {d}", d.weekday().label()))
                .unwrap_or_else(|| "no log".into())
        };
        centre(d, a.x + q + 2, a.y + 4, &day(days.first()), BODY);
        centre(d, a.x + 3 * q - 2, a.y + 4, &day(days.last()), BODY);
        let split = a.y + 6;
        d.cv.text(a.x, split, &"─".repeat(a.w), BODY);
        for y in split + 1..a.y + a.h {
            d.cv.put(mid, y, '│', BODY);
        }
        // The range: From and To each a date "at" an hour, centred in the left half.
        let lx = (a.w / 2).saturating_sub(18) / 2;
        let at = |field: usize, x: usize, y: usize, w: usize| Slot {
            field,
            label: (0, 0),
            look: SlotLook::Hidden,
            value: (x, y),
            width: w,
        };
        let top = split - a.y;
        centre(d, a.x + a.w / 4, split + 2, "From", LABEL);
        centre(d, a.x + a.w / 4, split + 5, "To", LABEL);
        d.cv.text(a.x + lx + 12, split + 3, "at", LABEL);
        d.cv.text(a.x + lx + 12, split + 6, "at", LABEL);
        let mut slots = vec![
            at(0, lx, top + 3, 11),
            at(1, lx + 15, top + 3, 2),
            at(2, lx, top + 6, 11),
            at(3, lx + 15, top + 6, 2),
            at(4, lx + 4, top + 8, 6),
        ];
        slots.push(Slot {
            field: 5,
            label: (2, top + 10),
            look: SlotLook::Leader(16),
            value: (18, top + 10),
            width: 10,
        });
        let rx = a.w / 2 + 2;
        slots.push(Slot {
            field: 6,
            label: (rx, a.h - 3),
            look: SlotLook::Plain,
            value: (rx, a.h - 2),
            width: a.w - rx - 1,
        });
        self.form.draw_slots(&mut d.cv, a.x, a.y, &slots);
        crate::screens::draw_keys(
            d,
            Section::PrintLog,
            mid + 4,
            split + 3,
            a.w / 2 - 6,
            a.y + a.h - 4,
        );
    }
}

// ------------------------------------------------------------------ assignment grid

#[derive(Debug)]
pub struct LogGridScreen {
    grid: Grid,
}

impl LogGridScreen {
    fn new(st: &StationState) -> LogGridScreen {
        // The screen draws the hours itself and rules the days and hours.
        let mut grid = Grid::week(1);
        grid.col_labels = vec![String::new(); 24];
        grid.spaced = true;
        for d in 0..7 {
            for h in 0..24 {
                let n = st.log_formats.grid[d][h];
                grid.cells[d][h] = if n == 0 { String::new() } else { n.to_string() };
            }
        }
        LogGridScreen { grid }
    }
}

impl Screen for LogGridScreen {
    fn section(&self) -> Section {
        Section::LogGrid
    }
    fn title(&self) -> String {
        "Log format assignment".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Type a format 1–3 in each hour; blank prints no log for that hour".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut g = [[0u8; 24]; 7];
                for (d, row) in g.iter_mut().enumerate() {
                    for (h, c) in row.iter_mut().enumerate() {
                        *c = self.grid.cells[d][h]
                            .parse::<u8>()
                            .ok()
                            .filter(|n| (1..=3).contains(n))
                            .unwrap_or(0);
                    }
                }
                cx.commit(ChangeSet::one(Change::SetLogGrid(g)));
                Nav::Pop
            }
            None if k.text.is_some_and(|c| !('1'..='3').contains(&c)) => Nav::Stay,
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        // The hours over the week, a format in each hour,
        // ruled between the days and the hours.
        use crate::widgets::{BODY, LABEL};
        let a = d.area;
        let (cw, lw) = (2, 6);
        let x = a.x + (a.w.saturating_sub(lw + 24 * cw + 1)) / 2;
        let y0 = a.y + 5;
        for (k, t) in ["HOURS", "of", "DAY"].iter().enumerate() {
            d.cv.text(x + lw - 1 - t.len(), a.y + 1 + k, t, LABEL);
        }
        crate::screens::draw_hour_heads(d, x + lw, a.y + 1, cw);
        // The grid's own (blank) heading row sits above its first day.
        self.grid.draw(&mut d.cv, x, y0 - 1, lw, cw, &|_, _| PANEL);
        for r in 0..=7 {
            d.cv.text(x - 1, y0 - 1 + 2 * r, &"─".repeat(lw + 24 * cw + 1), BODY);
        }
        for r in 0..7 {
            let y = y0 + 2 * r;
            d.cv.put(x - 1, y, '│', BODY);
            for h in 0..=24 {
                d.cv.put(x + lw - 1 + h * cw, y, '│', BODY);
            }
        }
    }
}

// ------------------------------------------------------------------ design

/// The design mockup: a ruler and five lines of item abbreviations and punctuation.
pub(crate) fn mockup(places: &[(u8, u16, u16, &str)], punct: &[Punct]) -> Vec<String> {
    let mut lines = vec![vec![' '; WIDTH]; LINES as usize];
    for &(line, col, len, abbr) in places {
        let ab: Vec<char> = abbr.chars().collect();
        for k in 0..len as usize {
            if let Some(c) = lines
                .get_mut(line as usize - 1)
                .and_then(|l| l.get_mut(col as usize - 1 + k))
            {
                *c = ab[k % ab.len().max(1)];
            }
        }
    }
    for p in punct {
        for k in 0..p.count as usize {
            if let Some(c) = lines
                .get_mut(p.line as usize - 1)
                .and_then(|l| l.get_mut(p.col as usize - 1 + k))
            {
                *c = p.ch;
            }
        }
    }
    let mut ruler = String::new();
    for c in 1..=WIDTH {
        ruler.push(if c % 10 == 0 {
            char::from_digit((c / 10 % 10) as u32, 10).unwrap_or('|')
        } else if c.is_multiple_of(5) {
            '+'
        } else {
            '.'
        });
    }
    std::iter::once(ruler)
        .chain(lines.into_iter().map(|l| l.into_iter().collect()))
        .collect()
}

/// The mockup under a format design: a numbered ruler with tick marks, then the lines as they
/// will print, from column `pan + 1`. `lines[0]` is the plain ruler [`mockup`] makes; the
/// drawn ruler replaces it.
pub(crate) fn draw_mockup(d: &mut Draw, r: Rect, lines: &[String], pan: usize) {
    let numbers = Style::new(Role::Label, Role::ListBg);
    let ticks = Style::new(Role::Body, Role::ListBg);
    d.cv.fill(r.x, r.y, r.w, r.h, ticks);
    let mut free = 0;
    for x in 0..r.w {
        let c = pan + 1 + x;
        if x >= free && (c == 1 || c.is_multiple_of(5)) {
            free = x
                + d.cv
                    .text_max(r.x + x, r.y, &c.to_string(), numbers, r.w - x)
                + 1;
        }
        let t = if c == 1 || c.is_multiple_of(5) {
            '┼'
        } else {
            '┴'
        };
        d.cv.put(r.x + x, r.y + 1, t, ticks);
    }
    for (i, l) in lines.iter().skip(1).enumerate().take(r.h.saturating_sub(2)) {
        let shown: String = l.chars().skip(pan).collect();
        d.cv.text_max(r.x, r.y + 2 + i, &shown, ticks, r.w);
    }
}

/// The items of a format design: names dotted to their abbreviation, then the values in olive
/// columns, headings in yellow. `cell` gives row `i`'s name, abbreviation and values.
pub(crate) fn draw_value_table(
    d: &mut Draw,
    r: Rect,
    heads: &[&str],
    list: &ListState,
    n: usize,
    col: usize,
    cell: &dyn Fn(usize) -> (String, &'static str, Vec<String>),
) {
    let lw = 35;
    let vx = lw + 6;
    let head = Style::new(Role::Label, Role::ListBg);
    d.cv.fill(r.x, r.y, r.w, r.h, LABEL);
    d.cv.text(r.x, r.y, "ITEM", head);
    d.cv.text(r.x + lw + 1, r.y, "ABBR", head);
    for (k, h) in heads.iter().enumerate() {
        d.cv.text(r.x + vx + k * 6, r.y, h, head);
    }
    let counter = list.counter(n);
    d.cv.text(
        (r.x + r.w).saturating_sub(counter.chars().count() + 1),
        r.y,
        &counter,
        head,
    );
    let rows = r.h.saturating_sub(1);
    for (line, i) in list.visible(n, rows).enumerate() {
        let y = r.y + 1 + line;
        let (label, abbr, vals) = cell(i);
        let t = fit(&dotted(&label, lw), lw);
        let on = i == list.cursor;
        d.cv.text(r.x, y, &t, if on { BRIGHT } else { LABEL });
        d.cv.text(r.x + lw + 1, y, abbr, if on { BRIGHT } else { LABEL });
        for (k, v) in vals.iter().enumerate() {
            let style = if on && k == col { CURSOR } else { FIELD };
            d.cv.text(r.x + vx + k * 6, y, &format!("{v:>4}"), style);
        }
    }
}

/// The song or breaknote design: line, column and length per item.
#[derive(Debug)]
pub struct Design {
    n: u8,
    songs: bool,
    /// (label, abbreviation, [line, column, length])
    rows: Vec<(&'static str, &'static str, [String; 3])>,
    punct: Vec<Punct>,
    list: ListState,
    col: usize,
    pan: usize,
}

const CLEAR: u32 = 10;

impl Design {
    fn new(n: u8, f: &LogFormat, songs: bool) -> Design {
        let row = |label, abbr, p: Option<(u8, u16, u16)>| {
            let v = p
                .map(|(l, c, n)| [l.to_string(), c.to_string(), n.to_string()])
                .unwrap_or_default();
            (label, abbr, v)
        };
        let rows = if songs {
            SongItem::ALL
                .iter()
                .map(|i| {
                    let p = f.song.iter().find(|p| p.item == *i);
                    row(i.label(), i.abbr(), p.map(|p| (p.line, p.col, p.len)))
                })
                .collect()
        } else {
            BreakItem::ALL
                .iter()
                .map(|i| {
                    let p = f.brk.iter().find(|p| p.item == *i);
                    row(i.label(), i.abbr(), p.map(|p| (p.line, p.col, p.len)))
                })
                .collect()
        };
        Design {
            n,
            songs,
            rows,
            punct: if songs {
                f.song_punct.clone()
            } else {
                f.brk_punct.clone()
            },
            list: ListState::default(),
            col: 0,
            pan: 0,
        }
    }

    /// The placements typed so far; a row needs all three numbers.
    fn places(&self) -> Result<Vec<(usize, u8, u16, u16)>, String> {
        let mut out = Vec::new();
        for (i, (label, _, v)) in self.rows.iter().enumerate() {
            if v.iter().all(|x| x.is_empty()) {
                continue;
            }
            let n = |x: &str| x.parse::<u16>().ok();
            match (n(&v[0]), n(&v[1]), n(&v[2])) {
                (Some(l), Some(c), Some(len)) => out.push((i, l as u8, c, len)),
                _ => return Err(format!("{label}: line, column and length")),
            }
        }
        Ok(out)
    }

    fn format(&self, st: &StationState) -> Result<LogFormat, String> {
        let mut f = st.log_formats.sets[self.n as usize].clone();
        let places = self.places()?;
        if self.songs {
            f.song = places
                .iter()
                .map(|&(i, line, col, len)| Placement {
                    item: SongItem::ALL[i],
                    line,
                    col,
                    len,
                })
                .collect();
        } else {
            f.brk = places
                .iter()
                .map(|&(i, line, col, len)| Placement {
                    item: BreakItem::ALL[i],
                    line,
                    col,
                    len,
                })
                .collect();
        }
        Ok(f)
    }
}

impl Screen for Design {
    fn section(&self) -> Section {
        Section::LogDesign
    }
    fn title(&self) -> String {
        format!(
            "{} design, {}",
            if self.songs { "Song" } else { "Breaknote" },
            if self.n == 0 {
                "work sheet".to_string()
            } else {
                format!("format {}", self.n)
            }
        )
    }
    fn status(&self, _: &StationState) -> String {
        "Line 1–5, column, length; Space blanks an item. F2 saves, F6 clears, F7 punctuation".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        let n = self.rows.len();
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.format(cx.st()) {
                Ok(f) => {
                    if commit_format(cx, self.n, f) {
                        cx.say("Design saved");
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
                text: "Clear every item of this design?".into(),
                id: CLEAR,
            },
            Some(Action::Punctuation) => {
                // Punctuation works on the saved design plus what is typed here.
                match self.format(cx.st()) {
                    Ok(f) => Nav::Push(Box::new(PunctScreen::new(
                        PunctFor::Log(self.n, self.songs),
                        if self.songs {
                            &f.song_punct
                        } else {
                            &f.brk_punct
                        },
                        if self.songs {
                            f.song
                                .iter()
                                .map(|p| (p.line, p.col, p.len, p.item.abbr()))
                                .collect()
                        } else {
                            f.brk
                                .iter()
                                .map(|p| (p.line, p.col, p.len, p.item.abbr()))
                                .collect()
                        },
                    ))),
                    Err(e) => {
                        cx.say(e);
                        Nav::Stay
                    }
                }
            }
            Some(Action::NextField) => {
                if self.col < 2 {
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
                self.rows[self.list.cursor].2[self.col].pop();
                Nav::Stay
            }
            Some(Action::ClearField) => {
                self.rows[self.list.cursor].2[self.col].clear();
                Nav::Stay
            }
            Some(Action::Delete) => {
                self.rows[self.list.cursor].2 = Default::default();
                Nav::Stay
            }
            Some(a) => {
                self.list.act(a, n);
                Nav::Stay
            }
            None => {
                match k.text {
                    Some(' ') => self.rows[self.list.cursor].2 = Default::default(),
                    Some(c) if c.is_ascii_digit() => {
                        let cell = &mut self.rows[self.list.cursor].2[self.col];
                        if cell.len() < 3 {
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
                r.2 = Default::default();
            }
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let a = d.area;
        let mh = 7.min(a.h / 2);
        let top = Rect { h: a.h - mh, ..a };
        draw_value_table(
            d,
            top,
            &["LINE", "COL", "LEN"],
            &self.list,
            self.rows.len(),
            self.col,
            &|i| {
                let (label, abbr, v) = &self.rows[i];
                (label.to_string(), *abbr, v.to_vec())
            },
        );
        let places: Vec<(u8, u16, u16, &str)> = self
            .places()
            .unwrap_or_default()
            .into_iter()
            .map(|(i, l, c, n)| (l, c, n, self.rows[i].1))
            .filter(|(l, c, n, _)| {
                (1..=LINES).contains(l) && *c >= 1 && (*c + n - 1) as usize <= WIDTH
            })
            .collect();
        let m = mockup(&places, &self.punct);
        draw_mockup(
            d,
            Rect {
                y: a.y + a.h - mh,
                h: mh,
                ..a
            },
            &m,
            self.pan,
        );
    }
}

// ------------------------------------------------------------------ punctuation

/// Whose punctuation is edited: a log format's song or breaknote design, or a report format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PunctFor {
    Log(u8, bool),
    Report(u8),
}

#[derive(Debug)]
pub struct PunctScreen {
    target: PunctFor,
    /// [character, line, column, count]
    rows: Vec<[String; 4]>,
    /// The design's items, for the mockup: (line, column, length, abbreviation).
    places: Vec<(u8, u16, u16, &'static str)>,
    list: ListState,
    col: usize,
}

impl PunctScreen {
    pub(crate) fn new(
        target: PunctFor,
        p: &[Punct],
        places: Vec<(u8, u16, u16, &'static str)>,
    ) -> PunctScreen {
        PunctScreen {
            target,
            rows: p
                .iter()
                .map(|p| {
                    [
                        p.ch.to_string(),
                        p.line.to_string(),
                        p.col.to_string(),
                        p.count.to_string(),
                    ]
                })
                .collect(),
            places,
            list: ListState::default(),
            col: 0,
        }
    }

    fn read(&self) -> Result<Vec<Punct>, String> {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.iter().any(|x| !x.is_empty()))
            .map(|(i, r)| {
                let n = |x: &str| x.parse::<u16>().ok();
                match (r[0].chars().next(), n(&r[1]), n(&r[2]), n(&r[3])) {
                    (Some(ch), Some(l), Some(c), Some(k)) => Ok(Punct {
                        ch,
                        line: l as u8,
                        col: c,
                        count: k,
                    }),
                    _ => Err(format!("Mark {}: character, line, column and count", i + 1)),
                }
            })
            .collect()
    }
}

impl Screen for PunctScreen {
    fn section(&self) -> Section {
        Section::LogPunct
    }
    fn title(&self) -> String {
        match self.target {
            PunctFor::Log(_, true) => "Song punctuation".into(),
            PunctFor::Log(_, false) => "Breaknote punctuation".into(),
            PunctFor::Report(n) => format!("Report {n} punctuation"),
        }
    }
    fn status(&self, _: &StationState) -> String {
        "Ins adds a mark, Del removes it; character, line, column, how many. F2 saves".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        let n = self.rows.len();
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read() {
                Ok(p) => {
                    let saved = match self.target {
                        PunctFor::Log(n, songs) => {
                            let mut f = cx.st().log_formats.sets[n as usize].clone();
                            if songs {
                                f.song_punct = p;
                            } else {
                                f.brk_punct = p;
                            }
                            commit_format(cx, n, f)
                        }
                        PunctFor::Report(n) => {
                            let mut f = crate::screens::reports::format_of(cx.st(), n);
                            f.punct = p;
                            crate::screens::reports::commit_format(cx, n, f)
                        }
                    };
                    if saved {
                        cx.say("Punctuation saved");
                        return Nav::Pop;
                    }
                    Nav::Stay
                }
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(Action::Insert) => {
                if n >= logformat::PUNCT_MAX {
                    cx.say("At most 50 marks");
                } else {
                    let at = if n == 0 { 0 } else { self.list.cursor + 1 };
                    self.rows.insert(at, Default::default());
                    self.list = ListState::at(at);
                    self.col = 0;
                }
                Nav::Stay
            }
            Some(Action::Delete) if n > 0 => {
                self.rows.remove(self.list.cursor);
                self.list.clamp(self.rows.len());
                Nav::Stay
            }
            Some(Action::ClearDesign) => {
                self.rows.clear();
                self.list = ListState::default();
                Nav::Stay
            }
            Some(Action::NextField) => {
                self.col = (self.col + 1) % 4;
                Nav::Stay
            }
            Some(Action::PrevField) => {
                self.col = (self.col + 3) % 4;
                Nav::Stay
            }
            Some(Action::Backspace) if n > 0 => {
                self.rows[self.list.cursor][self.col].pop();
                Nav::Stay
            }
            Some(Action::ClearField) if n > 0 => {
                self.rows[self.list.cursor][self.col].clear();
                Nav::Stay
            }
            Some(a) => {
                self.list.act(a, n);
                Nav::Stay
            }
            None => {
                if let Some(c) = k.text.filter(|c| !c.is_control())
                    && n > 0
                {
                    let cell = &mut self.rows[self.list.cursor][self.col];
                    if self.col == 0 {
                        *cell = c.to_string();
                    } else if c.is_ascii_digit() && cell.len() < 3 {
                        cell.push(c);
                    }
                }
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let a = d.area;
        let mh = 7.min(a.h / 2);
        let top = Rect { h: a.h - mh, ..a };
        draw_list(
            &mut d.cv,
            top,
            "Mark  Line   Col  Count",
            &self.list,
            self.rows.len(),
            &|i| {
                let r = &self.rows[i];
                (
                    format!("{:<4} {:>5} {:>5} {:>6}", r[0], r[1], r[2], r[3]),
                    BODY,
                )
            },
        );
        let vis = self.list.visible(self.rows.len(), top.h.saturating_sub(1));
        if let Some(line) = vis.clone().position(|i| i == self.list.cursor) {
            let x = top.x + [0, 5, 11, 17][self.col];
            let v = &self.rows[self.list.cursor][self.col];
            d.cv.text(x, top.y + 1 + line, &format!("{v:<4}"), CURSOR);
        }
        let punct = self.read().unwrap_or_default();
        let punct: Vec<Punct> = punct
            .into_iter()
            .filter(|p| {
                (1..=LINES).contains(&p.line)
                    && p.col >= 1
                    && (p.col + p.count.max(1) - 1) as usize <= WIDTH
            })
            .collect();
        draw_mockup(
            d,
            Rect {
                y: a.y + a.h - mh,
                h: mh,
                ..a
            },
            &mockup(&self.places, &punct),
            0,
        );
    }
}

// ------------------------------------------------------------------ header and footer

#[derive(Debug)]
pub struct Lines {
    n: u8,
    lines: [String; 9],
    list: ListState,
}

const EDIT_LINE: u32 = 20;

impl Lines {
    fn new(n: u8, f: &LogFormat) -> Lines {
        let mut lines: [String; 9] = Default::default();
        lines[..8].clone_from_slice(&f.header);
        lines[8] = f.footer.clone();
        Lines {
            n,
            lines,
            list: ListState::default(),
        }
    }
}

impl Screen for Lines {
    fn section(&self) -> Section {
        Section::LogLines
    }
    fn title(&self) -> String {
        "Header and footer".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Enter edits a line. @H @A hour, @M @D @Y date, @O clock, @KKKKKKK call, @WWW day, @IIII total, @UUUU music"
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut f = cx.st().log_formats.sets[self.n as usize].clone();
                f.header.clone_from_slice(&self.lines[..8]);
                f.footer = self.lines[8].clone();
                if commit_format(cx, self.n, f) {
                    cx.say("Header and footer saved");
                    return Nav::Pop;
                }
                Nav::Stay
            }
            Some(Action::Open) => Nav::Prompt {
                label: if self.list.cursor == 8 {
                    "Footer".into()
                } else {
                    format!("Header line {}", self.list.cursor + 1)
                },
                value: self.lines[self.list.cursor].clone(),
                max: WIDTH,
                id: EDIT_LINE,
            },
            Some(Action::ClearField) | Some(Action::Delete) => {
                self.lines[self.list.cursor].clear();
                Nav::Stay
            }
            Some(a) => {
                self.list.act(a, 9);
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
            "Line      Text (blank upper header lines print nothing)",
            &self.list,
            9,
            &|i| {
                let label = if i == 8 {
                    "Footer".to_string()
                } else {
                    format!("Header {}", i + 1)
                };
                (format!("{label:<10}{}", self.lines[i]), BODY)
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
    fn new(n: u8, f: &LogFormat) -> Params {
        Params {
            n,
            form: Form::new(vec![
                Field::new("Name", Kind::Text(24), &f.name),
                Field::new(
                    "Lines after songs",
                    Kind::Digits(1),
                    &f.after_song.to_string(),
                ),
                Field::new(
                    "Lines after breaknotes",
                    Kind::Digits(1),
                    &f.after_break.to_string(),
                ),
                Field::new(
                    "Lines after header",
                    Kind::Digits(1),
                    &f.after_header.to_string(),
                ),
                Field::new(
                    "Lines per page (0 none)",
                    Kind::Digits(3),
                    &f.page_lines.to_string(),
                ),
                Field::new(
                    "Print unscheduled",
                    Kind::Toggle(vec!["no", "yes"]),
                    if f.unscheduled { "yes" } else { "no" },
                ),
                Field::new(
                    "Line endings",
                    Kind::Toggle(vec!["LF", "CRLF"]),
                    if f.crlf { "CRLF" } else { "LF" },
                ),
                Field::new(
                    "Artist notes",
                    Kind::Toggle(vec!["none", "artist 1", "artists 1 and 2"]),
                    ["none", "artist 1", "artists 1 and 2"][f.artist_notes.min(2) as usize],
                ),
                Field::new(
                    "Anniversary days before",
                    Kind::Digits(1),
                    &f.anniv_before.to_string(),
                ),
                Field::new(
                    "Anniversary days after",
                    Kind::Digits(1),
                    &f.anniv_after.to_string(),
                ),
            ]),
        }
    }
}

impl Screen for Params {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Log parameters".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let num = |i: usize| self.form.get(i).parse::<u16>().unwrap_or(0);
                let mut f = cx.st().log_formats.sets[self.n as usize].clone();
                f.name = self.form.get(0).trim().to_string();
                f.after_song = num(1).min(9) as u8;
                f.after_break = num(2).min(9) as u8;
                f.after_header = num(3).min(9) as u8;
                f.page_lines = num(4);
                f.unscheduled = self.form.get(5) == "yes";
                f.crlf = self.form.get(6) == "CRLF";
                f.artist_notes = match self.form.get(7).as_str() {
                    "artist 1" => 1,
                    "artists 1 and 2" => 2,
                    _ => 0,
                };
                f.anniv_before = num(8).min(9) as u8;
                f.anniv_after = num(9).min(9) as u8;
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
        let r = centered(d.area, 64, 14);
        dialog(&mut d.cv, r, Some("Log parameters"));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 26);
    }
}

// ------------------------------------------------------------------ a format's parts

/// Open format `n`'s parts: a window over the Log formats menu.
pub fn format_parts(_: &mut Ctx, n: u8) -> Nav {
    Nav::Push(Box::new(FormatParts {
        n,
        list: crate::widgets::ListState::default(),
    }))
}

const PARTS: [&str; 4] = [
    "Song design",
    "Breaknote design",
    "Header/footer",
    "Parameters",
];

#[derive(Debug)]
pub struct FormatParts {
    n: u8,
    list: crate::widgets::ListState,
}

impl Screen for FormatParts {
    fn section(&self) -> Section {
        Section::Pick
    }
    fn title(&self) -> String {
        if self.n == 0 {
            "Work sheet".into()
        } else {
            format!("Format {}", self.n)
        }
    }
    fn modal(&self) -> bool {
        true
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let Some(a) = a else { return Nav::Stay };
        match a {
            Action::Back => Nav::Pop,
            Action::Open => {
                let n = self.n;
                let f = &cx.st().log_formats.sets[n as usize];
                match self.list.cursor {
                    0 => Nav::Push(Box::new(Design::new(n, f, true))),
                    1 => Nav::Push(Box::new(Design::new(n, f, false))),
                    2 => Nav::Push(Box::new(Lines::new(n, f))),
                    _ => Nav::Push(Box::new(Params::new(n, f))),
                }
            }
            a => {
                self.list.act(a, PARTS.len());
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = crate::screens::centered(d.area, 30, PARTS.len() + 4);
        let top = crate::widgets::dialog(&mut d.cv, r, Some(&self.title()));
        for (i, p) in PARTS.iter().enumerate() {
            let style = if i == self.list.cursor {
                crate::widgets::CURSOR
            } else {
                crate::widgets::BODY
            };
            d.cv.text(r.x + 3, top + 1 + i, &format!("{:<24}", p), style);
        }
    }
}
