//! Floating rules and priorities, per clock, and the validation of floating positions (SPEC
//! section 21).

use std::collections::BTreeMap;

use crate::clock::ClockPos;
use crate::ids::CatCode;
use crate::rules::context::{Dir, Timeline};
use crate::rules::{Cx, Neighbour, Slot};
use crate::station::StationState;
use crate::time::DateHour;

pub const QUOTA_MAX: u8 = 99;
pub const NOT_NEXT_MAX: usize = 4;

/// One category's floating rules on a clock.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FloatCat {
    /// Times an hour; 0 means the category does not float.
    pub quota: u8,
    pub max_sweep: Option<u8>,
    pub min_apart: Option<u8>,
    /// Categories it may not be next to (one way).
    pub not_next: Vec<CatCode>,
    pub random: bool,
}

/// A floating rule's priority.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum FloatDrop {
    Unbreakable,
    First,
    Second,
    Third,
}

impl FloatDrop {
    pub const ALL: [FloatDrop; 4] = [
        FloatDrop::Unbreakable,
        FloatDrop::First,
        FloatDrop::Second,
        FloatDrop::Third,
    ];
    pub fn code(self) -> &'static str {
        match self {
            FloatDrop::Unbreakable => "u",
            FloatDrop::First => "1",
            FloatDrop::Second => "2",
            FloatDrop::Third => "3",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            FloatDrop::Unbreakable => "Unbreakable",
            FloatDrop::First => "First drop",
            FloatDrop::Second => "Second drop",
            FloatDrop::Third => "Third drop",
        }
    }
    pub fn parse(s: &str) -> Option<FloatDrop> {
        FloatDrop::ALL
            .into_iter()
            .find(|d| d.code() == s || d.name().eq_ignore_ascii_case(s))
    }
}

/// A clock's floating rules and priorities.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FloatRules {
    pub cats: BTreeMap<CatCode, FloatCat>,
    pub sweep: FloatDrop,
    pub apart: FloatDrop,
    pub next: FloatDrop,
    /// Minimum apart is obeyed across stopsets.
    pub apart_across: bool,
    /// Not next to is obeyed across stopsets.
    pub next_across: bool,
}

impl Default for FloatRules {
    fn default() -> Self {
        FloatRules {
            cats: BTreeMap::new(),
            sweep: FloatDrop::First,
            apart: FloatDrop::Second,
            next: FloatDrop::Third,
            apart_across: true,
            next_across: true,
        }
    }
}

/// The three floating rules, in the order the priorities window lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FloatRule {
    Sweep,
    Apart,
    Next,
}

impl FloatRule {
    pub const ALL: [FloatRule; 3] = [FloatRule::Sweep, FloatRule::Apart, FloatRule::Next];
    /// The audit's word for it.
    pub fn word(self) -> &'static str {
        match self {
            FloatRule::Sweep => "sweep",
            FloatRule::Apart => "apart",
            FloatRule::Next => "next to",
        }
    }
}

impl FloatRules {
    pub fn total_quota(&self) -> u32 {
        self.cats.values().map(|c| c.quota as u32).sum()
    }

    pub fn priority(&self, r: FloatRule) -> FloatDrop {
        match r {
            FloatRule::Sweep => self.sweep,
            FloatRule::Apart => self.apart,
            FloatRule::Next => self.next,
        }
    }

    pub fn is_default(&self) -> bool {
        *self == FloatRules::default()
    }

    /// One line per floating category, `R=3,2,1,IH,y` (quota, max per sweep, min apart, not
    /// next to, random; blanks empty), then `pri=1,2,3,y,y`.
    pub fn encode(&self) -> String {
        if self.is_default() {
            return String::new();
        }
        let n = |v: Option<u8>| v.map(|n| n.to_string()).unwrap_or_default();
        let yn = |b: bool| if b { "y" } else { "n" };
        let mut out = String::new();
        for (c, f) in &self.cats {
            let next: String = f.not_next.iter().map(|c| c.as_char()).collect();
            out.push_str(&format!(
                "{c}={},{},{},{next},{}\n",
                f.quota,
                n(f.max_sweep),
                n(f.min_apart),
                yn(f.random)
            ));
        }
        out.push_str(&format!(
            "pri={},{},{},{},{}\n",
            self.sweep.code(),
            self.apart.code(),
            self.next.code(),
            yn(self.apart_across),
            yn(self.next_across)
        ));
        out
    }

    pub fn parse(s: &str) -> Result<FloatRules, String> {
        let mut out = FloatRules::default();
        let num = |v: &str, what: &str| -> Result<Option<u8>, String> {
            if v.is_empty() {
                return Ok(None);
            }
            v.parse::<u8>()
                .ok()
                .filter(|n| *n <= QUOTA_MAX)
                .map(Some)
                .ok_or_else(|| format!("floating {what} `{v}`"))
        };
        for line in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let (k, v) = line
                .split_once('=')
                .ok_or_else(|| format!("floating rule `{line}`"))?;
            let f: Vec<&str> = v.split(',').collect();
            if f.len() != 5 {
                return Err(format!("floating rule `{line}`: five fields"));
            }
            if k == "pri" {
                let d = |x: &str| FloatDrop::parse(x).ok_or_else(|| format!("priority `{x}`"));
                out.sweep = d(f[0])?;
                out.apart = d(f[1])?;
                out.next = d(f[2])?;
                out.apart_across = f[3] != "n";
                out.next_across = f[4] != "n";
                continue;
            }
            let cat = CatCode::parse(k)?;
            let mut not_next = Vec::new();
            for ch in f[3].chars().take(NOT_NEXT_MAX) {
                not_next.push(CatCode::new(ch)?);
            }
            out.cats.insert(
                cat,
                FloatCat {
                    quota: num(f[0], "quota")?.unwrap_or(0),
                    max_sweep: num(f[1], "maximum per sweep")?,
                    min_apart: num(f[2], "minimum apart")?,
                    not_next,
                    random: f[4] == "y",
                },
            );
        }
        Ok(out)
    }
}

