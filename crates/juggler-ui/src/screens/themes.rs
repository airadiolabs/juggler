//! Themes, the twofer/theme settings and rolling themes (SPEC section 20,
//! 172–176, 303–305, 425–427).

use juggler_core::themes::{self, NAME_MAX, PER_SONG, ROLLING_MAX, Scheduler, SpecialSet, Theme};
use juggler_core::{CatCode, Change, ChangeSet, LevelKey, SongId, StationState};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, JobId, JobUpdate, Nav, Rect, Screen};
use crate::screens::centered;
use crate::screens::report::{FILE_AS, file_job, file_prompt, filed};
use crate::widgets::{
    BODY, Field, Form, Grid, Kind, ListState, PANEL, dialog, draw_list, fit, panel,
};

/// Every theme, alphabetical.
pub fn alphabetical(st: &StationState) -> Vec<&Theme> {
    let mut v: Vec<&Theme> = st.themes.values().collect();
    v.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    v
}

fn count(st: &StationState, id: u16) -> usize {
    st.library
        .values()
        .filter(|s| s.themes.contains(&id))
        .count()
}

/// A pick list of every theme, for adding one somewhere.
pub fn pick_theme(st: &StationState, title: &str, id: u32) -> Nav {
    let items: Vec<String> = alphabetical(st)
        .iter()
        .map(|t| format!("{:>3} {}", t.id, t.name))
        .collect();
    if items.is_empty() {
        return Nav::Stay;
    }
    Nav::Pick {
        title: title.into(),
        items,
        cursor: 0,
        id,
    }
}

/// The theme picked from [`pick_theme`].
pub fn picked_theme(st: &StationState, i: usize) -> Option<u16> {
    alphabetical(st).get(i).map(|t| t.id)
}

// ------------------------------------------------------------------ theme management

pub fn manage(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(Themes {
        list: ListState::default(),
        report: None,
        job: None,
    }))
}

#[derive(Debug)]
pub struct Themes {
    list: ListState,
    report: Option<usize>,
    job: Option<JobId>,
}

const NEW: u32 = 500;
const RENAME: u32 = 501;
const DELETE: u32 = 502;
const FIND_NAME: u32 = 503;
const FIND_NUMBER: u32 = 504;
const REPORTS: u32 = 505;

