//! Floating rules and floating priorities for a clock (SPEC section 21). Both edit
//! the clock the clock editor holds; F2 hands the rules back to it, and the clock is saved with
//! the editor's F2.

use juggler_core::floating::{FloatCat, FloatDrop, FloatRules, NOT_NEXT_MAX, QUOTA_MAX};
use juggler_core::{CatCode, ClockCode, StationState};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, Nav, Screen};
use crate::screens::centered;
use crate::widgets::{Field, Form, Grid, Kind, PANEL, PANEL_BRIGHT, dialog};

/// The answer id the clock editor gets the rules under.
pub const FLOAT_RULES: u32 = 16;

const COLS: [&str; 5] = ["Quota", "Sweep", "Apart", "Not next", "Random"];

#[derive(Debug)]
pub struct FloatScreen {
    code: ClockCode,
    cats: Vec<CatCode>,
    grid: Grid,
    /// Priorities and across-stopsets, edited in the window.
    rules: FloatRules,
    /// Floating positions on the clock: the clock requests.
    requests: usize,
}

impl FloatScreen {
    pub fn new(st: &StationState, code: ClockCode, rules: &FloatRules, requests: usize) -> Self {
        let cats: Vec<CatCode> = st.policy.categories.keys().copied().collect();
        let mut grid = Grid::new(
            cats.iter()
                .map(|c| format!("{c} {}", st.policy.categories[c].name))
                .collect(),
            COLS.map(String::from).to_vec(),
            NOT_NEXT_MAX,
        );
        let n = |v: Option<u8>| v.map(|n| n.to_string()).unwrap_or_default();
        for (r, c) in cats.iter().enumerate() {
            let f = rules.cats.get(c).cloned().unwrap_or_default();
            grid.cells[r] = vec![
                if f.quota > 0 {
                    f.quota.to_string()
                } else {
                    String::new()
                },
                n(f.max_sweep),
                n(f.min_apart),
                f.not_next.iter().map(|c| c.as_char()).collect(),
                if f.random { "Y" } else { "N" }.into(),
            ];
        }
        FloatScreen {
            code,
            cats,
            grid,
            rules: rules.clone(),
            requests,
        }
    }

    /// The rules as typed, or what is wrong with them.
    fn read(&self, st: &StationState) -> Result<FloatRules, String> {
        let mut out = FloatRules {
            cats: Default::default(),
            ..self.rules.clone()
        };
        for (r, c) in self.cats.iter().enumerate() {
            let cell = |k: usize| self.grid.cells[r][k].trim().to_string();
            let num = |k: usize| -> Result<Option<u8>, String> {
                match cell(k) {
                    v if v.is_empty() => Ok(None),
                    v => v
                        .parse::<u8>()
                        .ok()
                        .filter(|n| *n <= QUOTA_MAX)
                        .map(Some)
                        .ok_or_else(|| format!("{c} {}: a number 0–99", COLS[k])),
                }
            };
            let mut not_next = Vec::new();
            for ch in cell(3).chars() {
                let n = CatCode::new(ch)?;
                if !st.policy.categories.contains_key(&n) {
                    return Err(format!("{c} not next: no category {n}"));
                }
                not_next.push(n);
            }
            let random = match cell(4).as_str() {
                "" | "N" => false,
                "Y" => true,
                _ => return Err(format!("{c} random: Y or N")),
            };
            let f = FloatCat {
                quota: num(0)?.unwrap_or(0),
                max_sweep: num(1)?,
                min_apart: num(2)?,
                not_next,
                random,
            };
            if f != FloatCat::default() {
                out.cats.insert(*c, f);
            }
        }
        Ok(out)
    }
}

