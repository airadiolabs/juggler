//! A song's future moves (SPEC section 25): up to five, each a date and/or a number of
//! plays, and the category, level and packet to move to. Made at startup. And its alternate
//! category (SPEC section 26).

use juggler_core::library::{FUTURE_MOVES_MAX, FutureMove};
use juggler_core::{CatCode, Change, ChangeSet, Date, SongId, StationState};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Ctx, Draw, Nav, Rect, Screen};
use crate::screens::centered;
use crate::widgets::{Field, Form, Grid, Kind, PANEL, dialog, panel};

const COLS: [&str; 5] = ["Date", "Plays", "Cat", "Lvl", "Packet"];

#[derive(Debug)]
pub struct FutureMoves {
    song: SongId,
    grid: Grid,
    /// The moves as loaded, for their "since" dates (Q-120).
    old: Vec<FutureMove>,
    /// Plays left per loaded move, as shown.
    left: Vec<Option<i64>>,
}

/// Plays of a song in the log from `since` on.
fn plays_since(st: &StationState, id: SongId, since: Date) -> i64 {
    st.log
        .range(juggler_core::DateHour::new(since, 0)..)
        .flat_map(|(_, h)| &h.entries)
        .filter(|e| e.song.is_some_and(|(s, _)| s == id))
        .count() as i64
}

impl FutureMoves {
    pub fn new(cx: &Ctx, song: SongId) -> FutureMoves {
        let st = cx.st();
        let old = st.library[&song].future_moves.clone();
        let mut grid = Grid::new(
            (1..=FUTURE_MOVES_MAX).map(|n| n.to_string()).collect(),
            COLS.map(String::from).to_vec(),
            10,
        );
        let mut left = Vec::new();
        for (r, m) in old.iter().enumerate() {
            grid.cells[r] = vec![
                m.date.map(|d| d.to_string()).unwrap_or_default(),
                m.plays.map(|p| p.to_string()).unwrap_or_default(),
                m.cat.to_string(),
                m.level.to_string(),
                m.packet.map(|p| p.to_string()).unwrap_or_default(),
            ];
            left.push(
                m.plays
                    .map(|p| (p as i64 - plays_since(st, song, m.since)).max(0)),
            );
        }
        FutureMoves {
            song,
            grid,
            old,
            left,
        }
    }

    fn read(&self, cx: &Ctx) -> Result<Vec<FutureMove>, String> {
        let st = cx.st();
        let today = cx.env.today;
        let mut out = Vec::new();
        for (r, row) in self.grid.cells.iter().enumerate() {
            let cell = |k: usize| row[k].trim().to_string();
            if row.iter().all(|c| c.trim().is_empty()) {
                continue;
            }
            let n = r + 1;
            let date = match cell(0) {
                d if d.is_empty() => None,
                d => {
                    let d = Date::parse(&d).ok_or(format!("Move {n}: dates are YYYY-MM-DD"))?;
                    // Not before today.
                    if d < today {
                        return Err(format!("Move {n}: the date is before today"));
                    }
                    Some(d)
                }
            };
            let plays = match cell(1) {
                p if p.is_empty() => None,
                p => Some(
                    p.parse::<u16>()
                        .ok()
                        .filter(|p| *p > 0)
                        .ok_or(format!("Move {n}: plays are 1–65535"))?,
                ),
            };
            if date.is_none() && plays.is_none() {
                return Err(format!("Move {n}: a date, a number of plays, or both"));
            }
            let cat = CatCode::parse(&cell(2)).map_err(|_| format!("Move {n}: a category"))?;
            if !st.policy.categories.contains_key(&cat) {
                return Err(format!("Move {n}: no category {cat}"));
            }
            let level = cell(3)
                .parse::<u8>()
                .ok()
                .filter(|l| (1..=3).contains(l))
                .ok_or(format!("Move {n}: level 1–3"))?;
            let packet = match cell(4) {
                p if p.is_empty() => None,
                p => Some(
                    p.parse::<u16>()
                        .map_err(|_| format!("Move {n}: a packet number"))?,
                ),
            };
            // An unchanged move keeps the day its plays count from; a new one counts from today.
            let since = self
                .old
                .get(r)
                .filter(|o| o.plays == plays && o.cat == cat && o.level == level)
                .map(|o| o.since)
                .unwrap_or(today);
            out.push(FutureMove {
                date,
                plays,
                since,
                cat,
                level,
                packet,
            });
        }
        // Dated moves in date order, then the others as typed.
        out.sort_by_key(|m| (m.date.is_none(), m.date));
        Ok(out)
    }
}