impl Screen for Themes {
    fn section(&self) -> Section {
        Section::Themes
    }
    fn title(&self) -> String {
        "Theme management".into()
    }
    fn status(&self, st: &StationState) -> String {
        format!(
            "{} themes   Ins adds, Enter renames, Del deletes, F3 / F4 find, F9 reports",
            st.themes.len()
        )
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let all = alphabetical(cx.st());
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Insert) => Nav::Prompt {
                label: "New theme".into(),
                value: String::new(),
                max: NAME_MAX,
                id: NEW,
            },
            Some(Action::Open) if !all.is_empty() => Nav::Prompt {
                label: format!("Rename theme {}", all[self.list.cursor].id),
                value: all[self.list.cursor].name.clone(),
                max: NAME_MAX,
                id: RENAME,
            },
            Some(Action::Delete) if !all.is_empty() => {
                let t = all[self.list.cursor];
                Nav::Confirm {
                    text: format!(
                        "Delete theme {} {}? It comes off {} songs.",
                        t.id,
                        t.name,
                        count(cx.st(), t.id)
                    ),
                    id: DELETE,
                }
            }
            Some(Action::FindName) => Nav::Prompt {
                label: "Find a theme by name".into(),
                value: String::new(),
                max: NAME_MAX,
                id: FIND_NAME,
            },
            Some(Action::FindNumber) => Nav::Prompt {
                label: "Find a theme by number".into(),
                value: String::new(),
                max: 3,
                id: FIND_NUMBER,
            },
            Some(Action::Export) => Nav::Pick {
                title: "Theme reports".into(),
                items: vec![
                    "Songs for each theme".into(),
                    "Themes for each song".into(),
                    "Directory of themes".into(),
                ],
                cursor: 0,
                id: REPORTS,
            },
            Some(a) => {
                self.list.act(a, all.len());
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        let all: Vec<Theme> = alphabetical(cx.st()).into_iter().cloned().collect();
        match (id, a) {
            (NEW, Answer::Text(name)) if !name.trim().is_empty() => {
                match themes::next_id(cx.st()) {
                    Some(n) => {
                        cx.commit(ChangeSet::one(Change::PutTheme(Theme {
                            id: n,
                            name: name.trim().into(),
                        })));
                        cx.say(format!("Theme {n} added"));
                        if let Some(i) = alphabetical(cx.st()).iter().position(|t| t.id == n) {
                            self.list = ListState::at(i);
                        }
                    }
                    None => cx.say("All 999 theme numbers are in use"),
                }
            }
            (RENAME, Answer::Text(name)) if !name.trim().is_empty() => {
                if let Some(t) = all.get(self.list.cursor) {
                    cx.commit(ChangeSet::one(Change::PutTheme(Theme {
                        id: t.id,
                        name: name.trim().into(),
                    })));
                }
            }
            (DELETE, Answer::Yes) => {
                if let Some(t) = all.get(self.list.cursor) {
                    let cs = themes::delete(cx.st(), t.id);
                    cx.commit(cs);
                    cx.say(format!("Theme {} deleted", t.id));
                    let n = cx.st().themes.len();
                    self.list.clamp(n);
                }
            }
            (FIND_NAME, Answer::Text(q)) => {
                let q = q.trim().to_lowercase();
                match all
                    .iter()
                    .position(|t| t.name.to_lowercase().starts_with(&q))
                {
                    Some(i) => self.list = ListState::at(i),
                    None => cx.say("No theme matches"),
                }
            }
            (FIND_NUMBER, Answer::Text(q)) => {
                match q
                    .trim()
                    .parse::<u16>()
                    .ok()
                    .and_then(|n| all.iter().position(|t| t.id == n))
                {
                    Some(i) => self.list = ListState::at(i),
                    None => cx.say("No theme with that number"),
                }
            }
            (REPORTS, Answer::Picked(i)) => {
                self.report = Some(i);
                return file_prompt("themes", cx.env.today);
            }
            (FILE_AS, Answer::Text(path)) => {
                if let Some(i) = self.report.take() {
                    let lines = juggler_core::reports::theme_reports(cx.st(), i);
                    self.job = Some(file_job(cx, path, lines));
                }
            }
            _ => {}
        }
        Nav::Stay
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        filed(cx, &mut self.job, id, u);
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        // The screen's keys on the left, the themes by
        // name on the right with their numbers and how many songs carry each.
        let st = d.st;
        let all = alphabetical(st);
        let a = d.area;
        let lw = 30;
        for y in a.y..a.y + a.h {
            d.cv.put(a.x + lw, y, '│', BODY);
        }
        crate::screens::draw_keys(d, self.section(), a.x + 2, a.y + 6, lw - 3, a.y + a.h);
        let list = crate::screen::Rect {
            x: a.x + lw + 1,
            w: a.w - lw - 1,
            ..a
        };
        draw_list(
            &mut d.cv,
            list,
            " Theme name               Number Count",
            &self.list,
            all.len(),
            &|i| {
                let t = all[i];
                (
                    format!(" {} {:>6} {:>5}", fit(&t.name, 24), t.id, count(st, t.id)),
                    BODY,
                )
            },
        );
        if all.is_empty() {
            d.cv.text(
                list.x + 2,
                list.y + 2,
                "No themes yet: Ins adds one.",
                crate::widgets::DIM,
            );
        }
    }
}

// ------------------------------------------------------------------ a song's themes

pub fn for_song(id: SongId) -> Nav {
    Nav::Push(Box::new(SongThemes {
        song: id,
        list: ListState::default(),
    }))
}

#[derive(Debug)]
pub struct SongThemes {
    song: SongId,
    list: ListState,
}

const ADD: u32 = 510;

impl SongThemes {
    fn set(&self, cx: &mut Ctx, themes: Vec<u16>) {
        if let Some(s) = cx.st().library.get(&self.song) {
            let mut s = s.clone();
            s.themes = themes;
            cx.commit(ChangeSet::one(Change::PutSong(Box::new(s))));
        }
    }
}

