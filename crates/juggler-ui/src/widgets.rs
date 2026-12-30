//! Building blocks shared by the screens: a scrolling list, a form of fields, and a cell grid.
//! Each takes actions, never keys (rule 6), and draws with theme roles only.

use std::cell::Cell;

use crate::grid::Canvas;
use crate::input::KeyInput;
use crate::keymap::Action;
use crate::screen::Rect;
use crate::theme::{Role, Style};

pub const BODY: Style = Style::new(Role::Body, Role::ListBg);
pub const BRIGHT: Style = Style::new(Role::Bright, Role::ListBg);
pub const PANEL: Style = Style::new(Role::Body, Role::ListBg);
pub const PANEL_BRIGHT: Style = Style::new(Role::Bright, Role::ListBg);
pub const LABEL: Style = Style::new(Role::Label, Role::ListBg);
pub const CURSOR: Style = Style::new(Role::CursorFg, Role::CursorBg);
pub const HEADER: Style = Style::new(Role::TitleFg, Role::TitleBg);
pub const WARN: Style = Style::new(Role::Warning, Role::ListBg);
pub const DIM: Style = Style::new(Role::Dim, Role::ListBg);
pub const FIELD: Style = Style::new(Role::White, Role::FieldBg);

/// Pad or cut `s` to exactly `w` characters.
pub fn fit(s: &str, w: usize) -> String {
    let mut out: String = s.chars().take(w).collect();
    let n = out.chars().count();
    out.extend(std::iter::repeat_n(' ', w - n));
    out
}

// ------------------------------------------------------------------ list

thread_local! {
    /// Rows a list moves on PgUp/PgDn: the body height of the grid, set by the app before each
    /// key. Paging depends only on the keys and the grid size, never on what was drawn, so keys
    /// typed ahead mean the same as keys typed one frame at a time (rule 1).
    static PAGE: Cell<usize> = const { Cell::new(20) };
}

thread_local! {
    /// The name in the frame's badge for the frame being drawn, set by the app before the
    /// screens draw: a panel with the same title leaves it out rather than say it twice.
    static BADGE: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

pub fn set_badge(title: &str) {
    BADGE.with(|b| {
        let mut b = b.borrow_mut();
        b.clear();
        b.push_str(title);
    });
}

fn is_badge(title: &str) -> bool {
    BADGE.with(|b| b.borrow().eq_ignore_ascii_case(title.trim()))
}

pub fn set_page(rows: usize) {
    PAGE.with(|p| p.set(rows.max(1)));
}

fn page() -> usize {
    PAGE.with(|p| p.get())
}

/// Cursor and scroll position of a scrolling list.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ListState {
    pub cursor: usize,
    top: usize,
}

impl ListState {
    pub fn at(cursor: usize) -> ListState {
        ListState { cursor, top: 0 }
    }

    /// Move for a navigation action. Returns false if the action is not navigation.
    pub fn act(&mut self, a: Action, len: usize) -> bool {
        let page = page();
        if len == 0 {
            self.cursor = 0;
            self.top = 0;
            return matches!(
                a,
                Action::Up
                    | Action::Down
                    | Action::PageUp
                    | Action::PageDown
                    | Action::Home
                    | Action::End
                    | Action::FirstRow
                    | Action::LastRow
            );
        }
        let last = len - 1;
        self.cursor = match a {
            Action::Up => self.cursor.saturating_sub(1),
            Action::Down => (self.cursor + 1).min(last),
            Action::PageUp => self.cursor.saturating_sub(page),
            Action::PageDown => (self.cursor + page).min(last),
            // Home / End: top / bottom visible row (SPEC section 4).
            Action::Home => self.top.min(last),
            Action::End => (self.top + page - 1).min(last),
            Action::FirstRow => 0,
            Action::LastRow => last,
            _ => return false,
        };
        self.follow(page);
        true
    }

    fn follow(&mut self, page: usize) {
        if self.cursor < self.top {
            self.top = self.cursor;
        }
        if self.cursor >= self.top + page {
            self.top = self.cursor + 1 - page;
        }
    }

    pub fn clamp(&mut self, len: usize) {
        self.cursor = self.cursor.min(len.saturating_sub(1));
        self.follow(page());
    }

