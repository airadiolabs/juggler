//! Library: the song card, show/change search, reordering a stack, daypart grids, artists.

use std::collections::{BTreeMap, BTreeSet};

use juggler_core::daypart::DaypartGrid;
use juggler_core::library::Song;
use juggler_core::report::{delete_song, get_setting, setting};
use juggler_core::{CatCode, Change, ChangeSet, LevelKey, SeededRng, SongId, StationState};
use juggler_store::import::SONG_COLUMNS;

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, Nav, Rect, Screen};
use crate::screens::history;
use crate::widgets::{
    BAND, BODY, BRIGHT, DIM, Field, Form, Grid, Kind, LABEL, ListState, PANEL, PANEL_BRIGHT, Slot,
    SlotLook, WARN, draw_list, fit, panel,
};

pub fn add_song(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(SongCard::new(None, Vec::new(), 0, CardMode::Add)))
}
pub fn search(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(Search::new()))
}
pub fn reorder(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(ReorderStart {
        form: Form::new(vec![
            Field::new("Category", Kind::Upper(1), ""),
            Field::new("Level", Kind::Digits(1), "1"),
        ]),
    }))
}
pub fn grids(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(Grids {
        list: ListState::default(),
    }))
}
pub fn artists(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(Artists {
        list: ListState::default(),
    }))
}

/// Open a song card on one song, read-only (the manual scheduler's Enter).
pub fn card_readonly(st: &StationState, id: SongId) -> Box<dyn Screen> {
    Box::new(SongCard::open(st, vec![id], 0, CardMode::ReadOnly))
}

/// Open a song card on a result list, at `index`.
pub fn card(st: &StationState, results: Vec<SongId>, index: usize) -> Box<dyn Screen> {
    Box::new(SongCard::open(st, results, index, CardMode::Edit))
}

// ------------------------------------------------------------------ song card

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardMode {
    Add,
    Edit,
    ReadOnly,
}

/// Index of the packet field on the card.
const PACKET_FIELD: usize = 7;

/// Field labels, in CSV column order, with their kinds.
pub(crate) fn card_fields() -> Vec<(&'static str, &'static str, Kind)> {
    vec![
        ("id", "ID", Kind::Upper(7)),
        ("title", "Title", Kind::Text(48)),
        ("artist1", "Artist", Kind::Text(40)),
        ("artist2", "Second artist", Kind::Text(40)),
        ("album", "Album", Kind::Text(37)),
        ("category", "Category", Kind::Upper(1)),
        ("level", "Level", Kind::Digits(1)),
        ("packet", "Packet", Kind::Digits(4)),
        ("runtime", "Runtime m:ss", Kind::Text(5)),
        ("intro1", "Intro 1 (s)", Kind::Digits(3)),
        ("intro2", "Intro 2 (s)", Kind::Digits(3)),
        ("intro3", "Intro 3 (s)", Kind::Digits(3)),
        ("ending", "Ending", Kind::Text(4)),
        ("energy", "Energy 1-5", Kind::Digits(1)),
        ("mood", "Mood 1-5", Kind::Digits(1)),
        ("tempo", "Tempo", Kind::Upper(2)),
        ("texture", "Texture", Kind::Digits(2)),
        ("bpm", "BPM", Kind::Digits(3)),
        ("sound_codes", "Sound codes", Kind::Text(5)),
        ("roles", "Roles", Kind::Upper(2)),
        ("artist_groups", "Artist groups", Kind::Text(2)),
        ("opener", "Opener", Kind::Text(4)),
        ("era", "Era", Kind::Text(4)),
        ("type", "Type", Kind::Text(4)),
        ("pattern", "Pattern", Kind::Text(4)),
        ("media", "Media", Kind::Text(4)),
        ("daypart_grid", "Daypart grid", Kind::Digits(3)),
        ("percent_back", "% back", Kind::Digits(3)),
        ("address", "Address", Kind::Text(24)),
        ("packet_target", "Target plays", Kind::Digits(2)),
        ("content", "Content", Kind::Toggle(vec!["", "yes"])),
        ("key_chord", "Key/chord", Kind::Text(7)),
    ]
}

fn values(s: &Song) -> Vec<String> {
    let o = |v: &Option<String>| v.clone().unwrap_or_default();
    let n = |v: Option<u16>| v.map(|x| x.to_string()).unwrap_or_default();
    let b = |v: Option<u8>| v.map(|x| x.to_string()).unwrap_or_default();
    vec![
        s.id.to_string(),
        s.title.clone(),
        s.artist1.clone(),
        o(&s.artist2),
        o(&s.album),
        s.category.to_string(),
        s.level.to_string(),
        n(s.packet),
        s.runtime.to_string(),
        n(s.intros[0]),
        n(s.intros[1]),
        n(s.intros[2]),
        o(&s.ending),
        b(s.energy),
        b(s.mood),
        o(&s.tempo),
        o(&s.texture),
        b(s.bpm),
        s.sound_codes.clone(),
        s.roles.clone(),
        s.artist_groups.clone(),
        o(&s.opener),
        o(&s.era),
        o(&s.kind),
        o(&s.pattern),
        o(&s.media),
        b(s.daypart_grid),
        s.percent_back.to_string(),
        o(&s.address),
        s.packet_target.to_string(),
        if s.content {
            "yes".into()
        } else {
            String::new()
        },
        s.key_chord.map(|k| k.to_string()).unwrap_or_default(),
    ]
}

#[derive(Debug)]
pub struct SongCard {
    form: Form,
    mode: CardMode,
    /// The result list the card steps through with PgUp/PgDn.
    results: Vec<SongId>,
    index: usize,
    autosave: bool,
    dirty: bool,
}

const DELETE: u32 = 1;
const DELETE_HISTORY: u32 = 2;
const PICK_FIELD: u32 = 3;
const SAVE_LIST: u32 = 4;

impl SongCard {
    pub fn new(id: Option<SongId>, results: Vec<SongId>, index: usize, mode: CardMode) -> SongCard {
        let mut c = SongCard {
            form: Form::default(),
            mode,
            results,
            index,
            autosave: false,
            dirty: false,
        };
        c.form = Form::new(
            card_fields()
                .into_iter()
                .map(|(_, l, k)| Field::new(l, k, ""))
                .collect(),
        );
        c.form.set(6, "1");
        c.form.set(27, "100");
        let _ = id;
        c
    }

    pub fn open(st: &StationState, results: Vec<SongId>, index: usize, mode: CardMode) -> SongCard {
        let mut c = SongCard::new(None, results, index, mode);
        c.load(st);
        c
    }

