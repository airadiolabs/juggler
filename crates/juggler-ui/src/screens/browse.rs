//! Browse and the conditional changer (SPEC section 17).

use juggler_core::browse::{self, Item, LAST_BROWSE, LAST_REQUEST, List, Request};
use juggler_core::changer::{self, Op, changeable};
use juggler_core::{Change, ChangeSet, SongId, StationState};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, JobId, JobUpdate, Nav, Screen};
use crate::screens::library;
use crate::screens::report::{FILE_AS, file_job, file_prompt, filed};
use crate::theme::{Role, Style};
use crate::widgets::{
    BODY, DIM, Field, Form, HEADER, Kind, LABEL, ListState, WARN, dotted, draw_list, fit, panel,
};

pub fn open(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(BrowseRequest::new(None)))
}

const PICK_LIST: u32 = 700;
const PICK_REQUEST: u32 = 701;
const SAVE_REQUEST: u32 = 702;
const SAVE_LIST: u32 = 703;
const REBROWSE: u32 = 704;
const CONFIRM: u32 = 705;
const CHANGER_LIST: u32 = 706;

/// Save a list under a name, the cursor as its bookmark.
pub fn save_list(cx: &mut Ctx, name: &str, songs: &[SongId], bookmark: usize) {
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    cx.commit(ChangeSet::one(Change::PutBrowseList {
        name: name.into(),
        list: Some(List {
            songs: songs.to_vec(),
            bookmark,
        }),
    }));
    cx.say(format!("Saved list \"{name}\""));
}

/// The saved lists, for Alt-G (alphabetical).
pub fn pick_list(cx: &mut Ctx) -> Nav {
    let items: Vec<String> = cx.st().browse_lists.keys().cloned().collect();
    if items.is_empty() {
        cx.say("No saved browse lists");
        return Nav::Stay;
    }
    Nav::Pick {
        title: "Get a browse list".into(),
        items,
        cursor: 0,
        id: PICK_LIST,
    }
}

/// The list picked from [`pick_list`], if this answer is that.
pub fn picked_list(cx: &Ctx, id: u32, a: Answer) -> Option<List> {
    match (id, a) {
        (PICK_LIST, Answer::Picked(i)) => cx.st().browse_lists.values().nth(i).cloned(),
        _ => None,
    }
}

fn song_line(st: &StationState, id: SongId) -> (String, crate::theme::Style) {
    match st.library.get(&id) {
        Some(s) => (
            format!(
                "{:<8}{} {} {:>4} {} {} {}",
                id.to_string(),
                s.category.as_char(),
                s.level,
                s.packet
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "0".into()),
                fit(&s.title, 30),
                fit(&s.artist1, 24),
                s.daypart_grid
                    .and_then(|g| st.daypart_grids.get(&g))
                    .map(|g| g.name.as_str())
                    .unwrap_or("")
            ),
            BODY,
        ),
        None => (
            format!("{:<8}This song has been deleted", id.to_string()),
            DIM,
        ),
    }
}

// ------------------------------------------------------------------ request

#[derive(Debug)]
pub struct BrowseRequest {
    /// (item, match, sort)
    rows: Vec<(Item, String, String)>,
    descending: bool,
    list: ListState,
    /// 0: match, 1: sort
    col: usize,
    /// Re-browse: hand the request back to the list below.
    rebrowse: bool,
    /// Editing report format N's filter: F2 saves it there (SPEC section 27).
    report: Option<u8>,
}

impl BrowseRequest {
    fn new(r: Option<&Request>) -> BrowseRequest {
        let mut b = BrowseRequest {
            rows: Item::ALL
                .iter()
                .map(|i| (*i, String::new(), String::new()))
                .collect(),
            descending: false,
            list: ListState::default(),
            col: 0,
            rebrowse: false,
            report: None,
        };
        if let Some(r) = r {
            b.load(r);
        }
        b
    }

