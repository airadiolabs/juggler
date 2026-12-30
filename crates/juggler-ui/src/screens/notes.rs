//! Song and artist notes and the mass changer (SPEC section 19).

use std::collections::BTreeSet;

use juggler_core::browse::Item;
use juggler_core::notes::{self, Note, SLOTS, Status, TEXT_MAX};
use juggler_core::{CatCode, Change, ChangeSet, Date, DateHour, SongId, StationState};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, JobId, JobUpdate, Nav, Screen};
use crate::screens::centered;
use crate::screens::report::{FILE_AS, file_job, file_prompt, filed};
use crate::widgets::{
    BODY, CURSOR, DIM, FIELD, Field, Form, Kind, LABEL, ListState, dialog, draw_list, fit,
};

// ------------------------------------------------------------------ whose notes

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Owner {
    Song(SongId),
    Artist(String),
}

impl Owner {
    fn ids(&self, st: &StationState) -> Vec<u32> {
        match self {
            Owner::Song(id) => st
                .library
                .get(id)
                .map(|s| s.notes.clone())
                .unwrap_or_default(),
            Owner::Artist(a) => st.artist_notes.get(a).cloned().unwrap_or_default(),
        }
    }

    fn set(&self, st: &StationState, ids: Vec<u32>) -> Option<Change> {
        match self {
            Owner::Song(id) => {
                let mut s = st.library.get(id)?.clone();
                s.notes = ids;
                Some(Change::PutSong(Box::new(s)))
            }
            Owner::Artist(a) => Some(Change::SetArtistNotes {
                artist: a.clone(),
                notes: ids,
            }),
        }
    }

    fn title(&self, st: &StationState) -> String {
        match self {
            Owner::Song(id) => format!(
                "Song notes: {id} {}",
                st.library.get(id).map(|s| s.title.as_str()).unwrap_or("")
            ),
            Owner::Artist(a) => format!("Artist notes: {a}"),
        }
    }
}

/// The notes window for a song (F3 on the song card, L in the manual scheduler).
pub fn for_song(id: SongId) -> Nav {
    Nav::Push(Box::new(NotesWindow::new(Owner::Song(id))))
}

const PICK_ARTIST: u32 = 600;

/// The notes window for a song's artist: straight there with one artist, else a choice
/// (F4 on the song card, A in the manual scheduler).
pub fn for_artist_of(st: &StationState, id: SongId) -> Nav {
    let Some(s) = st.library.get(&id) else {
        return Nav::Stay;
    };
    match &s.artist2 {
        None => Nav::Push(Box::new(NotesWindow::new(Owner::Artist(s.artist1.clone())))),
        Some(a2) => Nav::Pick {
            title: "Notes for which artist".into(),
            items: vec![s.artist1.clone(), a2.clone()],
            cursor: 0,
            id: PICK_ARTIST,
        },
    }
}

/// The answer to [`for_artist_of`]'s choice, for the screen that asked.
pub fn picked_artist(st: &StationState, id: SongId, which: u32, a: &Answer) -> Option<Nav> {
    let (PICK_ARTIST, Answer::Picked(i)) = (which, a) else {
        return None;
    };
    let s = st.library.get(&id)?;
    let name = if *i == 0 {
        s.artist1.clone()
    } else {
        s.artist2.clone()?
    };
    Some(Nav::Push(Box::new(NotesWindow::new(Owner::Artist(name)))))
}

pub fn for_artist(name: &str) -> Nav {
    Nav::Push(Box::new(NotesWindow::new(Owner::Artist(name.into()))))
}

fn status_text(n: &Note) -> &'static str {
    match n.status {
        Status::Rotate => "rotate",
        Status::Always => "always",
        Status::Anniversary => "anniv.",
        Status::Hold => "hold",
    }
}

// ------------------------------------------------------------------ the notes window

#[derive(Debug)]
pub struct NotesWindow {
    owner: Owner,
    list: ListState,
}

const ASSIGN: u32 = 601;

impl NotesWindow {
    fn new(owner: Owner) -> NotesWindow {
        NotesWindow {
            owner,
            list: ListState::default(),
        }
    }
}