    /// The rows to draw in `height` lines. Drawing never changes the list: a pane shorter than
    /// the page scrolls locally to keep the cursor in view.
    pub fn visible(&self, len: usize, height: usize) -> std::ops::Range<usize> {
        let height = height.max(1);
        let mut top = self.top;
        if self.cursor < top {
            top = self.cursor;
        }
        if self.cursor >= top + height {
            top = self.cursor + 1 - height;
        }
        top = top.min(len.saturating_sub(height.min(len)));
        top..len.min(top + height)
    }

    /// "n of N"
    pub fn counter(&self, len: usize) -> String {
        if len == 0 {
            "0 of 0".into()
        } else {
            format!("{} of {len}", self.cursor + 1)
        }
    }
}

/// Draw a list in `r`: one header line, then rows; the cursor row is highlighted. `row` gives
/// the text and style of row `i`.
pub fn draw_list(
    cv: &mut Canvas,
    r: Rect,
    header: &str,
    st: &ListState,
    len: usize,
    row: &dyn Fn(usize) -> (String, Style),
) {
    cv.fill(r.x, r.y, r.w, r.h, BODY);
    // The counter keeps its place at the right; the header stops a space short of it.
    let counter = st.counter(len);
    let cw = counter.chars().count() + 1;
    cv.fill(r.x, r.y, r.w, 1, HEADER);
    let hw = r.w.saturating_sub(cw + 1);
    cv.text_max(r.x, r.y, &fit(header, hw), HEADER, hw);
    cv.text((r.x + r.w).saturating_sub(cw), r.y, &counter, HEADER);
    let rows = r.h.saturating_sub(1);
    for (line, i) in st.visible(len, rows).enumerate() {
        let (text, style) = row(i);
        let style = if i == st.cursor { CURSOR } else { style };
        cv.text_max(r.x, r.y + 1 + line, &fit(&text, r.w), style, r.w);
    }
}

// ------------------------------------------------------------------ form

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Free text up to this many characters.
    Text(usize),
    /// Codes: letters are upper-cased.
    Upper(usize),
    /// Digits only, up to this many.
    Digits(usize),
    /// Space cycles the options; typing a letter picks the option starting with it.
    Toggle(Vec<&'static str>),
    /// Shown, not edited.
    Fixed,
    /// Typed text shown as `*` (a password).
    Secret(usize),
}

