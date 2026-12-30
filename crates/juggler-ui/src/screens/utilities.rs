//! Utilities: station parameters, import, export. Import and export read and write files in a
//! job, never on the input path.

use std::sync::Arc;

use juggler_core::report::{days_setting, get_setting, setting};
use juggler_core::{Change, ChangeSet, Date, StationInfo};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use juggler_store::mapping;

use crate::screen::{Answer, Ctx, Draw, JobId, JobUpdate, Nav, Screen};
use crate::widgets::{
    BODY, Field, Form, Kind, LABEL, ListState, PANEL, WARN, draw_list, fit, panel,
};

pub fn parameters(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(Parameters::new(cx)))
}
pub fn import(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(Import::new()))
}
pub fn export(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(Export::new(cx.env.today)))
}

// ------------------------------------------------------------------ station parameters

#[derive(Debug)]
pub struct Parameters {
    form: Form,
}

const KEYS: [(usize, (&str, &str)); 10] = [
    (3, setting::ADJUST_EXACT),
    (4, setting::SECONDS_UNDER),
    (5, setting::SECONDS_OVER),
    (6, setting::DAYS_BACK),
    (7, setting::DAYS_AHEAD),
    (8, setting::SONG_ID_TYPE),
    (9, setting::TIME_STYLE),
    (10, setting::DATE_STYLE),
    (11, setting::DIGGABLE_LIMIT),
    (12, setting::PATTERN_METHOD),
];

impl Parameters {
    fn new(cx: &Ctx) -> Parameters {
        let st = cx.st();
        let g = |s| get_setting(st, s).to_string();
        // The song ID type is set before songs exist.
        let id_kind = if st.library.is_empty() {
            Kind::Toggle(vec!["numeric", "alphanumeric"])
        } else {
            Kind::Fixed
        };
        Parameters {
            form: Form::new(vec![
                Field::new(
                    "Call letters",
                    Kind::Text(juggler_core::station::CALL_LETTERS_MAX),
                    &st.info.call_letters,
                ),
                Field::new(
                    "Slogan",
                    Kind::Text(juggler_core::station::SLOGAN_MAX),
                    &st.info.slogan,
                ),
                Field::new("Broadcast day starts at", Kind::Fixed, "0"),
                Field::new(
                    "Adjust timing to exact time",
                    Kind::Toggle(vec!["no", "yes"]),
                    &g(setting::ADJUST_EXACT),
                ),
                Field::new(
                    "Seconds under scheduled",
                    Kind::Digits(3),
                    &g(setting::SECONDS_UNDER),
                ),
                Field::new(
                    "Seconds over scheduled",
                    Kind::Digits(3),
                    &g(setting::SECONDS_OVER),
                ),
                Field::new(
                    "Days kept in the past",
                    Kind::Digits(3),
                    &g(setting::DAYS_BACK),
                ),
                Field::new(
                    "Days schedulable ahead",
                    Kind::Digits(2),
                    &g(setting::DAYS_AHEAD),
                ),
                Field::new("Song ID type", id_kind, &g(setting::SONG_ID_TYPE)),
                Field::new(
                    "Time style",
                    Kind::Toggle(vec!["12h", "24h"]),
                    &g(setting::TIME_STYLE),
                ),
                Field::new(
                    "Date style",
                    Kind::Toggle(vec!["mdy", "dmy"]),
                    &g(setting::DATE_STYLE),
                ),
                Field::new(
                    "Packets below this are diggable",
                    Kind::Digits(4),
                    &g(setting::DIGGABLE_LIMIT),
                ),
                Field::new(
                    "Clock pattern method",
                    Kind::Toggle(vec!["normal", "combined"]),
                    &g(setting::PATTERN_METHOD),
                ),
                Field::new(
                    "Last backup taken",
                    Kind::Fixed,
                    st.settings
                        .get(crate::screens::backup::LAST_BACKUP)
                        .map(String::as_str)
                        .unwrap_or("never"),
                ),
            ]),
        }
    }