    /// The filter of report format `n`.
    pub(crate) fn for_report(n: u8, r: &Request) -> BrowseRequest {
        let mut b = BrowseRequest::new(Some(r));
        b.report = Some(n);
        b
    }

    fn load(&mut self, r: &Request) {
        for row in &mut self.rows {
            row.1.clear();
            row.2.clear();
        }
        for (item, m, sort) in &r.rows {
            if let Some(row) = self.rows.iter_mut().find(|x| x.0 == *item) {
                row.1 = m.clone();
                row.2 = sort.map(|n| n.to_string()).unwrap_or_default();
            }
        }
        self.descending = r.descending;
    }

    fn request(&self) -> Result<Request, String> {
        let mut rows = Vec::new();
        for (item, m, sort) in &self.rows {
            let sort = match sort.trim() {
                "" => None,
                t => Some(
                    t.parse::<u8>()
                        .ok()
                        .filter(|n| (1..=9).contains(n))
                        .ok_or_else(|| format!("{}: sort is 1–9", item.label()))?,
                ),
            };
            if !m.trim().is_empty() || sort.is_some() {
                rows.push((*item, m.trim().to_string(), sort));
            }
        }
        Ok(Request {
            rows,
            descending: self.descending,
        })
    }

    fn cell(&mut self) -> &mut String {
        let r = &mut self.rows[self.list.cursor];
        if self.col == 0 { &mut r.1 } else { &mut r.2 }
    }
}

