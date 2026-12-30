//! Every screen of the application, by menu.

pub mod across;
pub mod analysis;
pub mod backup;
pub mod browse;
pub mod clocks;
pub mod doctor;
pub mod floating;
pub mod history;
pub mod library;
pub mod libutils;
pub mod manual;
pub mod manualtools;
pub mod menu;
pub mod modal;
pub mod moves;
pub mod notes;
pub mod packets;
pub mod policy;
pub mod printlog;
pub mod report;
pub mod reports;
pub mod runreports;
pub mod schedulers;
pub mod songinfo;
pub mod stations;
pub mod themes;
pub mod users;
pub mod utilities;

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::Rect;
use crate::screen::{Ctx, Draw, Nav, Screen};
use crate::widgets::{PANEL, PANEL_BRIGHT, panel};

/// A screen that is not built yet.
#[derive(Debug)]
pub struct Placeholder {
    pub title: &'static str,
}

impl Screen for Placeholder {
    fn section(&self) -> Section {
        Section::Placeholder
    }
    fn title(&self) -> String {
        self.title.into()
    }
    fn key(&mut self, _: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        if a == Some(Action::Back) {
            Nav::Pop
        } else {
            Nav::Stay
        }
    }
    fn draw(&self, d: &mut Draw) {
        let a = d.area;
        let w = 52.min(a.w.saturating_sub(2));
        let r = Rect {
            x: (a.w - w) / 2,
            y: a.y + a.h / 2 - 3,
            w,
            h: 5,
        };
        panel(&mut d.cv, r, "");
        d.cv.text(r.x + 2, r.y + 1, self.title, PANEL_BRIGHT);
        d.cv.text(
            r.x + 2,
            r.y + 3,
            "Not built yet. Comes in a later milestone.",
            PANEL,
        );
    }
}

/// The screen's keys from the profile, one per line from (`x`, `y`) to the row before `end`:
/// function keys in order, then the rest, Esc last. Moving, editing
/// and choosing keys are left to the legend.
pub fn draw_keys(d: &mut Draw, section: Section, x: usize, y: usize, w: usize, end: usize) {
    let skip = ["Choose", "Move", "Erase", "Clear", "Select"];
    let mut keys: Vec<(String, &str)> = crate::app::legend(d.keymap, section)
        .into_iter()
        .filter(|(_, label, _)| !skip.contains(label))
        .map(|(k, label, _)| (k, label))
        .collect();
    let order = |k: &str| match k.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        Some(n) => n,
        None if k.starts_with("Esc") => 1000,
        None => 100,
    };
    keys.sort_by_key(|(k, _)| order(k));
    for (y, (keys, label)) in (y..end).zip(keys) {
        let n = d.cv.text_max(x, y, &keys, crate::widgets::BRIGHT, 12);
        d.cv.text_max(
            x + n + 1,
            y,
            &format!("- {label}"),
            crate::widgets::BODY,
            w.saturating_sub(n + 1),
        );
    }
}

/// A box of days by hour, shared by the not-scheduled report and the history map:
/// the date and weekday of each row, then each hour's mark in its own cell
/// under the hours. `row(i)` gives row `i`'s date and its 24 marks; `rows` lines show, scrolled
/// to the list's cursor. Returns the box's width.
pub fn draw_day_box(
    d: &mut Draw,
    bx: usize,
    y: usize,
    rows: usize,
    list: &crate::widgets::ListState,
    n: usize,
    row: &dyn Fn(usize) -> (juggler_core::Date, [(char, crate::theme::Style); 24]),
) -> usize {
    let lw = 15;
    let bw = lw + 2 * 24 + 2;
    let cx = bx + 1 + lw;
    let frame = crate::theme::Style::new(crate::theme::Role::Body, crate::theme::Role::ListBg);
    let heads = 3;
    d.cv.single_frame(bx, y, bw, heads + rows + 2, frame);
    draw_hour_heads(d, cx + 1, y + 1, 2);
    d.cv.text(bx + 2, y + 2, "Date       Day", crate::widgets::LABEL);
    for (r, i) in list.visible(n, rows).enumerate() {
        let (date, cells) = row(i);
        let ry = y + 1 + heads + r;
        let on = i == list.cursor;
        let day = format!(" {date} {}", date.weekday().label());
        let style = if on {
            crate::widgets::CURSOR
        } else {
            crate::widgets::BODY
        };
        d.cv.text(bx + 1, ry, &crate::widgets::fit(&day, lw), style);
        for (h, (c, st)) in cells.iter().enumerate() {
            let x = cx + 2 * h;
            d.cv.put(x, ry, '│', frame);
            d.cv.put(x + 1, ry, *c, *st);
        }
    }
    bw
}