    fn save(&mut self, cx: &mut Ctx) -> Result<(), (usize, String)> {
        let num = |i: usize, lo: u32, hi: u32| -> Result<u32, (usize, String)> {
            let v = self.form.get(i);
            v.parse::<u32>()
                .ok()
                .filter(|n| (lo..=hi).contains(n))
                .ok_or((
                    i,
                    format!("{} must be {lo}–{hi}", self.form.fields[i].label),
                ))
        };
        num(4, 0, 999)?;
        num(5, 0, 999)?;
        let back = num(6, 1, 999)?;
        num(7, 1, 99)?;
        num(11, 0, 9999)?;
        let mut cs = ChangeSet::one(Change::SetStationInfo(
            StationInfo {
                call_letters: self.form.get(0),
                slogan: self.form.get(1),
            }
            .clamped(),
        ));
        for (i, (key, _)) in KEYS {
            cs.push(Change::PutSetting {
                key: key.into(),
                value: self.form.get(i),
            });
        }
        // Warn when history older than the window is gone before a separation needs it.
        let longest = cx
            .st()
            .policy
            .sets
            .iter()
            .flat_map(|p| p.rules.min_separation.values())
            .max()
            .copied()
            .unwrap_or(0);
        cx.commit(cs);
        if longest as i64 > back as i64 * 86_400 {
            cx.say(format!("Warning: days kept in the past is shorter than the longest minimum separation ({} days)", longest / 86_400 + 1));
        }
        let _ = days_setting(cx.st(), setting::DAYS_BACK);
        Ok(())
    }
}