impl Screen for SongThemes {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::NotesWindow
    }
    fn title(&self) -> String {
        format!("Themes of song {}", self.song)
    }
    fn status(&self, _: &StationState) -> String {
        "Ins adds a theme, Del takes one off; themes are made under Library → Notes and themes"
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let mine = cx
            .st()
            .library
            .get(&self.song)
            .map(|s| s.themes.clone())
            .unwrap_or_default();
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Insert) | Some(Action::PickList) | Some(Action::Open) => {
                if mine.len() >= PER_SONG {
                    cx.say("32 themes at most");
                    return Nav::Stay;
                }
                if cx.st().themes.is_empty() {
                    cx.say("No themes yet");
                    return Nav::Stay;
                }
                pick_theme(cx.st(), "Add a theme", ADD)
            }
            Some(Action::Delete) if self.list.cursor < mine.len() => {
                let mut v = mine;
                v.remove(self.list.cursor);
                self.set(cx, v);
                let n = self.list.cursor;
                self.list.clamp(n);
                Nav::Stay
            }
            Some(a) => {
                self.list.act(a, mine.len());
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let (ADD, Answer::Picked(i)) = (id, a)
            && let Some(t) = picked_theme(cx.st(), i)
        {
            let mut v = cx
                .st()
                .library
                .get(&self.song)
                .map(|s| s.themes.clone())
                .unwrap_or_default();
            if !v.contains(&t) {
                v.push(t);
                self.set(cx, v);
            }
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let st = d.st;
        let mine = st
            .library
            .get(&self.song)
            .map(|s| s.themes.clone())
            .unwrap_or_default();
        let r = centered(d.area, 50, 18);
        dialog(&mut d.cv, r, None);
        draw_list(
            &mut d.cv,
            Rect {
                x: r.x + 1,
                y: r.y + 1,
                w: r.w - 2,
                h: r.h - 2,
            },
            "  No. Theme",
            &self.list,
            mine.len(),
            &|i| {
                let name = st
                    .themes
                    .get(&mine[i])
                    .map(|t| t.name.as_str())
                    .unwrap_or("?");
                (format!("{:>5} {name}", mine[i]), BODY)
            },
        );
    }
}

// ------------------------------------------------------------------ twofer/theme settings

const SCHEDULERS: [Scheduler; 3] = Scheduler::ALL;

pub fn settings(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(SpecialScreen::new(Some(cx.st()), 1)))
}

#[derive(Debug)]
pub struct SpecialScreen {
    policy: u8,
    cats: Vec<CatCode>,
    grid: Grid,
    /// The list and rules categories being edited, per scheduler.
    sets: [SpecialSet; 3],
}

impl SpecialScreen {
    fn new(st: Option<&StationState>, policy: u8) -> SpecialScreen {
        SpecialScreen {
            policy,
            cats: Vec::new(),
            grid: Grid::new(Vec::new(), Vec::new(), 1),
            sets: Default::default(),
        }
        .loaded(st)
    }

    fn loaded(mut self, st: Option<&StationState>) -> SpecialScreen {
        let Some(st) = st else { return self };
        self.cats = st.policy.categories.keys().copied().collect();
        let mut grid = Grid::new(
            self.cats
                .iter()
                .map(|c| format!("{c} {}", st.policy.categories[c].name))
                .collect(),
            [
                "Th1", "Th2", "Th3", "Tw1", "Tw2", "Tw3", "Ti1", "Ti2", "Ti3",
            ]
            .map(String::from)
            .to_vec(),
            1,
        );
        grid.upper = true;
        let special = &st.policy.set(self.policy).special;
        for (r, c) in self.cats.iter().enumerate() {
            for (k, which) in SCHEDULERS.iter().enumerate() {
                for l in 1..=3u8 {
                    grid.cells[r][k * 3 + l as usize - 1] = special
                        .get(*which)
                        .groups
                        .get(&LevelKey::new(*c, l))
                        .map(|g| g.to_string())
                        .unwrap_or_else(|| "N".into());
                }
            }
        }
        self.grid = grid;
        self.sets = [
            special.theme.clone(),
            special.twofer.clone(),
            special.timing.clone(),
        ];
        self
    }