impl Screen for FloatScreen {
    fn section(&self) -> Section {
        Section::FloatGrid
    }
    fn title(&self) -> String {
        format!("Floating rules, clock {}", self.code)
    }
    fn status(&self, _: &StationState) -> String {
        "Quota an hour, max per sweep, min songs apart, not next to (up to 4), random Y/N. F5 priorities"
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read(cx.st()) {
                // The total quota must cover the floating positions.
                Ok(r) if (r.total_quota() as usize) < self.requests => {
                    cx.say(format!(
                        "Total quota {} is less than the {} clock requests",
                        r.total_quota(),
                        self.requests
                    ));
                    Nav::Stay
                }
                Ok(r) => Nav::Answer(FLOAT_RULES, Answer::Text(r.encode())),
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(Action::PickList) => Nav::Push(Box::new(FloatPriorities::new(&self.rules))),
            None if k.text.is_some_and(|c| !c.is_ascii_alphanumeric()) => Nav::Stay,
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, _: &mut Ctx, _: u32, a: Answer) -> Nav {
        if let Answer::Text(t) = a
            && let Ok(p) = FloatRules::parse(&format!("pri={t}"))
        {
            self.rules.sweep = p.sweep;
            self.rules.apart = p.apart;
            self.rules.next = p.next;
            self.rules.apart_across = p.apart_across;
            self.rules.next_across = p.next_across;
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        // Each category's floating rules in ruled
        // columns under two-line headings, the clock's requests and total quota at the foot.
        let a = d.area;
        let (x, lw, cw) = (a.x, 17, 12);
        let heads = [
            ("Quota", "per hour"),
            ("Maximum", "per sweep"),
            ("Minimum", "songs apart"),
            ("Not next to", "category(s)"),
            ("Random", "order?"),
        ];
        d.cv.text(x + 1, a.y + 1, "Category name", crate::widgets::LABEL);
        self.grid.draw(&mut d.cv, x, a.y + 1, lw, cw, &|_, _| PANEL);
        for (c, (t, b)) in heads.iter().enumerate() {
            let cx = x + lw + c * cw;
            d.cv.text(cx, a.y, t, crate::widgets::LABEL);
            d.cv.text(cx, a.y + 1, b, crate::widgets::LABEL);
        }
        for c in 0..=heads.len() {
            for y in a.y..a.y + a.h - 1 {
                d.cv.put(x + lw - 1 + c * cw, y, '│', crate::widgets::BODY);
            }
        }
        let total: u32 = self
            .grid
            .cells
            .iter()
            .filter_map(|row| row[0].trim().parse::<u32>().ok())
            .sum();
        let foot = format!("{} clock requests   {total} total quota", self.requests);
        d.cv.text(
            a.x + a.w - foot.len() - 1,
            a.y + a.h - 1,
            &foot,
            PANEL_BRIGHT,
        );
    }
}

/// Floating priorities: each rule's priority, and whether apart and not next to
/// hold across stopsets.
#[derive(Debug)]
pub struct FloatPriorities {
    form: Form,
}

impl FloatPriorities {
    fn new(r: &FloatRules) -> FloatPriorities {
        let drops = || FloatDrop::ALL.map(FloatDrop::name).to_vec();
        let yn = |b: bool| if b { "Yes" } else { "No" };
        FloatPriorities {
            form: Form::new(vec![
                Field::new("Maximum per sweep", Kind::Toggle(drops()), r.sweep.name()),
                Field::new("Minimum songs apart", Kind::Toggle(drops()), r.apart.name()),
                Field::new("Not next to category", Kind::Toggle(drops()), r.next.name()),
                Field::new(
                    "Apart across stopsets",
                    Kind::Toggle(vec!["Yes", "No"]),
                    yn(r.apart_across),
                ),
                Field::new(
                    "Not next to across stopsets",
                    Kind::Toggle(vec!["Yes", "No"]),
                    yn(r.next_across),
                ),
            ]),
        }
    }
}

impl Screen for FloatPriorities {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Floating priorities".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Space changes a setting; F2 keeps them for the floating rules".into()
    }
    fn key(&mut self, _: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let d = |i: usize| {
                    FloatDrop::parse(&self.form.get(i))
                        .unwrap_or(FloatDrop::First)
                        .code()
                };
                let yn = |i: usize| if self.form.get(i) == "Yes" { "y" } else { "n" };
                Nav::Answer(
                    0,
                    Answer::Text(format!("{},{},{},{},{}", d(0), d(1), d(2), yn(3), yn(4))),
                )
            }
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 56, 9);
        dialog(&mut d.cv, r, Some("Floating priorities"));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 30);
    }
}