impl Screen for Parameters {
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Station parameters".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.save(cx) {
                Ok(()) => Nav::Pop,
                Err((i, e)) => {
                    self.form.focus_on(i);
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
    fn modal(&self) -> bool {
        true
    }
    fn draw(&self, d: &mut Draw) {
        // A window over the Utilities menu: the last backup on
        // top, the station's identity and timing, then the log window and the display.
        use crate::widgets::{LABEL, Slot, SlotLook};
        let (w, h) = (54, 22.min(d.area.h));
        let r = crate::screens::centered(d.area, w, h);
        let top = crate::widgets::dialog(&mut d.cv, r, Some("Station parameters")) + 1;
        let x = r.x + 2;
        let lw = 32;
        let row = |field: usize, y: usize| Slot {
            field,
            label: (0, y),
            look: SlotLook::Leader(lw),
            value: (lw, y),
            width: w - 4 - lw,
        };
        let mut slots = vec![row(13, 0), row(0, 2)];
        // The slogan under its own label, centred, as long as the station's slogan may be.
        slots.push(Slot {
            field: 1,
            label: (0, 3),
            look: SlotLook::Plain,
            value: (4, 4),
            width: w - 12,
        });
        for (k, f) in (2..=5).enumerate() {
            slots.push(row(f, 5 + k));
        }
        d.cv.text(r.x + (w - 10) / 2, top + 9, "LOG WINDOW", LABEL);
        slots.push(row(6, 10));
        slots.push(row(7, 11));
        d.cv.text(r.x + (w - 7) / 2, top + 12, "DISPLAY", LABEL);
        for (k, f) in (8..=12).enumerate() {
            slots.push(row(f, 13 + k));
        }
        slots.retain(|s| top + s.value.1 < r.y + r.h - 1);
        self.form.draw_slots(&mut d.cv, x, top, &slots);
    }
}

// ------------------------------------------------------------------ import

/// What an import job hands back.
pub struct ImportDone {
    pub result: Result<Imported, String>,
}

/// What an import job found.
pub enum Imported {
    /// Imported: the changes, a summary and the rejects.
    Done(ChangeSet, String, Vec<String>),
    /// A song file in another layout: map its columns first (SPEC section 28).
    Map {
        text: Arc<String>,
        header: Vec<String>,
        first: Vec<String>,
    },
}

#[derive(Debug)]
pub struct Import {
    form: Form,
    job: Option<JobId>,
    summary: String,
    rejects: Vec<String>,
}

impl Import {
    fn new() -> Import {
        Import {
            form: Form::new(vec![
                Field::new("Import", Kind::Toggle(vec!["songs", "setup"]), "songs"),
                Field::new("File", Kind::Text(120), ""),
            ]),
            job: None,
            summary: String::new(),
            rejects: Vec::new(),
        }
    }
}

impl Screen for Import {
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Import".into()
    }
    fn status(&self, _: &juggler_core::StationState) -> String {
        if self.job.is_some() {
            "importing…".into()
        } else {
            String::new()
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            // A running import finishes before the screen can close, so its changes land.
            Some(Action::Back) if self.job.is_none() => Nav::Pop,
            Some(Action::Commit) if self.job.is_none() => {
                let (kind, path) = (self.form.get(0), self.form.get(1));
                if path.trim().is_empty() {
                    cx.say("Type the file to import");
                    return Nav::Stay;
                }
                let st = cx.snapshot();
                let today = cx.env.today;
                self.summary.clear();
                self.rejects.clear();
                self.job = Some(cx.spawn(Box::new(move |post| {
                    let result = run_import(&st, &kind, &path, today);
                    post(JobUpdate::Done(Arc::new(ImportDone { result })));
                })));
                Nav::Stay
            }
            Some(Action::PickList) => Nav::Stay,
            _ => {
                if self.job.is_none() {
                    self.form.act(a, k);
                }
                Nav::Stay
            }
        }
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        if Some(id) != self.job {
            return Nav::Stay;
        }
        if let JobUpdate::Done(any) = u {
            self.job = None;
            match any.downcast_ref::<ImportDone>().map(|d| &d.result) {
                Some(Ok(Imported::Done(cs, summary, rejects))) => {
                    cx.commit(cs.clone());
                    self.summary = summary.clone();
                    self.rejects = rejects.clone();
                }
                Some(Ok(Imported::Map {
                    text,
                    header,
                    first,
                })) => {
                    return Nav::Push(Box::new(ImportMap::new(
                        cx.st(),
                        text.clone(),
                        header.clone(),
                        first.clone(),
                    )));
                }
                Some(Err(e)) => self.summary = e.clone(),
                None => {}
            }
        }
        Nav::Stay
    }
    fn answer(&mut self, _: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let (MAPPED, Answer::Text(t)) = (id, a) {
            let mut lines = t.lines().map(str::to_string);
            self.summary = lines.next().unwrap_or_default();
            self.rejects = lines.collect();
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let a = d.area;
        // A band across the screen; what the import did goes below it.
        let r = crate::screen::Rect { h: 7, ..a };
        panel(&mut d.cv, r, "Import");
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 10);
        d.cv.text(
            r.x + 2,
            r.y + 5,
            "F2 imports. Songs: CSV with a header row. Setup: TOML (Q-43).",
            PANEL,
        );
        let y = r.y + r.h + 1;
        d.cv.text_max(2, y, &self.summary, BODY, a.w - 4);
        for (i, line) in self
            .rejects
            .iter()
            .take(a.h.saturating_sub(y + 2 - a.y))
            .enumerate()
        {
            d.cv.text_max(4, y + 1 + i, line, WARN, a.w - 6);
        }
    }
}

fn run_import(
    st: &juggler_core::StationState,
    kind: &str,
    path: &str,
    today: Date,
) -> Result<Imported, String> {
    let text = std::fs::read_to_string(path.trim()).map_err(|e| format!("{path}: {e}"))?;
    if kind == "setup" {
        let cs = juggler_store::import::setup_toml(st, &text).map_err(|e| e.join("; "))?;
        let n = cs.changes.len();
        return Ok(Imported::Done(
            cs,
            format!("Setup applied: {n} changes"),
            Vec::new(),
        ));
    }
    let header = mapping::header(&text)?;
    if !mapping::is_plain(&header) {
        return Ok(Imported::Map {
            first: mapping::first_row(&text),
            text: Arc::new(text),
            header,
        });
    }
    let r = juggler_store::import::songs_csv(st, &text, today)?;
    let (cs, summary, rejects) = summarise(r);
    Ok(Imported::Done(cs, summary, rejects))
}

fn summarise(r: juggler_store::import::SongImport) -> (ChangeSet, String, Vec<String>) {
    let rejects = r
        .rejects
        .iter()
        .map(|(l, why)| format!("line {l}: {why}"))
        .collect();
    let summary = format!(
        "{} added, {} updated, {} unchanged, {} rejected",
        r.added,
        r.updated,
        r.unchanged,
        r.rejects.len()
    );
    (r.changes, summary, rejects)
}

