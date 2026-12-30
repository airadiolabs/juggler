//! Utilities → Library utilities (SPEC section 28): delete songs, library parameters and the
//! available ID numbers report.

use std::collections::{BTreeMap, BTreeSet};

use juggler_core::report::{available_ids, delete_songs, get_setting, setting};
use juggler_core::{CatCode, Change, ChangeSet, DateHour, SongId, StationState};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, Nav, Screen};
use crate::screens::browse::{pick_list, picked_list};
use crate::screens::report::Report;
use crate::widgets::{
    BODY, CURSOR, DIM, Field, Form, Kind, ListState, PANEL, draw_list, fit, panel,
};

pub fn delete(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(DeleteSongs::new(cx.st())))
}

pub fn parameters(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(LibraryParams::new(cx.st())))
}

/// The unused song ID numbers.
pub fn available(cx: &mut Ctx) -> Nav {
    if get_setting(cx.st(), setting::SONG_ID_TYPE) != "numeric" {
        cx.say("Available ID numbers needs numbers-only song IDs");
        return Nav::Stay;
    }
    let mut lines = vec!["Unused song ID numbers".to_string(), String::new()];
    lines.extend(available_ids(cx.st()));
    Nav::Push(Report::boxed("Available ID numbers", lines))
}

// ------------------------------------------------------------------ delete songs

const GET_CATEGORY: u32 = 1;
const CONFIRM: u32 = 2;
/// Most IDs typed one by one; a category or a browse list adds all its songs.
const TYPED_MAX: usize = 50;

/// Songs to delete, each shown with its last play.
#[derive(Debug)]
pub struct DeleteSongs {
    rows: Vec<SongId>,
    typed: String,
    list: ListState,
    /// Browse lists whose songs are here; they go with them.
    lists: BTreeSet<String>,
    /// Each song's latest play, past or future, read once when the screen opens.
    last: BTreeMap<SongId, DateHour>,
    typed_count: usize,
}

impl DeleteSongs {
    fn new(st: &StationState) -> DeleteSongs {
        let mut last = BTreeMap::new();
        for (at, h) in &st.log {
            for e in &h.entries {
                if let Some((id, _)) = e.song {
                    last.insert(id, *at);
                }
            }
        }
        DeleteSongs {
            rows: Vec::new(),
            typed: String::new(),
            list: ListState::default(),
            lists: BTreeSet::new(),
            last,
            typed_count: 0,
        }
    }

    fn add(&mut self, ids: impl IntoIterator<Item = SongId>) {
        for id in ids {
            if !self.rows.contains(&id) {
                self.rows.push(id);
            }
        }
        self.list = ListState::at(self.rows.len());
    }

    fn enter(&mut self, cx: &mut Ctx) {
        let t = std::mem::take(&mut self.typed);
        if t.is_empty() {
            return;
        }
        if self.typed_count >= TYPED_MAX {
            cx.say(format!(
                "At most {TYPED_MAX} IDs typed; F6 or Alt-G adds more"
            ));
            return;
        }
        match SongId::new(&t) {
            Ok(id) if cx.st().library.contains_key(&id) => {
                self.typed_count += 1;
                self.add([id]);
            }
            _ => cx.say(format!("No song {t}")),
        }
    }
}