    fn read(&self) -> [SpecialSet; 3] {
        let mut out = self.sets.clone();
        for (k, set) in out.iter_mut().enumerate() {
            set.groups.clear();
            for (r, c) in self.cats.iter().enumerate() {
                for l in 1..=3u8 {
                    if let Ok(g) = self.grid.cells[r][k * 3 + l as usize - 1].parse::<u8>()
                        && (1..=9).contains(&g)
                    {
                        set.groups.insert(LevelKey::new(*c, l), g);
                    }
                }
            }
        }
        out
    }
}

impl Screen for SpecialScreen {
    fn section(&self) -> Section {
        Section::SpecialGrid
    }
    fn title(&self) -> String {
        format!("Twofer/theme/timing, policy {}", self.policy)
    }
    fn status(&self, _: &StationState) -> String {
        "Th themes, Tw twofers, Ti timing; 1–9 group, N not used. F5 list and rules, F3/F4 policy"
            .into()
    }
    fn answer(&mut self, cx: &mut Ctx, _: u32, _: Answer) -> Nav {
        // The settings form saved the list and rules categories; the grid's edits stay.
        let special = &cx.st().policy.set(self.policy).special;
        for (k, which) in SCHEDULERS.iter().enumerate() {
            self.sets[k].list_from = special.get(*which).list_from;
            self.sets[k].rules_from = special.get(*which).rules_from;
        }
        Nav::Stay
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut cs = ChangeSet::default();
                for (which, set) in SCHEDULERS.into_iter().zip(self.read()) {
                    if *cx.st().policy.set(self.policy).special.get(which) != set {
                        cs.push(Change::SetSpecial {
                            policy: self.policy,
                            which,
                            set: Box::new(set),
                        });
                    }
                }
                cx.commit(cs);
                cx.say("Saved");
                Nav::Stay
            }
            Some(a @ (Action::PrevPolicy | Action::NextPolicy)) => {
                let p = if a == Action::NextPolicy {
                    self.policy % 9 + 1
                } else {
                    (self.policy + 7) % 9 + 1
                };
                *self = SpecialScreen::new(Some(cx.st()), p);
                Nav::Stay
            }
            Some(Action::PickList) => {
                self.sets = self.read();
                let which = (self.grid.c / 3).min(SCHEDULERS.len() - 1);
                Nav::Push(Box::new(SpecialForm::new(
                    self.policy,
                    which,
                    &self.sets[which],
                )))
            }
            None if k.text.is_some_and(|c| {
                !(c.is_ascii_digit() && c != '0') && !c.eq_ignore_ascii_case(&'n')
            }) =>
            {
                Nav::Stay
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
            w: 74.min(a.w - 2),
            h: (self.cats.len() + 8).min(a.h - 2),
        };
        panel(&mut d.cv, r, &self.title());
        self.grid
            .draw(&mut d.cv, r.x + 2, r.y + 1, 22, 5, &|_, _| PANEL);
        let line = |s: &SpecialSet| {
            format!(
                "list from {}, rules from {}",
                s.list_from
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "(none)".into()),
                s.rules_from
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "*".into())
            )
        };
        let y = r.y + self.cats.len() + 3;
        if y + 1 < a.y + a.h {
            d.cv.text_max(
                r.x + 2,
                y,
                &format!("Themes:  {}", line(&self.sets[0])),
                PANEL,
                r.w - 4,
            );
            d.cv.text_max(
                r.x + 2,
                y + 1,
                &format!("Twofers: {}", line(&self.sets[1])),
                PANEL,
                r.w - 4,
            );
        }
        if y + 2 < a.y + a.h {
            d.cv.text_max(
                r.x + 2,
                y + 2,
                &format!("Timing:  {}", line(&self.sets[2])),
                PANEL,
                r.w - 4,
            );
        }
    }
}

/// Which categories' list and rule settings a special scheduler uses.
#[derive(Debug)]
pub struct SpecialForm {
    policy: u8,
    which: usize,
    set: SpecialSet,
    form: Form,
}

