//! Utilities → Other stations (SPEC section 33): copy songs, copy clocks, simulcast and repeat,
//! to or from another station on the station list. The other station's file is only ever
//! touched in a job (rule 2), through the store (rule 10).

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use juggler_core::report::RepeatPeriod;
use juggler_core::transfer::{self, Conflict, CopyInto, HourCopy};
use juggler_core::{CatCode, ChangeSet, ClockCode, DateHour, LevelKey, SongId, StationState};
use juggler_store::ChangeSink;

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, JobId, JobUpdate, Nav, Screen};
use crate::screens::browse::{pick_list, picked_list};
use crate::screens::centered;
use crate::screens::report::Report;
use crate::widgets::{
    BODY, CURSOR, DIM, Field, Form, Kind, LABEL, ListState, PANEL, dialog, draw_list, fit,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Songs,
    Clocks,
    Hours,
}

pub fn songs(cx: &mut Ctx) -> Nav {
    start(cx, What::Songs)
}
pub fn clocks(cx: &mut Ctx) -> Nav {
    start(cx, What::Clocks)
}
pub fn hours(cx: &mut Ctx) -> Nav {
    start(cx, What::Hours)
}

fn start(cx: &mut Ctx, what: What) -> Nav {
    let mut a = Across {
        what,
        stations: Vec::new(),
        target: None,
        to: true,
        other: None,
        job: None,
        stage: Stage::Loading,
        rows: Vec::new(),
        col: 0,
        typed: String::new(),
        tagged: BTreeSet::new(),
        list: ListState::default(),
    };
    let file = juggler_store::stations::registry_path(&cx.env.data);
    let me = cx.env.station_path.clone();
    a.job = Some(cx.spawn(Box::new(move |post| {
        let r = juggler_store::stations::Registry::load(&file).map(|reg| {
            reg.entries
                .into_iter()
                .filter(|e| !e.archived && me.as_ref().is_none_or(|m| *m != e.path))
                .map(|e| (e.path, format!("{} {}", e.calls, e.slogan)))
                .collect::<Vec<_>>()
        });
        post(JobUpdate::Done(Arc::new(Loaded::Stations(r))));
    })));
    Nav::Push(Box::new(a))
}

#[derive(Debug)]
enum Loaded {
    Stations(Result<Vec<(PathBuf, String)>, String>),
    Other(Result<Box<StationState>, String>),
    /// Copied into the other station: the report.
    Done(Result<Vec<String>, String>),
    /// Read from the other station: the changes for this one and the report.
    Back(Result<(ChangeSet, Vec<String>), String>),
}

#[derive(Debug, PartialEq, Eq)]
enum Stage {
    Loading,
    /// Picking songs or clocks in the source.
    Pick,
    Running,
}

const STATION: u32 = 1;
const DIRECTION: u32 = 2;
const GET_CATEGORY: u32 = 3;
const OPTIONS: u32 = 4;

/// One "other stations" task.
#[derive(Debug)]
pub struct Across {
    what: What,
    stations: Vec<(PathBuf, String)>,
    target: Option<usize>,
    /// Copy to the other station (else from it).
    to: bool,
    /// The other station, read when copying from it.
    other: Option<Arc<StationState>>,
    job: Option<JobId>,
    stage: Stage,
    /// The songs to copy, each with its Copy into fields as typed: ID, category, level,
    /// packet.
    rows: Vec<(SongId, [String; 4])>,
    /// The field the cursor is in: 0 the song's own ID, 1–4 the Copy into fields.
    col: usize,
    typed: String,
    /// The clocks tagged to copy.
    tagged: BTreeSet<ClockCode>,
    list: ListState,
}

impl Across {
    fn name(&self) -> String {
        self.target
            .and_then(|i| self.stations.get(i))
            .map(|s| s.1.clone())
            .unwrap_or_default()
    }

    /// The station songs and clocks are copied from.
    fn source<'a>(&'a self, here: &'a StationState) -> &'a StationState {
        if self.to {
            here
        } else {
            self.other.as_deref().unwrap_or(here)
        }
    }