    fn load(&mut self, st: &StationState) {
        let Some(s) = self
            .results
            .get(self.index)
            .and_then(|id| st.library.get(id))
        else {
            return;
        };
        for (i, v) in values(s).iter().enumerate() {
            self.form.set(i, v);
        }
        let ro = self.mode == CardMode::ReadOnly;
        for (i, f) in self.form.fields.iter_mut().enumerate() {
            if ro || (i == 0 && self.mode == CardMode::Edit) {
                f.kind = Kind::Fixed;
            }
        }
        self.form.focus_on(if ro { 0 } else { 1 });
        self.dirty = false;
    }

    fn song(&self, st: &StationState) -> Result<Song, String> {
        let keys: Vec<&str> = SONG_COLUMNS.to_vec();
        let vals: Vec<String> = (0..self.form.fields.len())
            .map(|i| self.form.get(i))
            .collect();
        let row: BTreeMap<&str, &str> = keys
            .iter()
            .copied()
            .zip(vals.iter().map(String::as_str))
            .collect();
        let alnum = get_setting(st, setting::SONG_ID_TYPE) == "alphanumeric";
        juggler_store::import::song_from_row(st, &row, alnum)
    }

    /// Save. Q-11: a new song enters at the top of its stack, to be shuffled in later;
    /// a song whose category or level changes goes to the bottom of its new stack.
    fn save(&mut self, cx: &mut Ctx) -> Result<SongId, String> {
        let mut song = self.song(cx.st())?;
        let today = cx.env.today;
        let mut cs = ChangeSet::default();
        let old = cx.st().library.get(&song.id).cloned();
        // A packet belongs to one category/level.
        if let Some(p) = song.packet
            && let Some(other) = cx
                .st()
                .library
                .values()
                .find(|o| o.id != song.id && o.packet == Some(p) && o.key() != song.key())
        {
            self.form.focus_on(PACKET_FIELD);
            return Err(format!(
                "Packet {p} is used in {}; use a new number or one already in {}",
                other.key(),
                song.key()
            ));
        }
        // Changing category, level or packet resets percentage back to 100.
        if let Some(o) = &old
            && (o.key() != song.key() || o.packet != song.packet)
            && song.percent_back == o.percent_back
        {
            song.percent_back = 100;
        }
        match (&old, self.mode) {
            (Some(_), CardMode::Add) => {
                self.form.focus_on(0);
                return Err(format!("Song {} already exists", song.id));
            }
            (Some(o), _) => {
                song.date_added = o.date_added;
                song.last_edited = Some(today);
                // What the card does not show stays as it was.
                song.notes = o.notes.clone();
                song.themes = o.themes.clone();
                song.future_moves = o.future_moves.clone();
                song.alternate = o.alternate;
                song.extra = o.extra.clone();
                song.chart = o.chart.clone();
                song.research = o.research.clone();
                song.entered = o.entered;
                song.history = o.history.clone();
                song.drop_alternate_if_own();
                // Q-125: no packets with alternates.
                if song.alternate.is_some() && song.packet.is_some() {
                    self.form.focus_on(PACKET_FIELD);
                    return Err("A song with an alternate category cannot be packeted".into());
                }
                if o.key() != song.key() {
                    let from: Vec<SongId> = cx
                        .st()
                        .stacks
                        .get(&o.key())
                        .cloned()
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|i| *i != song.id)
                        .collect();
                    let mut to = cx.st().stacks.get(&song.key()).cloned().unwrap_or_default();
                    // It may stand there already, as its alternate.
                    to.retain(|i| *i != song.id);
                    to.push(song.id);
                    cs.push(Change::SetStack {
                        key: o.key(),
                        songs: from,
                    });
                    cs.push(Change::SetStack {
                        key: song.key(),
                        songs: to,
                    });
                }
            }
            (None, _) => {
                song.date_added = Some(today);
                song.last_edited = Some(today);
                let mut to = cx.st().stacks.get(&song.key()).cloned().unwrap_or_default();
                to.insert(0, song.id);
                cs.push(Change::SetStack {
                    key: song.key(),
                    songs: to,
                });
            }
        }
        let id = song.id;
        cs.changes.insert(0, Change::PutSong(Box::new(song)));
        cx.commit(cs);
        self.dirty = false;
        Ok(id)
    }

    fn step(&mut self, cx: &mut Ctx, to: usize) -> Nav {
        if self.results.is_empty() || self.mode == CardMode::Add {
            return Nav::Stay;
        }
        if self.dirty && self.mode == CardMode::Edit {
            if self.autosave {
                if let Err(e) = self.save(cx) {
                    cx.say(e);
                    return Nav::Stay;
                }
            } else {
                cx.say("Unsaved changes: F2 saves; Ctrl-A turns on auto-save");
                return Nav::Stay;
            }
        }
        self.index = to.min(self.results.len() - 1);
        self.load(cx.st());
        Nav::Stay
    }

    fn current(&self) -> Option<SongId> {
        SongId::new(&self.form.get(0)).ok()
    }
}

