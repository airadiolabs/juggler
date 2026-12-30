//! Test doubles shared by tests and benchmarks.

use std::sync::{Arc, Mutex};

use juggler_core::{ChangeSet, Date, StationState};
use juggler_store::ChangeSink;

use crate::app::{App, Effect, Event, Mode};
use crate::grid::Grid;
use crate::input::KeyInput;
use crate::keymap::Keymap;
use crate::screen::{Env, InlineJobs};
use crate::theme::Theme;

/// Records submitted change sets; the test decides when they are "saved".
#[derive(Clone, Default)]
pub struct RecordingSink {
    pub sets: Arc<Mutex<Vec<ChangeSet>>>,
}

impl ChangeSink for RecordingSink {
    fn submit(&mut self, set: ChangeSet) -> u64 {
        let mut s = self.sets.lock().unwrap();
        s.push(set);
        s.len() as u64
    }
    fn flush(&mut self) {}
}

/// Deterministic pseudo-random numbers for generated key streams (xorshift64*).
/// Not a general-purpose RNG; the engine gets its seeded generator from elsewhere.
pub struct Lcg(pub u64);

impl Lcg {
    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

/// Parse a key as tests write it: a single character is typed as that character, anything
/// else is profile syntax (`F2`, `Ctrl-M`, `Esc`).
pub fn key(s: &str) -> KeyInput {
    let mut cs = s.chars();
    match (cs.next(), cs.next()) {
        (Some(c), None) => KeyInput::char(c),
        _ => KeyInput::parse(s).unwrap_or_else(|e| panic!("{e}")),
    }
}

/// An app with in-memory store and jobs that run on the spot: everything a test needs to drive
/// the UI key by key.
pub struct Harness {
    pub app: App,
    pub jobs: InlineJobs,
    pub sink: RecordingSink,
    pub effects: Vec<Effect>,
    /// Render after every key at this size, so a screen that cannot draw fails the test.
    pub render_each: Option<(usize, usize)>,
}

impl Harness {
    pub fn new(st: StationState, today: Date) -> Harness {
        Harness::with_mode(st, today, Mode::Normal)
    }

    pub fn with_mode(st: StationState, today: Date, mode: Mode) -> Harness {
        let jobs = InlineJobs::default();
        let sink = RecordingSink::default();
        let app = App::new(
            Keymap::classic(),
            Theme::classic(),
            st,
            Box::new(sink.clone()),
            Box::new(jobs.clone()),
            Env::fixed(today),
            mode,
        );
        Harness {
            app,
            jobs,
            sink,
            effects: Vec::new(),
            render_each: None,
        }
    }

    /// One key, then whatever its jobs posted.
    pub fn key(&mut self, k: &str) {
        self.app.handle(Event::Key(key(k)), &mut self.effects);
        self.pump_jobs();
        self.render_check();
    }

    fn render_check(&self) {
        if let Some((c, r)) = self.render_each {
            let _ = self.screen(c, r);
        }
    }

    pub fn keys(&mut self, ks: &[&str]) {
        for k in ks {
            self.key(k);
        }
    }

    pub fn typed(&mut self, s: &str) {
        for c in s.chars() {
            self.app
                .handle(Event::Key(KeyInput::char(c)), &mut self.effects);
        }
        self.pump_jobs();
        self.render_check();
    }

    /// On the categories screen: type each category into the next blank row as (code, name,
    /// pass order, level 1 depth), save, then give the passes on the pass order screen (F5).
    /// Ends back on the categories screen.
    pub fn categories(&mut self, rows: &[(&str, &str, &str, &str)]) {
        let first = self.st().policy.categories.len();
        self.key("Ctrl-Home");
        for _ in 0..first {
            self.key("Down");
        }
        for (code, name, _, depth) in rows {
            self.key("Home");
            self.typed(code); // a full code moves on to the name
            self.typed(name);
            self.keys(&["Right", "Right"]);
            self.typed(depth);
            self.key("Down");
        }
        self.key("F2");
        self.key("1");
        self.key("F5");
        let codes: Vec<String> = self
            .st()
            .policy
            .categories
            .keys()
            .map(|c| c.to_string())
            .collect();
        for c in codes {
            let pass = rows.iter().find(|r| r.0 == c).map(|r| r.2).unwrap_or("");
            self.typed(pass);
            self.key("Down");
        }
        self.key("F2");
    }

    pub fn pump_jobs(&mut self) {
        loop {
            let pending: Vec<Event> = std::mem::take(&mut *self.jobs.queue.lock().unwrap());
            if pending.is_empty() {
                break;
            }
            for ev in pending {
                self.app.handle(ev, &mut self.effects);
            }
        }
    }

    /// Acknowledge every submitted change set, as the writer thread would.
    pub fn saved(&mut self) {
        let n = self.sink.sets.lock().unwrap().len() as u64;
        self.app.handle(Event::Saved(n), &mut self.effects);
    }

    pub fn screen(&self, cols: usize, rows: usize) -> Grid {
        let mut g = Grid::new(cols, rows);
        self.app.render(&mut g);
        g
    }

    pub fn text(&self) -> String {
        self.screen(120, 40).text()
    }

    pub fn st(&self) -> &StationState {
        self.app.station()
    }
}