// ------------------------------------------------------------------ column mapping

const MAPPED: u32 = 810;
const PICK_FIELD: u32 = 811;

/// The defaults below the columns: label, then the value as typed.
const DEFAULTS: [&str; 5] = [
    "Category for new songs",
    "Level for new songs",
    "Runtime for new songs",
    "First new ID",
    "Featured artists to artist 2",
];

/// Map a song file's columns to song fields (SPEC section 28, Q-131).
#[derive(Debug)]
pub struct ImportMap {
    text: Arc<String>,
    header: Vec<String>,
    first: Vec<String>,
    columns: Vec<Option<String>>,
    /// Category, level, runtime, first ID as typed; featured as yes/no.
    defaults: [String; 5],
    list: ListState,
    job: Option<JobId>,
}

#[derive(Debug)]
struct MapDone(Result<(ChangeSet, String, Vec<String>), String>);

impl ImportMap {
    fn new(
        st: &juggler_core::StationState,
        text: Arc<String>,
        header: Vec<String>,
        first: Vec<String>,
    ) -> ImportMap {
        let m = mapping::Mapping::for_header(st, &header);
        ImportMap {
            text,
            first,
            columns: m.columns.clone(),
            defaults: [
                m.category.map(|c| c.to_string()).unwrap_or_default(),
                m.level.to_string(),
                m.runtime.map(|r| r.to_string()).unwrap_or_default(),
                m.first_id.map(|n| n.to_string()).unwrap_or_default(),
                if m.featured { "yes" } else { "no" }.into(),
            ],
            header,
            list: ListState::default(),
            job: None,
        }
    }

    fn rows(&self) -> usize {
        self.header.len() + DEFAULTS.len()
    }

    /// The default row under the cursor, if it is one.
    fn default_row(&self) -> Option<usize> {
        self.list.cursor.checked_sub(self.header.len())
    }

    fn mapping(&self) -> Result<mapping::Mapping, String> {
        let d = &self.defaults;
        Ok(mapping::Mapping {
            columns: self.columns.clone(),
            category: match d[0].trim() {
                "" => None,
                c => Some(juggler_core::CatCode::parse(c)?),
            },
            level: d[1].trim().parse().map_err(|_| "Level is 1–3")?,
            runtime: match d[2].trim() {
                "" => None,
                r => Some(juggler_core::Runtime::parse(r).ok_or("Runtime is m:ss")?),
            },
            first_id: match d[3].trim() {
                "" => None,
                n => Some(n.parse().map_err(|_| "First new ID is a number")?),
            },
            featured: d[4] == "yes",
        })
    }

    fn fields() -> Vec<&'static str> {
        juggler_store::import::SONG_COLUMNS.to_vec()
    }
}