impl Screen for SongCard {
    fn section(&self) -> Section {
        Section::SongCard
    }
    fn title(&self) -> String {
        match self.mode {
            CardMode::Add => "Add song".into(),
            _ => format!("Song card  {}", self.form.get(0)),
        }
    }
    fn status(&self, _: &StationState) -> String {
        let pos = if self.results.len() > 1 {
            format!("{} of {}", self.index + 1, self.results.len())
        } else {
            String::new()
        };
        format!("{pos}{}", if self.autosave { "  auto-save on" } else { "" })
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        self.form.order = crate::screens::songinfo::card_order(cx);
        let ro = self.mode == CardMode::ReadOnly;
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) if !ro => match self.save(cx) {
                Ok(id) => {
                    if self.mode == CardMode::Add {
                        cx.say(format!("Added {id}"));
                        // A fresh card for the next song, keeping category and level.
                        let (c, l) = (self.form.get(5), self.form.get(6));
                        *self = SongCard::new(None, Vec::new(), 0, CardMode::Add);
                        self.form.set(5, &c);
                        self.form.set(6, &l);
                        Nav::Stay
                    } else {
                        Nav::Pop
                    }
                }
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(Action::PageUp) => self.step(cx, self.index.saturating_sub(1)),
            Some(Action::PageDown) => self.step(cx, self.index + 1),
            Some(Action::FirstRow) => self.step(cx, 0),
            Some(Action::LastRow) => self.step(cx, usize::MAX),
            Some(Action::History) => match self.current() {
                Some(id) if cx.st().library.contains_key(&id) => {
                    Nav::Push(history::for_song(cx, id))
                }
                _ => Nav::Stay,
            },
            Some(Action::SongNotes) if self.mode != CardMode::Add => match self.current() {
                Some(id) if cx.st().library.contains_key(&id) => {
                    crate::screens::notes::for_song(id)
                }
                _ => Nav::Stay,
            },
            Some(Action::SongThemes) if self.mode != CardMode::Add => match self.current() {
                Some(id) if cx.st().library.contains_key(&id) => {
                    crate::screens::themes::for_song(id)
                }
                _ => Nav::Stay,
            },
            Some(Action::Alternate) if self.mode != CardMode::Add => match self.current() {
                Some(id) if cx.st().library.contains_key(&id) => Nav::Push(Box::new(
                    crate::screens::moves::AlternateForm::new(cx.st(), id),
                )),
                _ => Nav::Stay,
            },
            Some(Action::ChartInfo) if self.mode != CardMode::Add => match self.current() {
                Some(id) if cx.st().library.contains_key(&id) => Nav::Push(Box::new(
                    crate::screens::songinfo::ChartForm::new(cx.st(), id),
                )),
                _ => Nav::Stay,
            },
            Some(Action::Research) if self.mode != CardMode::Add => match self.current() {
                Some(id) if cx.st().library.contains_key(&id) => Nav::Push(Box::new(
                    crate::screens::songinfo::ResearchForm::new(cx.st(), id),
                )),
                _ => Nav::Stay,
            },
            Some(Action::AdditionalInfo) if self.mode != CardMode::Add => match self.current() {
                Some(id) if cx.st().library.contains_key(&id) => {
                    Nav::Push(Box::new(crate::screens::moves::ExtraForm::new(cx.st(), id)))
                }
                _ => Nav::Stay,
            },
            Some(Action::FutureMoves) if self.mode != CardMode::Add => match self.current() {
                Some(id) if cx.st().library.contains_key(&id) => {
                    Nav::Push(Box::new(crate::screens::moves::FutureMoves::new(cx, id)))
                }
                _ => Nav::Stay,
            },
            Some(Action::ArtistNotes) if self.mode != CardMode::Add => match self.current() {
                Some(id) => crate::screens::notes::for_artist_of(cx.st(), id),
                None => Nav::Stay,
            },
            Some(Action::SaveList) if self.results.len() > 1 => Nav::Prompt {
                label: "Save this list as".into(),
                value: String::new(),
                max: 40,
                id: SAVE_LIST,
            },
            Some(Action::ToggleAutosave) => {
                self.autosave = !self.autosave;
                cx.say(if self.autosave {
                    "Auto-save on"
                } else {
                    "Auto-save off"
                });
                Nav::Stay
            }
            Some(Action::DeleteHistory) if !ro && self.mode == CardMode::Edit => Nav::Confirm {
                text: format!(
                    "Delete the play history of {}?\nIts scheduled positions become unscheduled.",
                    self.form.get(0)
                ),
                id: DELETE_HISTORY,
            },
            Some(Action::DeleteSong) if self.mode == CardMode::Edit => {
                let holds: Vec<String> = cx
                    .st()
                    .policy
                    .categories
                    .values()
                    .filter(|c| c.pass.is_none())
                    .map(|c| format!("Move to hold category {} {}", c.code, c.name))
                    .collect();
                let mut items = vec![format!(
                    "Delete {}: its positions become unscheduled, its history goes",
                    self.form.get(0)
                )];
                items.extend(holds);
                Nav::Pick {
                    title: "Delete song".into(),
                    items,
                    cursor: 0,
                    id: DELETE,
                }
            }
            Some(Action::PickList) if !ro => {
                let st = cx.st();
                let items: Vec<String> = match self.form.focus {
                    5 => st
                        .policy
                        .categories
                        .values()
                        .map(|c| format!("{} {}", c.code, c.name))
                        .collect(),
                    26 => st
                        .daypart_grids
                        .values()
                        .map(|g| format!("{} {}", g.id, g.name))
                        .collect(),
                    _ => return Nav::Stay,
                };
                Nav::Pick {
                    title: self.form.fields[self.form.focus].label.clone(),
                    items,
                    cursor: 0,
                    id: PICK_FIELD,
                }
            }
            Some(Action::NextField) | Some(Action::PrevField) => {
                // Tab validates and moves on (SPEC section 8).
                if !ro && let Err(e) = self.song(cx.st()) {
                    let key = card_fields()[self.form.focus].0;
                    if e.contains(key) {
                        cx.say(e);
                    }
                }
                self.form.act(a, k);
                Nav::Stay
            }
            _ => {
                if !ro
                    && self.form.act(a, k)
                    && a.is_none_or(|a| {
                        matches!(
                            a,
                            Action::Backspace
                                | Action::Delete
                                | Action::ClearField
                                | Action::Toggle
                        )
                    })
                {
                    self.dirty = true;
                }
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let (SAVE_LIST, Answer::Text(name)) = (id, &a) {
            crate::screens::browse::save_list(cx, name, &self.results, self.index);
            return Nav::Stay;
        }
        if let Some(song) = self.current()
            && let Some(nav) = crate::screens::notes::picked_artist(cx.st(), song, id, &a)
        {
            return nav;
        }
        let Some(song) = self.current() else {
            return Nav::Stay;
        };
        match (id, a) {
            (PICK_FIELD, Answer::Picked(i)) => {
                let st = cx.st();
                let v = match self.form.focus {
                    5 => st.policy.categories.keys().nth(i).map(|c| c.to_string()),
                    26 => st.daypart_grids.keys().nth(i).map(|g| g.to_string()),
                    _ => None,
                };
                if let Some(v) = v {
                    let f = self.form.focus;
                    self.form.set(f, &v);
                    self.dirty = true;
                }
                Nav::Stay
            }
            (DELETE, Answer::Picked(0)) => {
                let cs = delete_song(cx.st(), song);
                cx.commit(cs);
                cx.say(format!("Deleted {song}"));
                Nav::Pop
            }
            (DELETE, Answer::Picked(i)) => {
                let Some(hold) = cx
                    .st()
                    .policy
                    .categories
                    .values()
                    .filter(|c| c.pass.is_none())
                    .nth(i - 1)
                    .map(|c| c.code)
                else {
                    return Nav::Stay;
                };
                self.form.set(5, &hold.to_string());
                self.form.set(6, "1");
                match self.save(cx) {
                    Ok(_) => cx.say(format!("Moved {song} to hold category {hold}")),
                    Err(e) => cx.say(e),
                }
                Nav::Stay
            }
            (DELETE_HISTORY, Answer::Yes) => {
                let mut cs: ChangeSet = delete_song(cx.st(), song);
                cs.changes.retain(|c| matches!(c, Change::PutHour { .. }));
                let n = cs.changes.len();
                cx.commit(cs);
                cx.say(format!("History of {song} deleted from {n} hours"));
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        // The address field carries the station's own label.
        let mut form = self.form.clone();
        if let Some(i) = card_fields().iter().position(|f| f.0 == "address") {
            form.fields[i].label = get_setting(d.st, setting::ADDRESS_LABEL).to_string();
        }
        let form = form;
        let a = d.area;
        let fields = card_fields();
        let at = |key: &str| fields.iter().position(|f| f.0 == key).unwrap_or(0);
        let width = |key: &str| fields[at(key)].2.width();
        // The top: labels on blue bands, values on olive beneath (rows 0 to 5).
        for y in [0, 2, 4] {
            d.cv.fill(a.x, a.y + y, a.w, 1, BAND);
        }
        let band = |key: &str, x: usize, y: usize, w: usize| Slot {
            field: at(key),
            label: (x, y),
            look: SlotLook::Band,
            value: (x, y + 1),
            width: w,
        };
        let address_w = a.w.saturating_sub(56).max(4);
        let mut slots = vec![
            band("id", 0, 0, 7),
            band("title", 9, 0, 48),
            band("category", 59, 0, 1),
            band("level", 63, 0, 1),
            band("packet", 66, 0, 4),
            band("artist1", 0, 2, 37),
            band("artist2", 39, 2, 37),
            band("album", 0, 4, 37),
            band("runtime", 39, 4, 5),
            band("percent_back", 47, 4, 3),
            band("address", 55, 4, address_w),
        ];
        // Short labels on the band where the field's own label is longer than its place.
        let mut form = form;
        for (key, short) in [
            ("category", "Cat"),
            ("level", "Lv"),
            ("percent_back", "%Bk"),
        ] {
            form.fields[at(key)].label = short.into();
        }
        if let Some(f) = form.fields.get_mut(at("runtime")) {
            f.label = "Runtime".into();
        }
        // Below: two columns of dotted fields.
        let left = [
            "intro1",
            "intro2",
            "intro3",
            "ending",
            "energy",
            "mood",
            "tempo",
            "texture",
            "bpm",
            "sound_codes",
            "roles",
            "artist_groups",
            "opener",
        ];
        let middle = [
            "era",
            "type",
            "pattern",
            "media",
            "daypart_grid",
            "packet_target",
            "content",
            "key_chord",
        ];
        for (i, key) in left.iter().enumerate() {
            slots.push(Slot {
                field: at(key),
                label: (1, 7 + i),
                look: SlotLook::Leader(14),
                value: (15, 7 + i),
                width: width(key),
            });
        }
        for (i, key) in middle.iter().enumerate() {
            slots.push(Slot {
                field: at(key),
                label: (25, 7 + i),
                look: SlotLook::Leader(13),
                value: (38, 7 + i),
                width: width(key),
            });
        }
        form.draw_slots(&mut d.cv, a.x, a.y, &slots);
        // The right: the card's own keys, from the profile.
        let common = ["Move", "Select", "Save", "Erase", "Clear", "Back", "Help"];
        let mut y = a.y + 7;
        for (keys, label, _) in crate::app::legend(d.keymap, self.section()) {
            if common.contains(&label) || y + 1 >= a.y + a.h {
                continue;
            }
            let x = a.x + 49;
            let n = d.cv.text_max(x, y, &keys, BRIGHT, 10);
            d.cv.text_max(x + n + 1, y, label, BODY, a.w.saturating_sub(50 + n));
            y += 1;
        }
        let r = a;
        if let Ok(s) = self.song(d.st)
            && let Some(saved) = d.st.library.get(&s.id)
        {
            let info = format!(
                "Added {}  edited {}",
                saved.date_added.map(|x| x.to_string()).unwrap_or_default(),
                saved.last_edited.map(|x| x.to_string()).unwrap_or_default()
            );
            d.cv.text_max(r.x + 1, r.y + r.h - 1, &info, BODY, r.w - 2);
        }
    }
}

// ------------------------------------------------------------------ show/change

#[derive(Debug)]
pub struct Search {
    form: Form,
}

impl Search {
    fn new() -> Search {
        Search {
            form: Form::new(vec![
                Field::new("ID (* wildcard)", Kind::Upper(7), ""),
                Field::new("Artist", Kind::Text(40), ""),
                Field::new("Title", Kind::Text(48), ""),
                Field::new("Category", Kind::Upper(1), ""),
                Field::new("Level", Kind::Digits(1), ""),
            ]),
        }
    }
}

pub use juggler_core::search::{artist_matches, glob, title_matches};

/// Run a show/change search: one criterion at a time, except category with level.
pub fn find(
    st: &StationState,
    id: &str,
    artist: &str,
    title: &str,
    cat: &str,
    level: &str,
) -> Result<Vec<SongId>, String> {
    let given = [
        !id.is_empty(),
        !artist.is_empty(),
        !title.is_empty(),
        !cat.is_empty(),
    ]
    .iter()
    .filter(|x| **x)
    .count();
    if given != 1 {
        return Err("Fill in one of ID, artist, title or category".into());
    }
    if !cat.is_empty() {
        let c = CatCode::parse(cat)?;
        let levels: Vec<u8> = match level.parse::<u8>() {
            Ok(l) => vec![l],
            Err(_) => (1..=3).collect(),
        };
        return Ok(levels
            .into_iter()
            .flat_map(|l| {
                st.stacks
                    .get(&LevelKey::new(c, l))
                    .cloned()
                    .unwrap_or_default()
            })
            .collect());
    }
    Ok(st
        .library
        .values()
        .filter(|s| {
            if !id.is_empty() {
                glob(id, s.id.as_str())
            } else if !artist.is_empty() {
                artist_matches(artist, &s.artist1)
                    || s.artist2
                        .as_deref()
                        .is_some_and(|a| artist_matches(artist, a))
            } else {
                title_matches(title, &s.title)
            }
        })
        .map(|s| s.id)
        .collect())
}

impl Screen for Search {
    fn section(&self) -> Section {
        Section::Search
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        match crate::screens::browse::picked_list(cx, id, a) {
            Some(l) if !l.songs.is_empty() => {
                let i = l.bookmark.min(l.songs.len() - 1);
                Nav::Push(card(cx.st(), l.songs, i))
            }
            Some(_) => {
                cx.say("That list is empty");
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn title(&self) -> String {
        "Show/change".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let f = |i| self.form.get(i);
                match find(cx.st(), &f(0), &f(1), &f(2), &f(3), &f(4)) {
                    Ok(r) if r.is_empty() => {
                        cx.say("No songs match");
                        Nav::Stay
                    }
                    Ok(r) if r.len() == 1 => Nav::Push(card(cx.st(), r, 0)),
                    Ok(r) => Nav::Push(Box::new(SongList {
                        results: r,
                        list: ListState::default(),
                    })),
                    Err(e) => {
                        cx.say(e);
                        Nav::Stay
                    }
                }
            }
            Some(Action::GetList) => crate::screens::browse::pick_list(cx),
            Some(Action::PickList) => Nav::Stay,
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        // A screen-wide panel: its name is already the frame's badge, so it is drawn bare.
        let r = d.area;
        panel(&mut d.cv, r, "Show/change");
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 18);
        let help = [
            "ID: 12*   Artist: P C (word prefixes) or =Chic",
            "Title: Love, Love *, *Love*, =Rain",
            "Category with an optional level lists the stack in order.  F2 finds.",
            "Alt-G opens a saved browse list on the song card.",
        ];
        for (i, h) in help.iter().enumerate() {
            d.cv.text_max(r.x + 2, r.y + 8 + i, h, PANEL, r.w - 4);
        }
    }
}

#[derive(Debug)]
pub struct SongList {
    results: Vec<SongId>,
    list: ListState,
}

pub fn song_row(st: &StationState, id: SongId) -> String {
    match st.library.get(&id) {
        Some(s) => format!(
            "{:<8}{:<4}{:<34}{:<26}{}",
            s.id.to_string(),
            s.key().to_string(),
            fit(&s.title, 33),
            fit(&s.artist1, 25),
            s.runtime
        ),
        None => id.to_string(),
    }
}

impl Screen for SongList {
    fn section(&self) -> Section {
        Section::List
    }
    fn title(&self) -> String {
        "Songs found".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Open) if !self.results.is_empty() => {
                Nav::Push(card(cx.st(), self.results.clone(), self.list.cursor))
            }
            Some(a) => {
                self.list.act(a, self.results.len());
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        let st = d.st;
        draw_list(
            &mut d.cv,
            d.area,
            "ID      Cat Title                             Artist                    Time",
            &self.list,
            self.results.len(),
            &|i| (song_row(st, self.results[i]), BODY),
        );
    }
}

// ------------------------------------------------------------------ reorder

#[derive(Debug)]
pub struct ReorderStart {
    form: Form,
}

impl Screen for ReorderStart {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Reorder a category/level".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let key = CatCode::parse(&self.form.get(0))
                    .ok()
                    .zip(self.form.get(1).parse::<u8>().ok())
                    .map(|(c, l)| LevelKey::new(c, l));
                match key {
                    Some(key) if cx.st().policy.categories.contains_key(&key.cat) => {
                        let stack = cx.st().stacks.get(&key).cloned().unwrap_or_default();
                        Nav::Replace(Box::new(Reorder {
                            key,
                            stack,
                            list: ListState::default(),
                            carrying: false,
                            dirty: false,
                        }))
                    }
                    _ => {
                        cx.say("Type a category code and a level 1–3");
                        Nav::Stay
                    }
                }
            }
            Some(Action::PickList) => {
                let items = cx
                    .st()
                    .policy
                    .categories
                    .values()
                    .map(|c| format!("{} {}", c.code, c.name))
                    .collect();
                Nav::Pick {
                    title: "Category".into(),
                    items,
                    cursor: 0,
                    id: 1,
                }
            }
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, _: u32, a: Answer) -> Nav {
        if let Answer::Picked(i) = a
            && let Some(c) = cx.st().policy.categories.keys().nth(i)
        {
            self.form.set(0, &c.to_string());
        }
        Nav::Stay
    }
    fn status(&self, _: &StationState) -> String {
        "F2 finds the songs; F5 lists the categories".into()
    }
    fn draw(&self, d: &mut Draw) {
        use crate::widgets::{Slot, SlotLook};
        // A window over the Library menu, the category and
        // level on one line, and what to do under a rule.
        let r = crate::screens::centered(d.area, 54, 11);
        let top = crate::widgets::dialog(&mut d.cv, r, Some("Reorder a category/level"));
        let y = top + 1 - r.y;
        let slots = [
            Slot {
                field: 0,
                label: (14, y),
                look: SlotLook::Plain,
                value: (23, y),
                width: 2,
            },
            Slot {
                field: 1,
                label: (28, y),
                look: SlotLook::Plain,
                value: (34, y),
                width: 2,
            },
        ];
        self.form.draw_slots(&mut d.cv, r.x, r.y, &slots);
        let frame = crate::theme::Style::new(crate::theme::Role::White, crate::theme::Role::ListBg);
        d.cv.text(r.x, top + 3, &format!("├{}┤", "─".repeat(r.w - 2)), frame);
        d.cv.text(
            r.x + 3,
            top + 5,
            "Enter the category and level you want to",
            BODY,
        );
        d.cv.text(
            r.x + 3,
            top + 6,
            "rearrange, then F2 to find their songs.",
            BODY,
        );
    }
}

#[derive(Debug)]
pub struct Reorder {
    key: LevelKey,
    stack: Vec<SongId>,
    list: ListState,
    carrying: bool,
    dirty: bool,
}

const SHUFFLE: u32 = 10;

/// Space never-played songs evenly through the stack, keeping everything else in relative order
/// (the "no last play" spread).
pub fn spread_unplayed(stack: &[SongId], played: &BTreeSet<SongId>) -> Vec<SongId> {
    let (fresh, old): (Vec<SongId>, Vec<SongId>) =
        stack.iter().partition(|id| !played.contains(id));
    let n = stack.len();
    let k = fresh.len();
    if k == 0 || k == n {
        return stack.to_vec();
    }
    let slots: BTreeSet<usize> = (0..k).map(|i| ((2 * i + 1) * n) / (2 * k)).collect();
    let (mut f, mut o) = (fresh.into_iter(), old.into_iter());
    (0..n)
        .map(|i| {
            if slots.contains(&i) {
                f.next().or_else(|| o.next())
            } else {
                o.next().or_else(|| f.next())
            }
            .unwrap()
        })
        .collect()
}

impl Screen for Reorder {
    fn section(&self) -> Section {
        Section::Reorder
    }
    fn title(&self) -> String {
        format!("Reorder {}", self.key)
    }
    fn status(&self, _: &StationState) -> String {
        if self.carrying {
            "Carrying: arrows move it, Enter drops".into()
        } else {
            String::new()
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let n = self.stack.len();
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                cx.commit(ChangeSet::one(Change::SetStack {
                    key: self.key,
                    songs: self.stack.clone(),
                }));
                Nav::Pop
            }
            Some(Action::Kick) if n > 0 => {
                let id = self.stack.remove(self.list.cursor);
                self.stack.push(id);
                self.dirty = true;
                Nav::Stay
            }
            Some(Action::Shuffle) => Nav::Prompt {
                label: "Shuffle the top percent".into(),
                value: "75".into(),
                max: 3,
                id: SHUFFLE,
            },
            Some(Action::Spread) => {
                let played: BTreeSet<SongId> = cx
                    .st()
                    .log
                    .values()
                    .flat_map(|h| h.entries.iter().filter_map(|e| e.song.map(|s| s.0)))
                    .collect();
                self.stack = spread_unplayed(&self.stack, &played);
                self.dirty = true;
                cx.say("Never-played songs spread through the stack");
                Nav::Stay
            }
            Some(Action::Carry) if n > 0 => {
                self.carrying = !self.carrying;
                Nav::Stay
            }
            Some(Action::Open) if self.carrying => {
                self.carrying = false;
                Nav::Stay
            }
            Some(Action::Open) if n > 0 => {
                Nav::Push(card(cx.st(), self.stack.clone(), self.list.cursor))
            }
            Some(a) => {
                let from = self.list.cursor;
                self.list.act(a, n);
                if self.carrying && from != self.list.cursor {
                    let id = self.stack.remove(from);
                    self.stack.insert(self.list.cursor, id);
                    self.dirty = true;
                }
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if id == SHUFFLE
            && let Answer::Text(t) = a
        {
            match t.trim().parse::<usize>() {
                Ok(p) if (1..=100).contains(&p) => {
                    let k = self.stack.len() * p / 100;
                    let mut rng = SeededRng::new(cx.next_seed());
                    rng.shuffle(&mut self.stack[..k]);
                    self.dirty = true;
                    cx.say(format!("Shuffled the top {k} songs"));
                }
                _ => cx.say("A percentage 1–100"),
            }
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let st = d.st;
        let carrying = self.carrying;
        draw_list(
            &mut d.cv,
            d.area,
            "  #  ID      Cat Title                             Artist                    Time",
            &self.list,
            self.stack.len(),
            &|i| {
                let mark = if carrying && i == self.list.cursor {
                    '»'
                } else {
                    ' '
                };
                (
                    format!("{mark}{:>3}  {}", i + 1, song_row(st, self.stack[i])),
                    BODY,
                )
            },
        );
    }
}

// ------------------------------------------------------------------ daypart grids

#[derive(Debug)]
pub struct Grids {
    list: ListState,
}

const NEW_GRID: u32 = 20;
const DROP_GRID: u32 = 21;

impl Screen for Grids {
    fn section(&self) -> Section {
        Section::EditList
    }
    fn title(&self) -> String {
        "Daypart grids".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let ids: Vec<u8> = cx.st().daypart_grids.keys().copied().collect();
        match a {
            // The Directory by Dayparting for every song.
            Some(Action::Export) => {
                let st = cx.st();
                let f = juggler_core::directory::standard()
                    .into_iter()
                    .find(|f| f.name == "Directory by Dayparting")
                    .expect("a standard format");
                let text = juggler_core::directory::render(
                    st,
                    &f,
                    &juggler_core::directory::Input::All,
                    cx.env.today,
                );
                let lines = text.lines().map(|l| l.replace('\u{c}', "")).collect();
                Nav::Push(crate::screens::report::Report::boxed(
                    "Directory by Dayparting",
                    lines,
                ))
            }
            Some(Action::Back) | Some(Action::Commit) => Nav::Pop,
            Some(Action::Insert) => Nav::Prompt {
                label: "Name of the new grid".into(),
                value: String::new(),
                max: 30,
                id: NEW_GRID,
            },
            Some(Action::Open) if !ids.is_empty() => {
                let g = cx.st().daypart_grids[&ids[self.list.cursor]].clone();
                Nav::Push(Box::new(GridEditor::new(g)))
            }
            Some(Action::Delete) if !ids.is_empty() => {
                let id = ids[self.list.cursor];
                let used = cx
                    .st()
                    .library
                    .values()
                    .filter(|s| s.daypart_grid == Some(id))
                    .count();
                if used > 0 {
                    cx.say(format!("Grid {id} is used by {used} songs"));
                    Nav::Stay
                } else {
                    Nav::Confirm {
                        text: format!("Delete daypart grid {id}?"),
                        id: DROP_GRID,
                    }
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
        match (id, a) {
            (NEW_GRID, Answer::Text(name)) => {
                let Some(gid) = (1..=250u8).find(|g| !cx.st().daypart_grids.contains_key(g)) else {
                    cx.say("All 250 grids are in use");
                    return Nav::Stay;
                };
                Nav::Push(Box::new(GridEditor::new(DaypartGrid {
                    id: gid,
                    name,
                    restricted: [[false; 24]; 7],
                })))
            }
            (DROP_GRID, Answer::Yes) => {
                if let Some(g) = cx.st().daypart_grids.keys().nth(self.list.cursor).copied() {
                    cx.commit(ChangeSet::one(Change::RemoveDaypartGrid(g)));
                }
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        let st = d.st;
        let grids: Vec<&DaypartGrid> = st.daypart_grids.values().collect();
        draw_list(
            &mut d.cv,
            d.area,
            "  ID  Name                           Songs  Restricted hours",
            &self.list,
            grids.len(),
            &|i| {
                let g = grids[i];
                let used = st
                    .library
                    .values()
                    .filter(|s| s.daypart_grid == Some(g.id))
                    .count();
                let hours = g.restricted.iter().flatten().filter(|x| **x).count();
                (
                    format!("{:>4}  {:<30} {:>5}  {hours}", g.id, fit(&g.name, 30), used),
                    BODY,
                )
            },
        );
    }
}

#[derive(Debug)]
pub struct GridEditor {
    grid: Grid,
    id: u8,
    name: String,
}

impl GridEditor {
    fn new(g: DaypartGrid) -> GridEditor {
        let mut grid = Grid::week(1);
        grid.mark = Some("#");
        for (d, row) in g.restricted.iter().enumerate() {
            for (h, x) in row.iter().enumerate() {
                if *x {
                    grid.cells[d][h] = "#".into();
                }
            }
        }
        GridEditor {
            grid,
            id: g.id,
            name: g.name,
        }
    }
}

impl Screen for GridEditor {
    fn section(&self) -> Section {
        Section::ToggleGrid
    }
    fn title(&self) -> String {
        format!("Daypart grid {} {}", self.id, self.name)
    }
    fn status(&self, st: &StationState) -> String {
        let n = st
            .library
            .values()
            .filter(|s| s.daypart_grid == Some(self.id))
            .count();
        format!(
            "Shared: editing this grid changes all {n} songs that use it.  Space restricts an hour."
        )
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut restricted = [[false; 24]; 7];
                for (d, row) in restricted.iter_mut().enumerate() {
                    for (h, x) in row.iter_mut().enumerate() {
                        *x = !self.grid.cells[d][h].is_empty();
                    }
                }
                cx.commit(ChangeSet::one(Change::PutDaypartGrid(DaypartGrid {
                    id: self.id,
                    name: self.name.clone(),
                    restricted,
                })));
                Nav::Pop
            }
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let a = d.area;
        let r = Rect {
            x: a.x + 1,
            y: a.y + 1,
            w: 4 + 24 * 3 + 4,
            h: 11,
        };
        panel(&mut d.cv, r, &self.title());
        self.grid.draw(&mut d.cv, r.x + 2, r.y + 1, 5, 3, &|r, c| {
            if self.grid.cells[r][c].is_empty() {
                PANEL
            } else {
                PANEL_BRIGHT
            }
        });
    }
}

// ------------------------------------------------------------------ artists

#[derive(Debug)]
pub struct Artists {
    list: ListState,
}

/// Sort key: the last word of the name; an underscore binds words into one.
pub fn artist_sort_key(name: &str) -> String {
    name.split_whitespace()
        .last()
        .unwrap_or(name)
        .replace('_', " ")
        .to_lowercase()
}

fn artist_list(st: &StationState) -> Vec<(String, usize)> {
    let mut m: BTreeMap<String, usize> = BTreeMap::new();
    for s in st.library.values() {
        *m.entry(s.artist1.clone()).or_default() += 1;
        if let Some(a) = &s.artist2 {
            *m.entry(a.clone()).or_default() += 1;
        }
    }
    let mut v: Vec<(String, usize)> = m.into_iter().collect();
    v.sort_by(|a, b| {
        artist_sort_key(&a.0)
            .cmp(&artist_sort_key(&b.0))
            .then(a.0.cmp(&b.0))
    });
    v
}

impl Screen for Artists {
    fn section(&self) -> Section {
        Section::Artists
    }
    fn status(&self, _: &StationState) -> String {
        "Enter shows the artist's information; F10 artist notes".into()
    }
    fn title(&self) -> String {
        "Artists".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let list = artist_list(cx.st());
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::ArtistNotes) if !list.is_empty() => {
                crate::screens::notes::for_artist(&list[self.list.cursor].0)
            }
            Some(Action::Open) if !list.is_empty() => Nav::Push(Box::new(ArtistInfo::new(
                &list[self.list.cursor].0,
                crate::screens::policy::current_policy(cx),
            ))),
            Some(a) => {
                self.list.act(a, list.len());
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        // Back from the artist's information: the cursor stays on that artist, under its new
        // name if it was renamed.
        if let (ARTIST_SHOWN, Answer::Text(name)) = (id, a)
            && let Some(i) = artist_list(cx.st()).iter().position(|(n, _)| *n == name)
        {
            self.list.cursor = i;
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        // The artists down the right, a word on the left.
        let list = artist_list(d.st);
        let a = d.area;
        let w = 30.min(a.w / 2);
        let r = Rect {
            x: a.x + a.w - w,
            w,
            ..a
        };
        for x in [r.x - 1] {
            for y in a.y..a.y + a.h {
                d.cv.text(x, y, "│", BODY);
            }
        }
        draw_list(&mut d.cv, r, "Artist", &self.list, list.len(), &|i| {
            (fit(&list[i].0, w), BODY)
        });
        let y = a.y + a.h / 2 - 2;
        for (i, l) in [
            "Use the arrow and paging keys to find the",
            "artist whose name or notes you want to",
            "change, then press Enter.",
        ]
        .iter()
        .enumerate()
        {
            d.cv.text_max(a.x + 2, y + 2 * i, l, BODY, r.x.saturating_sub(a.x + 4));
        }
        let _ = (DIM, WARN);
    }
}

/// The artists window's answer from the information screen: the artist's name as it left.
const ARTIST_SHOWN: u32 = 1;
const ARTIST_NAME_MAX: usize = 40;

/// One artist's information: the name, typed over and saved with F2 to rename the
/// artist on every song; whether it is a special artist, and its special artist separation in
/// the policy shown (F3 / F4); whether it has notes (F10).
#[derive(Debug)]
pub struct ArtistInfo {
    /// The name as saved.
    name: String,
    /// The name as typed.
    typed: String,
    policy: u8,
}

impl ArtistInfo {
    fn new(name: &str, policy: u8) -> ArtistInfo {
        ArtistInfo {
            name: name.into(),
            typed: name.into(),
            policy,
        }
    }

    fn songs(&self, st: &StationState) -> usize {
        st.library
            .values()
            .filter(|s| s.artist1 == self.name || s.artist2.as_deref() == Some(&self.name))
            .count()
    }

    /// Renaming an artist changes it on every song, and carries its notes and its
    /// special artist separations with it.
    fn rename(&mut self, cx: &mut Ctx) {
        let (old, new) = (self.name.clone(), self.typed.trim().to_string());
        if new.is_empty() {
            cx.say("An artist needs a name");
            return;
        }
        if new == old {
            return;
        }
        let mut cs = ChangeSet::default();
        for s in cx.st().library.values() {
            if s.artist1 == old || s.artist2.as_deref() == Some(old.as_str()) {
                let mut s2 = s.clone();
                if s2.artist1 == old {
                    s2.artist1 = new.clone();
                }
                if s2.artist2.as_deref() == Some(old.as_str()) {
                    s2.artist2 = Some(new.clone());
                }
                cs.push(Change::PutSong(Box::new(s2)));
            }
        }
        let n = cs.changes.len();
        if let Some(notes) = cx.st().artist_notes.get(&old).cloned() {
            let mut merged = cx.st().artist_notes.get(&new).cloned().unwrap_or_default();
            for x in notes {
                if !merged.contains(&x) && merged.len() < juggler_core::notes::SLOTS {
                    merged.push(x);
                }
            }
            cs.push(Change::SetArtistNotes {
                artist: old.clone(),
                notes: Vec::new(),
            });
            cs.push(Change::SetArtistNotes {
                artist: new.clone(),
                notes: merged,
            });
        }
        for p in 1..=juggler_core::policy::POLICIES {
            let rules = &cx.st().policy.set(p).rules;
            if let Some(sep) = rules.special_artist.get(&old).copied() {
                let mut r = rules.clone();
                r.special_artist.remove(&old);
                r.special_artist.entry(new.clone()).or_insert(sep);
                cs.push(Change::SetRuleSettings {
                    policy: p,
                    rules: Box::new(r),
                });
            }
        }
        cx.commit(cs);
        cx.say(format!("Renamed {old} to {new} on {n} songs"));
        self.name = new.clone();
        self.typed = new;
    }
}

impl Screen for ArtistInfo {
    fn section(&self) -> Section {
        Section::ArtistInfo
    }
    fn title(&self) -> String {
        "Artist information".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Type over the name and F2 renames the artist on every song".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Answer(ARTIST_SHOWN, Answer::Text(self.name.clone())),
            Some(Action::Commit) => {
                self.rename(cx);
                Nav::Stay
            }
            Some(a @ (Action::PrevPolicy | Action::NextPolicy)) => {
                self.policy = crate::screens::policy::stepped(cx, self.policy, a);
                Nav::Stay
            }
            Some(Action::ArtistNotes) if self.typed.trim() != self.name => {
                cx.say("F2 saves the new name first");
                Nav::Stay
            }
            Some(Action::ArtistNotes) => crate::screens::notes::for_artist(&self.name),
            Some(Action::Backspace) => {
                self.typed.pop();
                Nav::Stay
            }
            Some(Action::ClearField | Action::Delete) => {
                self.typed.clear();
                Nav::Stay
            }
            Some(Action::Toggle) => {
                self.type_char(' ');
                Nav::Stay
            }
            None => {
                if let Some(c) = k.text.filter(|c| !c.is_control()) {
                    self.type_char(c);
                }
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        // The name and its songs at the top, special artist
        // and notes below, and on the right the special artist separation in the policy shown.
        let st = d.st;
        let a = d.area;
        let split = a.x + a.w - 15;
        for y in a.y..a.y + a.h {
            d.cv.text(split, y, "│", BODY);
        }
        let x = a.x + 3;
        d.cv.text(x, a.y + 1, "Artist", LABEL);
        d.cv.text(x + ARTIST_NAME_MAX + 2, a.y + 1, "Songs", LABEL);
        d.cv.text(
            a.x + 1,
            a.y + 2,
            &fit(&self.typed, ARTIST_NAME_MAX + 2),
            crate::widgets::CURSOR,
        );
        d.cv.text(
            x + ARTIST_NAME_MAX + 2,
            a.y + 2,
            &format!("{:>5}", self.songs(st)),
            BRIGHT,
        );
        let yes = |b: bool| if b { "Yes" } else { "No" };
        let sep = st
            .policy
            .set(self.policy)
            .rules
            .special_artist
            .get(&self.name)
            .copied();
        let special = (1..=juggler_core::policy::POLICIES).any(|p| {
            st.policy
                .set(p)
                .rules
                .special_artist
                .contains_key(&self.name)
        });
        let y = a.y + a.h / 3;
        d.cv.text(x, y, "Special artist", LABEL);
        d.cv.text(x + 5, y + 1, yes(special), BRIGHT);
        d.cv.text(split + 4, y, "Dy Hr Mn", LABEL);
        if let Some(s) = sep {
            let (dy, hr, mn) = (s / 86_400, s % 86_400 / 3600, s % 3600 / 60);
            let cell = |n: u32| {
                if n == 0 {
                    "  ".to_string()
                } else {
                    format!("{n:>2}")
                }
            };
            d.cv.text(
                split + 4,
                y + 1,
                &format!("{} {} {}", cell(dy), cell(hr), cell(mn)),
                BRIGHT,
            );
        }
        let y = a.y + 2 * a.h / 3;
        let notes = st
            .artist_notes
            .get(&self.name)
            .is_some_and(|n| !n.is_empty());
        d.cv.text(x, y, "Artist notes (F10)", LABEL);
        d.cv.text(x + 5, y + 1, yes(notes), BRIGHT);
        let foot = a.y + a.h - 1;
        let station = format!("{}   {}", st.info.call_letters, st.info.slogan);
        d.cv.text_max(a.x + 1, foot, &station, BODY, split - a.x - 2);
        d.cv.text(split + 4, foot, &format!("Policy {}", self.policy), BODY);
    }
}

impl ArtistInfo {
    fn type_char(&mut self, c: char) {
        if self.typed.chars().count() < ARTIST_NAME_MAX {
            self.typed.push(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_patterns() {
        assert!(artist_matches("P C", "Phil Collins"));
        assert!(!artist_matches("P C", "Pet Shop Boys"));
        assert!(artist_matches("=Chic", "Chic"));
        assert!(!artist_matches("=Chic", "Chicago"));
        assert!(title_matches("Love", "Lovely Day"));
        assert!(title_matches("Love *", "Love Shack"));
        assert!(!title_matches("Love *", "Lovely Day"));
        assert!(title_matches("*love*", "Endless Love Song"));
        assert!(title_matches("=Rain", "Rain"));
        assert!(!title_matches("=Rain", "Rain Song"));
        assert!(glob("12*", "1234") && !glob("12*", "3124"));
    }

    #[test]
    fn spread_keeps_order_and_places_new_songs_evenly() {
        let ids: Vec<SongId> = (1..=8)
            .map(|n| SongId::new(&n.to_string()).unwrap())
            .collect();
        let played: BTreeSet<SongId> = ids[..6].iter().copied().collect();
        let out = spread_unplayed(&ids, &played);
        let old: Vec<&SongId> = out.iter().filter(|i| played.contains(i)).collect();
        assert_eq!(
            old,
            ids[..6].iter().collect::<Vec<_>>(),
            "played songs keep their order"
        );
        let pos: Vec<usize> = out
            .iter()
            .enumerate()
            .filter(|(_, i)| !played.contains(i))
            .map(|(p, _)| p)
            .collect();
        assert_eq!(pos, vec![2, 6]);
    }

    #[test]
    fn artist_sorting() {
        assert_eq!(artist_sort_key("Phil Collins"), "collins");
        assert_eq!(artist_sort_key("The Rolling_Stones"), "rolling stones");
    }
}
