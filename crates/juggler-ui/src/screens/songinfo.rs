//! Chart information, research and custom field orders (SPEC section 29).

use juggler_core::library::{
    CHART_FIELDS, RESEARCH_COLS, RESEARCH_NOTE_MAX, RESEARCH_ROWS, parse_score, score_text,
};
use juggler_core::report::{field_order, get_setting, research_labels, setting};
use juggler_core::{Change, ChangeSet, Date, SongId, StationState};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, Nav, Screen};
use crate::screens::centered;
use crate::screens::library::card_fields;
use crate::widgets::{BODY, CURSOR, Field, Form, Kind, LABEL, ListState, dialog, draw_list, fit};

/// Save a song's new state if it changed, stamped as edited today.
fn save(cx: &mut Ctx, mut s: juggler_core::library::Song) {
    if cx.st().library.get(&s.id) != Some(&s) {
        s.last_edited = Some(cx.env.today);
        cx.commit(ChangeSet::one(Change::PutSong(Box::new(s))));
    }
}

// ------------------------------------------------------------------ chart information

/// Chart information (Q-136).
#[derive(Debug)]
pub struct ChartForm {
    song: SongId,
    form: Form,
}

impl ChartForm {
    pub fn new(st: &StationState, song: SongId) -> ChartForm {
        let c = &st.library[&song].chart;
        ChartForm {
            song,
            form: Form::new(
                CHART_FIELDS
                    .iter()
                    .enumerate()
                    .map(|(i, (_, label, max, text))| {
                        let kind = match (i, text) {
                            (10, _) => Kind::Text(10),
                            (_, true) => Kind::Text(*max as usize),
                            _ => Kind::Digits(max.to_string().len()),
                        };
                        Field::new(label, kind, &c.get(i))
                    })
                    .collect(),
            ),
        }
    }
}

impl Screen for ChartForm {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        format!("Chart information, song {}", self.song)
    }
    fn status(&self, _: &StationState) -> String {
        "Positions 1–99, peak month 1–12, peak year in four digits, dates YYYY-MM-DD. F2 saves"
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let Some(mut s) = cx.st().library.get(&self.song).cloned() else {
                    return Nav::Pop;
                };
                for i in 0..CHART_FIELDS.len() {
                    if let Err(e) = s.chart.set(i, &self.form.get(i)) {
                        self.form.focus_on(i);
                        cx.say(e);
                        return Nav::Stay;
                    }
                }
                save(cx, s);
                Nav::Pop
            }
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 60, 15);
        dialog(&mut d.cv, r, Some(&self.title()));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 22);
    }
}

// ------------------------------------------------------------------ research

/// Research scores (Q-137): per row a date and four scores, then the test again date and
/// a note.
#[derive(Debug)]
pub struct ResearchForm {
    song: SongId,
    form: Form,
}

/// Fields per research row: the date, then the scores.
const PER_ROW: usize = 1 + RESEARCH_COLS;

impl ResearchForm {
    pub fn new(st: &StationState, song: SongId) -> ResearchForm {
        let r = &st.library[&song].research;
        let (rows, cols) = research_labels(st);
        let mut fields = Vec::new();
        for (i, row) in r.rows.iter().enumerate() {
            fields.push(Field::new(
                &format!("{} date", rows[i]),
                Kind::Text(10),
                &row.date.map(|d| d.to_string()).unwrap_or_default(),
            ));
            for (j, sc) in row.scores.iter().enumerate() {
                fields.push(Field::new(
                    &format!("{} {}", rows[i], cols[j]),
                    Kind::Text(5),
                    &sc.map(score_text).unwrap_or_default(),
                ));
            }
        }
        fields.push(Field::new(
            "Test again",
            Kind::Text(10),
            &r.test_again.map(|d| d.to_string()).unwrap_or_default(),
        ));
        fields.push(Field::new("Note", Kind::Text(RESEARCH_NOTE_MAX), &r.note));
        ResearchForm {
            song,
            form: Form::new(fields),
        }
    }

    fn date(&self, i: usize) -> Result<Option<Date>, String> {
        match self.form.get(i).trim() {
            "" => Ok(None),
            v => Date::parse(v)
                .map(Some)
                .ok_or_else(|| format!("`{v}` is not YYYY-MM-DD")),
        }
    }
}