    fn clock_codes(&self, here: &StationState) -> Vec<ClockCode> {
        self.source(here).clocks.keys().copied().collect()
    }

    /// Run the copy: into the other station, or read it and change this one.
    fn run(&mut self, cx: &mut Ctx, opts: Opts) {
        let Some(path) = self
            .target
            .and_then(|i| self.stations.get(i))
            .map(|s| s.0.clone())
        else {
            return;
        };
        let here = cx.snapshot();
        let today = cx.env.today;
        let rows = match self.copy_rows() {
            Ok(r) => r,
            Err(e) => {
                cx.say(e);
                return;
            }
        };
        let (what, tagged, to) = (self.what, self.tagged.clone(), self.to);
        let other = self.other.clone();
        self.stage = Stage::Running;
        self.job = Some(cx.spawn(Box::new(move |post| {
            let work = |src: &StationState, dst: &StationState| -> (ChangeSet, Vec<String>) {
                match what {
                    What::Songs => transfer::copy_songs_into(src, dst, &rows, opts.conflict, today),
                    What::Clocks => {
                        let codes: Vec<ClockCode> = tagged.iter().copied().collect();
                        transfer::copy_clocks(src, dst, &codes, opts.overwrite)
                    }
                    What::Hours => {
                        let (cs, unmatched) = transfer::copy_hours(src, dst, &opts.hours);
                        let mut report = vec![format!(
                            "{} hours changed in {} {}",
                            cs.changes
                                .iter()
                                .filter(|c| matches!(c, juggler_core::Change::PutHour { .. }))
                                .count(),
                            dst.info.call_letters,
                            dst.info.slogan
                        )];
                        if unmatched.is_empty() {
                            report.push("All IDs found.".into());
                        } else {
                            report.push(String::new());
                            report.extend(transfer::unmatched_report(src, dst, &unmatched));
                        }
                        (cs, report)
                    }
                }
            };
            if to {
                let r = juggler_store::open(&path, |_| {})
                    .map_err(|e| format!("{}: {e}", path.display()))
                    .and_then(|(dst, mut w)| {
                        let (cs, report) = work(&here, &dst);
                        let cs = juggler_core::report::track_moves(&dst, cs, today);
                        if !cs.is_empty() {
                            w.submit(cs);
                        }
                        w.close().map_err(|e| e.to_string())?;
                        Ok(report)
                    });
                post(JobUpdate::Done(Arc::new(Loaded::Done(r))));
            } else {
                let r = match other {
                    Some(src) => Ok(work(&src, &here)),
                    None => Err("The other station was not read".into()),
                };
                post(JobUpdate::Done(Arc::new(Loaded::Back(r))));
            }
        })));
    }
}

/// What the options form decided.
#[derive(Clone, Debug, Default)]
struct Opts {
    conflict: Conflict,
    overwrite: bool,
    hours: HourCopy,
}