impl Kind {
    pub fn width(&self) -> usize {
        match self {
            Kind::Text(n) | Kind::Upper(n) | Kind::Digits(n) | Kind::Secret(n) => *n,
            Kind::Toggle(o) => o.iter().map(|s| s.len()).max().unwrap_or(1),
            Kind::Fixed => 24,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub label: String,
    pub kind: Kind,
    pub value: Vec<char>,
}

impl Field {
    pub fn new(label: &str, kind: Kind, value: &str) -> Field {
        Field {
            label: label.into(),
            kind,
            value: value.chars().collect(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Form {
    pub fields: Vec<Field>,
    pub focus: usize,
    pub cursor: usize,
    /// A custom field order: Tab and Shift-Tab visit only these fields, in this
    /// order; the arrow keys still reach every field.
    pub order: Option<Vec<usize>>,
}

impl Form {
    pub fn new(fields: Vec<Field>) -> Form {
        let mut f = Form {
            fields,
            focus: 0,
            cursor: 0,
            order: None,
        };
        f.focus = f
            .fields
            .iter()
            .position(|x| x.kind != Kind::Fixed)
            .unwrap_or(0);
        f.cursor = f.len_of(f.focus);
        f
    }

    fn len_of(&self, i: usize) -> usize {
        self.fields.get(i).map(|f| f.value.len()).unwrap_or(0)
    }

    pub fn get(&self, i: usize) -> String {
        self.fields[i].value.iter().collect()
    }

    pub fn set(&mut self, i: usize, v: &str) {
        self.fields[i].value = v.chars().collect();
        if i == self.focus {
            self.cursor = self.cursor.min(self.fields[i].value.len());
        }
    }

    pub fn focus_on(&mut self, i: usize) {
        self.focus = i.min(self.fields.len().saturating_sub(1));
        self.cursor = self.len_of(self.focus);
    }

    /// Tab within the custom order, if there is one. A field outside the order goes to the
    /// order's first field.
    fn ordered(&mut self, forward: bool) -> bool {
        let Some(order) = self.order.as_ref().filter(|o| !o.is_empty()) else {
            return false;
        };
        let n = order.len();
        let next = match order.iter().position(|i| *i == self.focus) {
            Some(p) if forward => order[(p + 1) % n],
            Some(p) => order[(p + n - 1) % n],
            None => order[0],
        };
        self.focus = next.min(self.fields.len().saturating_sub(1));
        self.cursor = self.len_of(self.focus);
        true
    }

    fn step(&mut self, forward: bool) {
        let n = self.fields.len();
        for _ in 0..n {
            self.focus = if forward {
                (self.focus + 1) % n
            } else {
                (self.focus + n - 1) % n
            };
            if self.fields[self.focus].kind != Kind::Fixed {
                break;
            }
        }
        self.cursor = self.len_of(self.focus);
    }

    /// Handle editing and moving. Returns false for anything the form does not use.
    pub fn act(&mut self, a: Option<Action>, k: KeyInput) -> bool {
        if self.fields.is_empty() {
            return false;
        }
        let kind = self.fields[self.focus].kind.clone();
        match a {
            Some(Action::NextField) if self.ordered(true) => {}
            Some(Action::PrevField) if self.ordered(false) => {}
            Some(Action::NextField) | Some(Action::Down) => self.step(true),
            Some(Action::PrevField) | Some(Action::Up) => self.step(false),
            Some(Action::Home) => self.focus_on(0),
            Some(Action::End) => self.focus_on(self.fields.len() - 1),
            // Left and Right cross to the neighbouring field at the edge (SPEC section 4).
            Some(Action::Left) => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                } else if self.focus > 0 {
                    self.step(false);
                }
            }
            Some(Action::Right) => {
                if self.cursor < self.len_of(self.focus) {
                    self.cursor += 1;
                } else if self.focus + 1 < self.fields.len() {
                    self.step(true);
                    self.cursor = 0;
                }
            }
            Some(Action::Toggle) => match &kind {
                Kind::Toggle(opts) => {
                    let cur = self.get(self.focus);
                    let i = opts
                        .iter()
                        .position(|o| *o == cur)
                        .map(|i| (i + 1) % opts.len())
                        .unwrap_or(0);
                    let v = opts[i];
                    self.set(self.focus, v);
                }
                _ => return self.type_char(&kind, ' '),
            },
            Some(Action::Backspace) => {
                if self.cursor > 0 && !matches!(kind, Kind::Toggle(_) | Kind::Fixed) {
                    self.cursor -= 1;
                    self.fields[self.focus].value.remove(self.cursor);
                }
            }
            Some(Action::Delete) => {
                if self.cursor < self.len_of(self.focus)
                    && !matches!(kind, Kind::Toggle(_) | Kind::Fixed)
                {
                    self.fields[self.focus].value.remove(self.cursor);
                }
            }
            Some(Action::ClearField) => {
                if !matches!(kind, Kind::Toggle(_) | Kind::Fixed) {
                    self.fields[self.focus].value.clear();
                    self.cursor = 0;
                }
            }
            Some(_) => return false,
            None => match k.text.filter(|c| !c.is_control()) {
                Some(c) => return self.type_char(&kind, c),
                None => return false,
            },
        }
        true
    }

    fn type_char(&mut self, kind: &Kind, c: char) -> bool {
        let f = &mut self.fields[self.focus];
        let (ok, c) = match kind {
            Kind::Text(n) | Kind::Secret(n) => (f.value.len() < *n, c),
            Kind::Upper(n) => (
                f.value.len() < *n && !c.is_whitespace(),
                c.to_ascii_uppercase(),
            ),
            Kind::Digits(n) => (f.value.len() < *n && c.is_ascii_digit(), c),
            Kind::Toggle(opts) => {
                if let Some(o) = opts
                    .iter()
                    .find(|o| o.to_ascii_lowercase().starts_with(c.to_ascii_lowercase()))
                {
                    f.value = o.chars().collect();
                    self.cursor = f.value.len();
                }
                return true;
            }
            Kind::Fixed => (false, c),
        };
        if ok {
            f.value.insert(self.cursor.min(f.value.len()), c);
            self.cursor += 1;
        }
        true
    }

    /// Draw fields one per line from (`x`, `y`), labels `label_w` wide.
    pub fn draw(&self, cv: &mut Canvas, x: usize, y: usize, label_w: usize) {
        self.draw_columns(cv, x, y, label_w, usize::MAX, 0);
    }

    /// Draw fields down columns of `rows` lines each, columns `col_w` apart.
    pub fn draw_columns(
        &self,
        cv: &mut Canvas,
        x0: usize,
        y0: usize,
        label_w: usize,
        rows: usize,
        col_w: usize,
    ) {
        let rows = rows.max(1);
        for (i, f) in self.fields.iter().enumerate() {
            let (row, x) = (y0 + i % rows, x0 + (i / rows) * col_w);
            // The label, dotted out to its field; one too long is cut a space short of it.
            if label_w > 0 {
                cv.text(x, row, &fit(&dotted(&f.label, label_w), label_w), LABEL);
            }
            let w = f.kind.width();
            let v: String = if matches!(f.kind, Kind::Secret(_)) {
                "*".repeat(f.value.len())
            } else {
                f.value.iter().collect()
            };
            let style = if f.kind == Kind::Fixed {
                PANEL_BRIGHT
            } else {
                FIELD
            };
            // A field never runs into the screen's frame: on a narrow screen it shows what fits.
            let room = cv.grid.cols().saturating_sub(3 + x + label_w);
            let shown = (w + 1).min(room);
            cv.text(x + label_w, row, &fit(&v, shown), style);
            if i == self.focus && f.kind != Kind::Fixed {
                if matches!(f.kind, Kind::Toggle(_)) {
                    cv.text(x + label_w, row, &fit(&v, w.min(shown)), CURSOR);
                } else {
                    let ch = match f.value.get(self.cursor) {
                        Some(_) if matches!(f.kind, Kind::Secret(_)) => '*',
                        Some(c) => *c,
                        None => ' ',
                    };
                    cv.put(
                        x + label_w + self.cursor.min(shown.saturating_sub(1)),
                        row,
                        ch,
                        CURSOR,
                    );
                }
            }
        }
    }
}

/// Where one field of a form goes on a laid-out screen (the song card and the like).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub field: usize,
    /// Where its label goes, and how it is drawn.
    pub label: (usize, usize),
    pub look: SlotLook,
    /// Where its value goes, and how many columns it shows.
    pub value: (usize, usize),
    pub width: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotLook {
    /// On a blue band, above or beside the value.
    Band,
    /// Dotted to this width ("Mood ·····"), on black.
    Leader(usize),
    /// The label as it is, on black.
    Plain,
    /// No label: the screen draws its own.
    Hidden,
}

/// Label bands and leaders on a laid-out screen.
pub const BAND: Style = Style::new(Role::Bright, Role::PanelBg);

/// A label dotted out to its value: "Mood ······". One too long for `w` is cut a space short of it.
pub fn dotted(label: &str, w: usize) -> String {
    if w == 0 {
        return String::new();
    }
    let mut t: String = label.chars().take(w - 1).collect();
    let n = t.chars().count();
    if n + 1 < w {
        t.push(' ');
        t.extend(std::iter::repeat_n('·', w - n - 2));
    }
    t
}

impl Form {
    /// Draw the fields at their slots, offset by (`x0`, `y0`). A value longer than its slot
    /// shows the part round the cursor.
    pub fn draw_slots(&self, cv: &mut Canvas, x0: usize, y0: usize, slots: &[Slot]) {
        for s in slots {
            let Some(f) = self.fields.get(s.field) else {
                continue;
            };
            let (lx, ly) = (x0 + s.label.0, y0 + s.label.1);
            match s.look {
                SlotLook::Band => {
                    cv.text(lx, ly, &f.label, BAND);
                }
                SlotLook::Leader(w) => {
                    cv.text(lx, ly, &fit(&dotted(&f.label, w), w), LABEL);
                }
                SlotLook::Plain => {
                    cv.text(lx, ly, &f.label, LABEL);
                }
                SlotLook::Hidden => {}
            }
            let (vx, vy) = (x0 + s.value.0, y0 + s.value.1);
            let w = s.width.max(1);
            let chars: Vec<char> = if matches!(f.kind, Kind::Secret(_)) {
                vec!['*'; f.value.len()]
            } else {
                f.value.clone()
            };
            let focused = s.field == self.focus && f.kind != Kind::Fixed;
            // The window over the value: from the start, or ending at the cursor.
            let start = if focused && self.cursor >= w {
                self.cursor + 1 - w
            } else {
                0
            };
            let shown: String = chars.iter().skip(start).take(w).collect();
            let style = if f.kind == Kind::Fixed {
                Style::new(Role::Bright, Role::FieldBg)
            } else {
                FIELD
            };
            cv.text(vx, vy, &fit(&shown, w), style);
            if focused {
                if matches!(f.kind, Kind::Toggle(_)) {
                    cv.text(vx, vy, &fit(&shown, w), CURSOR);
                } else {
                    let ch = chars.get(self.cursor).copied().unwrap_or(' ');
                    cv.put(vx + self.cursor - start, vy, ch, CURSOR);
                }
            }
        }
    }
}

// ------------------------------------------------------------------ grid

/// A table of short text cells with a cell cursor: 7 × 24 grids and the like.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    pub row_labels: Vec<String>,
    pub col_labels: Vec<String>,
    pub cells: Vec<Vec<String>>,
    /// Characters a cell may hold.
    pub max: usize,
    pub r: usize,
    pub c: usize,
    /// For toggle grids: the mark of a set cell.
    pub mark: Option<&'static str>,
    pub upper: bool,
    /// Rows two lines apart, leaving a line between them for the screen to rule.
    pub spaced: bool,
    /// Columns of their own widths and lengths, where a grid mixes a name with numbers;
    /// empty, every column is `cw` wide and holds `max`.
    pub widths: Vec<usize>,
    pub maxes: Vec<usize>,
    /// Rows drawn at most, scrolling to keep the cursor in sight; 0 draws them all.
    pub shown: usize,
}

pub const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

impl Grid {
    pub fn new(row_labels: Vec<String>, col_labels: Vec<String>, max: usize) -> Grid {
        let cells = vec![vec![String::new(); col_labels.len()]; row_labels.len()];
        Grid {
            row_labels,
            col_labels,
            cells,
            max,
            r: 0,
            c: 0,
            mark: None,
            upper: true,
            spaced: false,
            widths: Vec::new(),
            maxes: Vec::new(),
            shown: 0,
        }
    }

    /// A weekday × hour grid.
    pub fn week(max: usize) -> Grid {
        Grid::new(
            WEEKDAYS.iter().map(|s| s.to_string()).collect(),
            (0..24).map(|h| h.to_string()).collect(),
            max,
        )
    }

    pub fn get(&self, r: usize, c: usize) -> &str {
        &self.cells[r][c]
    }

    fn cur(&mut self) -> &mut String {
        &mut self.cells[self.r][self.c]
    }

    /// Handle moving, copying and typing. Returns false for anything else.
    pub fn act(&mut self, a: Option<Action>, k: KeyInput) -> bool {
        let (rows, cols) = (
            self.cells.len(),
            self.cells.first().map(|r| r.len()).unwrap_or(0),
        );
        if rows == 0 || cols == 0 {
            return false;
        }
        match a {
            Some(Action::Up) => self.r = self.r.saturating_sub(1),
            Some(Action::Down) => self.r = (self.r + 1).min(rows - 1),
            Some(Action::Left) => self.c = self.c.saturating_sub(1),
            Some(Action::Right) => self.c = (self.c + 1).min(cols - 1),
            Some(Action::Home) => self.c = 0,
            Some(Action::End) => self.c = cols - 1,
            Some(Action::FirstRow) => self.r = 0,
            Some(Action::LastRow) => self.r = rows - 1,
            Some(Action::CopyAbove) => {
                if self.r > 0 {
                    let v = self.cells[self.r - 1][self.c].clone();
                    *self.cur() = v;
                }
            }
            Some(Action::CopyLeft) => {
                if self.c > 0 {
                    let v = self.cells[self.r][self.c - 1].clone();
                    *self.cur() = v;
                }
            }
            Some(Action::CopyRow) => {
                if self.r > 0 {
                    self.cells[self.r] = self.cells[self.r - 1].clone();
                }
            }
            Some(Action::Toggle) => match self.mark {
                Some(m) => {
                    let set = self.cur().is_empty();
                    *self.cur() = if set { m.to_string() } else { String::new() };
                }
                None => return false,
            },
            Some(Action::Backspace) => {
                self.cur().pop();
            }
            Some(Action::Delete) | Some(Action::ClearField) => self.cur().clear(),
            Some(_) => return false,
            None => {
                let Some(c) = k.text.filter(|c| !c.is_control() && !c.is_whitespace()) else {
                    return false;
                };
                if self.mark.is_some() {
                    return false;
                }
                let c = if self.upper {
                    c.to_ascii_uppercase()
                } else {
                    c
                };
                let max = self.maxes.get(self.c).copied().unwrap_or(self.max);
                let cell = self.cur();
                if cell.chars().count() >= max {
                    cell.clear();
                }
                cell.push(c);
                // A full cell moves on, so a row of codes can be typed straight through.
                if cell.chars().count() >= max && self.c + 1 < cols {
                    self.c += 1;
                }
            }
        }
        true
    }

    /// Draw at (`x`, `y`) with `label_w` for row labels and `cw` per cell.
    pub fn draw(
        &self,
        cv: &mut Canvas,
        x: usize,
        y: usize,
        label_w: usize,
        cw: usize,
        style_of: &dyn Fn(usize, usize) -> crate::theme::Style,
    ) {
        // A grid wider than the screen's frame allows moves left, then narrows its row labels,
        // so 24 hours of three-column cells still fit the 80-column text screen.
        let n = self.col_labels.len();
        let width = |c: usize| self.widths.get(c).copied().unwrap_or(cw);
        let at = |c: usize| (0..c).map(width).sum::<usize>();
        let total = at(n);
        let limit = cv.grid.cols().saturating_sub(1);
        let (mut x, mut label_w) = (x, label_w);
        while x + label_w + total > limit && x > 1 {
            x -= 1;
        }
        while x + label_w + total > limit && label_w > 4 {
            label_w -= 1;
        }
        for (c, l) in self.col_labels.iter().enumerate() {
            let shown = if width(c) <= 2 && c % 2 == 1 && l.len() > 1 {
                String::new()
            } else {
                l.clone()
            };
            cv.text(x + label_w + at(c), y, &fit(&shown, width(c)), LABEL);
        }
        let step = if self.spaced { 2 } else { 1 };
        let first = if self.shown > 0 {
            (self.r + 1).saturating_sub(self.shown)
        } else {
            0
        };
        let last = if self.shown > 0 {
            first + self.shown
        } else {
            usize::MAX
        };
        for (r, l) in self.row_labels.iter().enumerate() {
            if r < first || r >= last {
                continue;
            }
            let row = y + 1 + (r - first) * step;
            cv.text(x, row, &fit(l, label_w), LABEL);
            for c in 0..self.col_labels.len() {
                let v = &self.cells[r][c];
                let shown = if v.is_empty() {
                    "·".to_string()
                } else {
                    v.clone()
                };
                let style = if r == self.r && c == self.c {
                    CURSOR
                } else {
                    style_of(r, c)
                };
                cv.text(
                    x + label_w + at(c),
                    row,
                    &fit(&shown, width(c).saturating_sub(1).max(1)),
                    style,
                );
            }
        }
    }
}

/// A dialog over the screen: a black box with a single line round it and, given a title, a
/// red title bar across its first row. Returns the row its contents start on.
pub fn dialog(cv: &mut Canvas, r: Rect, title: Option<&str>) -> usize {
    let r = inside_frame(cv, r);
    cv.single_frame(r.x, r.y, r.w, r.h, Style::new(Role::White, Role::ListBg));
    let Some(t) = title else {
        return r.y + 1;
    };
    cv.fill(r.x + 1, r.y + 1, r.w.saturating_sub(2), 1, HEADER);
    let t = fit(t, r.w.saturating_sub(4));
    let t = t.trim_end();
    let tx = r.x + 1 + (r.w.saturating_sub(2 + t.chars().count())) / 2;
    cv.text(tx, r.y + 1, t, HEADER);
    r.y + 2
}

/// A box laid out wider than the screen's frame allows moves left, then narrows to fit.
fn inside_frame(cv: &Canvas, r: Rect) -> Rect {
    let limit = cv.grid.cols().saturating_sub(1);
    let mut r = r;
    if r.x + r.w > limit {
        r.x = limit.saturating_sub(r.w).max(1);
        r.w = r.w.min(limit - r.x);
    }
    r
}

/// A framed panel with a title, filling `r`.
pub fn panel(cv: &mut Canvas, r: Rect, title: &str) {
    let r = inside_frame(cv, r);
    // A panel as wide as the screen is the screen: it sits inside the screen's frame, and its
    // name is already in the frame's badge.
    if r.w + 6 >= cv.grid.cols() {
        cv.fill(r.x, r.y, r.w, r.h, PANEL);
        return;
    }
    cv.frame(r.x, r.y, r.w, r.h, PANEL);
    if !title.is_empty() && !is_badge(title) {
        let t = format!(" {title} ");
        let tx = r.x + (r.w.saturating_sub(t.chars().count())) / 2;
        cv.text(tx, r.y, &t, PANEL_BRIGHT);
    }
}