impl Screen for BrowseRequest {
    fn section(&self) -> Section {
        Section::BrowseRequest
    }
    fn title(&self) -> String {
        if let Some(n) = self.report {
            format!("Report {n} filter")
        } else if self.rebrowse {
            "Re-browse".into()
        } else {
            "Browse request".into()
        }
    }
    fn status(&self, _: &StationState) -> String {
        if self.report.is_some() {
            return "F2 saves the filter  F6 clear  Ctrl-G get a saved request".into();
        }
        format!(
            "F2 browse  F6 clear  F7 {}  Ctrl-S save  Ctrl-G get  Alt-G list",
            if self.descending {
                "descending"
            } else {
                "ascending"
            }
        )
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        let n = self.rows.len();
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let req = match self.request() {
                    Ok(r) => r,
                    Err(e) => {
                        cx.say(e);
                        return Nav::Stay;
                    }
                };
                if let Err(e) = req.matchers() {
                    cx.say(e);
                    return Nav::Stay;
                }
                if let Some(n) = self.report {
                    let mut f = crate::screens::reports::format_of(cx.st(), n);
                    f.filter = req;
                    if crate::screens::reports::commit_format(cx, n, f) {
                        cx.say("Filter saved");
                        return Nav::Pop;
                    }
                    return Nav::Stay;
                }
                cx.commit(ChangeSet::one(Change::PutBrowseRequest {
                    name: LAST_REQUEST.into(),
                    request: Some(req.clone()),
                }));
                if self.rebrowse {
                    return Nav::Answer(REBROWSE, Answer::Text(req.encode()));
                }
                let songs = browse::run(cx.st(), &req, None).unwrap_or_default();
                if songs.is_empty() {
                    cx.say("No songs match");
                    return Nav::Stay;
                }
                save_last(cx, &songs);
                Nav::Push(Box::new(BrowseList::new("Custom browse", songs)))
            }
            Some(Action::ClearRequest) => {
                self.load(&Request::default());
                Nav::Stay
            }
            Some(Action::SortOrder) => {
                self.descending = !self.descending;
                Nav::Stay
            }
            Some(Action::SaveRequest) => Nav::Prompt {
                label: "Save this request as (a saved name is overwritten)".into(),
                value: String::new(),
                max: 40,
                id: SAVE_REQUEST,
            },
            Some(Action::GetRequest) => {
                let items: Vec<String> = cx.st().browse_requests.keys().cloned().collect();
                if items.is_empty() {
                    cx.say("No saved requests");
                    return Nav::Stay;
                }
                Nav::Pick {
                    title: "Get a browse request".into(),
                    items,
                    cursor: 0,
                    id: PICK_REQUEST,
                }
            }
            Some(Action::GetList) if !self.rebrowse && self.report.is_none() => pick_list(cx),
            Some(Action::NextField) | Some(Action::Right) if self.col == 0 => {
                self.col = 1;
                Nav::Stay
            }
            Some(Action::NextField) => {
                self.col = 0;
                self.list.act(Action::Down, n);
                Nav::Stay
            }
            Some(Action::PrevField) | Some(Action::Left) => {
                self.col = 0;
                Nav::Stay
            }
            Some(Action::Backspace) => {
                self.cell().pop();
                Nav::Stay
            }
            Some(Action::ClearField) | Some(Action::Delete) => {
                self.cell().clear();
                Nav::Stay
            }
            Some(a) => {
                self.list.act(a, n);
                Nav::Stay
            }
            None => {
                if let Some(c) = k.text.filter(|c| !c.is_control()) {
                    let max = if self.col == 0 { 60 } else { 1 };
                    let cell = self.cell();
                    if cell.chars().count() < max {
                        cell.push(c);
                    }
                }
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        match (id, a) {
            (SAVE_REQUEST, Answer::Text(name)) if !name.trim().is_empty() => {
                match self.request() {
                    Ok(r) => {
                        cx.commit(ChangeSet::one(Change::PutBrowseRequest {
                            name: name.trim().into(),
                            request: Some(r),
                        }));
                        cx.say(format!("Saved request \"{}\"", name.trim()));
                    }
                    Err(e) => cx.say(e),
                }
                Nav::Stay
            }
            (PICK_REQUEST, Answer::Picked(i)) => {
                if let Some(r) = cx.st().browse_requests.values().nth(i).cloned() {
                    self.load(&r);
                }
                Nav::Stay
            }
            (id, a) => match picked_list(cx, id, a) {
                Some(l) => {
                    let name = cx
                        .st()
                        .browse_lists
                        .iter()
                        .find(|(_, v)| **v == l)
                        .map(|(k, _)| k.clone())
                        .unwrap_or_default();
                    let mut bl = BrowseList::new(&name, l.songs);
                    bl.list = ListState::at(l.bookmark);
                    Nav::Push(Box::new(bl))
                }
                None => Nav::Stay,
            },
        }
    }
    fn draw(&self, d: &mut Draw) {
        let a = d.area;
        // Three columns on grey, ruled apart: the item with a dotted leader, the match, and
        // the sort digit. The row being edited is blue.
        let iw = 20;
        let mw = a.w.saturating_sub(iw + 7).clamp(10, 61);
        let sx = iw + 1 + mw + 1;
        let sw = a.w.saturating_sub(sx);
        let grey = Style::new(Role::PanelBg, Role::CursorBg);
        let head = Style::new(Role::TitleBg, Role::CursorBg);
        let rule = Style::new(Role::White, Role::CursorBg);
        d.cv.fill(a.x, a.y, a.w, a.h, grey);
        d.cv.text(a.x + 1, a.y, "ITEM", head);
        d.cv.text_max(
            a.x + iw + 1,
            a.y,
            "MATCH  * any  \\ not  ; or  + and  ~ through  > <  ^ top",
            head,
            mw,
        );
        d.cv.text_max(
            a.x + sx,
            a.y,
            if self.descending {
                "SORT desc"
            } else {
                "SORT asc"
            },
            head,
            sw,
        );
        for y in a.y..a.y + a.h {
            d.cv.put(a.x + iw, y, '│', rule);
            d.cv.put(a.x + iw + 1 + mw, y, '│', rule);
        }
        let address =
            juggler_core::report::get_setting(d.st, juggler_core::report::setting::ADDRESS_LABEL);
        let rows = a.h.saturating_sub(1);
        for (line, i) in self.list.visible(self.rows.len(), rows).enumerate() {
            let y = a.y + 1 + line;
            let (item, m, srt) = &self.rows[i];
            let label = if *item == Item::Address {
                address
            } else {
                item.label()
            };
            let t = fit(&dotted(label, iw), iw);
            let on = i == self.list.cursor;
            let (ls, vs) = if on {
                (
                    Style::new(Role::Bright, Role::PanelBg),
                    Style::new(Role::White, Role::PanelBg),
                )
            } else {
                (grey, Style::new(Role::ListBg, Role::CursorBg))
            };
            d.cv.text(a.x, y, &t, ls);
            if on {
                // The cell being edited: the end of a long match shows.
                let shown: String = m
                    .chars()
                    .rev()
                    .take(mw - 1)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                d.cv.text(a.x + iw + 1, y, &fit(&shown, mw), vs);
                d.cv.text(a.x + sx, y, &fit(srt, sw), vs);
                let (x, len) = if self.col == 0 {
                    (a.x + iw + 1, shown.chars().count())
                } else {
                    (a.x + sx, srt.chars().count())
                };
                d.cv.put(x + len, y, ' ', Style::new(Role::ListBg, Role::White));
            } else {
                d.cv.text_max(a.x + iw + 1, y, m, vs, mw);
                d.cv.text_max(a.x + sx, y, srt, vs, sw);
            }
        }
    }
}