impl Screen for Across {
    fn section(&self) -> Section {
        match self.what {
            What::Songs => Section::CopySongs,
            _ => Section::EditList,
        }
    }
    fn title(&self) -> String {
        let what = match self.what {
            What::Songs => "Copy songs",
            What::Clocks => "Copy clocks",
            What::Hours => "Simulcast or repeat",
        };
        match self.target {
            Some(_) => format!(
                "{what} {} {}",
                if self.to { "to" } else { "from" },
                self.name()
            ),
            None => what.into(),
        }
    }
    fn status(&self, _: &StationState) -> String {
        match (&self.stage, self.what) {
            (Stage::Loading, _) => "Reading…".into(),
            (Stage::Running, _) => "Copying…".into(),
            (_, What::Songs) => format!(
                "{} songs. Tab to Copy into. F6 category, Alt-G list, Del removes, F2 copies",
                self.rows.len()
            ),
            (_, What::Clocks) => format!(
                "{} clocks tagged. Enter tags, Delete untags. F2 copies",
                self.tagged.len()
            ),
            (_, What::Hours) => String::new(),
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        if self.stage != Stage::Pick {
            return match a {
                Some(Action::Back) if self.job.is_none() => Nav::Pop,
                _ => Nav::Stay,
            };
        }
        let st = cx.snapshot();
        match (self.what, a) {
            (_, Some(Action::Back)) => Nav::Pop,
            (What::Songs, Some(Action::Commit)) => {
                self.enter(cx, &st);
                if self.rows.is_empty() {
                    cx.say("No songs to copy");
                    return Nav::Stay;
                }
                if let Err(e) = self.copy_rows() {
                    cx.say(e);
                    return Nav::Stay;
                }
                Nav::Push(options(self.what))
            }
            (What::Clocks, Some(Action::Commit)) => {
                if self.tagged.is_empty() {
                    cx.say("Tag the clocks to copy with Enter");
                    return Nav::Stay;
                }
                Nav::Push(options(self.what))
            }
            (What::Songs, Some(Action::Open)) => {
                // Enter ends the row: the next row's own ID.
                if self.col == 0 {
                    self.enter(cx, &st);
                } else {
                    self.col = 0;
                    self.list.act(Action::Down, self.rows.len() + 1);
                }
                Nav::Stay
            }
            (What::Songs, Some(Action::NextField | Action::Right)) => {
                if self.col == 0 {
                    let at = self.list.cursor;
                    self.enter(cx, &st);
                    if at < self.rows.len() {
                        self.list = ListState::at(at);
                        self.col = 1;
                    }
                } else if self.col < 4 {
                    self.col += 1;
                } else if a == Some(Action::NextField) {
                    self.col = 0;
                    self.list.act(Action::Down, self.rows.len() + 1);
                }
                Nav::Stay
            }
            (What::Songs, Some(Action::PrevField | Action::Left)) => {
                self.col = self.col.saturating_sub(1);
                Nav::Stay
            }
            (What::Songs, Some(Action::GetCategory)) => Nav::Prompt {
                label: "Category and optional level (G or G1)".into(),
                value: String::new(),
                max: 2,
                id: GET_CATEGORY,
            },
            (What::Songs, Some(Action::GetList)) => pick_list(cx),
            (What::Songs, Some(Action::Delete))
                if self.col == 0 && self.list.cursor < self.rows.len() =>
            {
                self.rows.remove(self.list.cursor);
                Nav::Stay
            }
            (What::Songs, Some(Action::Backspace)) => {
                match self.field() {
                    Some(f) => {
                        f.pop();
                    }
                    None => {
                        self.typed.pop();
                    }
                }
                Nav::Stay
            }
            (What::Songs, Some(Action::ClearField)) => {
                match self.field() {
                    Some(f) => f.clear(),
                    None => self.typed.clear(),
                }
                Nav::Stay
            }
            (What::Songs, Some(a)) => {
                self.list.act(a, self.rows.len() + 1);
                if self.list.cursor >= self.rows.len() {
                    self.col = 0;
                }
                Nav::Stay
            }
            (What::Songs, None) => {
                let Some(c) = k.text.filter(|c| c.is_ascii_alphanumeric()) else {
                    return Nav::Stay;
                };
                let c = c.to_ascii_uppercase();
                let col = self.col;
                match self.field() {
                    Some(f) => {
                        let max = [juggler_core::ids::SONG_ID_MAX, 1, 1, 4][col - 1];
                        if max == 1 {
                            *f = c.to_string();
                        } else if f.len() < max {
                            f.push(c);
                        }
                    }
                    None => {
                        if self.typed.len() < juggler_core::ids::SONG_ID_MAX {
                            self.typed.push(c);
                        }
                    }
                }
                Nav::Stay
            }
            (What::Clocks, Some(Action::Open)) => {
                if let Some(c) = self.clock_codes(&st).get(self.list.cursor) {
                    self.tagged.insert(*c);
                    let n = self.clock_codes(&st).len();
                    self.list.act(Action::Down, n);
                }
                Nav::Stay
            }
            (What::Clocks, Some(Action::Delete)) => {
                if let Some(c) = self.clock_codes(&st).get(self.list.cursor) {
                    self.tagged.remove(c);
                }
                Nav::Stay
            }
            (What::Clocks, Some(a)) => {
                let n = self.clock_codes(&st).len();
                self.list.act(a, n);
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        let st = cx.snapshot();
        match (id, a) {
            (STATION, Answer::Picked(i)) => {
                self.target = Some(i);
                Nav::Pick {
                    title: format!("{} and {}", st.info.call_letters, self.name()),
                    items: vec![
                        format!("Copy to {}", self.name()),
                        format!("Copy from {}", self.name()),
                    ],
                    cursor: 0,
                    id: DIRECTION,
                }
            }
            (DIRECTION, Answer::Picked(i)) => {
                self.to = i == 0;
                if self.to {
                    return self.ready(cx);
                }
                // Read the other station first: what is copied comes from it.
                let path = self.stations[self.target.unwrap_or(0)].0.clone();
                self.stage = Stage::Loading;
                self.job = Some(cx.spawn(Box::new(move |post| {
                    let r = juggler_store::open(&path, |_| {})
                        .map_err(|e| format!("{}: {e}", path.display()))
                        .and_then(|(st, w)| {
                            w.close().map_err(|e| e.to_string())?;
                            Ok(Box::new(st))
                        });
                    post(JobUpdate::Done(Arc::new(Loaded::Other(r))));
                })));
                Nav::Stay
            }
            (GET_CATEGORY, Answer::Text(t)) => {
                let mut c = t.trim().chars();
                if let Some(cat) = c
                    .next()
                    .and_then(|c| CatCode::new(c.to_ascii_uppercase()).ok())
                {
                    let level: Option<u8> = c.as_str().parse().ok();
                    let ids: Vec<SongId> = self
                        .source(&st)
                        .library
                        .values()
                        .filter(|s| s.category == cat && level.is_none_or(|l| s.level == l))
                        .map(|s| s.id)
                        .collect();
                    if ids.is_empty() {
                        cx.say(format!("No songs in {}", t.trim().to_ascii_uppercase()));
                    }
                    self.add(&st, ids);
                }
                Nav::Stay
            }
            (OPTIONS, Answer::Text(t)) => {
                match parse_opts(self.what, &t) {
                    Ok(o) => self.run(cx, o),
                    Err(e) => cx.say(e),
                }
                Nav::Stay
            }
            (id, a) => {
                if let Some(l) = picked_list(cx, id, a) {
                    let src = self.source(&st);
                    let ids: Vec<SongId> = l
                        .songs
                        .into_iter()
                        .filter(|id| src.library.contains_key(id))
                        .collect();
                    self.add(&st, ids);
                }
                Nav::Stay
            }
        }
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        if self.job != Some(id) {
            return Nav::Stay;
        }
        let JobUpdate::Done(any) = u else {
            return Nav::Stay;
        };
        self.job = None;
        match any.downcast_ref::<Loaded>() {
            Some(Loaded::Stations(Ok(v))) => {
                self.stations = v.clone();
                if v.is_empty() {
                    cx.say("No other station on the station list (Utilities → Stations adds one)");
                    return Nav::Pop;
                }
                Nav::Pick {
                    title: "Which other station".into(),
                    items: v.iter().map(|s| s.1.clone()).collect(),
                    cursor: 0,
                    id: STATION,
                }
            }
            Some(Loaded::Other(Ok(st))) => {
                self.other = Some(Arc::new((**st).clone()));
                self.ready(cx)
            }
            Some(Loaded::Done(Ok(report))) => {
                self.stage = Stage::Pick;
                cx.say(format!("Copied to {}", self.name()));
                Nav::Push(Report::boxed(self.title(), report.clone()))
            }
            Some(Loaded::Back(Ok((cs, report)))) => {
                self.stage = Stage::Pick;
                cx.commit(cs.clone());
                cx.say(format!("Copied from {}", self.name()));
                Nav::Push(Report::boxed(self.title(), report.clone()))
            }
            Some(
                Loaded::Stations(Err(e))
                | Loaded::Other(Err(e))
                | Loaded::Done(Err(e))
                | Loaded::Back(Err(e)),
            ) => {
                self.stage = Stage::Pick;
                cx.say(e.clone());
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        let st = d.st;
        let a = d.area;
        match (self.what, &self.stage) {
            (_, Stage::Loading) => {
                d.cv.fill(a.x, a.y, a.w, a.h, BODY);
                d.cv.text(a.x + 1, a.y, "Reading the station list…", DIM);
            }
            (What::Songs, _) => self.draw_songs(d),
            (What::Clocks, _) => {
                let src = self.source(st);
                let codes = self.clock_codes(st);
                draw_list(
                    &mut d.cv,
                    a,
                    "   Clock  Name",
                    &self.list,
                    codes.len(),
                    &|i| {
                        let c = codes[i];
                        let name = src.clocks.get(&c).map(|x| x.name.as_str()).unwrap_or("");
                        if self.tagged.contains(&c) {
                            (format!(" ✓ {c}     {name}"), LABEL)
                        } else {
                            (format!("   {c}     {name}"), BODY)
                        }
                    },
                );
            }
            (What::Hours, _) => {
                d.cv.fill(a.x, a.y, a.w, a.h, BODY);
                d.cv.text(a.x + 1, a.y, &self.title(), PANEL);
            }
        }
    }
}

impl Across {
    /// The station and direction are chosen: songs and clocks are picked here; hours go
    /// straight to their form.
    fn ready(&mut self, _cx: &mut Ctx) -> Nav {
        self.stage = Stage::Pick;
        self.list = ListState::default();
        if self.what == What::Hours {
            return Nav::Push(options(What::Hours));
        }
        Nav::Stay
    }

    fn add(&mut self, st: &StationState, ids: Vec<SongId>) {
        for id in ids {
            if !self.rows.iter().any(|r| r.0 == id) {
                let row = (id, Self::into_fields(self.source(st), id));
                self.rows.push(row);
            }
        }
        self.list = ListState::at(self.rows.len());
        self.col = 0;
    }

    /// A song's Copy into fields as it is in its own station.
    fn into_fields(src: &StationState, id: SongId) -> [String; 4] {
        match src.library.get(&id) {
            Some(s) => {
                let c = CopyInto::of(s);
                [
                    c.id.to_string(),
                    c.cat.to_string(),
                    c.level.to_string(),
                    c.packet.map(|p| p.to_string()).unwrap_or_default(),
                ]
            }
            None => Default::default(),
        }
    }

    /// The Copy into field under the cursor, if it is in one.
    fn field(&mut self) -> Option<&mut String> {
        let (r, c) = (self.list.cursor, self.col);
        if c == 0 {
            return None;
        }
        self.rows.get_mut(r).map(|row| &mut row.1[c - 1])
    }

    /// The ID typed in the first column: a new row at the end, or another song on this row.
    fn enter(&mut self, cx: &mut Ctx, st: &StationState) {
        let t = std::mem::take(&mut self.typed);
        if t.is_empty() {
            return;
        }
        let at = self.list.cursor;
        match SongId::new(&t) {
            Ok(id) if self.source(st).library.contains_key(&id) => {
                if at < self.rows.len() {
                    let row = (id, Self::into_fields(self.source(st), id));
                    self.rows[at] = row;
                    self.list.act(Action::Down, self.rows.len() + 1);
                } else {
                    self.add(st, vec![id]);
                }
            }
            _ => cx.say(format!("No song {t}")),
        }
    }

    /// The Copy into fields read back, or the row and field at fault.
    fn copy_rows(&self) -> Result<Vec<(SongId, Option<CopyInto>)>, String> {
        self.rows
            .iter()
            .enumerate()
            .map(|(i, (id, f))| {
                let bad = |what: &str| format!("Row {}: {what}", i + 1);
                let into = CopyInto {
                    id: SongId::new(f[0].trim()).map_err(|_| bad("the Copy into ID"))?,
                    cat: f[1]
                        .chars()
                        .next()
                        .and_then(|c| CatCode::new(c).ok())
                        .ok_or_else(|| bad("the Copy into category"))?,
                    level: f[2]
                        .parse()
                        .ok()
                        .filter(|l| (1..=juggler_core::ids::LEVELS).contains(l))
                        .ok_or_else(|| bad("the Copy into level, 1–3"))?,
                    packet: match f[3].trim() {
                        "" | "0" => None,
                        p => Some(p.parse().map_err(|_| bad("the Copy into packet"))?),
                    },
                };
                Ok((*id, Some(into)))
            })
            .collect()
    }

    /// The Copy songs screen: Copy from on the left, the song's
    /// title and artist, and the Copy into column at the right.
    fn draw_songs(&self, d: &mut Draw) {
        let st = d.st;
        let a = d.area;
        let src = self.source(st);
        d.cv.fill(a.x, a.y, a.w, a.h, BODY);
        // Column starts: own ID, CL pack, title, artist, Copy into.
        let xs = [0usize, 9, 17, 40, 61];
        for x in &xs[1..] {
            for y in a.y..a.y + a.h {
                d.cv.put(a.x + x - 1, y, '│', BODY);
            }
        }
        d.cv.text(a.x, a.y, "Copy from:", LABEL);
        d.cv.text(a.x + xs[4] + 3, a.y, "Copy into:", LABEL);
        d.cv.text(a.x, a.y + 1, "ID", LABEL);
        d.cv.text(a.x + xs[1], a.y + 1, "CL Pack", LABEL);
        d.cv.text(a.x + xs[2] + 8, a.y + 1, "Title", LABEL);
        d.cv.text(a.x + xs[3] + 7, a.y + 1, "Artist", LABEL);
        d.cv.text(a.x + xs[4], a.y + 1, "ID      C L Pack", LABEL);
        let n = self.rows.len() + 1;
        let rows = a.h.saturating_sub(2);
        for (line, i) in self.list.visible(n, rows).enumerate() {
            let y = a.y + 2 + line;
            let here = i == self.list.cursor;
            let style = |c: usize| if here && self.col == c { CURSOR } else { BODY };
            let Some((id, into)) = self.rows.get(i) else {
                d.cv.text(a.x, y, &format!("{:<8}", self.typed), style(0));
                continue;
            };
            let own = if here && self.col == 0 && !self.typed.is_empty() {
                self.typed.clone()
            } else {
                id.to_string()
            };
            d.cv.text(a.x, y, &format!("{own:<8}"), style(0));
            match src.library.get(id) {
                Some(s) => {
                    let pack = s.packet.map(|p| p.to_string()).unwrap_or_default();
                    d.cv.text(
                        a.x + xs[1],
                        y,
                        &format!("{}{} {pack:>4}", s.category, s.level),
                        BODY,
                    );
                    d.cv.text(a.x + xs[2], y, &fit(&s.title, 22), BODY);
                    d.cv.text(a.x + xs[3], y, &fit(&s.artist1, 20), BODY);
                }
                None => {
                    d.cv.text(a.x + xs[1], y, "not in the library", DIM);
                }
            }
            let x = a.x + xs[4];
            d.cv.text(x, y, &format!("{:<7}", into[0]), style(1));
            d.cv.text(x + 8, y, &format!("{:<1}", into[1]), style(2));
            d.cv.text(x + 10, y, &format!("{:<1}", into[2]), style(3));
            d.cv.text(x + 12, y, &format!("{:>4}", into[3]), style(4));
        }
    }
}

// ------------------------------------------------------------------ options

fn options(what: What) -> Box<dyn Screen> {
    let fields = match what {
        What::Songs => vec![Field::new(
            "If the ID is taken",
            Kind::Toggle(vec!["don't copy", "overwrite", "next free number"]),
            "don't copy",
        )],
        What::Clocks => vec![Field::new(
            "If the clock code is taken",
            Kind::Toggle(vec!["don't copy", "overwrite"]),
            "don't copy",
        )],
        What::Hours => vec![
            Field::new(
                "Copy",
                Kind::Toggle(vec!["simulcast", "repeat"]),
                "simulcast",
            ),
            Field::new("From date", Kind::Text(13), ""),
            Field::new("To date", Kind::Text(13), ""),
            Field::new("Simulcast hours (like 6-9)", Kind::Text(5), "0-23"),
            Field::new("Repeat to date:hour", Kind::Text(13), ""),
            Field::new(
                "Breaknotes",
                Kind::Toggle(vec!["don't copy", "copy"]),
                "don't copy",
            ),
            Field::new(
                "Stacks",
                Kind::Toggle(vec!["update", "don't update"]),
                "update",
            ),
            Field::new("Leave out levels (like X1 Y2)", Kind::Upper(40), ""),
        ],
    };
    Box::new(Options {
        what,
        form: Form::new(fields),
    })
}

/// The options of a copy, then F2 to run it.
#[derive(Debug)]
pub struct Options {
    what: What,
    form: Form,
}

/// The form's fields joined for the answer.
fn join(f: &Form) -> String {
    (0..f.fields.len())
        .map(|i| f.get(i))
        .collect::<Vec<_>>()
        .join("\u{1f}")
}

fn levels(s: &str) -> Result<BTreeSet<LevelKey>, String> {
    let mut out = BTreeSet::new();
    for w in s.split([' ', ',']).filter(|w| !w.is_empty()) {
        let mut c = w.chars();
        let bad = || format!("`{w}`: a category and level, like X1");
        let cat = CatCode::new(c.next().ok_or_else(bad)?)?;
        out.insert(LevelKey::new(cat, c.as_str().parse().map_err(|_| bad())?));
    }
    Ok(out)
}

fn parse_opts(what: What, s: &str) -> Result<Opts, String> {
    let v: Vec<&str> = s.split('\u{1f}').collect();
    let mut o = Opts::default();
    match what {
        What::Songs => {
            o.conflict = match v[0] {
                "overwrite" => Conflict::Overwrite,
                "next free number" => Conflict::NextNumber,
                _ => Conflict::Skip,
            };
        }
        What::Clocks => o.overwrite = v[0] == "overwrite",
        What::Hours => {
            let date = |t: &str| {
                DateHour::parse(t.trim(), 0).ok_or(format!("`{t}`: YYYY-MM-DD or YYYY-MM-DD:HH"))
            };
            let (from, to) = (date(v[1])?, date(v[2])?);
            let to_end = if v[2].contains(':') {
                to
            } else {
                DateHour::new(to.date, 23)
            };
            if to_end < from {
                return Err("To comes before From".into());
            }
            o.hours.periods = if v[0] == "repeat" {
                vec![RepeatPeriod {
                    from,
                    to: to_end,
                    target: date(v[4])?,
                }]
            } else {
                let (lo, hi) = v[3]
                    .split_once('-')
                    .and_then(|(a, b)| {
                        Some((a.trim().parse::<u8>().ok()?, b.trim().parse::<u8>().ok()?))
                    })
                    .filter(|(a, b)| a <= b && *b < 24)
                    .ok_or("Simulcast hours like 6-9, 0–23")?;
                let mut grid = [[false; 24]; 7];
                for row in grid.iter_mut() {
                    for h in lo..=hi {
                        row[h as usize] = true;
                    }
                }
                transfer::simulcast_periods(from.date, to_end.date, &grid)
            };
            o.hours.events = v[5] == "copy";
            o.hours.update = v[6] == "update";
            o.hours.exclude = levels(v[7])?;
        }
    }
    Ok(o)
}

impl Screen for Options {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Copy options".into()
    }
    fn status(&self, _: &StationState) -> String {
        "F2 copies".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match parse_opts(self.what, &join(&self.form)) {
                Ok(_) => Nav::Answer(OPTIONS, Answer::Text(join(&self.form))),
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
        let h = self.form.fields.len() + 4;
        let r = centered(d.area, 76, h);
        dialog(&mut d.cv, r, Some("Copy options"));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 38);
    }
}