impl Screen for FutureMoves {
    fn section(&self) -> Section {
        Section::TextGrid
    }
    fn title(&self) -> String {
        format!("Future moves, song {}", self.song)
    }
    fn status(&self, _: &StationState) -> String {
        "A date and/or plays, then where to: category, level, packet. Made at startup. F2 saves"
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read(cx) {
                Ok(moves) => {
                    let mut s = cx.st().library[&self.song].clone();
                    s.future_moves = moves;
                    s.last_edited = Some(cx.env.today);
                    cx.commit(ChangeSet::one(Change::PutSong(Box::new(s))));
                    Nav::Pop
                }
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let a = d.area;
        let r = Rect {
            x: a.x + 2,
            y: a.y + 2,
            w: 72.min(a.w - 4),
            h: 10,
        };
        panel(&mut d.cv, r, &self.title());
        self.grid
            .draw(&mut d.cv, r.x + 2, r.y + 1, 4, 11, &|_, _| PANEL);
        for (i, l) in self.left.iter().enumerate() {
            if let Some(l) = l {
                d.cv.text(r.x + 61, r.y + 2 + i, &format!("{l} left"), PANEL);
            }
        }
    }
}

/// The alternate category window: category, level and the grid whose marked hours keep
/// the song in its own category. Blank category takes the alternate away.
#[derive(Debug)]
pub struct AlternateForm {
    song: SongId,
    form: Form,
}

impl AlternateForm {
    pub fn new(st: &StationState, song: SongId) -> AlternateForm {
        let a = st.library[&song].alternate;
        let v =
            |f: &dyn Fn(juggler_core::library::Alternate) -> String| a.map(f).unwrap_or_default();
        AlternateForm {
            song,
            form: Form::new(vec![
                Field::new(
                    "Alternate category",
                    Kind::Upper(1),
                    &v(&|a| a.cat.to_string()),
                ),
                Field::new("Level", Kind::Digits(1), &v(&|a| a.level.to_string())),
                Field::new(
                    "Grid (marked: own category)",
                    Kind::Digits(3),
                    &v(&|a| a.grid.to_string()),
                ),
            ]),
        }
    }

    fn read(&self) -> Result<Option<juggler_core::library::Alternate>, String> {
        let cat = self.form.get(0);
        if cat.trim().is_empty() {
            return Ok(None);
        }
        let cat = CatCode::parse(cat.trim())?;
        let level = self
            .form
            .get(1)
            .parse::<u8>()
            .map_err(|_| "A level 1–3".to_string())?;
        let grid = self
            .form
            .get(2)
            .parse::<u8>()
            .map_err(|_| "A daypart grid number".to_string())?;
        Ok(Some(juggler_core::library::Alternate { cat, level, grid }))
    }
}

impl Screen for AlternateForm {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        format!("Alternate category, song {}", self.song)
    }
    fn status(&self, _: &StationState) -> String {
        "In the grid's marked hours the song keeps its own category; elsewhere it takes this one"
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let r = self.read().and_then(|alt| {
                    juggler_core::report::set_alternate(cx.st(), self.song, alt, cx.env.today)
                });
                match r {
                    Ok(cs) => {
                        cx.commit(cs);
                        Nav::Pop
                    }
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
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 60, 7);
        dialog(&mut d.cv, r, Some(&self.title()));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 30);
    }
}

// ------------------------------------------------------------------ additional information

/// The song's additional information (SPEC section 28). No rule reads it.
#[derive(Debug)]
pub struct ExtraForm {
    song: SongId,
    form: Form,
}

impl ExtraForm {
    pub fn new(st: &StationState, song: SongId) -> ExtraForm {
        let e = &st.library[&song].extra;
        ExtraForm {
            song,
            form: Form::new(
                juggler_core::library::EXTRA_FIELDS
                    .iter()
                    .enumerate()
                    .map(|(i, (_, label, max))| Field::new(label, Kind::Text(*max), e.get(i)))
                    .collect(),
            ),
        }
    }
}

impl Screen for ExtraForm {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        format!("Additional information, song {}", self.song)
    }
    fn status(&self, _: &StationState) -> String {
        "For browse, reports and the log; no rule reads these. F2 saves".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let Some(old) = cx.st().library.get(&self.song) else {
                    return Nav::Pop;
                };
                let mut s = old.clone();
                for i in 0..juggler_core::library::EXTRA_FIELDS.len() {
                    if let Err(e) = s.extra.set(i, &self.form.get(i)) {
                        self.form.focus_on(i);
                        cx.say(e);
                        return Nav::Stay;
                    }
                }
                if s != *old {
                    s.last_edited = Some(cx.env.today);
                    cx.commit(ChangeSet::one(Change::PutSong(Box::new(s))));
                }
                Nav::Pop
            }
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 90, 13);
        dialog(&mut d.cv, r, Some(&self.title()));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 20);
    }
}
