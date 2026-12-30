//! Modals: a yes/no confirmation, a one-line prompt, a pick list, and help.

use crate::input::KeyInput;
use crate::keymap::{Action, Keymap, Section};
use crate::screen::{Answer, Ctx, Draw, Nav, Screen};
use crate::screens::centered;
use crate::widgets::{BODY, BRIGHT, Field, Form, Kind, ListState, dialog, draw_list};

/// F2 confirms, Esc cancels (SPEC section 4).
#[derive(Debug)]
pub struct Confirm {
    pub text: String,
    pub id: u32,
}

impl Screen for Confirm {
    fn section(&self) -> Section {
        Section::Confirm
    }
    fn title(&self) -> String {
        "Confirm".into()
    }
    fn modal(&self) -> bool {
        true
    }
    fn key(&mut self, _: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        match a {
            Some(Action::Commit) => Nav::Answer(self.id, Answer::Yes),
            Some(Action::Back) => Nav::Pop,
            _ => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        let lines: Vec<&str> = self.text.lines().collect();
        let w = lines
            .iter()
            .map(|l| l.chars().count())
            .max()
            .unwrap_or(10)
            .max(30)
            + 4;
        let r = centered(d.area, w, lines.len() + 6);
        let top = dialog(&mut d.cv, r, Some("Confirm"));
        for (i, l) in lines.iter().enumerate() {
            d.cv.text_max(r.x + 2, top + 1 + i, l, BODY, r.w - 4);
        }
        d.cv.text(r.x + 2, r.y + r.h - 2, "F2 confirms, Esc cancels", BRIGHT);
    }
}

#[derive(Debug)]
pub struct Prompt {
    form: Form,
    id: u32,
}

impl Prompt {
    pub fn new(label: String, value: &str, max: usize, id: u32) -> Prompt {
        Prompt {
            form: Form::new(vec![Field::new(&label, Kind::Text(max.max(1)), value)]),
            id,
        }
    }
}

impl Screen for Prompt {
    fn section(&self) -> Section {
        Section::Prompt
    }
    fn title(&self) -> String {
        self.form.fields[0].label.clone()
    }
    fn modal(&self) -> bool {
        true
    }
    fn key(&mut self, _: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Commit) | Some(Action::Open) => {
                Nav::Answer(self.id, Answer::Text(self.form.get(0)))
            }
            Some(Action::Back) => Nav::Pop,
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        // The question is the title bar; the field sits on its own below it.
        let f = &self.form.fields[0];
        let w = (f.label.chars().count() + 6).max(f.kind.width() + 6);
        let r = centered(d.area, w.max(34), 6);
        let top = dialog(&mut d.cv, r, Some(&f.label));
        self.form.draw(&mut d.cv, r.x + 2, top + 1, 0);
    }
}

#[derive(Debug)]
pub struct Pick {
    title: String,
    items: Vec<String>,
    list: ListState,
    id: u32,
}

impl Pick {
    pub fn new(title: String, items: Vec<String>, cursor: usize, id: u32) -> Pick {
        Pick {
            title,
            items,
            list: ListState::at(cursor),
            id,
        }
    }
}

impl Screen for Pick {
    fn section(&self) -> Section {
        Section::Pick
    }
    fn title(&self) -> String {
        self.title.clone()
    }
    fn modal(&self) -> bool {
        true
    }
    fn key(&mut self, _: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        match a {
            Some(Action::Open) if !self.items.is_empty() => {
                Nav::Answer(self.id, Answer::Picked(self.list.cursor))
            }
            Some(Action::Back) => Nav::Pop,
            Some(a) => {
                self.list.act(a, self.items.len());
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        let w = self
            .items
            .iter()
            .map(|s| s.chars().count())
            .max()
            .unwrap_or(10)
            // The title shares its row with the counter.
            .max(
                self.title.chars().count()
                    + self.list.counter(self.items.len()).chars().count()
                    + 2,
            )
            + 4;
        let h = (self.items.len() + 3).min(d.area.h);
        let r = centered(d.area, w.max(24), h);
        // The list's own header row is the title bar.
        dialog(&mut d.cv, r, None);
        let inner = crate::screen::Rect {
            x: r.x + 1,
            y: r.y + 1,
            w: r.w - 2,
            h: r.h - 2,
        };
        draw_list(
            &mut d.cv,
            inner,
            &self.title,
            &self.list,
            self.items.len(),
            &|i| (self.items[i].clone(), BODY),
        );
    }
}

/// F1: every key that works on the screen below, with what it does.
#[derive(Debug)]
pub struct Help {
    of: Section,
    lines: Vec<String>,
    list: ListState,
}

impl Help {
    pub fn new(keymap: &Keymap, of: Section) -> Help {
        let mut lines = Vec::new();
        for (a, chords) in keymap.effective(of) {
            let keys: Vec<String> = chords.iter().map(|c| c.to_string()).collect();
            lines.push(format!(
                "{:<22} {}",
                keys.join("  "),
                a.name().replace('_', " ")
            ));
        }
        for (a, chords) in keymap.effective(Section::App) {
            let keys: Vec<String> = chords.iter().map(|c| c.to_string()).collect();
            lines.push(format!(
                "{:<22} {}",
                keys.join("  "),
                a.name().replace('_', " ")
            ));
        }
        Help {
            of,
            lines,
            list: ListState::default(),
        }
    }
}

impl Screen for Help {
    fn section(&self) -> Section {
        Section::Help
    }
    fn title(&self) -> String {
        format!(
            "Help: {}",
            crate::keymap::spec(self.of).name.replace('_', " ")
        )
    }
    fn modal(&self) -> bool {
        true
    }
    fn key(&mut self, _: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(a) => {
                self.list.act(a, self.lines.len());
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 64, d.area.h.saturating_sub(2));
        dialog(&mut d.cv, r, None);
        let inner = crate::screen::Rect {
            x: r.x + 1,
            y: r.y + 1,
            w: r.w - 2,
            h: r.h - 2,
        };
        draw_list(
            &mut d.cv,
            inner,
            "Key                    Does",
            &self.list,
            self.lines.len(),
            &|i| (self.lines[i].clone(), BODY),
        );
    }
}