impl SpecialForm {
    fn new(policy: u8, which: usize, set: &SpecialSet) -> SpecialForm {
        SpecialForm {
            policy,
            which,
            set: set.clone(),
            form: Form::new(vec![
                Field::new(
                    "Get priority list from category",
                    Kind::Upper(1),
                    &set.list_from.map(|c| c.to_string()).unwrap_or_default(),
                ),
                Field::new(
                    "Get rule settings from category (* each song's)",
                    Kind::Upper(1),
                    &set.rules_from
                        .map(|c| c.to_string())
                        .unwrap_or_else(|| "*".into()),
                ),
            ]),
        }
    }
}

impl Screen for SpecialForm {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        match self.which {
            0 => "Themes".into(),
            1 => "Twofers".into(),
            _ => "Timing".into(),
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let cat = |v: String| -> Result<Option<CatCode>, String> {
                    match v.trim() {
                        "" | "*" => Ok(None),
                        c => {
                            let c = CatCode::parse(c)?;
                            if cx.st().policy.categories.contains_key(&c) {
                                Ok(Some(c))
                            } else {
                                Err(format!("No category {c}"))
                            }
                        }
                    }
                };
                match (cat(self.form.get(0)), cat(self.form.get(1))) {
                    (Ok(l), Ok(r)) => {
                        let mut set = self.set.clone();
                        set.list_from = l;
                        set.rules_from = r;
                        let which = SCHEDULERS[self.which];
                        // The grid's groups as saved, with these two settings.
                        let mut saved = cx.st().policy.set(self.policy).special.get(which).clone();
                        saved.list_from = set.list_from;
                        saved.rules_from = set.rules_from;
                        cx.commit(ChangeSet::one(Change::SetSpecial {
                            policy: self.policy,
                            which,
                            set: Box::new(saved),
                        }));
                        Nav::Answer(0, Answer::Yes)
                    }
                    (Err(e), _) | (_, Err(e)) => {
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
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 64, 6);
        dialog(&mut d.cv, r, Some(&self.title()));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 50);
    }
}

// ------------------------------------------------------------------ rolling themes

pub fn rolling(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(Rolling {
        list: themes::rolling(cx.st()),
        cursor: ListState::default(),
    }))
}

#[derive(Debug)]
pub struct Rolling {
    list: Vec<u16>,
    cursor: ListState,
}

const ROLL_ADD: u32 = 520;

impl Screen for Rolling {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::NotesWindow
    }
    fn title(&self) -> String {
        "Rolling themes".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Ins adds a theme after the cursor, Del removes; they take turns down the list. F2 saves"
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let v: Vec<String> = self.list.iter().map(|t| t.to_string()).collect();
                cx.commit(ChangeSet::one(Change::PutSetting {
                    key: "rolling_themes".into(),
                    value: v.join(","),
                }));
                Nav::Pop
            }
            Some(Action::Insert) | Some(Action::PickList) | Some(Action::Open) => {
                if self.list.len() >= ROLLING_MAX {
                    cx.say("18 themes at most");
                    return Nav::Stay;
                }
                pick_theme(cx.st(), "Rolling theme", ROLL_ADD)
            }
            Some(Action::Delete) if !self.list.is_empty() => {
                self.list.remove(self.cursor.cursor);
                self.cursor.clamp(self.list.len());
                Nav::Stay
            }
            Some(a) => {
                self.cursor.act(a, self.list.len());
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let (ROLL_ADD, Answer::Picked(i)) = (id, a)
            && let Some(t) = picked_theme(cx.st(), i)
        {
            let at = if self.list.is_empty() {
                0
            } else {
                self.cursor.cursor + 1
            };
            self.list.insert(at, t);
            self.cursor = ListState::at(at);
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let st = d.st;
        let r = centered(d.area, 50, 22);
        dialog(&mut d.cv, r, None);
        draw_list(
            &mut d.cv,
            Rect {
                x: r.x + 1,
                y: r.y + 1,
                w: r.w - 2,
                h: r.h - 2,
            },
            "  #  No. Theme",
            &self.cursor,
            self.list.len(),
            &|i| {
                let t = self.list[i];
                let name = st.themes.get(&t).map(|x| x.name.as_str()).unwrap_or("?");
                (format!("{:>3} {:>4} {name}", i + 1, t), BODY)
            },
        );
    }
}