/// The floating rules of the clock an hour was generated from.
pub fn rules_for<'a>(st: &'a StationState, tl: &Timeline, at: DateHour) -> Option<&'a FloatRules> {
    let code = tl.log.get(&at)?.clock;
    st.clocks.get(&code).map(|c| &c.floating)
}

fn category_at(st: &StationState, tl: &Timeline, slot: Slot) -> Option<CatCode> {
    let id = tl.song_id_at(slot)?;
    st.library.get(&id).map(|s| s.key_at(st, slot.0).cat)
}

/// The category's songs in the sweep around `slot`: between the stopsets either side,
/// looking back through this and the previous hour and on through this and the next.
fn sweep_count(st: &StationState, tl: &Timeline, slot: Slot, cat: CatCode) -> usize {
    let mut n = 0;
    for dir in [Dir::Back, Dir::Forward] {
        let hours: [DateHour; 2] = match dir {
            Dir::Back => [slot.0, prev_hour(slot.0)],
            Dir::Forward => [slot.0, slot.0.next()],
        };
        'hours: for (k, at) in hours.into_iter().enumerate() {
            let Some(h) = tl.log.get(&at) else {
                break;
            };
            let idx: Vec<usize> = match (dir, k) {
                (Dir::Back, 0) => (0..slot.1 as usize).rev().collect(),
                (Dir::Back, _) => (0..h.entries.len()).rev().collect(),
                (Dir::Forward, 0) => (slot.1 as usize + 1..h.entries.len()).collect(),
                (Dir::Forward, _) => (0..h.entries.len()).collect(),
            };
            for i in idx {
                let e = &h.entries[i];
                match e.pos {
                    ClockPos::Breaknote(b) => {
                        if st.breaknotes.get(&b).is_some_and(|b| b.stopset) {
                            break 'hours;
                        }
                    }
                    _ => {
                        if category_at(st, tl, (at, i as u8)) == Some(cat) {
                            n += 1;
                        }
                    }
                }
            }
        }
    }
    n
}

fn prev_hour(at: DateHour) -> DateHour {
    if at.hour == 0 {
        DateHour::new(at.date.add_days(-1), 23)
    } else {
        DateHour::new(at.date, at.hour - 1)
    }
}

/// Does `slot` pass one floating rule for `cat`?
pub fn passes(
    st: &StationState,
    tl: &Timeline,
    slot: Slot,
    cat: CatCode,
    rules: &FloatRules,
    rule: FloatRule,
) -> bool {
    let Some(f) = rules.cats.get(&cat) else {
        return true;
    };
    let cx = Cx::new(st, tl, slot, cat);
    let holds = |n: &Neighbour, cats: &[CatCode]| match n {
        Neighbour::Song(s, _) => cats.contains(&s.category),
        Neighbour::Empty(_) => false,
    };
    match rule {
        FloatRule::Sweep => f
            .max_sweep
            .is_none_or(|m| sweep_count(st, tl, slot, cat) < m as usize),
        // Q-105: the positions between count, filled or not; across stopsets No stops the look.
        FloatRule::Apart => f.min_apart.filter(|n| *n > 0).is_none_or(|n| {
            [Dir::Back, Dir::Forward].into_iter().all(|d| {
                !cx.neighbours(d, n as usize, rules.apart_across)
                    .iter()
                    .any(|x| holds(x, &[cat]))
            })
        }),
        FloatRule::Next => {
            f.not_next.is_empty()
                || [Dir::Back, Dir::Forward].into_iter().all(|d| {
                    !cx.neighbours(d, 1, rules.next_across)
                        .iter()
                        .any(|x| holds(x, &f.not_next))
                })
        }
    }
}

/// The floating positions valid for `cat` among `empty`, dropping floating rules by priority
/// until some are, and the rules dropped.
pub fn validate(
    st: &StationState,
    tl: &Timeline,
    empty: &[Slot],
    cat: CatCode,
    rules: &FloatRules,
) -> (Vec<Slot>, Vec<FloatRule>) {
    let mut dropped: Vec<FloatRule> = Vec::new();
    let check = |dropped: &[FloatRule]| -> Vec<Slot> {
        empty
            .iter()
            .copied()
            .filter(|s| {
                FloatRule::ALL
                    .into_iter()
                    .filter(|r| !dropped.contains(r))
                    .all(|r| passes(st, tl, *s, cat, rules, r))
            })
            .collect()
    };
    let mut valid = check(&dropped);
    for d in [FloatDrop::First, FloatDrop::Second, FloatDrop::Third] {
        if !valid.is_empty() {
            break;
        }
        let more: Vec<FloatRule> = FloatRule::ALL
            .into_iter()
            .filter(|r| rules.priority(*r) == d)
            .collect();
        if more.is_empty() {
            continue;
        }
        dropped.extend(more);
        valid = check(&dropped);
    }
    (valid, dropped)
}