impl Screen for ImportMap {
    fn section(&self) -> Section {
        Section::ImportMap
    }
    fn title(&self) -> String {
        "Column mapping".into()
    }
    fn status(&self, _: &juggler_core::StationState) -> String {
        if self.job.is_some() {
            return "importing…".into();
        }
        match self.default_row() {
            None => "Enter or F5 picks a song field; Delete ignores the column. F2 imports".into(),
            Some(4) => "Space switches. F2 imports".into(),
            Some(_) => "Type the value. F2 imports".into(),
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        if self.job.is_some() {
            return Nav::Stay;
        }
        let n = self.rows();
        match (a, self.default_row()) {
            (Some(Action::Back), _) => Nav::Pop,
            (Some(Action::Commit), _) => {
                let m = match self.mapping().and_then(|m| m.check(cx.st()).map(|_| m)) {
                    Ok(m) => m,
                    Err(e) => {
                        cx.say(e);
                        return Nav::Stay;
                    }
                };
                let (key, value) = m.setting(&self.header);
                cx.commit(ChangeSet::one(Change::PutSetting { key, value }));
                let st = cx.snapshot();
                let text = self.text.clone();
                let today = cx.env.today;
                self.job = Some(cx.spawn(Box::new(move |post| {
                    let r = mapping::songs_mapped(&st, &text, &m, today).map(summarise);
                    post(JobUpdate::Done(Arc::new(MapDone(r))));
                })));
                Nav::Stay
            }
            (Some(Action::Open) | Some(Action::PickList), None) => {
                let mut items = vec!["(ignore this column)".to_string()];
                items.extend(ImportMap::fields().iter().map(|f| f.to_string()));
                let cursor = self.columns[self.list.cursor]
                    .as_deref()
                    .and_then(|f| ImportMap::fields().iter().position(|x| *x == f))
                    .map(|i| i + 1)
                    .unwrap_or(0);
                Nav::Pick {
                    title: format!("Use {} as", self.header[self.list.cursor]),
                    items,
                    cursor,
                    id: PICK_FIELD,
                }
            }
            (Some(Action::Delete) | Some(Action::ClearField), None) => {
                self.columns[self.list.cursor] = None;
                Nav::Stay
            }
            (Some(Action::Toggle), Some(4)) => {
                let v = &mut self.defaults[4];
                *v = if v == "yes" { "no" } else { "yes" }.into();
                Nav::Stay
            }
            (Some(Action::Backspace), Some(i)) if i < 4 => {
                self.defaults[i].pop();
                Nav::Stay
            }
            (Some(Action::Delete) | Some(Action::ClearField), Some(i)) if i < 4 => {
                self.defaults[i].clear();
                Nav::Stay
            }
            (Some(a), _) => {
                self.list.act(a, n);
                Nav::Stay
            }
            (None, Some(i)) => {
                if let Some(c) = k.text.filter(|c| !c.is_control()) {
                    if i == 4 {
                        match c.to_ascii_lowercase() {
                            'y' => self.defaults[4] = "yes".into(),
                            'n' => self.defaults[4] = "no".into(),
                            _ => {}
                        }
                    } else if self.defaults[i].chars().count() < 7 {
                        let c = if i == 0 { c.to_ascii_uppercase() } else { c };
                        self.defaults[i].push(c);
                    }
                }
                Nav::Stay
            }
            (None, None) => Nav::Stay,
        }
    }
    fn answer(&mut self, _: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let (PICK_FIELD, Answer::Picked(i)) = (id, a) {
            let f = i
                .checked_sub(1)
                .and_then(|i| ImportMap::fields().get(i).map(|f| f.to_string()));
            self.columns[self.list.cursor] = f;
        }
        Nav::Stay
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        if self.job != Some(id) {
            return Nav::Stay;
        }
        if let JobUpdate::Done(any) = u
            && let Some(MapDone(r)) = any.downcast_ref::<MapDone>()
        {
            self.job = None;
            match r {
                Ok((cs, summary, rejects)) => {
                    cx.commit(cs.clone());
                    let mut text = summary.clone();
                    for line in rejects {
                        text.push('\n');
                        text.push_str(line);
                    }
                    return Nav::Answer(MAPPED, Answer::Text(text));
                }
                Err(e) => cx.say(e.clone()),
            }
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let h = self.header.len();
        draw_list(
            &mut d.cv,
            d.area,
            "Column                    First row                         Use as",
            &self.list,
            self.rows(),
            &|i| {
                if i < h {
                    let first = self.first.get(i).map(String::as_str).unwrap_or("");
                    let field = self.columns[i].as_deref().unwrap_or("");
                    (
                        format!("{} {} {}", fit(&self.header[i], 25), fit(first, 33), field),
                        BODY,
                    )
                } else {
                    let j = i - h;
                    (
                        format!("{} {}", fit(DEFAULTS[j], 59), self.defaults[j]),
                        LABEL,
                    )
                }
            },
        );
    }
}

// ------------------------------------------------------------------ export

pub struct ExportDone {
    pub result: Result<String, String>,
}

#[derive(Debug)]
pub struct Export {
    form: Form,
    job: Option<JobId>,
}

impl Export {
    fn new(today: Date) -> Export {
        Export {
            form: Form::new(vec![
                Field::new("From date", Kind::Text(10), &today.to_string()),
                Field::new("To date", Kind::Text(10), &today.to_string()),
                Field::new("Format", Kind::Toggle(vec!["csv", "json"]), "csv"),
                Field::new("Directory", Kind::Text(120), "."),
                // Last, so the fields above keep their Tab order (rule 5).
                Field::new("Export", Kind::Toggle(vec!["logs", "plays (CSV)"]), "logs"),
            ]),
            job: None,
        }
    }
}

impl Screen for Export {
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Export".into()
    }
    fn status(&self, _: &juggler_core::StationState) -> String {
        if self.job.is_some() {
            "exporting…".into()
        } else {
            String::new()
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) if self.job.is_none() => Nav::Pop,
            Some(Action::Commit) if self.job.is_none() => {
                let (Some(from), Some(to)) = (
                    Date::parse(&self.form.get(0)),
                    Date::parse(&self.form.get(1)),
                ) else {
                    cx.say("Dates are YYYY-MM-DD");
                    return Nav::Stay;
                };
                if to < from || to.0 - from.0 > 99 {
                    cx.say("To must be on or after From, at most 100 days");
                    return Nav::Stay;
                }
                let format = if self.form.get(2) == "json" {
                    juggler_store::export::Format::Json
                } else {
                    juggler_store::export::Format::Csv
                };
                let dir = self.form.get(3);
                let st = cx.snapshot();
                if self.form.get(4) != "logs" {
                    // Every song played in the range, one file (SPEC section 32).
                    self.job = Some(cx.spawn(Box::new(move |post| {
                        let path = std::path::Path::new(&dir)
                            .join(juggler_store::export::plays_file_name(&st, from, to));
                        let result =
                            std::fs::write(&path, juggler_store::export::plays(&st, from, to))
                                .map(|_| format!("Wrote {}", path.display()))
                                .map_err(|e| format!("{}: {e}", path.display()));
                        post(JobUpdate::Done(Arc::new(ExportDone { result })));
                    })));
                    return Nav::Stay;
                }
                self.job = Some(cx.spawn(Box::new(move |post| {
                    let mut written = 0;
                    let mut result = Ok(String::new());
                    let mut d = from;
                    while d <= to {
                        let path = std::path::Path::new(&dir)
                            .join(juggler_store::export::file_name(&st, d, format));
                        if let Err(e) =
                            std::fs::write(&path, juggler_store::export::day(&st, d, format))
                        {
                            result = Err(format!("{}: {e}", path.display()));
                            break;
                        }
                        written += 1;
                        d = d.add_days(1);
                    }
                    let result = result.map(|_| format!("Wrote {written} day files to {dir}"));
                    post(JobUpdate::Done(Arc::new(ExportDone { result })));
                })));
                Nav::Stay
            }
            Some(Action::PickList) => Nav::Stay,
            _ => {
                if self.job.is_none() {
                    self.form.act(a, k);
                }
                Nav::Stay
            }
        }
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        if Some(id) == self.job
            && let JobUpdate::Done(any) = u
        {
            self.job = None;
            if let Some(d) = any.downcast_ref::<ExportDone>() {
                match &d.result {
                    Ok(m) | Err(m) => cx.say(m.clone()),
                }
            }
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        // A screen-wide panel: its name is already the frame's badge, so it is drawn bare.
        let r = d.area;
        panel(&mut d.cv, r, "Export logs");
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 12);
        d.cv.text(r.x + 2, r.y + 6, "F2 writes one file per day.", PANEL);
    }
}