fn save_last(cx: &mut Ctx, songs: &[SongId]) {
    cx.commit(ChangeSet::one(Change::PutBrowseList {
        name: LAST_BROWSE.into(),
        list: Some(List {
            songs: songs.to_vec(),
            bookmark: 0,
        }),
    }));
}

// ------------------------------------------------------------------ list

#[derive(Debug)]
pub struct BrowseList {
    name: String,
    songs: Vec<SongId>,
    list: ListState,
    carrying: bool,
    /// First and (once marked) last row of a block.
    block: Option<(usize, Option<usize>)>,
    job: Option<JobId>,
}

impl BrowseList {
    fn new(name: &str, songs: Vec<SongId>) -> BrowseList {
        BrowseList {
            name: name.into(),
            songs,
            list: ListState::default(),
            carrying: false,
            block: None,
            job: None,
        }
    }

    fn block_range(&self) -> Option<(usize, usize)> {
        match self.block {
            Some((a, Some(b))) => Some((a.min(b), a.max(b))),
            _ => None,
        }
    }
}

impl Screen for BrowseList {
    fn section(&self) -> Section {
        Section::BrowseList
    }
    fn title(&self) -> String {
        format!("Browse list: {}", self.name)
    }
    fn status(&self, _: &StationState) -> String {
        let mut s = format!("{} matches", self.list.counter(self.songs.len()));
        if self.carrying {
            s.push_str("   carrying: arrows move it, Enter drops");
        }
        match self.block {
            Some((_, None)) => s.push_str("   Alt-B on the last song of the block"),
            Some(_) => s.push_str("   block: Delete removes, Alt-B elsewhere moves it"),
            None => {}
        }
        s
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let n = self.songs.len();
        let Some(a) = a else { return Nav::Stay };
        match a {
            Action::Back => Nav::Pop,
            Action::Open => {
                if self.carrying {
                    self.carrying = false;
                    return Nav::Stay;
                }
                if n == 0 {
                    return Nav::Stay;
                }
                Nav::Push(library::card(cx.st(), self.songs.clone(), self.list.cursor))
            }
            Action::ReBrowse => {
                let mut r = BrowseRequest::new(cx.st().browse_requests.get(LAST_REQUEST));
                r.rebrowse = true;
                Nav::Push(Box::new(r))
            }
            Action::Delete => {
                if let Some((a, b)) = self.block_range() {
                    self.songs.drain(a..=b);
                    self.block = None;
                } else if n > 0 {
                    self.songs.remove(self.list.cursor);
                }
                self.list.clamp(self.songs.len());
                Nav::Stay
            }
            Action::Carry if n > 0 => {
                self.carrying = !self.carrying;
                Nav::Stay
            }
            Action::MarkBlock if n > 0 => {
                let c = self.list.cursor;
                match (self.block, self.block_range()) {
                    (None, _) => self.block = Some((c, None)),
                    (Some((s, None)), _) => self.block = Some((s, Some(c))),
                    (_, Some((a, b))) => {
                        if c < a || c > b {
                            // Move the block so its first song lands at the cursor.
                            let moved: Vec<SongId> = self.songs.drain(a..=b).collect();
                            let at = if c > b { c - moved.len() + 1 } else { c };
                            let at = at.min(self.songs.len());
                            for (i, id) in moved.into_iter().enumerate() {
                                self.songs.insert(at + i, id);
                            }
                            self.list = ListState::at(at);
                        }
                        self.block = None;
                    }
                    _ => {}
                }
                Nav::Stay
            }
            Action::ClearBlock => {
                self.block = None;
                Nav::Stay
            }
            Action::GetList => pick_list(cx),
            Action::SaveList => Nav::Prompt {
                label: "Save this list as".into(),
                value: if self.name == "Custom browse" {
                    String::new()
                } else {
                    self.name.clone()
                },
                max: 40,
                id: SAVE_LIST,
            },
            Action::Export => file_prompt(&format!("browse {}", self.name), cx.env.today),
            Action::Changer if n > 0 => Nav::Push(Box::new(ChangerMenu {
                name: self.name.clone(),
                songs: self.songs.clone(),
            })),
            a => {
                let before = self.list.cursor;
                self.list.act(a, n);
                if self.carrying && self.list.cursor != before {
                    let id = self.songs.remove(before);
                    self.songs.insert(self.list.cursor, id);
                }
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        match (id, a) {
            (SAVE_LIST, Answer::Text(name)) => {
                save_list(cx, &name, &self.songs, self.list.cursor);
                if !name.trim().is_empty() {
                    self.name = name.trim().into();
                }
            }
            (FILE_AS, Answer::Text(path)) => {
                let lines = juggler_core::reports::browse_list(cx.st(), &self.name, &self.songs);
                self.job = Some(file_job(cx, path, lines));
            }
            (REBROWSE, Answer::Text(t)) => {
                if let Ok(req) = Request::parse(&t) {
                    match browse::run(cx.st(), &req, Some(&self.songs)) {
                        Ok(songs) => {
                            self.songs = songs;
                            self.list = ListState::default();
                            self.block = None;
                            save_last(cx, &self.songs);
                            cx.say(format!("{} songs", self.songs.len()));
                        }
                        Err(e) => cx.say(e),
                    }
                }
            }
            (id, a) => {
                if let Some(l) = picked_list(cx, id, a) {
                    self.songs.extend(l.songs);
                }
            }
        }
        Nav::Stay
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        filed(cx, &mut self.job, id, u);
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let st = d.st;
        let block = self.block_range().or(self.block.map(|(a, _)| (a, a)));
        draw_list(
            &mut d.cv,
            d.area,
            &format!(
                "{:<8}C L Pack {:<30} {:<24} Dayparting",
                "ID", "Title", "Artist"
            ),
            &self.list,
            self.songs.len(),
            &|i| {
                let (t, s) = song_line(st, self.songs[i]);
                let marked = block.is_some_and(|(a, b)| i >= a && i <= b);
                (t, if marked { WARN } else { s })
            },
        );
    }
}

// ------------------------------------------------------------------ conditional changer

#[derive(Debug)]
pub struct ChangerMenu {
    name: String,
    songs: Vec<SongId>,
}

impl Screen for ChangerMenu {
    fn section(&self) -> Section {
        Section::ChangerMenu
    }
    fn title(&self) -> String {
        "Conditional changer".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let Some(a) = a else { return Nav::Stay };
        if a == Action::Back {
            return Nav::Pop;
        }
        match a.option_number() {
            Some(1) => Nav::Push(Box::new(ChangerForm::new(Stage::Add, self.songs.clone()))),
            Some(2) => Nav::Push(Box::new(ChangerForm::new(
                Stage::Delete,
                self.songs.clone(),
            ))),
            Some(3) => Nav::Push(Box::new(ChangerForm::new(
                Stage::ReplaceWhat,
                self.songs.clone(),
            ))),
            Some(4) => {
                let items: Vec<String> = cx.st().browse_lists.keys().cloned().collect();
                if items.is_empty() {
                    cx.say("No saved browse lists");
                    return Nav::Stay;
                }
                Nav::Pick {
                    title: "List to be changed".into(),
                    items,
                    cursor: 0,
                    id: CHANGER_LIST,
                }
            }
            _ => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let (CHANGER_LIST, Answer::Picked(i)) = (id, a)
            && let Some((name, l)) = cx.st().browse_lists.iter().nth(i)
        {
            self.name = name.clone();
            self.songs = l.songs.clone();
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        // The choices down the left, what each does on the
        // right, and the list that will be changed under it.
        let a = d.area;
        let lw = 24;
        for y in a.y..a.y + a.h - 2 {
            d.cv.put(a.x + lw, y, '│', BODY);
        }
        d.cv.text(a.x, a.y + a.h - 2, &"─".repeat(a.w), BODY);
        d.cv.put(a.x + lw, a.y + a.h - 2, '┴', BODY);
        for (i, o) in ["1. Add", "2. Delete", "3. Replace", "4. Get saved list"]
            .iter()
            .enumerate()
        {
            d.cv.text(a.x + 3, a.y + 7 + 2 * i, o, LABEL);
        }
        d.cv.text(a.x + 1, a.y + 16, "Esc - Return to browse", BODY);
        let help = [
            "Every song on the list at the foot of the screen",
            "is changed. To change another saved list, 4.",
            "",
            "1. Add: put something into a field. A field that",
            "   holds one value (mood) takes the new one; a",
            "   field that holds several (sound codes) gains it.",
            "",
            "2. Delete: take one value out of a field (mood 3),",
            "   or everything in it (*); or the play history.",
            "",
            "3. Replace: one value for another, a delete and",
            "   then an add.",
            "",
            "4. Get saved list: change a list saved in browse.",
        ];
        for (k, l) in help.iter().enumerate() {
            d.cv.text_max(a.x + lw + 2, a.y + 1 + k, l, BODY, a.w - lw - 3);
        }
        let list = format!(
            "List to be changed: {} ({} songs)",
            self.name,
            self.songs.len()
        );
        d.cv.text_max(a.x + lw + 2, a.y + a.h - 1, &list, LABEL, a.w - lw - 3);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Stage {
    Add,
    Delete,
    ReplaceWhat,
    /// The *what* values, field by field.
    ReplaceWith(Vec<(Item, String)>),
}

fn changer_items() -> Vec<Item> {
    Item::ALL
        .iter()
        .copied()
        .filter(|i| changeable(*i))
        .collect()
}

#[derive(Debug)]
pub struct ChangerForm {
    stage: Stage,
    items: Vec<Item>,
    form: Form,
    songs: Vec<SongId>,
}

impl ChangerForm {
    fn new(stage: Stage, songs: Vec<SongId>) -> ChangerForm {
        let items = changer_items();
        let mut fields: Vec<Field> = items
            .iter()
            .map(|i| Field::new(i.label(), Kind::Text(24), ""))
            .collect();
        if stage == Stage::Delete {
            fields.push(Field::new(
                "Delete play history",
                Kind::Toggle(vec!["no", "yes"]),
                "no",
            ));
        }
        ChangerForm {
            stage,
            items,
            form: Form::new(fields),
            songs,
        }
    }

    fn filled(&self) -> Vec<(Item, String)> {
        self.items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                let v = self.form.get(i);
                (!v.trim().is_empty()).then(|| (*item, v.trim().to_string()))
            })
            .collect()
    }

    fn op(&self) -> Result<Op, String> {
        let f = self.filled();
        Ok(match &self.stage {
            Stage::Add => Op::Add(f),
            Stage::Delete => Op::Delete {
                fields: f,
                history: self.form.get(self.items.len()) == "yes",
            },
            Stage::ReplaceWhat => return Err("not yet".into()),
            Stage::ReplaceWith(what) => {
                let mut v = Vec::new();
                for (item, w) in what {
                    let with = f
                        .iter()
                        .find(|(i, _)| i == item)
                        .map(|(_, x)| x.clone())
                        .ok_or_else(|| {
                            format!("{}: fill it on both the what and with forms", item.label())
                        })?;
                    v.push((*item, w.clone(), with));
                }
                if let Some((i, _)) = f.iter().find(|(i, _)| !what.iter().any(|(w, _)| w == i)) {
                    return Err(format!(
                        "{}: fill it on both the what and with forms",
                        i.label()
                    ));
                }
                Op::Replace(v)
            }
        })
    }
}

impl Screen for ChangerForm {
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        match self.stage {
            Stage::Add => "Add what".into(),
            Stage::Delete => "Delete what".into(),
            Stage::ReplaceWhat => "Replace what".into(),
            Stage::ReplaceWith(_) => "Replace with".into(),
        }
    }
    fn status(&self, _: &StationState) -> String {
        match self.stage {
            Stage::ReplaceWhat => "Fill the values to replace (* any), then F2".into(),
            Stage::Delete => "A value deletes only that value; * deletes any".into(),
            _ => format!("F2 changes the {} songs on the list", self.songs.len()),
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                if self.stage == Stage::ReplaceWhat {
                    let what = self.filled();
                    if what.is_empty() {
                        cx.say("Fill at least one field");
                        return Nav::Stay;
                    }
                    let mut next = ChangerForm::new(Stage::ReplaceWith(what), self.songs.clone());
                    next.form.focus_on(self.form.focus);
                    return Nav::Replace(Box::new(next));
                }
                match self.op().and_then(|op| {
                    changer::change(cx.st(), &self.songs, &op, cx.env.today).map(|r| (op, r))
                }) {
                    Ok((_, (_, 0))) => {
                        cx.say("No song on the list would change");
                        Nav::Stay
                    }
                    Ok((_, (_, n))) => Nav::Confirm {
                        text: format!(
                            "Change {n} of the {} songs on the list?\nThere is no undo.",
                            self.songs.len()
                        ),
                        id: CONFIRM,
                    },
                    Err(e) => {
                        cx.say(e);
                        Nav::Stay
                    }
                }
            }
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if (id, a) != (CONFIRM, Answer::Yes) {
            return Nav::Stay;
        }
        match self
            .op()
            .and_then(|op| changer::change(cx.st(), &self.songs, &op, cx.env.today))
        {
            Ok((cs, n)) => {
                cx.commit(cs);
                cx.say(format!("Changed {n} of {} songs", self.songs.len()));
                Nav::Pop
            }
            Err(e) => {
                cx.say(e);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let a = d.area;
        let rows = a.h.saturating_sub(3).max(1);
        panel(&mut d.cv, a, &self.title());
        let cols = self.form.fields.len().div_ceil(rows);
        let col_w = (a.w.saturating_sub(4) / cols.max(1)).max(30);
        self.form
            .draw_columns(&mut d.cv, a.x + 2, a.y + 1, 20, rows, col_w);
        if let Stage::ReplaceWith(what) = &self.stage {
            let s: Vec<String> = what
                .iter()
                .map(|(i, v)| format!("{} {v}", i.label()))
                .collect();
            d.cv.text_max(
                a.x + 2,
                a.y + a.h - 2,
                &format!("Replacing: {}", s.join(", ")),
                HEADER,
                a.w - 4,
            );
        }
    }
}
