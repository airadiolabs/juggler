//! `juggler doctor`: every key is recorded, none is acted on.

use std::any::Any;
use std::fmt::Write as _;

use crate::app::Event;
use crate::input::{Chord, KeyInput};
use crate::keymap::{Action, Keymap, Section};
use crate::screen::{Ctx, Draw, Nav, Screen};
use crate::theme::{Role, Style};

/// Keys from the classic inventory (docs/KEYS.md) that no screen binds yet. The doctor probes
/// them too, so one run answers Q-30 for the whole program.
const INVENTORY_PROBES: &[&str] = &[
    "F3",
    "F4",
    "F6",
    "F7",
    "F8",
    "F10",
    "Ctrl-M",
    "Ctrl-J",
    "Ctrl-S",
    "Ctrl-G",
    "Ctrl-T",
    "Ctrl-B",
    "Ctrl-O",
    "Ctrl-PgUp",
    "Ctrl-PgDn",
    "Ctrl-Left",
    "Ctrl-Right",
    "Alt-F3",
    "Alt-F6",
    "Alt-F10",
    "Shift-PrtSc",
    "Alt-M",
    "Alt-A",
    "Alt-B",
    "Alt-C",
    "Alt-D",
    "Alt-F",
    "Alt-G",
    "Alt-H",
    "Alt-I",
    "Alt-N",
    "Alt-O",
    "Alt-R",
    "Alt-S",
    "Alt-U",
    "Alt-1",
    "Alt-2",
    "Alt-3",
    "Alt-4",
    "Alt-5",
    "Alt-6",
    "?",
];

#[derive(Debug)]
pub struct Doctor {
    keys: Vec<(Chord, Vec<String>, bool)>,
    finish: Vec<Chord>,
    finish_presses: u32,
    unexpected: Vec<Chord>,
    close_requests: u32,
    focus_lost: u32,
}

impl Doctor {
    pub fn new(keymap: &Keymap) -> Doctor {
        let mut keys: Vec<(Chord, Vec<String>, bool)> = keymap
            .all_chords()
            .into_iter()
            .map(|(c, uses)| (c, uses, false))
            .collect();
        for k in INVENTORY_PROBES {
            let c = Chord::parse(k).expect("inventory probe parses");
            if !keys.iter().any(|(d, _, _)| *d == c) {
                keys.push((c, vec!["KEYS.md inventory".into()], false));
            }
        }
        let finish = keymap
            .effective(Section::Doctor)
            .into_iter()
            .filter(|(a, _)| *a == Action::Finish)
            .flat_map(|(_, c)| c)
            .collect();
        Doctor {
            keys,
            finish,
            finish_presses: 0,
            unexpected: Vec::new(),
            close_requests: 0,
            focus_lost: 0,
        }
    }

    fn report(&self) -> String {
        let mut s = String::new();
        let arrived = self.keys.iter().filter(|k| k.2).count();
        let _ = writeln!(
            s,
            "juggler doctor: {arrived} of {} classic keys arrived.",
            self.keys.len()
        );
        let _ = writeln!(s, "\nDid not arrive:");
        for (c, uses, ok) in &self.keys {
            if !ok {
                let _ = writeln!(s, "  {:<14} {}", c.to_string(), uses.join(", "));
            }
        }
        let _ = writeln!(s, "\nArrived:");
        for (c, uses, ok) in &self.keys {
            if *ok {
                let _ = writeln!(s, "  {:<14} {}", c.to_string(), uses.join(", "));
            }
        }
        let _ = writeln!(
            s,
            "\nClose requests from the desktop: {}",
            self.close_requests
        );
        let _ = writeln!(s, "Times the window lost focus: {}", self.focus_lost);
        if !self.unexpected.is_empty() {
            let keys: Vec<String> = self.unexpected.iter().map(|c| c.to_string()).collect();
            let _ = writeln!(s, "Other keys pressed: {}", keys.join(" "));
        }
        s
    }
}

/// The report, if `s` is the doctor.
pub fn report(s: &dyn Screen) -> Option<String> {
    let any: &dyn Any = s.as_any()?;
    any.downcast_ref::<Doctor>().map(|d| d.report())
}

/// Close requests and focus changes, if `s` is the doctor. Returns true if it took the event.
pub fn observe(s: &mut dyn Screen, ev: &Event) -> bool {
    let Some(d) = s.as_any_mut().and_then(|a| a.downcast_mut::<Doctor>()) else {
        return false;
    };
    match ev {
        Event::CloseRequested => d.close_requests += 1,
        Event::Focus(false) => d.focus_lost += 1,
        _ => {}
    }
    true
}

impl Screen for Doctor {
    fn section(&self) -> Section {
        Section::Doctor
    }
    fn title(&self) -> String {
        "Doctor".into()
    }
    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
    fn key(&mut self, _: &mut Ctx, _: Option<Action>, k: KeyInput) -> Nav {
        match self.keys.iter_mut().find(|(c, _, _)| *c == k.chord) {
            Some(entry) => entry.2 = true,
            None => {
                if !self.unexpected.contains(&k.chord) {
                    self.unexpected.push(k.chord);
                }
            }
        }
        if self.finish.contains(&k.chord) {
            self.finish_presses += 1;
            if self.finish_presses >= 3 {
                return Nav::Quit;
            }
        } else {
            self.finish_presses = 0;
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let (cols, rows) = (d.area.w, d.area.h + 3);
        let body = Style::new(Role::Body, Role::ListBg);
        let arrived = self.keys.iter().filter(|k| k.2).count();
        d.cv.text(
            2,
            2,
            "Press every key below once. Keys that reach JUGGLER are ticked.",
            body,
        );
        d.cv.text(
            2,
            3,
            "Press the finish key three times in a row to end and print the report.",
            body,
        );
        d.cv.text(
            2,
            4,
            &format!(
                "{arrived} of {} arrived.  Close requests: {}.  Focus lost: {}.",
                self.keys.len(),
                self.close_requests,
                self.focus_lost
            ),
            Style::new(Role::Bright, Role::ListBg),
        );
        let colw = 16;
        let per_col = rows.saturating_sub(9).max(1);
        for (i, (c, _, ok)) in self.keys.iter().enumerate() {
            let (cx, cy) = (2 + (i / per_col) * colw, 6 + i % per_col);
            if cx + colw > cols {
                break;
            }
            let (mark, role) = if *ok {
                ('✓', Role::Bright)
            } else {
                ('·', Role::Dim)
            };
            d.cv.put(cx, cy, mark, Style::new(role, Role::ListBg));
            d.cv.text_max(
                cx + 2,
                cy,
                &c.to_string(),
                Style::new(if *ok { Role::Bright } else { Role::Body }, Role::ListBg),
                colw - 3,
            );
        }
    }
}