/// Every note, alphabetical by text.
fn alphabetical(st: &StationState) -> Vec<&Note> {
    let mut v: Vec<&Note> = st.notes.values().collect();
    v.sort_by(|a, b| {
        a.text
            .to_lowercase()
            .cmp(&b.text.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    v
}

impl Screen for NotesWindow {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::NotesWindow
    }
    fn title(&self) -> String {
        "Notes".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Enter edits, Ins writes a new note, F5 assigns an existing one, Del takes it off".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let st = cx.st();
        let ids = self.owner.ids(st);
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Open) => match ids.get(self.list.cursor).and_then(|i| st.notes.get(i)) {
                Some(n) => Nav::Push(Box::new(NoteForm::edit(n))),
                None => Nav::Push(Box::new(NoteForm::new(self.owner.clone()))),
            },
            Some(Action::Insert) => {
                if ids.len() >= SLOTS {
                    cx.say("Five notes at most");
                    return Nav::Stay;
                }
                Nav::Push(Box::new(NoteForm::new(self.owner.clone())))
            }
            Some(Action::PickList) => {
                if ids.len() >= SLOTS {
                    cx.say("Five notes at most");
                    return Nav::Stay;
                }
                let items: Vec<String> = alphabetical(st)
                    .iter()
                    .map(|n| format!("{:>4} {}", n.id, n.text))
                    .collect();
                if items.is_empty() {
                    cx.say("No notes yet: Ins writes one");
                    return Nav::Stay;
                }
                Nav::Pick {
                    title: "Assign a note".into(),
                    items,
                    cursor: 0,
                    id: ASSIGN,
                }
            }
            Some(Action::Delete) if self.list.cursor < ids.len() => {
                let mut ids = ids;
                ids.remove(self.list.cursor);
                if let Some(c) = self.owner.set(st, ids) {
                    cx.commit(ChangeSet::one(c));
                }
                Nav::Stay
            }
            Some(a) => {
                self.list.act(a, SLOTS);
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let (ASSIGN, Answer::Picked(i)) = (id, a) {
            let st = cx.st();
            let Some(n) = alphabetical(st).get(i).map(|n| n.id) else {
                return Nav::Stay;
            };
            let mut ids = self.owner.ids(st);
            if ids.contains(&n) {
                cx.say("That note is already here");
                return Nav::Stay;
            }
            ids.push(n);
            if let Some(c) = self.owner.set(st, ids) {
                cx.commit(ChangeSet::one(c));
            }
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let st = d.st;
        let ids = self.owner.ids(st);
        let r = centered(d.area, 78, 12);
        dialog(&mut d.cv, r, Some(&self.owner.title(st)));
        for slot in 0..SLOTS {
            let y = r.y + 2 + slot * 2;
            let n = ids.get(slot).and_then(|i| st.notes.get(i));
            let text = match n {
                Some(n) => format!(
                    "{}  #{:<4} {:<60} {}",
                    slot + 1,
                    n.id,
                    fit(&n.text, 60),
                    status_text(n)
                ),
                None => format!("{}  (empty)", slot + 1),
            };
            let style = if slot == self.list.cursor {
                CURSOR
            } else if n.is_some() {
                FIELD
            } else {
                DIM
            };
            d.cv.text_max(r.x + 2, y, &fit(&text, r.w - 4), style, r.w - 4);
        }
    }
}

// ------------------------------------------------------------------ one note

#[derive(Debug)]
pub struct NoteForm {
    /// None: a new note, assigned to the owner on save.
    id: Option<u32>,
    owner: Option<Owner>,
    form: Form,
}

impl NoteForm {
    fn fields(n: &Note) -> Form {
        let kill_date = n.kill.map(|k| k.date.to_string()).unwrap_or_default();
        let kill_hour = n.kill.map(|k| k.hour.to_string()).unwrap_or_default();
        Form::new(vec![
            Field::new("Text", Kind::Text(TEXT_MAX), &n.text),
            Field::new(
                "Start date",
                Kind::Text(10),
                &n.start.map(|d| d.to_string()).unwrap_or_default(),
            ),
            Field::new("Kill date", Kind::Text(10), &kill_date),
            Field::new("Kill hour (0–23)", Kind::Digits(2), &kill_hour),
            Field::new(
                "Kill count",
                Kind::Digits(4),
                &n.kill_count.map(|c| c.to_string()).unwrap_or_default(),
            ),
            Field::new(
                "Anniversary",
                Kind::Text(10),
                &n.anniversary.map(|d| d.to_string()).unwrap_or_default(),
            ),
            Field::new(
                "Print status",
                Kind::Toggle(vec!["rotate", "always", "anniversary", "hold"]),
                n.status.code(),
            ),
        ])
    }

    fn new(owner: Owner) -> NoteForm {
        NoteForm {
            id: None,
            owner: Some(owner),
            form: Self::fields(&Note::default()),
        }
    }

    fn edit(n: &Note) -> NoteForm {
        NoteForm {
            id: Some(n.id),
            owner: None,
            form: Self::fields(n),
        }
    }

    fn read(&self, st: &StationState) -> Result<Note, String> {
        let f = |i: usize| self.form.get(i).trim().to_string();
        let date = |i: usize, what: &str| -> Result<Option<Date>, String> {
            match f(i).as_str() {
                "" => Ok(None),
                v => Date::parse(v)
                    .map(Some)
                    .ok_or(format!("{what} is YYYY-MM-DD")),
            }
        };
        if f(0).is_empty() {
            return Err("A note needs its text".into());
        }
        let kill = match (date(2, "Kill date")?, f(3).as_str()) {
            (None, "") => None,
            (None, _) => return Err("A kill hour needs a kill date".into()),
            // No hour: midnight.
            (Some(d), "") => Some(DateHour::new(d, 0)),
            (Some(d), h) => Some(DateHour::new(
                d,
                h.parse::<u8>()
                    .ok()
                    .filter(|h| *h < 24)
                    .ok_or("Kill hour is 0–23")?,
            )),
        };
        let kill_count = match f(4).as_str() {
            "" => None,
            v => Some(
                v.parse::<u16>()
                    .ok()
                    .filter(|n| (1..=9999).contains(n))
                    .ok_or("Kill count is 1–9999")?,
            ),
        };
        let status = Status::parse(&f(6)).unwrap_or_default();
        let anniversary = date(5, "Anniversary")?;
        if status == Status::Anniversary && anniversary.is_none() {
            return Err("An anniversary note needs its date".into());
        }
        let old = self.id.and_then(|i| st.notes.get(&i));
        Ok(Note {
            id: match self.id {
                Some(i) => i,
                None => notes::next_id(st).ok_or("All 9,999 note numbers are in use")?,
            },
            text: f(0),
            start: date(1, "Start date")?,
            kill,
            kill_count,
            anniversary,
            status,
            last_printed: old.and_then(|o| o.last_printed),
        })
    }
}

impl Screen for NoteForm {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        match self.id {
            Some(i) => format!("Note {i}"),
            None => "New note".into(),
        }
    }
    fn status(&self, _: &StationState) -> String {
        "F2 saves; a shared note changes on every song and artist that has it".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read(cx.st()) {
                Ok(n) => {
                    let mut cs = ChangeSet::default();
                    let id = n.id;
                    cs.push(Change::PutNote(Box::new(n)));
                    if let Some(o) = &self.owner {
                        let mut ids = o.ids(cx.st());
                        ids.push(id);
                        if let Some(c) = o.set(cx.st(), ids) {
                            cs.push(c);
                        }
                    }
                    cx.commit(cs);
                    cx.say(format!("Note {id} saved"));
                    Nav::Pop
                }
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
        let r = centered(d.area, 86, 11);
        dialog(&mut d.cv, r, Some(&self.title()));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 18);
    }
}

// ------------------------------------------------------------------ note reports

/// Library management utilities → Note reports: a window over the menu. Enter tags a
/// report, Delete untags it, the Yes/No adds the second line; F9 views or files the tagged
/// reports. F5 opens every note, where notes are edited and killed and the audit runs.
pub fn reports(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(NoteReports {
        tagged: [false; 4],
        full: false,
        at: 0,
        job: None,
    }))
}

const REPORTS: [&str; 4] = [
    "Notes sorted alphabetically",
    "Notes sorted by number",
    "Songs for each note",
    "Artists for each note",
];
/// The row of the Yes/No under the four reports.
const FULL_ROW: usize = 4;
const MAKE: u32 = 614;

#[derive(Debug)]
pub struct NoteReports {
    tagged: [bool; 4],
    full: bool,
    at: usize,
    job: Option<JobId>,
}

impl NoteReports {
    fn kinds(&self) -> Vec<usize> {
        (0..4).filter(|&k| self.tagged[k]).collect()
    }
}

impl Screen for NoteReports {
    fn section(&self) -> Section {
        Section::NoteReports
    }
    fn title(&self) -> String {
        "Note reports".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Enter tags, Del untags, F9 views or files the tagged reports, F5 every note".into()
    }
    fn modal(&self) -> bool {
        true
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Up) => {
                self.at = self.at.saturating_sub(1);
                Nav::Stay
            }
            Some(Action::Down) => {
                self.at = (self.at + 1).min(FULL_ROW);
                Nav::Stay
            }
            Some(Action::Open) | Some(Action::Toggle) if self.at == FULL_ROW => {
                self.full = !self.full;
                Nav::Stay
            }
            Some(Action::Open) => {
                self.tagged[self.at] = true;
                Nav::Stay
            }
            Some(Action::Delete) if self.at < FULL_ROW => {
                self.tagged[self.at] = false;
                Nav::Stay
            }
            Some(Action::PickList) => list(cx),
            Some(Action::Export) if self.job.is_none() => {
                if self.kinds().is_empty() {
                    cx.say("Tag a report with Enter first");
                    return Nav::Stay;
                }
                Nav::Pick {
                    title: "Print options".into(),
                    items: vec!["View".into(), "File".into()],
                    cursor: 0,
                    id: MAKE,
                }
            }
            _ => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        match (id, a) {
            (MAKE, Answer::Picked(0)) => {
                let lines = juggler_core::reports::note_reports(cx.st(), &self.kinds(), self.full);
                Nav::Push(crate::screens::report::Report::boxed("Note reports", lines))
            }
            (MAKE, Answer::Picked(_)) => file_prompt("notes", cx.env.today),
            (FILE_AS, Answer::Text(path)) => {
                let lines = juggler_core::reports::note_reports(cx.st(), &self.kinds(), self.full);
                self.job = Some(file_job(cx, path, lines));
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        filed(cx, &mut self.job, id, u);
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        // The window: the four reports, the second-line Yes/No, then how to
        // tag and make them.
        let (w, h) = (62, 20.min(d.area.h));
        let r = centered(d.area, w, h);
        let top = dialog(&mut d.cv, r, Some("Note reports")) + 1;
        let x = r.x + 17;
        for (k, name) in REPORTS.iter().enumerate() {
            let mark = if self.tagged[k] { "✓ " } else { "  " };
            let style = if self.at == k {
                CURSOR
            } else if self.tagged[k] {
                LABEL
            } else {
                BODY
            };
            d.cv.text(x - 2, top + 1 + k, mark, LABEL);
            d.cv.text(x, top + 1 + k, &format!("{name:<27}"), style);
        }
        let y = top + 7;
        d.cv.text(
            r.x + 6,
            y,
            "Include 2nd line with start date, kill date/hour,",
            BODY,
        );
        d.cv.text(r.x + 11, y + 1, "kill count, anniversary & status ?", BODY);
        let yes = if self.full { "Yes" } else { "No " };
        let style = if self.at == FULL_ROW { CURSOR } else { FIELD };
        d.cv.text(r.x + 46, y + 1, yes, style);
        for (k, l) in [
            "Press Enter to tag a report.",
            "Press Del to untag a report.",
            "Press F9 to view or file the tagged reports.",
            "Press F5 for every note: edit, kill, audit.",
        ]
        .iter()
        .enumerate()
        {
            let cx = r.x + (w - l.chars().count()) / 2;
            d.cv.text(cx, y + 4 + k, l, BODY);
        }
    }
}

// ------------------------------------------------------------------ every note

pub fn list(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(NotesList {
        list: ListState::default(),
        kill: None,
    }))
}

/// Every note, alphabetical: Enter edits, Delete kills, F7 runs the notes audit.
#[derive(Debug)]
pub struct NotesList {
    list: ListState,
    kill: Option<u32>,
}

const KILL: u32 = 610;
const AUDIT: u32 = 611;

impl Screen for NotesList {
    fn section(&self) -> Section {
        Section::NotesList
    }
    fn title(&self) -> String {
        "Notes".into()
    }
    fn status(&self, st: &StationState) -> String {
        format!(
            "{} notes   Enter edits, Del kills, F7 notes audit",
            st.notes.len()
        )
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let st = cx.st();
        let all = alphabetical(st);
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Open) if !all.is_empty() => {
                Nav::Push(Box::new(NoteForm::edit(all[self.list.cursor])))
            }
            Some(Action::Delete) if !all.is_empty() => {
                let n = all[self.list.cursor];
                self.kill = Some(n.id);
                Nav::Confirm {
                    text: format!(
                        "Kill note {}? It comes off every song and artist and is deleted.",
                        n.id
                    ),
                    id: KILL,
                }
            }
            Some(Action::Audit) => Nav::Confirm {
                text: "Kill every note past its kill date or with a kill count of 0?".into(),
                id: AUDIT,
            },
            Some(a) => {
                self.list.act(a, all.len());
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        match (id, a) {
            (KILL, Answer::Yes) => {
                if let Some(n) = self.kill.take() {
                    let cs = notes::kill(cx.st(), &BTreeSet::from([n]));
                    cx.commit(cs);
                    cx.say(format!("Note {n} killed"));
                    let len = cx.st().notes.len();
                    self.list.clamp(len);
                }
                Nav::Stay
            }
            (AUDIT, Answer::Yes) => {
                let before = cx.st().notes.len();
                let cs = notes::audit(cx.st(), cx.env.today);
                cx.commit(cs);
                let killed = before - cx.st().notes.len();
                cx.say(format!("The notes audit killed {killed} notes"));
                let len = cx.st().notes.len();
                self.list.clamp(len);
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        let st = d.st;
        let all = alphabetical(st);
        draw_list(
            &mut d.cv,
            d.area,
            "  No. Text                                                          Status  Used",
            &self.list,
            all.len(),
            &|i| {
                let n = all[i];
                let used = st
                    .library
                    .values()
                    .filter(|s| s.notes.contains(&n.id))
                    .count()
                    + st.artist_notes
                        .values()
                        .filter(|v| v.contains(&n.id))
                        .count();
                (
                    format!(
                        "{:>5} {} {:<7} {:>4}",
                        n.id,
                        fit(&n.text, 61),
                        status_text(n),
                        used
                    ),
                    BODY,
                )
            },
        );
    }
}

// ------------------------------------------------------------------ the mass changer

/// The fields the mass changer shows, in order.
const COLS: [(Item, &str, usize); 16] = [
    (Item::Category, "C", 1),
    (Item::Level, "L", 1),
    (Item::Packet, "Pack", 4),
    (Item::Roles, "RL", 2),
    (Item::ArtistGroups, "AG", 2),
    (Item::Mood, "MO", 1),
    (Item::Energy, "EN", 1),
    (Item::Tempo, "TE", 2),
    (Item::Texture, "TX", 2),
    (Item::SoundCodes, "SOUND", 5),
    (Item::Opener, "OP", 2),
    (Item::Era, "ER", 2),
    (Item::Type, "TY", 2),
    (Item::Pattern, "PA", 2),
    (Item::DaypartGrid, "DPT", 3),
    (Item::PercentBack, "%BK", 3),
];

pub const ROWS_MAX: usize = 100;

pub fn mass_changer(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(MassChanger {
        rows: Vec::new(),
        list: ListState::default(),
        col: 0,
        typed: String::new(),
        dirty: false,
    }))
}

#[derive(Debug, Clone)]
struct MassRow {
    id: String,
    /// The song's values when loaded, and as edited.
    loaded: Vec<String>,
    values: Vec<String>,
}

#[derive(Debug)]
pub struct MassChanger {
    rows: Vec<MassRow>,
    list: ListState,
    /// 0: the ID column; 1.. the fields.
    col: usize,
    /// The ID being typed on a new row.
    typed: String,
    dirty: bool,
}

const GET_CATEGORY: u32 = 620;
const PICK_GRID: u32 = 621;
const LEAVE: u32 = 622;

fn values(st: &StationState, id: SongId) -> Option<Vec<String>> {
    let s = st.library.get(&id)?;
    let o = |v: &Option<String>| v.clone().unwrap_or_default();
    Some(
        COLS.iter()
            .map(|(item, _, _)| match item {
                Item::Category => s.category.to_string(),
                Item::Level => s.level.to_string(),
                Item::Packet => s.packet.map(|p| p.to_string()).unwrap_or_default(),
                Item::Roles => s.roles.clone(),
                Item::ArtistGroups => s.artist_groups.clone(),
                Item::Mood => s.mood.map(|m| m.to_string()).unwrap_or_default(),
                Item::Energy => s.energy.map(|m| m.to_string()).unwrap_or_default(),
                Item::Tempo => o(&s.tempo),
                Item::Texture => o(&s.texture),
                Item::SoundCodes => s.sound_codes.clone(),
                Item::Opener => o(&s.opener),
                Item::Era => o(&s.era),
                Item::Type => o(&s.kind),
                Item::Pattern => o(&s.pattern),
                Item::DaypartGrid => s.daypart_grid.map(|g| g.to_string()).unwrap_or_default(),
                Item::PercentBack => s.percent_back.to_string(),
                _ => String::new(),
            })
            .collect(),
    )
}

impl MassChanger {
    fn add(&mut self, st: &StationState, id: SongId) -> bool {
        if self.rows.len() >= ROWS_MAX || self.rows.iter().any(|r| r.id == id.as_str()) {
            return false;
        }
        let Some(v) = values(st, id) else {
            return false;
        };
        self.rows.push(MassRow {
            id: id.to_string(),
            loaded: v.clone(),
            values: v,
        });
        true
    }

    /// Type an ID on the current (new) row and load it.
    fn enter_id(&mut self, cx: &mut Ctx) {
        let t = self.typed.trim().to_string();
        self.typed.clear();
        if t.is_empty() {
            return;
        }
        let Ok(id) = SongId::new(&t) else {
            cx.say(format!("{t} is not a song ID"));
            return;
        };
        if !cx.st().library.contains_key(&id) {
            cx.say(format!("No song {t}"));
            return;
        }
        let at = self.list.cursor;
        if at < self.rows.len() {
            // Typing over an ID replaces the row.
            if let Some(v) = values(cx.st(), id) {
                self.rows[at] = MassRow {
                    id: id.to_string(),
                    loaded: v.clone(),
                    values: v,
                };
            }
        } else if !self.add(cx.st(), id) {
            cx.say("Already on the list, or the list is full (100)");
        }
    }

    fn edits(&self) -> Vec<(SongId, Vec<(Item, String)>)> {
        self.rows
            .iter()
            .filter_map(|r| {
                let id = SongId::new(&r.id).ok()?;
                let changed: Vec<(Item, String)> = COLS
                    .iter()
                    .zip(r.values.iter().zip(&r.loaded))
                    .filter(|(_, (v, l))| v != l)
                    .map(|((item, _, _), (v, _))| (*item, v.clone()))
                    .collect();
                (!changed.is_empty()).then_some((id, changed))
            })
            .collect()
    }

    fn save(&mut self, cx: &mut Ctx) -> bool {
        let edits = self.edits();
        match juggler_core::changer::edit(cx.st(), &edits, cx.env.today) {
            Ok((cs, n)) => {
                cx.commit(cs);
                cx.say(format!("Changed {n} songs"));
                self.rows.clear();
                self.list = ListState::default();
                self.col = 0;
                self.dirty = false;
                true
            }
            Err((r, e)) => {
                // Go to the row with the problem.
                let id = edits[r].0.to_string();
                if let Some(i) = self.rows.iter().position(|x| x.id == id) {
                    self.list = ListState::at(i);
                }
                cx.say(e);
                false
            }
        }
    }
}

impl Screen for MassChanger {
    fn section(&self) -> Section {
        Section::MassChanger
    }
    fn title(&self) -> String {
        "Mass changer".into()
    }
    fn status(&self, _: &StationState) -> String {
        format!(
            "{} songs   Type an ID, Tab shows it; F6 a category, Alt-G a list, F2 saves all",
            self.rows.len()
        )
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        let n = self.rows.len() + 1; // the empty row for a new ID
        let on_row = self.list.cursor < self.rows.len();
        match a {
            Some(Action::Back) => {
                if self.dirty {
                    Nav::Push(Box::new(crate::screens::manual::LeaveDay::with_id(LEAVE)))
                } else {
                    Nav::Pop
                }
            }
            Some(Action::Commit) => {
                if !self.typed.is_empty() {
                    self.enter_id(cx);
                }
                self.save(cx);
                Nav::Stay
            }
            Some(Action::GetCategory) => Nav::Prompt {
                label: "Category and optional level (G or G1)".into(),
                value: String::new(),
                max: 2,
                id: GET_CATEGORY,
            },
            Some(Action::GetList) => crate::screens::browse::pick_list(cx),
            Some(Action::PickList)
                if on_row
                    && COLS[self.col.saturating_sub(1)].0 == Item::DaypartGrid
                    && self.col > 0 =>
            {
                let items: Vec<String> = cx
                    .st()
                    .daypart_grids
                    .values()
                    .map(|g| format!("{:>3} {}", g.id, g.name))
                    .collect();
                if items.is_empty() {
                    cx.say("No daypart grids");
                    return Nav::Stay;
                }
                Nav::Pick {
                    title: "Standard dayparting".into(),
                    items,
                    cursor: 0,
                    id: PICK_GRID,
                }
            }
            Some(Action::NextField) => {
                if self.col == 0 && !self.typed.is_empty() {
                    self.enter_id(cx);
                }
                if self.list.cursor < self.rows.len() {
                    self.col = (self.col + 1).min(COLS.len());
                }
                Nav::Stay
            }
            Some(Action::PrevField) | Some(Action::Left) => {
                self.col = self.col.saturating_sub(1);
                Nav::Stay
            }
            Some(Action::Right) if on_row => {
                self.col = (self.col + 1).min(COLS.len());
                Nav::Stay
            }
            Some(Action::Open) => {
                // Enter: to the next row's ID column.
                if self.col == 0 && !self.typed.is_empty() {
                    self.enter_id(cx);
                }
                self.col = 0;
                self.list.act(Action::Down, self.rows.len() + 1);
                Nav::Stay
            }
            Some(Action::Backspace) => {
                if self.col == 0 {
                    self.typed.pop();
                } else if on_row {
                    self.rows[self.list.cursor].values[self.col - 1].pop();
                    self.dirty = true;
                }
                Nav::Stay
            }
            Some(Action::ClearField) if on_row && self.col > 0 => {
                self.rows[self.list.cursor].values[self.col - 1].clear();
                self.dirty = true;
                Nav::Stay
            }
            Some(Action::Delete) if on_row && self.col == 0 => {
                // Take the song off the table.
                self.rows.remove(self.list.cursor);
                Nav::Stay
            }
            Some(a) => {
                self.typed.clear();
                self.list.act(a, n);
                Nav::Stay
            }
            None => {
                if let Some(c) = k.text.filter(|c| !c.is_control()) {
                    if self.col == 0 {
                        if self.typed.chars().count() < 7 {
                            self.typed.push(c.to_ascii_uppercase());
                        }
                    } else if on_row {
                        let (item, _, w) = COLS[self.col - 1];
                        let v = &mut self.rows[self.list.cursor].values[self.col - 1];
                        if v.chars().count() < w {
                            let c = if matches!(item, Item::SoundCodes | Item::ArtistGroups) {
                                c
                            } else {
                                c.to_ascii_uppercase()
                            };
                            v.push(c);
                            self.dirty = true;
                        }
                    }
                }
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        match (id, a) {
            (GET_CATEGORY, Answer::Text(t)) => {
                let t = t.trim();
                let Some(c) = t.get(..1).and_then(|c| CatCode::parse(c).ok()) else {
                    cx.say("A category code, and a level if you want one");
                    return Nav::Stay;
                };
                let level = t.get(1..).and_then(|l| l.parse::<u8>().ok());
                let st = cx.snapshot();
                let ids: Vec<SongId> = st
                    .stacks
                    .iter()
                    .filter(|(k, _)| k.cat == c && level.is_none_or(|l| k.level == l))
                    .flat_map(|(_, v)| v.iter().copied())
                    .collect();
                let n = ids.iter().filter(|i| self.add(&st, **i)).count();
                cx.say(format!("Added {n} songs"));
                Nav::Stay
            }
            (PICK_GRID, Answer::Picked(i)) => {
                if let Some(g) = cx.st().daypart_grids.keys().nth(i).copied()
                    && self.list.cursor < self.rows.len()
                    && self.col > 0
                {
                    self.rows[self.list.cursor].values[self.col - 1] = g.to_string();
                    self.dirty = true;
                }
                Nav::Stay
            }
            (LEAVE, Answer::Picked(0)) => {
                if self.save(cx) {
                    Nav::Pop
                } else {
                    Nav::Stay
                }
            }
            (LEAVE, Answer::Picked(_)) => Nav::Pop,
            (id, a) => {
                if let Some(l) = crate::screens::browse::picked_list(cx, id, a) {
                    let st = cx.snapshot();
                    let n = l.songs.iter().filter(|i| self.add(&st, **i)).count();
                    cx.say(format!("Added {n} songs"));
                }
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let st = d.st;
        let a = d.area;
        // Ruled between the columns.
        let mut header = format!("{:<7}|", "ID");
        for (_, h, w) in COLS {
            header.push_str(&format!("{:<w$}|", h, w = w.max(h.len())));
        }
        header.push_str("TITLE");
        let widths: Vec<usize> = COLS.iter().map(|(_, h, w)| (*w).max(h.len())).collect();
        let line = |r: &MassRow| {
            let mut s = format!("{:<7}|", r.id);
            for (v, w) in r.values.iter().zip(&widths) {
                s.push_str(&format!("{v:<w$}|"));
            }
            let title = SongId::new(&r.id)
                .ok()
                .and_then(|i| st.library.get(&i))
                .map(|s| s.title.clone())
                .unwrap_or_default();
            s.push_str(&title);
            s
        };
        let n = self.rows.len() + 1;
        draw_list(
            &mut d.cv,
            a,
            &header,
            &self.list,
            n,
            &|i| match self.rows.get(i) {
                Some(r) => (line(r), BODY),
                None => (format!("{:<8}(type an ID)", self.typed), DIM),
            },
        );
        // The cell being typed.
        let vis = self.list.visible(n, a.h.saturating_sub(1));
        if let Some(row) = vis.clone().position(|i| i == self.list.cursor) {
            let y = a.y + 1 + row;
            if self.col == 0 {
                d.cv.text(a.x, y, &format!("{:<8}", self.typed), CURSOR);
            } else if let Some(r) = self.rows.get(self.list.cursor) {
                let x = a.x + 8 + widths[..self.col - 1].iter().map(|w| w + 1).sum::<usize>();
                d.cv.text(
                    x,
                    y,
                    &format!("{:<w$}", r.values[self.col - 1], w = widths[self.col - 1]),
                    CURSOR,
                );
            }
        }
    }
}