// ------------------------------------------------------------------ repeat hours

pub fn repeat(cx: &mut Ctx) -> Nav {
    let today = cx.env.today.to_string();
    let mut fields = Vec::new();
    for i in 0..PERIODS {
        let d = if i == 0 { today.as_str() } else { "" };
        fields.push(Field::new(
            &format!("Period {}: from date", i + 1),
            Kind::Text(10),
            d,
        ));
        fields.push(Field::new("  hours (10-15)", Kind::Text(5), ""));
        fields.push(Field::new("  to date", Kind::Text(10), ""));
        fields.push(Field::new("  starting hour", Kind::Digits(2), ""));
    }
    fields.push(Field::new(
        "Move copied songs back in their stacks",
        Kind::Toggle(vec!["no", "yes"]),
        "no",
    ));
    Nav::Push(Box::new(Repeat {
        form: Form::new(fields),
    }))
}

/// Repeat hours (Q-86): copy a scheduled date's hours to a later date, song by
/// song, with no rules.
#[derive(Debug)]
pub struct Repeat {
    form: Form,
}

/// Periods on the repeat screen.
const PERIODS: usize = 8;

impl Repeat {
    fn read(&self) -> Result<Vec<juggler_core::report::RepeatPeriod>, String> {
        use juggler_core::{Date, DateHour};
        let mut out = Vec::new();
        for i in 0..PERIODS {
            let f = |k: usize| self.form.get(i * 4 + k).trim().to_string();
            if f(0).is_empty() && f(1).is_empty() && f(2).is_empty() {
                continue;
            }
            let date = |s: String| {
                Date::parse(&s).ok_or(format!("Period {}: dates are YYYY-MM-DD", i + 1))
            };
            let from = date(f(0))?;
            let (a, b) = f(1)
                .split_once('-')
                .and_then(|(a, b)| {
                    let (a, b): (u8, u8) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
                    (a <= b && b < 24).then_some((a, b))
                })
                .ok_or(format!("Period {}: hours like 10-15", i + 1))?;
            let to = date(f(2))?;
            let h: u8 = f(3)
                .parse()
                .ok()
                .filter(|h| *h < 24)
                .ok_or(format!("Period {}: a starting hour 0–23", i + 1))?;
            out.push(juggler_core::report::RepeatPeriod {
                from: DateHour::new(from, a),
                to: DateHour::new(from, b),
                target: DateHour::new(to, h),
            });
        }
        if out.is_empty() {
            return Err("Fill in a period".into());
        }
        Ok(out)
    }
}

