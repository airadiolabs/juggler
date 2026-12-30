//! The manual scheduler's tools (SPEC section 30): its parameters, the criteria form and the
//! read-only breaknote view.

use std::collections::BTreeSet;

use juggler_core::find::Criteria;
use juggler_core::{CatCode, Change, ChangeSet, LevelKey, StationState};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, Nav, Screen};
use crate::screens::centered;
use crate::widgets::{Field, Form, Kind, dialog};

/// The answer ids the manual scheduler takes from these screens.
pub const CRITERIA: u32 = 40;
pub const PARAMS: u32 = 41;
const PICK_ARTIST: u32 = 42;

// ------------------------------------------------------------------ parameters

/// (setting key, label, choices; empty for typed text) in form order.
const PARAMS_FIELDS: [(&str, &str, &[&str]); 11] = [
    (
        "manual_content",
        "Content at start",
        &["music", "music and breaknotes", "breaknotes"],
    ),
    (
        "manual_show",
        "Show at start",
        &["column sets", "flow graphs"],
    ),
    ("manual_cols", "Column set at start", &["1", "2", "3", "4"]),
    (
        "manual_graph",
        "Flow graph at start",
        &["mood", "energy", "tempo", "type", "era", "pattern"],
    ),
    (
        "manual_four",
        "Four-hour format at start",
        &["1", "2", "3", "4", "5", "6", "7", "8"],
    ),
    (
        "manual_history",
        "F7 shows the history of",
        &[
            "song",
            "title",
            "artist",
            "album",
            "artist group",
            "browse list",
        ],
    ),
    (
        "manual_q",
        "Q filters on",
        &[
            "list", "mood", "tempo", "sound", "runtime", "type", "role", "opener", "group",
        ],
    ),
    (
        "manual_q_source",
        "Q looks in",
        &["level", "category", "level number", "all"],
    ),
    (
        "manual_packets",
        "In K windows, show whole non-diggable packets?",
        &["no", "yes"],
    ),
    (
        "manual_criteria",
        "  only these categories/levels (blank: all)",
        &[],
    ),
    (
        "manual_themes",
        "  levels set to N in themes/twofers/timing?",
        &["no", "yes"],
    ),
];

/// The manual scheduler's parameters (Q-143).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MsParams {
    values: Vec<String>,
}

impl MsParams {
    pub fn load(st: &StationState) -> MsParams {
        MsParams {
            values: PARAMS_FIELDS
                .iter()
                .map(|(k, _, choices)| {
                    st.settings
                        .get(*k)
                        .filter(|v| choices.is_empty() || choices.contains(&v.as_str()))
                        .cloned()
                        .unwrap_or_else(|| {
                            choices.first().map(|c| c.to_string()).unwrap_or_default()
                        })
                })
                .collect(),
        }
    }

    fn get(&self, i: usize) -> &str {
        &self.values[i]
    }

    fn index(&self, i: usize) -> usize {
        PARAMS_FIELDS[i]
            .2
            .iter()
            .position(|c| *c == self.values[i])
            .unwrap_or(0)
    }

    pub fn content(&self) -> usize {
        self.index(0)
    }
    /// The data column at start: a column set 1–4, or 11–16 for a flow graph.
    pub fn cols(&self) -> u8 {
        if self.index(1) == 1 {
            11 + self.index(3) as u8
        } else {
            1 + self.index(2) as u8
        }
    }
    pub fn graph(&self) -> u8 {
        1 + self.index(3) as u8
    }
    pub fn four(&self) -> u8 {
        1 + self.index(4) as u8
    }
    pub fn history(&self) -> &str {
        self.get(5)
    }
    /// The characteristic Q goes straight to, if any.
    pub fn q(&self) -> Option<juggler_core::find::QChar> {
        juggler_core::find::QChar::parse(self.get(6))
    }
    pub fn q_source(&self) -> juggler_core::find::QSource {
        juggler_core::find::QSource::parse(self.get(7))
    }
    pub fn packets(&self) -> bool {
        self.get(8) == "yes"
    }
    pub fn criteria(&self) -> BTreeSet<LevelKey> {
        parse_levels(self.get(9)).unwrap_or_default()
    }
    pub fn themes(&self) -> bool {
        self.get(10) == "yes"
    }

    fn encode(&self) -> String {
        self.values.join("\u{1f}")
    }

    pub fn parse(s: &str) -> MsParams {
        MsParams {
            values: s.split('\u{1f}').map(str::to_string).collect(),
        }
    }
}

/// `A1 G2`, or commas: category and level pairs.
fn parse_levels(s: &str) -> Result<BTreeSet<LevelKey>, String> {
    let mut out = BTreeSet::new();
    for w in s.split([' ', ',']).filter(|w| !w.is_empty()) {
        let mut c = w.chars();
        let bad = || format!("`{w}`: a category and level, like A1");
        let cat = CatCode::new(c.next().ok_or_else(bad)?.to_ascii_uppercase())?;
        let level: u8 = c.as_str().parse().map_err(|_| bad())?;
        if !(1..=juggler_core::ids::LEVELS).contains(&level) {
            return Err(bad());
        }
        out.insert(LevelKey::new(cat, level));
    }
    Ok(out)
}

