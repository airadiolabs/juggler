//! The history map (SPEC section 9): when a song or a group of songs was scheduled.

use juggler_core::histmap::{Display, HistoryMap, Selection, cell, history_map};
use juggler_core::report::{days_setting, setting};
use juggler_core::{CatCode, Date, SongId};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Ctx, Draw, Nav, Screen};
use crate::theme::{Role, Style};
use crate::widgets::{BODY, Field, Form, Kind, LABEL, ListState};

pub fn open(cx: &mut Ctx) -> Nav {
    let today = cx.env.today;
    let from = today.add_days(-days_setting(cx.st(), setting::DAYS_BACK));
    let to = today.add_days(days_setting(cx.st(), setting::DAYS_AHEAD));
    Nav::Push(Box::new(HistoryForm {
        form: Form::new(vec![
            Field::new(
                "Select by",
                Kind::Toggle(vec!["song", "artist", "title", "category", "ids"]),
                "category",
            ),
            Field::new("Song, artist, title, category or IDs", Kind::Text(60), ""),
            Field::new("Level (category only)", Kind::Digits(1), ""),
            Field::new(
                "Display",
                Kind::Toggle(vec!["combined", "individual"]),
                "combined",
            ),
            Field::new("From date", Kind::Text(10), &from.to_string()),
            Field::new("To date", Kind::Text(10), &to.to_string()),
        ]),
    }))
}

/// The history map for one song (the song card's and the manual scheduler's F7).
pub fn for_song(cx: &mut Ctx, id: SongId) -> Box<dyn Screen> {
    for_selection(cx, &Selection::Song(id), Display::Individual)
}

/// The history map for any selection over the log window.
pub fn for_selection(cx: &mut Ctx, sel: &Selection, display: Display) -> Box<dyn Screen> {
    let today = cx.env.today;
    let from = today.add_days(-days_setting(cx.st(), setting::DAYS_BACK));
    let to = today.add_days(days_setting(cx.st(), setting::DAYS_AHEAD));
    Box::new(HistoryView::new(history_map(
        cx.st(),
        sel,
        from,
        to,
        display,
    )))
}

#[derive(Debug)]
pub struct HistoryForm {
    form: Form,
}

impl HistoryForm {
    fn selection(&self) -> Result<Selection, String> {
        let v = self.form.get(1).trim().to_string();
        if v.is_empty() {
            return Err("Say what to map".into());
        }
        Ok(match self.form.get(0).as_str() {
            "song" => Selection::Song(SongId::new(&v)?),
            "artist" => Selection::Artist(v),
            "title" => Selection::Title(v),
            "category" => Selection::Category {
                cat: CatCode::parse(&v)?,
                level: self.form.get(2).parse().ok(),
            },
            _ => Selection::Ids(
                v.split(|c: char| c == ',' || c.is_whitespace())
                    .filter(|s| !s.is_empty())
                    .map(SongId::new)
                    .collect::<Result<_, _>>()?,
            ),
        })
    }
}

impl Screen for HistoryForm {
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "History map".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let dates = (
                    Date::parse(&self.form.get(4)),
                    Date::parse(&self.form.get(5)),
                );
                let (Some(from), Some(to)) = dates else {
                    cx.say("Dates are YYYY-MM-DD");
                    return Nav::Stay;
                };
                match self.selection() {
                    Ok(sel) => {
                        let display = if self.form.get(3) == "individual" {
                            Display::Individual
                        } else {
                            Display::Combined
                        };
                        let map = history_map(cx.st(), &sel, from, to, display);
                        if map.maps.iter().all(|m| m.songs.is_empty()) {
                            cx.say("No songs match");
                            return Nav::Stay;
                        }
                        Nav::Push(Box::new(HistoryView::new(map)))
                    }
                    Err(e) => {
                        cx.say(e);
                        Nav::Stay
                    }
                }
            }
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
        // A window over the menu asks what to map.
        let r = crate::screens::centered(d.area, 76.min(d.area.w - 2), self.form.fields.len() + 4);
        let top = crate::widgets::dialog(&mut d.cv, r, Some("History map"));
        self.form.draw(&mut d.cv, r.x + 2, top + 1, 38);
    }
}

#[derive(Debug)]
pub struct HistoryView {
    map: HistoryMap,
    which: usize,
    list: ListState,
}

impl HistoryView {
    fn new(map: HistoryMap) -> HistoryView {
        HistoryView {
            map,
            which: 0,
            list: ListState::default(),
        }
    }
}

impl Screen for HistoryView {
    fn section(&self) -> Section {
        Section::HistoryMap
    }
    fn title(&self) -> String {
        "History map".into()
    }
    fn status(&self, _: &juggler_core::StationState) -> String {
        let n = self.map.maps.len();
        if n > 1 {
            format!(
                "Map {} of {n}: F3 / F4 step through the songs",
                self.which + 1
            )
        } else {
            String::new()
        }
    }
    fn key(&mut self, _: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let n = self.map.maps.len();
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::PrevItem) => {
                self.which = self.which.saturating_sub(1);
                Nav::Stay
            }
            Some(Action::NextItem) => {
                self.which = (self.which + 1).min(n.saturating_sub(1));
                Nav::Stay
            }
            Some(a) => {
                let rows = self
                    .map
                    .maps
                    .get(self.which)
                    .map(|m| m.rows.len())
                    .unwrap_or(0);
                self.list.act(a, rows);
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        // The song or the songs mapped, then a box of days
        // by hour, the latest first. One song's category history is the line under it.
        let a = d.area;
        let Some(m) = self.map.maps.get(self.which) else {
            return;
        };
        let st = d.st;
        let (who, history) = match m.songs.as_slice() {
            [one] => match st.library.get(one) {
                Some(s) => {
                    let clp = |c: juggler_core::CatCode, l: u8| format!("{c}{l}");
                    let date = |d: Option<juggler_core::Date>| {
                        d.map(|d| d.to_string()).unwrap_or_default()
                    };
                    let mut h = format!(
                        "Category history: {} since {} now",
                        clp(s.category, s.level),
                        date(s.entered)
                    );
                    for e in &s.history {
                        h.push_str(&format!(
                            "; {} {} {} plays",
                            clp(e.cat, e.level),
                            date(e.entered),
                            e.plays
                        ));
                    }
                    (
                        format!("{} {} {}  {}", s.id, s.key(), s.title, s.artist1),
                        h,
                    )
                }
                None => (String::new(), String::new()),
            },
            many => (format!("{} songs", many.len()), String::new()),
        };
        d.cv.text_max(a.x + 1, a.y, &who, LABEL, a.w - 2);
        d.cv.text_max(a.x + 1, a.y + 1, &history, BODY, a.w - 2);
        let rows = a.h.saturating_sub(2 + 3 + 2);
        let bx = a.x + (a.w - 65) / 2;
        let shade = Style::new(Role::Bright, Role::Dim);
        crate::screens::draw_day_box(d, bx, a.y + 2, rows, &self.list, m.rows.len(), &|i| {
            let (date, counts) = &m.rows[i];
            let mut cells = [(' ', BODY); 24];
            for (h, n) in counts.iter().enumerate() {
                let restricted = m.restricted.is_some_and(|r| r[date.weekday().index()][h]);
                let style = if restricted {
                    shade
                } else {
                    Style::new(Role::Bright, Role::ListBg)
                };
                cells[h] = (cell(*n), style);
            }
            (*date, cells)
        });
    }
}