impl Screen for ResearchForm {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        format!("Research, song {}", self.song)
    }
    fn status(&self, _: &StationState) -> String {
        "Scores .5–100, kept to the nearest half point. F2 saves".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let Some(mut s) = cx.st().library.get(&self.song).cloned() else {
                    return Nav::Pop;
                };
                for i in 0..RESEARCH_ROWS {
                    let base = i * PER_ROW;
                    match self.date(base) {
                        Ok(d) => s.research.rows[i].date = d,
                        Err(e) => {
                            self.form.focus_on(base);
                            cx.say(e);
                            return Nav::Stay;
                        }
                    }
                    for j in 0..RESEARCH_COLS {
                        let f = base + 1 + j;
                        let v = self.form.get(f);
                        s.research.rows[i].scores[j] = match v.trim() {
                            "" => None,
                            t => match parse_score(t) {
                                Some(h) => Some(h),
                                None => {
                                    self.form.focus_on(f);
                                    cx.say(format!("`{t}` is not a score"));
                                    return Nav::Stay;
                                }
                            },
                        };
                    }
                }
                let t = RESEARCH_ROWS * PER_ROW;
                match self.date(t) {
                    Ok(d) => s.research.test_again = d,
                    Err(e) => {
                        self.form.focus_on(t);
                        cx.say(e);
                        return Nav::Stay;
                    }
                }
                s.research.note = self.form.get(t + 1).trim().to_string();
                save(cx, s);
                Nav::Pop
            }
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 96, 26);
        dialog(&mut d.cv, r, Some(&self.title()));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 30);
    }
}

// ------------------------------------------------------------------ custom field orders

/// The orders a station can keep.
pub const ORDERS_MAX: u8 = 9;

/// The card's field order now: the session's choice, else the standard one; none for all
/// fields (Q-139).
pub fn card_order(cx: &Ctx) -> Option<Vec<usize>> {
    let n = cx.env.field_order.unwrap_or_else(|| {
        get_setting(cx.st(), setting::FIELD_ORDER)
            .parse()
            .unwrap_or(0)
    });
    let (_, codes) = field_order(cx.st(), n)?;
    let fields = card_fields();
    let order: Vec<usize> = codes
        .iter()
        .filter_map(|c| fields.iter().position(|f| f.0 == c))
        .collect();
    (!order.is_empty()).then_some(order)
}

pub fn orders(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(FieldOrders {
        list: ListState::default(),
    }))
}

const NEW_ORDER: u32 = 1;
const DELETE_ORDER: u32 = 2;

/// The saved field orders. Row 0 is `All fields`.
#[derive(Debug)]
pub struct FieldOrders {
    list: ListState,
}

impl FieldOrders {
    fn n(&self) -> u8 {
        self.list.cursor as u8
    }
}