pub fn params_form(st: &StationState) -> Box<dyn Screen> {
    let p = MsParams::load(st);
    Box::new(ParamsForm {
        form: Form::new(
            PARAMS_FIELDS
                .iter()
                .enumerate()
                .map(|(i, (_, label, choices))| {
                    let kind = if choices.is_empty() {
                        Kind::Upper(40)
                    } else {
                        Kind::Toggle(choices.to_vec())
                    };
                    Field::new(label, kind, p.get(i))
                })
                .collect(),
        ),
    })
}

/// The parameters form: F2 saves and uses them; Esc uses them until the scheduler closes.
#[derive(Debug)]
pub struct ParamsForm {
    form: Form,
}

impl ParamsForm {
    fn read(&self) -> Result<MsParams, String> {
        parse_levels(&self.form.get(9))?;
        Ok(MsParams {
            values: (0..PARAMS_FIELDS.len())
                .map(|i| self.form.get(i).trim().to_string())
                .collect(),
        })
    }
}

impl Screen for ParamsForm {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Manual scheduler parameters".into()
    }
    fn status(&self, _: &StationState) -> String {
        "F2 saves them; Esc uses them only until the manual scheduler closes".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) | Some(Action::Commit) => match self.read() {
                Ok(p) => {
                    if a == Some(Action::Commit) {
                        let mut cs = ChangeSet::default();
                        for (i, (key, ..)) in PARAMS_FIELDS.iter().enumerate() {
                            if cx.st().settings.get(*key) != Some(&p.values[i]) {
                                cs.push(Change::PutSetting {
                                    key: key.to_string(),
                                    value: p.values[i].clone(),
                                });
                            }
                        }
                        cx.commit(cs);
                        cx.say("Parameters saved");
                    }
                    Nav::Answer(PARAMS, Answer::Text(p.encode()))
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
        // How the scheduler starts, with dotted leaders,
        // then what F7 and Q do, then the questions with their answers at the right.
        use crate::widgets::{BODY, LABEL, Slot, SlotLook};
        let r = centered(d.area, 78, 21);
        let top = dialog(&mut d.cv, r, Some("Manual scheduler parameters"));
        let x = r.x + 2;
        let w = r.w - 4;
        let lead = |field: usize, y: usize, lw: usize, vw: usize| Slot {
            field,
            label: (2, y),
            look: SlotLook::Leader(lw),
            value: (2 + lw, y),
            width: vw,
        };
        d.cv.text(
            x,
            top,
            "When you first enter the manual scheduler, set it up as:",
            BODY,
        );
        let mut slots: Vec<Slot> = (0..5).map(|f| lead(f, 1 + f, 30, 16)).collect();
        slots.extend((5..8).map(|f| lead(f, 2 + f, 30, 16)));
        let q = w - 6;
        slots.push(Slot {
            field: 8,
            label: (0, 11),
            look: SlotLook::Leader(q),
            value: (q, 11),
            width: 4,
        });
        d.cv.text(
            x,
            top + 13,
            "In a C criteria artist or title search, look at",
            LABEL,
        );
        slots.push(Slot {
            field: 9,
            label: (0, 14),
            look: SlotLook::Leader(w - 20),
            value: (w - 20, 14),
            width: 20,
        });
        d.cv.text(
            x,
            top + 16,
            "For T themes and 2 twofers, leave out categories/",
            LABEL,
        );
        slots.push(Slot {
            field: 10,
            label: (0, 17),
            look: SlotLook::Leader(q),
            value: (q, 17),
            width: 4,
        });
        self.form.draw_slots(&mut d.cv, x, top, &slots);
    }
}

// ------------------------------------------------------------------ criteria

/// The criteria form: the first filled field decides; a category may carry a
/// level.
#[derive(Debug)]
pub struct CriteriaForm {
    form: Form,
}

pub fn criteria_form() -> Box<dyn Screen> {
    Box::new(CriteriaForm {
        form: Form::new(vec![
            Field::new("ID", Kind::Text(7), ""),
            Field::new("Category", Kind::Upper(1), ""),
            Field::new("Level", Kind::Digits(1), ""),
            Field::new("Packet (* any)", Kind::Text(4), ""),
            Field::new("Title", Kind::Text(48), ""),
            Field::new("Artist (F5 list)", Kind::Text(40), ""),
        ]),
    })
}

/// The criteria as text for the answer: `field\x1fvalue`.
pub fn criteria_text(c: &Criteria) -> String {
    match c {
        Criteria::Id(v) => format!("id\u{1f}{v}"),
        Criteria::Category(cat, l) => format!(
            "cat\u{1f}{cat}{}",
            l.map(|l| l.to_string()).unwrap_or_default()
        ),
        Criteria::Packet(p) => format!(
            "packet\u{1f}{}",
            p.map(|p| p.to_string()).unwrap_or("*".into())
        ),
        Criteria::Title(v) => format!("title\u{1f}{v}"),
        Criteria::Artist(v) => format!("artist\u{1f}{v}"),
    }
}