/// The screen's keys from the profile flowed across `lines` lines, "F1-Help F5-Options …", as
/// the manual scheduler lists them under its schedule.
pub fn draw_key_lines(d: &mut Draw, section: Section, x: usize, y: usize, w: usize, lines: usize) {
    // Moving, choosing and editing are left to the frame's legend, as in draw_keys.
    let skip = ["Choose", "Move", "Erase", "Clear", "Select"];
    let items: Vec<String> = crate::app::legend(d.keymap, section)
        .into_iter()
        .filter(|(_, label, _)| !skip.contains(label))
        .map(|(k, label, _)| format!("{k}-{label}"))
        .collect();
    let (mut line, mut col) = (0, 0);
    for it in items {
        let n = it.chars().count();
        if col > 0 && col + 1 + n > w {
            line += 1;
            col = 0;
        }
        if line >= lines {
            break;
        }
        let at = if col == 0 { col } else { col + 1 };
        let (k, label) = it.split_once('-').unwrap_or((&it, ""));
        d.cv.text(x + at, y + line, k, crate::widgets::BRIGHT);
        d.cv.text(
            x + at + k.chars().count(),
            y + line,
            &format!("-{label}"),
            crate::widgets::BODY,
        );
        col = at + n;
    }
}

/// The 24 hours over a week grid, headed as follows: in the
/// station's 12-hour style 12, 1 … 11 on row `y` over M, A … N, P … on the row below; in
/// 24-hour style 00–23 on the row below. One hour every `cw` columns from `x`. Cells too
/// narrow for two digits stack them: tens on row `y`, units below, then M, A, N, P.
pub fn draw_hour_heads(d: &mut Draw, x: usize, y: usize, cw: usize) {
    use juggler_core::report::{get_setting, setting};
    let twelve = get_setting(d.st, setting::TIME_STYLE) != "24h";
    let label = crate::widgets::LABEL;
    for h in 0..24u8 {
        let hx = x + h as usize * cw;
        if cw < 3 {
            let n = if twelve {
                match h % 12 {
                    0 => 12,
                    n => n,
                }
            } else {
                h
            };
            if n >= 10 {
                d.cv.text(hx, y, &(n / 10).to_string(), label);
            }
            d.cv.text(hx, y + 1, &(n % 10).to_string(), label);
            if twelve {
                let half = match h {
                    0 => "M",
                    12 => "N",
                    1..12 => "A",
                    _ => "P",
                };
                d.cv.text(hx, y + 2, half, label);
            }
        } else if twelve {
            let n = match h % 12 {
                0 => 12,
                n => n,
            };
            let half = match h {
                0 => "M",
                12 => "N",
                1..12 => "A",
                _ => "P",
            };
            d.cv.text(hx, y, &format!("{n:<2}"), crate::widgets::LABEL);
            d.cv.text(hx, y + 1, half, crate::widgets::LABEL);
        } else {
            d.cv.text(hx, y + 1, &format!("{h:02}"), crate::widgets::LABEL);
        }
    }
}

/// A centred panel `w` × `h` inside the body.
pub fn centered(a: Rect, w: usize, h: usize) -> Rect {
    let w = w.min(a.w.saturating_sub(2));
    let h = h.min(a.h);
    Rect {
        x: a.x + (a.w - w) / 2,
        y: a.y + (a.h - h) / 2,
        w,
        h,
    }
}