impl Screen for Repeat {
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Repeat hours".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read() {
                Ok(periods) => {
                    let update = self.form.get(PERIODS * 4) == "yes";
                    let cs = juggler_core::report::repeat_hours(cx.st(), &periods, update);
                    let n = cs.changes.len();
                    cx.commit(cs);
                    cx.say(format!("Repeated; {n} changes saved"));
                    Nav::Pop
                }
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
        // Where the hours come from on the left, where they
        // go on the right, a period to a row.
        use crate::widgets::{BODY, LABEL, Slot, SlotLook};
        let a = d.area;
        let st = d.st;
        let mid = 46;
        let centre = |d: &mut Draw, x0: usize, w: usize, y: usize, t: &str| {
            d.cv.text_max(
                a.x + x0 + w.saturating_sub(t.chars().count()) / 2,
                y,
                t,
                LABEL,
                w,
            );
        };
        let call = &st.info.call_letters;
        let slogan = &st.info.slogan;
        centre(d, 0, mid, a.y + 2, &format!("FROM: {call}"));
        centre(d, 0, mid, a.y + 3, slogan);
        centre(d, mid + 1, a.w - mid - 1, a.y + 2, &format!("TO: {call}"));
        centre(d, mid + 1, a.w - mid - 1, a.y + 3, slogan);
        for y in a.y..a.y + a.h - 2 {
            d.cv.put(a.x + mid, y, '│', BODY);
        }
        let head = a.y + 6;
        d.cv.text(a.x + 6, head, "Date          Hours (10-15)", LABEL);
        d.cv.text_max(
            a.x + mid + 4,
            head,
            "Date        Start (0-23)",
            LABEL,
            a.w - mid - 5,
        );
        let mut slots = Vec::new();
        for k in 0..PERIODS {
            let y = head - a.y + 1 + k;
            for (j, (x, w)) in [(6, 11), (20, 6), (mid + 4, 11), (mid + 16, 3)]
                .into_iter()
                .enumerate()
            {
                slots.push(Slot {
                    field: k * 4 + j,
                    label: (0, 0),
                    look: SlotLook::Hidden,
                    value: (x, y),
                    width: w,
                });
            }
        }
        slots.push(Slot {
            field: PERIODS * 4,
            label: (2, a.h - 2),
            look: SlotLook::Leader(40),
            value: (42, a.h - 2),
            width: 4,
        });
        self.form.draw_slots(&mut d.cv, a.x, a.y, &slots);
        d.cv.text(
            a.x + 2,
            a.y + a.h - 1,
            "Songs go into the first empty positions; no rules.",
            BODY,
        );
    }
}