pub fn parse_criteria(s: &str) -> Option<Criteria> {
    let (k, v) = s.split_once('\u{1f}')?;
    Some(match k {
        "id" => Criteria::Id(v.into()),
        "cat" => {
            let mut c = v.chars();
            let cat = CatCode::new(c.next()?).ok()?;
            Criteria::Category(cat, c.as_str().parse().ok())
        }
        "packet" if v == "*" => Criteria::Packet(None),
        "packet" => Criteria::Packet(Some(v.parse().ok()?)),
        "title" => Criteria::Title(v.into()),
        _ => Criteria::Artist(v.into()),
    })
}

impl CriteriaForm {
    fn read(&self) -> Result<Criteria, String> {
        let g = |i: usize| self.form.get(i).trim().to_string();
        if !g(0).is_empty() {
            return Ok(Criteria::Id(g(0)));
        }
        if !g(1).is_empty() {
            let cat = CatCode::parse(&g(1))?;
            let level = match g(2).as_str() {
                "" => None,
                l => Some(
                    l.parse::<u8>()
                        .ok()
                        .filter(|l| (1..=juggler_core::ids::LEVELS).contains(l))
                        .ok_or("Level is 1–3")?,
                ),
            };
            return Ok(Criteria::Category(cat, level));
        }
        if !g(2).is_empty() {
            return Err("A level needs a category".into());
        }
        if !g(3).is_empty() {
            return Ok(Criteria::Packet(match g(3).as_str() {
                "*" => None,
                p => Some(p.parse().map_err(|_| "Packet is a number or *")?),
            }));
        }
        if !g(4).is_empty() {
            return Ok(Criteria::Title(g(4)));
        }
        if !g(5).is_empty() {
            return Ok(Criteria::Artist(g(5)));
        }
        Err("Fill one field".into())
    }
}

impl Screen for CriteriaForm {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Criteria
    }
    fn title(&self) -> String {
        "Criteria".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Fill one field (or a category and level); Enter finds. * is a wildcard".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Open) | Some(Action::Commit) => match self.read() {
                Ok(c) => Nav::Answer(CRITERIA, Answer::Text(criteria_text(&c))),
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(Action::PickList) if self.form.focus == 5 => {
                let mut names: BTreeSet<String> = BTreeSet::new();
                for s in cx.st().library.values() {
                    names.insert(s.artist1.clone());
                    if let Some(a2) = &s.artist2 {
                        names.insert(a2.clone());
                    }
                }
                if names.is_empty() {
                    return Nav::Stay;
                }
                Nav::Pick {
                    title: "Artists".into(),
                    items: names.into_iter().collect(),
                    cursor: 0,
                    id: PICK_ARTIST,
                }
            }
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let (PICK_ARTIST, Answer::Picked(i)) = (id, a) {
            let mut names: BTreeSet<String> = BTreeSet::new();
            for s in cx.st().library.values() {
                names.insert(s.artist1.clone());
                if let Some(a2) = &s.artist2 {
                    names.insert(a2.clone());
                }
            }
            if let Some(n) = names.into_iter().nth(i) {
                // An exact name (search's `=`), so a picked artist finds only that artist.
                let c = Criteria::Artist(format!("={n}"));
                return Nav::Answer(CRITERIA, Answer::Text(criteria_text(&c)));
            }
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 70, 10);
        dialog(&mut d.cv, r, Some("Criteria"));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 18);
    }
}

// ------------------------------------------------------------------ breaknote view

/// A scheduled breaknote, read only.
#[derive(Debug)]
pub struct BreaknoteView {
    form: Form,
    n: u32,
}

pub fn breaknote_view(st: &StationState, n: u32) -> Box<dyn Screen> {
    let b = st.breaknotes.get(&n);
    Box::new(BreaknoteView {
        n,
        form: Form::new(vec![
            Field::new("Number", Kind::Fixed, &n.to_string()),
            Field::new(
                "Text",
                Kind::Fixed,
                b.map(|b| b.text.as_str()).unwrap_or("(deleted)"),
            ),
            Field::new(
                "Runtime",
                Kind::Fixed,
                &b.map(|b| b.runtime.to_string()).unwrap_or_default(),
            ),
            Field::new(
                "Stopset",
                Kind::Fixed,
                if b.is_some_and(|b| b.stopset) {
                    "yes"
                } else {
                    "no"
                },
            ),
        ]),
    })
}

impl Screen for BreaknoteView {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Placeholder
    }
    fn title(&self) -> String {
        format!("Breaknote {}", self.n)
    }
    fn status(&self, _: &StationState) -> String {
        "Read only. Esc returns".into()
    }
    fn key(&mut self, _: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            _ => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 90, 8);
        dialog(&mut d.cv, r, Some(&self.title()));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 10);
    }
}