impl Screen for FieldOrders {
    fn section(&self) -> Section {
        Section::FieldOrders
    }
    fn title(&self) -> String {
        "Custom field ordering".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Insert a new order, F4 edit, Enter use for this session, F5 make standard, F6 delete"
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let n = self.n();
        let exists = n > 0 && field_order(cx.st(), n).is_some();
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Insert) => {
                match (1..=ORDERS_MAX).find(|i| field_order(cx.st(), *i).is_none()) {
                    Some(free) => {
                        self.list = ListState::at(free as usize);
                        Nav::Prompt {
                            label: "Name the new field order".into(),
                            value: String::new(),
                            max: 30,
                            id: NEW_ORDER,
                        }
                    }
                    None => {
                        cx.say(format!("At most {ORDERS_MAX} field orders"));
                        Nav::Stay
                    }
                }
            }
            Some(Action::Formats) if exists => {
                let (name, codes) = field_order(cx.st(), n).unwrap_or_default();
                Nav::Push(Box::new(OrderEdit::new(n, name, codes)))
            }
            Some(Action::Open) if n == 0 || exists => {
                cx.env.field_order = Some(n);
                cx.say("This order is used until the program closes");
                Nav::Stay
            }
            Some(Action::PickList) if n == 0 || exists => {
                cx.env.field_order = None;
                cx.commit(ChangeSet::one(Change::PutSetting {
                    key: setting::FIELD_ORDER.0.into(),
                    value: n.to_string(),
                }));
                cx.say("Standard field order saved");
                Nav::Stay
            }
            Some(Action::ClearDesign) if exists => Nav::Confirm {
                text: "Delete this field order?".into(),
                id: DELETE_ORDER,
            },
            Some(Action::ClearDesign) if n == 0 => {
                cx.say("All fields cannot be deleted");
                Nav::Stay
            }
            Some(a) => {
                self.list.act(a, ORDERS_MAX as usize + 1);
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        let n = self.n();
        match (id, a) {
            (NEW_ORDER, Answer::Text(name)) => {
                let name = name.trim().replace(['|', ','], " ");
                if name.is_empty() {
                    return Nav::Stay;
                }
                Nav::Push(Box::new(OrderEdit::new(n, name, Vec::new())))
            }
            (DELETE_ORDER, Answer::Yes) => {
                let mut cs = ChangeSet::one(Change::PutSetting {
                    key: format!("field_order_{n}"),
                    value: String::new(),
                });
                // Deleting the standard order makes All fields standard again.
                if get_setting(cx.st(), setting::FIELD_ORDER) == n.to_string() {
                    cs.push(Change::PutSetting {
                        key: setting::FIELD_ORDER.0.into(),
                        value: "0".into(),
                    });
                }
                if cx.env.field_order == Some(n) {
                    cx.env.field_order = None;
                }
                cx.commit(cs);
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        // The keys at the top; under a rule, the standard
        // order on the left and the saved orders on the right.
        let st = d.st;
        let a = d.area;
        let standard: u8 = get_setting(st, setting::FIELD_ORDER).parse().unwrap_or(0);
        // The keys, from the profile, each named for what it does here.
        let names = [
            (Action::Insert, "Define a new order"),
            (Action::Formats, "Edit this order"),
            (Action::PickList, "Make this the standard order"),
            (Action::ClearDesign, "Delete this saved order"),
            (Action::Open, "Use this order for this session only"),
        ];
        let legend = crate::app::legend(d.keymap, self.section());
        let mut y = a.y + 1;
        for (act, what) in names {
            if let Some((keys, _, _)) = legend.iter().find(|(_, _, acts)| acts.contains(&act)) {
                d.cv.text(a.x + 16, y, &format!("{keys} - {what}"), BODY);
                y += 1;
            }
        }
        let rule = a.y + 6;
        let mid = a.x + a.w / 2;
        d.cv.text(a.x, rule, &"─".repeat(a.w), BODY);
        d.cv.put(a.x - 1, rule, '╟', BODY);
        d.cv.put(a.x + a.w, rule, '╢', BODY);
        d.cv.put(mid, rule, '┬', BODY);
        for y in rule + 1..a.y + a.h {
            d.cv.put(mid, y, '│', BODY);
        }
        let label = crate::widgets::LABEL;
        d.cv.text(
            a.x + 2 + (mid - a.x - 26) / 2,
            rule + 1,
            "Standard custom field order",
            label,
        );
        d.cv.text(
            mid + 2 + (a.x + a.w - mid - 26) / 2,
            rule + 1,
            "Saved custom field orders",
            label,
        );
        let name = match standard {
            0 => "All fields".to_string(),
            n => field_order(st, n).map(|(n, _)| n).unwrap_or_default(),
        };
        d.cv.text_max(a.x + 2, rule + 4, &name, BODY, mid - a.x - 3);
        let list = crate::screen::Rect {
            x: mid + 1,
            y: rule + 3,
            w: a.x + a.w - mid - 1,
            h: a.y + a.h - rule - 3,
        };
        draw_list(
            &mut d.cv,
            list,
            " #  Name                     Fields",
            &self.list,
            ORDERS_MAX as usize + 1,
            &|i| {
                let mark = if i as u8 == standard { "*" } else { " " };
                if i == 0 {
                    return (format!("{mark}-  All fields"), BODY);
                }
                match field_order(st, i as u8) {
                    Some((name, codes)) => (
                        format!("{mark}{i}  {} {:>3}", fit(&name, 24), codes.len()),
                        BODY,
                    ),
                    None => (format!(" {i}"), crate::widgets::DIM),
                }
            },
        );
    }
}

/// One field order: Insert adds the field under the cursor, Delete takes it out.
#[derive(Debug)]
pub struct OrderEdit {
    n: u8,
    name: String,
    codes: Vec<String>,
    list: ListState,
}

impl OrderEdit {
    fn new(n: u8, name: String, codes: Vec<String>) -> OrderEdit {
        OrderEdit {
            n,
            name,
            codes,
            list: ListState::default(),
        }
    }
}

impl Screen for OrderEdit {
    fn section(&self) -> Section {
        Section::FieldOrderEdit
    }
    fn title(&self) -> String {
        format!("Field order {}: {}", self.n, self.name)
    }
    fn status(&self, _: &StationState) -> String {
        "Insert adds the field to the order, Delete takes it out. F2 saves".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let fields = card_fields();
        let code = fields[self.list.cursor].0.to_string();
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                if self.codes.is_empty() {
                    cx.say("An order needs at least one field");
                    return Nav::Stay;
                }
                cx.commit(ChangeSet::one(Change::PutSetting {
                    key: format!("field_order_{}", self.n),
                    value: format!("{}|{}", self.name, self.codes.join(",")),
                }));
                cx.say("Field order saved");
                Nav::Pop
            }
            Some(Action::Insert) => {
                if !self.codes.contains(&code) {
                    self.codes.push(code);
                }
                self.list.act(Action::Down, fields.len());
                Nav::Stay
            }
            Some(Action::Delete) => {
                self.codes.retain(|c| *c != code);
                Nav::Stay
            }
            Some(a) => {
                self.list.act(a, fields.len());
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        let fields = card_fields();
        let a = d.area;
        draw_list(
            &mut d.cv,
            a,
            "Order  Field",
            &self.list,
            fields.len(),
            &|i| {
                let (code, label, _) = &fields[i];
                match self.codes.iter().position(|c| c == code) {
                    Some(p) => (format!("{:>5}  {label}", p + 1), LABEL),
                    None => (format!("       {label}"), BODY),
                }
            },
        );
        let _ = CURSOR;
    }
}