impl Screen for DeleteSongs {
    fn section(&self) -> Section {
        Section::DeleteSongs
    }
    fn title(&self) -> String {
        "Delete songs".into()
    }
    fn status(&self, _: &StationState) -> String {
        format!(
            "{} songs. Type an ID, Enter. F6 a category, Alt-G a browse list, Delete removes a row. F2 deletes",
            self.rows.len()
        )
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        let n = self.rows.len() + 1;
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Open) | Some(Action::NextField) => {
                self.enter(cx);
                Nav::Stay
            }
            Some(Action::Commit) => {
                self.enter(cx);
                if self.rows.is_empty() {
                    cx.say("No songs to delete");
                    return Nav::Stay;
                }
                let today = cx.env.today;
                let ahead: Vec<String> = self
                    .rows
                    .iter()
                    .filter(|id| self.last.get(id).is_some_and(|at| at.date > today))
                    .map(|id| id.to_string())
                    .collect();
                let mut text = format!(
                    "Delete {} songs for good? Their plays leave every log.",
                    self.rows.len()
                );
                if !ahead.is_empty() {
                    text.push_str(&format!(
                        " Scheduled after today: {}.",
                        ahead.iter().take(8).cloned().collect::<Vec<_>>().join(", ")
                    ));
                    if ahead.len() > 8 {
                        text.push_str(&format!(" and {} more.", ahead.len() - 8));
                    }
                }
                Nav::Confirm { text, id: CONFIRM }
            }
            Some(Action::GetCategory) => Nav::Prompt {
                label: "Category and optional level (G or G1)".into(),
                value: String::new(),
                max: 2,
                id: GET_CATEGORY,
            },
            Some(Action::GetList) => pick_list(cx),
            Some(Action::Delete) if self.list.cursor < self.rows.len() => {
                self.rows.remove(self.list.cursor);
                Nav::Stay
            }
            Some(Action::Backspace) => {
                self.typed.pop();
                Nav::Stay
            }
            Some(Action::ClearField) => {
                self.typed.clear();
                Nav::Stay
            }
            Some(a) => {
                self.list.act(a, n);
                Nav::Stay
            }
            None => {
                if let Some(c) = k.text.filter(|c| c.is_ascii_alphanumeric())
                    && self.typed.len() < juggler_core::ids::SONG_ID_MAX
                {
                    self.typed.push(c.to_ascii_uppercase());
                    self.list = ListState::at(self.rows.len());
                }
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        match (id, a) {
            (GET_CATEGORY, Answer::Text(t)) => {
                let mut c = t.trim().chars();
                let Some(cat) = c
                    .next()
                    .and_then(|c| CatCode::new(c.to_ascii_uppercase()).ok())
                else {
                    return Nav::Stay;
                };
                let level: Option<u8> = c.as_str().parse().ok();
                let ids: Vec<SongId> = cx
                    .st()
                    .library
                    .values()
                    .filter(|s| s.category == cat && level.is_none_or(|l| s.level == l))
                    .map(|s| s.id)
                    .collect();
                if ids.is_empty() {
                    cx.say(format!("No songs in {}", t.trim().to_ascii_uppercase()));
                } else {
                    self.add(ids);
                }
                Nav::Stay
            }
            (CONFIRM, Answer::Yes) => {
                let ids: BTreeSet<SongId> = self.rows.iter().copied().collect();
                let mut cs = delete_songs(cx.st(), &ids);
                for name in &self.lists {
                    cs.push(Change::PutBrowseList {
                        name: name.clone(),
                        list: None,
                    });
                }
                cx.commit(cs);
                cx.say(format!("Deleted {} songs", ids.len()));
                self.rows.clear();
                self.lists.clear();
                self.typed_count = 0;
                self.list = ListState::default();
                Nav::Stay
            }
            (id, a) => {
                if let Some(l) = picked_list(cx, id, a) {
                    if let Some((name, _)) = cx.st().browse_lists.iter().find(|(_, v)| **v == l) {
                        self.lists.insert(name.clone());
                    }
                    let ids: Vec<SongId> = l
                        .songs
                        .into_iter()
                        .filter(|id| cx.st().library.contains_key(id))
                        .collect();
                    self.add(ids);
                }
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let st = d.st;
        let a = d.area;
        draw_list(
            &mut d.cv,
            a,
            // Ruled, within 80 columns.
            "ID     |CLPack|Title                  |Artist               |Last play",
            &self.list,
            self.rows.len() + 1,
            &|i| match self.rows.get(i) {
                Some(id) => match st.library.get(id) {
                    Some(s) => (
                        format!(
                            "{:<7}|{}{}{:>4}|{}|{}|{}",
                            id.to_string(),
                            s.category,
                            s.level,
                            s.packet.map(|p| p.to_string()).unwrap_or_default(),
                            fit(&s.title, 23),
                            fit(&s.artist1, 21),
                            self.last
                                .get(id)
                                .map(|at| at.to_string())
                                .unwrap_or_default()
                        ),
                        BODY,
                    ),
                    None => (format!("{:<7} deleted", id.to_string()), DIM),
                },
                None => (format!("{:<7}", self.typed), BODY),
            },
        );
        let vis = self
            .list
            .visible(self.rows.len() + 1, a.h.saturating_sub(1));
        if self.list.cursor == self.rows.len()
            && let Some(line) = vis.clone().position(|i| i == self.rows.len())
        {
            d.cv.put(a.x + self.typed.len(), a.y + 1 + line, ' ', CURSOR);
        }
    }
}

// ------------------------------------------------------------------ library parameters

/// Song ID type, the diggable limit and the address label.
#[derive(Debug)]
pub struct LibraryParams {
    form: Form,
}

impl LibraryParams {
    fn new(st: &StationState) -> LibraryParams {
        let g = |s| get_setting(st, s).to_string();
        // The song ID type is set before songs exist.
        let id_kind = if st.library.is_empty() {
            Kind::Toggle(vec!["numeric", "alphanumeric"])
        } else {
            Kind::Fixed
        };
        let mut p = LibraryParams {
            form: Form::new(vec![
                Field::new("Song ID type", id_kind, &g(setting::SONG_ID_TYPE)),
                Field::new(
                    "Packets below this are diggable",
                    Kind::Digits(4),
                    &g(setting::DIGGABLE_LIMIT),
                ),
                Field::new(
                    "Label for the address field",
                    Kind::Text(24),
                    &g(setting::ADDRESS_LABEL),
                ),
            ]),
        };
        // Research window labels.
        let (rows, cols) = juggler_core::report::research_labels(st);
        for (i, l) in rows.iter().enumerate() {
            p.form.fields.push(Field::new(
                &format!("Research row {}", i + 1),
                Kind::Text(14),
                l,
            ));
        }
        for (i, l) in cols.iter().enumerate() {
            p.form.fields.push(Field::new(
                &format!("Research column {}", i + 1),
                Kind::Text(10),
                l,
            ));
        }
        p
    }
}

impl Screen for LibraryParams {
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Library parameters".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Song IDs are always upper case (Q-134). F2 saves".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let limit = self.form.get(1);
                if limit.parse::<u16>().is_err() {
                    cx.say("The diggable limit is a packet number 0–9999");
                    return Nav::Stay;
                }
                let label = self.form.get(2).trim().to_string();
                let label = if label.is_empty() {
                    setting::ADDRESS_LABEL.1.to_string()
                } else {
                    label
                };
                let mut cs = ChangeSet::default();
                for ((key, _), value) in [
                    (setting::SONG_ID_TYPE, self.form.get(0)),
                    (setting::DIGGABLE_LIMIT, limit),
                    (setting::ADDRESS_LABEL, label),
                ] {
                    if cx.st().settings.get(key) != Some(&value) {
                        cs.push(Change::PutSetting {
                            key: key.into(),
                            value,
                        });
                    }
                }
                for (i, (what, default)) in (0..4)
                    .map(|i| ("row", format!("Research {}", i + 1)))
                    .chain((0..4).map(|i| ("col", format!("Score {}", i + 1))))
                    .enumerate()
                {
                    let n = i % 4 + 1;
                    let v = self.form.get(3 + i).trim().to_string();
                    let v = if v.is_empty() { default } else { v };
                    let key = format!("research_{what}_{n}");
                    if cx.st().settings.get(&key) != Some(&v) {
                        cs.push(Change::PutSetting { key, value: v });
                    }
                }
                cx.commit(cs);
                cx.say("Library parameters saved");
                Nav::Pop
            }
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        // A screen-wide panel: its name is already the frame's badge, so it is drawn bare.
        let r = d.area;
        panel(&mut d.cv, r, "Library parameters");
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 33);
        d.cv.text(
            r.x + 2,
            r.y + 14,
            "The address label shows on the card, in browse and in reports.",
            PANEL,
        );
    }
}
