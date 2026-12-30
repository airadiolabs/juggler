//! The application state machine. [`App::handle`] takes one event and updates in-memory state;
//! [`App::render`] draws the current state into a grid. Neither touches disk, a lock or the
//! clock: committed edits go to a [`ChangeSink`], which only queues them, and long work goes to
//! a job.

use std::sync::Arc;

use juggler_core::StationState;
use juggler_store::ChangeSink;

use crate::grid::{Canvas, Grid};
use crate::input::{Chord, Key, KeyInput};
use crate::keymap::{Action, Keymap, Section};
use crate::screen::{Ctx, Draw, Env, JobId, JobUpdate, Jobs, Nav, Rect, Screen, ShareCx};
use crate::screens;
use crate::theme::{Role, Style, Theme};

/// Everything the UI reacts to.
#[derive(Clone, Debug)]
pub enum Event {
    Key(KeyInput),
    /// The store has every change set up to this sequence number on disk.
    Saved(u64),
    SaveFailed(u64, String),
    /// The desktop asked the window to close (on GNOME this is also what Alt-F4 becomes).
    CloseRequested,
    Focus(bool),
    /// A report from a background job.
    Job(JobId, JobUpdate),
    /// A request from the HTTP API, answered here in arrival order (SPEC section 18).
    Api(juggler_api::Call),
    /// From a joined program, when this one owns a shared station (SPEC section 22).
    Owner(juggler_share::ToOwner),
    /// From the owner, when this program has joined a shared station.
    Joined(juggler_share::ToClient),
    /// A backup or a restore the store finished (SPEC section 24).
    Store(juggler_store::StoreEvent),
}

/// How this program shares its station (SPEC section 22).
pub enum Share {
    Alone,
    Owner(juggler_share::Hub),
    Joined {
        session: u32,
        seats: Vec<juggler_core::share::Seat>,
        /// Says where this user is now.
        claim: Box<dyn Fn(Option<Area>, Option<juggler_core::Date>) + Send>,
        /// Our change sets the owner has not taken yet, replayed over others' (Q-112).
        unacked: Vec<(u64, juggler_core::ChangeSet)>,
    },
}

use juggler_core::share::Area;

/// Things only the window layer can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Quit,
    FontBigger,
    FontSmaller,
    ToggleWindow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    /// `juggler doctor`: every key is recorded, none is acted on.
    Doctor,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SaveState {
    pub submitted: u64,
    pub committed: u64,
    pub failed: Option<String>,
}

pub struct App {
    keymap: Keymap,
    theme: Theme,
    station: Arc<StationState>,
    sink: Box<dyn ChangeSink + Send>,
    jobs: Box<dyn Jobs>,
    env: Env,
    stack: Vec<Box<dyn Screen>>,
    save: SaveState,
    message: String,
    quit: bool,
    next_job: JobId,
    size: (usize, usize),
    /// As-run replies waiting for their change set to be saved: (sequence, reply).
    api_pending: Vec<(u64, juggler_api::Pending)>,
    share: Share,
    share_cx: ShareCx,
    /// Areas entered from menus: (stack depth of the screen opened, area).
    claims: Vec<(usize, Area)>,
    /// Where others were last told this user is.
    told: (Option<Area>, Option<juggler_core::Date>),
}

impl App {
    pub fn new(
        keymap: Keymap,
        theme: Theme,
        station: StationState,
        sink: Box<dyn ChangeSink + Send>,
        jobs: Box<dyn Jobs>,
        env: Env,
        mode: Mode,
    ) -> App {
        let first: Box<dyn Screen> = match mode {
            Mode::Normal => Box::new(screens::menu::Menu::main()),
            Mode::Doctor => Box::new(screens::doctor::Doctor::new(&keymap)),
        };
        App {
            keymap,
            theme,
            station: Arc::new(station),
            sink,
            jobs,
            env,
            stack: vec![first],
            save: SaveState::default(),
            message: String::new(),
            quit: false,
            next_job: 0,
            size: (80, 25),
            api_pending: Vec::new(),
            share: Share::Alone,
            share_cx: ShareCx::default(),
            claims: Vec::new(),
            told: (None, None),
        }
    }

    /// Share the station as its owner, or work on one joined (SPEC section 22).
    pub fn set_share(&mut self, share: Share) {
        self.share = share;
        self.share_cx.on = !matches!(self.share, Share::Alone);
        self.share_cx.me = match &self.share {
            Share::Joined { session, seats, .. } => seats
                .iter()
                .find(|s| s.session == *session)
                .map(|s| s.user.clone()),
            _ => None,
        };
        self.refresh_others();
    }

    pub fn shared(&self) -> bool {
        self.share_cx.on
    }

    /// Everyone else on the station.
    pub fn others(&self) -> &[juggler_core::share::Seat] {
        &self.share_cx.others
    }

    fn refresh_others(&mut self) {
        self.share_cx.others = match &self.share {
            Share::Alone => Vec::new(),
            Share::Owner(hub) => hub.others(0),
            Share::Joined { session, seats, .. } => seats
                .iter()
                .filter(|s| s.session != *session)
                .cloned()
                .collect(),
        };
    }

    /// After every event: pass on what was committed, and tell the others where this user is.
    fn after_event(&mut self) {
        let out = std::mem::take(&mut self.share_cx.out);
        match &mut self.share {
            Share::Alone => {}
            Share::Owner(hub) => {
                for (_, cs) in &out {
                    hub.local(cs);
                }
            }
            Share::Joined { unacked, .. } => unacked.extend(out),
        }
        self.share_cx.entering = None;
        while self
            .claims
            .last()
            .is_some_and(|(depth, _)| *depth > self.stack.len())
        {
            self.claims.pop();
        }
        let now = (
            self.claims.last().map(|c| c.1.clone()),
            self.stack.iter().find_map(|s| s.editing()),
        );
        if now != self.told {
            match &mut self.share {
                Share::Alone => {}
                // The owner's entry was checked against the hub's own list.
                Share::Owner(hub) => {
                    let _ = hub.claim_mine(now.0.clone(), now.1);
                }
                Share::Joined { claim, .. } => claim(now.0.clone(), now.1),
            }
            self.told = now;
        }
    }

    /// Where relative automation file names go (the station file's directory).
    pub fn set_dir(&mut self, dir: std::path::PathBuf) {
        self.env.dir = dir;
    }

    /// The program's environment: data directory, opener, station file (tests set these).
    pub fn env_mut(&mut self) -> &mut Env {
        &mut self.env
    }

    /// The grid size the window lays out. Paging in lists follows it.
    pub fn resize(&mut self, cols: usize, rows: usize) {
        self.size = (cols, rows);
    }

    pub fn station(&self) -> &StationState {
        &self.station
    }

    pub fn quitting(&self) -> bool {
        self.quit
    }

    /// Write everything queued to disk. Called once, on exit.
    pub fn shutdown(&mut self) {
        self.sink.flush();
    }

    /// The title of the screen on top, for tests.
    pub fn top_title(&self) -> String {
        self.stack.last().map(|s| s.title()).unwrap_or_default()
    }

    pub fn top_section(&self) -> Option<Section> {
        self.stack.last().map(|s| s.section())
    }

    /// A text dump of the whole state, for the type-ahead replay test.
    pub fn snapshot(&self) -> String {
        format!(
            "{:?}\n{:?}\n{:?}\n{}\n{}",
            self.stack, self.station, self.save, self.message, self.quit
        )
    }

    /// The doctor's findings, once it has run.
    pub fn doctor_report(&self) -> Option<String> {
        self.stack
            .first()
            .and_then(|s| screens::doctor::report(s.as_ref()))
    }

    fn ctx(&mut self) -> (Ctx<'_>, &mut Vec<Box<dyn Screen>>) {
        (
            Ctx {
                station: &mut self.station,
                sink: self.sink.as_mut(),
                save: &mut self.save,
                keymap: &self.keymap,
                jobs: self.jobs.as_ref(),
                message: &mut self.message,
                env: &mut self.env,
                next_job: &mut self.next_job,
                share: &mut self.share_cx,
            },
            &mut self.stack,
        )
    }

    /// Handle one event. Effects the window must carry out are pushed onto `out`.
    pub fn handle(&mut self, ev: Event, out: &mut Vec<Effect>) {
        if self.quit {
            return;
        }
        self.event(ev, out);
        self.after_event();
    }

    fn event(&mut self, ev: Event, out: &mut Vec<Effect>) {
        match ev {
            Event::Owner(ev) => {
                let Share::Owner(hub) = &mut self.share else {
                    return;
                };
                // A joined program's change set: applied here in arrival order, saved, and
                // passed on (Q-112).
                if let Some((session, seq, set)) = hub.handle(ev, &self.station) {
                    Arc::make_mut(&mut self.station).apply(&set);
                    let n = self.sink.submit(set.clone());
                    self.save.submitted = n;
                    if let Share::Owner(hub) = &mut self.share {
                        hub.taken(session, seq, set, n);
                    }
                }
                self.refresh_others();
            }
            Event::Joined(ev) => self.joined(ev, out),
            Event::Store(e) => self.store_event(e),
            Event::Saved(n) => {
                if let Share::Owner(hub) = &mut self.share {
                    hub.saved(n, None);
                }
                self.save.committed = self.save.committed.max(n);
                let (done, wait) = std::mem::take(&mut self.api_pending)
                    .into_iter()
                    .partition(|(seq, _)| *seq <= n);
                self.api_pending = wait;
                for (_, p) in done {
                    p.saved();
                }
            }
            Event::SaveFailed(n, e) => {
                if let Share::Owner(hub) = &mut self.share {
                    hub.saved(n, Some(&e));
                }
                self.save.committed = self.save.committed.max(n);
                let (done, wait) = std::mem::take(&mut self.api_pending)
                    .into_iter()
                    .partition(|(seq, _)| *seq <= n);
                self.api_pending = wait;
                for (_, p) in done {
                    p.failed(&e);
                }
                self.save.failed = Some(e);
            }
            Event::CloseRequested | Event::Focus(_) => {
                let handled = self
                    .stack
                    .last_mut()
                    .is_some_and(|s| screens::doctor::observe(s.as_mut(), &ev));
                // Q-39 default: a close request from the desktop quits, after the store flush.
                if !handled && matches!(ev, Event::CloseRequested) {
                    self.quit(out);
                }
            }
            Event::Job(id, u) => {
                let n = self.stack.len();
                let mut top_nav = Nav::Stay;
                for i in (0..n).rev() {
                    let (mut cx, stack) = self.ctx();
                    let nav = stack[i].job(&mut cx, id, &u);
                    if i == n - 1 {
                        top_nav = nav;
                    }
                }
                self.apply(top_nav, out);
            }
            Event::Key(k) => self.key(k, out),
            Event::Api(call) => {
                // A date open with unsaved edits refuses an as-run (Q-97), here or anywhere
                // on a shared station.
                let busy = self
                    .stack
                    .iter()
                    .find_map(|s| s.editing())
                    .or(match &self.share {
                        Share::Owner(hub) => hub.busy(),
                        _ => None,
                    });
                let st = self.station.clone();
                if let Some((cs, pending)) = juggler_api::answer(call, &st, busy) {
                    let (mut cx, _) = self.ctx();
                    cx.commit(cs);
                    cx.say("The as-run was reconciled");
                    // The client hears back once the change is on disk (rule 10).
                    self.api_pending.push((self.save.submitted, pending));
                }
            }
        }
    }

    /// Start on the station list instead of the main menu (SPEC section 24).
    /// Start on the Join screen: the shared station at `addr` wants a password (SPEC
    /// section 34).
    pub fn start_on_join(&mut self, addr: &str, user: &str) {
        self.stack = vec![screens::users::join(addr, user)];
    }

    pub fn start_on_list(&mut self) {
        let (mut cx, _) = self.ctx();
        let list = screens::stations::StationList::start(&mut cx);
        self.stack = vec![Box::new(list)];
    }

    /// The first open of a day by the station's owner: warn of a long gap, then roll the log
    /// window. A joined program leaves this to the owner.
    pub fn startup(&mut self) {
        if matches!(self.share, Share::Joined { .. }) {
            return;
        }
        let today = self.env.today;
        if let Some(w) = juggler_core::startup::gap_warning(&self.station, today) {
            self.stack
                .push(Box::new(screens::stations::Startup::new(w)));
            return;
        }
        let (cs, moved) = juggler_core::startup::startup(&self.station, today);
        let (mut cx, _) = self.ctx();
        cx.commit(cs);
        if moved > 0 {
            cx.say(format!("Future moves: {moved} songs moved"));
        }
    }

    fn store_event(&mut self, e: juggler_store::StoreEvent) {
        match e {
            juggler_store::StoreEvent::Committed(n) => self.event(Event::Saved(n), &mut Vec::new()),
            juggler_store::StoreEvent::Failed(n, why) => {
                self.event(Event::SaveFailed(n, why), &mut Vec::new())
            }
            juggler_store::StoreEvent::BackedUp(r) => {
                let now = (self.env.now)();
                let (mut cx, _) = self.ctx();
                match r {
                    Ok(p) => {
                        cx.commit(juggler_core::ChangeSet::one(
                            juggler_core::Change::PutSetting {
                                key: screens::backup::LAST_BACKUP.into(),
                                value: now.replace('T', " ").chars().take(16).collect(),
                            },
                        ));
                        cx.say(format!("Backed up to {}", p.display()));
                    }
                    Err(e) => cx.say(format!("The backup failed: {e}")),
                }
            }
            juggler_store::StoreEvent::Restored(r) => match r {
                Ok(st) => {
                    self.station = Arc::new(*st);
                    self.stack = vec![Box::new(screens::menu::Menu::main())];
                    self.claims.clear();
                    self.message =
                        "Restored. The station is as it was when the backup was taken".into();
                }
                Err(e) => self.message = format!("The restore failed: {e}"),
            },
        }
    }

    /// Take over a newly opened station: the old one's queue is written away from the input
    /// path, and the new one starts at its main menu (SPEC section 24).
    fn switch(&mut self, o: crate::screen::Opened) {
        let old = std::mem::replace(&mut self.sink, o.sink);
        let _ = std::thread::Builder::new()
            .name("juggler-close".into())
            .spawn(move || {
                let mut old = old;
                old.flush();
            });
        self.station = Arc::new(o.station);
        self.env.dir = o
            .path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| ".".into());
        self.env.station_path = Some(o.path);
        self.save = SaveState::default();
        self.claims.clear();
        self.told = (None, None);
        self.set_share(o.share);
        self.stack = vec![Box::new(screens::menu::Menu::main())];
        self.startup();
    }

    /// What the owner says to a joined program.
    fn joined(&mut self, ev: juggler_share::ToClient, out: &mut Vec<Effect>) {
        use juggler_share::ToClient as T;
        match ev {
            T::Applied(n) => {
                if let Share::Joined { unacked, .. } = &mut self.share {
                    unacked.retain(|u| u.0 > n);
                }
            }
            T::Saved(n) => self.event(Event::Saved(n), out),
            T::Failed(n, e) => self.event(Event::SaveFailed(n, e), out),
            T::Remote(cs) => {
                let st = Arc::make_mut(&mut self.station);
                st.apply(&cs);
                if let Share::Joined { unacked, .. } = &self.share {
                    for (_, u) in unacked {
                        st.apply(u);
                    }
                }
            }
            T::Seats(s) => {
                if let Share::Joined { seats, .. } = &mut self.share {
                    *seats = s;
                }
                self.refresh_others();
            }
            // Entered at the same moment as someone in the way: back to the menu (Q-113).
            T::Refused(why) => {
                if let Some((depth, _)) = self.claims.pop() {
                    self.stack.truncate(depth.saturating_sub(1).max(1));
                    self.told.0 = None;
                }
                self.message = why;
            }
            T::Lost(why) => {
                if let Share::Joined { seats, .. } = &mut self.share {
                    seats.clear();
                }
                self.refresh_others();
                self.message = format!(
                    "The owner is gone ({why}). Edits are kept on this computer and sent when you join again"
                );
            }
        }
    }

    fn key(&mut self, k: KeyInput, out: &mut Vec<Effect>) {
        let Some(section) = self.stack.last().map(|s| s.section()) else {
            return;
        };
        // Body rows less the list header.
        crate::widgets::set_page(self.size.1.saturating_sub(4));
        if section == Section::Doctor {
            let (mut cx, stack) = self.ctx();
            let nav = stack.last_mut().unwrap().key(&mut cx, None, k);
            return self.apply(nav, out);
        }
        if let Some(a) = self.keymap.app_action(k.chord) {
            out.push(match a {
                Action::FontBigger => Effect::FontBigger,
                Action::FontSmaller => Effect::FontSmaller,
                _ => Effect::ToggleWindow,
            });
            return;
        }
        let action = self.keymap.action(section, k.chord);
        self.message.clear();
        if action == Some(Action::Help) && section != Section::Help {
            self.stack
                .push(Box::new(screens::modal::Help::new(&self.keymap, section)));
            return;
        }
        let (mut cx, stack) = self.ctx();
        let nav = stack.last_mut().unwrap().key(&mut cx, action, k);
        self.apply(nav, out);
    }

    fn quit(&mut self, out: &mut Vec<Effect>) {
        self.quit = true;
        out.push(Effect::Quit);
    }

    fn apply(&mut self, nav: Nav, out: &mut Vec<Effect>) {
        match nav {
            Nav::Stay => {}
            Nav::Push(s) => {
                self.stack.push(s);
                if let Some(a) = self.share_cx.entering.take() {
                    self.claims.push((self.stack.len(), a));
                }
            }
            Nav::Replace(s) => {
                self.stack.pop();
                self.stack.push(s);
            }
            Nav::Pop => {
                self.stack.pop();
                if self.stack.is_empty() {
                    self.quit(out);
                }
            }
            Nav::Quit => self.quit(out),
            Nav::Confirm { text, id } => self
                .stack
                .push(Box::new(screens::modal::Confirm { text, id })),
            Nav::Prompt {
                label,
                value,
                max,
                id,
            } => self.stack.push(Box::new(screens::modal::Prompt::new(
                label, &value, max, id,
            ))),
            Nav::Pick {
                title,
                items,
                cursor,
                id,
            } => self.stack.push(Box::new(screens::modal::Pick::new(
                title, items, cursor, id,
            ))),
            Nav::Open(o) => self.switch(*o),
            Nav::Answer(id, a) => {
                self.stack.pop();
                if self.stack.is_empty() {
                    return self.quit(out);
                }
                let (mut cx, stack) = self.ctx();
                let nav = stack.last_mut().unwrap().answer(&mut cx, id, a);
                self.apply(nav, out);
            }
        }
    }

    // -------------------------------------------------------------- drawing

    pub fn render(&self, grid: &mut Grid) {
        let theme = &self.theme;
        let (cols, rows) = (grid.cols(), grid.rows());
        Canvas {
            grid: &mut *grid,
            theme,
        }
        .clear(Role::ListBg);
        let Some(top) = self.stack.last() else { return };
        let base = self.stack.iter().rposition(|s| !s.modal()).unwrap_or(0);
        {
            let mut cv = Canvas {
                grid: &mut *grid,
                theme,
            };
            // The frame: a double line round the screen, the name badge at the top left, the
            // screen's badge at the top right, the station between them (SPEC section 3).
            let line = Style::new(Role::Body, Role::ListBg);
            let badge = Style::new(Role::ListBg, Role::Body);
            cv.frame(0, 1, cols, rows.saturating_sub(1), line);
            // "M" marks a shared station, as the classic multi-user edition did.
            let name = if self.share_cx.on {
                " J U G G L E R  M "
            } else {
                " J U G G L E R "
            };
            let left = cv.text(3, 1, name, badge);
            crate::widgets::set_badge(&self.stack[base].title());
            let screen_title = format!(" {} ", self.stack[base].title());
            let tw = screen_title.chars().count();
            let tx = cols.saturating_sub(tw + 3).max(3 + left + 1);
            cv.text_max(tx, 1, &screen_title, badge, cols.saturating_sub(tx + 1));
            let info = &self.station.info;
            let who = format!(" {}  {} ", info.call_letters, info.slogan);
            let ww = who.chars().count();
            let (from, to) = (3 + left + 1, tx.saturating_sub(1));
            if ww <= to.saturating_sub(from) {
                cv.text(from + (to - from - ww) / 2, 1, &who, line);
            }
        }
        let area = Rect {
            x: 1,
            y: 2,
            w: cols.saturating_sub(2),
            h: rows.saturating_sub(3),
        };
        for s in &self.stack[base..] {
            let mut d = Draw {
                cv: Canvas {
                    grid: &mut *grid,
                    theme,
                },
                st: &self.station,
                area,
                keymap: &self.keymap,
                today: self.env.today,
                others: &self.share_cx.others,
            };
            s.draw(&mut d);
        }
        let mut cv = Canvas { grid, theme };
        // The hint line: the last message, else what the top screen says about where the cursor
        // is; a dialog with nothing to say leaves the hint of the screen it opened over.
        let hint = Style::new(Role::Label, Role::ListBg);
        cv.fill(0, 0, cols, 1, hint);
        let left = if self.message.is_empty() {
            self.stack[base..]
                .iter()
                .rev()
                .map(|s| s.status(&self.station))
                .find(|s| !s.is_empty())
                .unwrap_or_default()
        } else {
            self.message.clone()
        };
        let (status, role) = if let Some(e) = &self.save.failed {
            (format!("save failed: {e}"), Role::Warning)
        } else if self.save.committed < self.save.submitted {
            ("saving".to_string(), Role::Bright)
        } else if self.save.submitted > 0 {
            ("saved".to_string(), Role::Dim)
        } else {
            (String::new(), Role::Body)
        };
        let n = status.chars().count();
        // The hint takes the row up to the save state; cut, it ends in an ellipsis.
        let room = cols.saturating_sub(if n > 0 { n + 2 } else { 0 });
        if left.chars().count() > room {
            let cut: String = left.chars().take(room.saturating_sub(1)).collect();
            cv.text(0, 0, &format!("{}…", cut.trim_end()), hint);
        } else {
            cv.text(0, 0, &left, hint);
        }
        cv.text(
            cols.saturating_sub(n),
            0,
            &status,
            Style::new(role, Role::ListBg),
        );

        // Key legend, set into the bottom of the frame: "F1-Help F2-Save".
        let line = Style::new(Role::Body, Role::ListBg);
        let mut entries = legend(&self.keymap, top.section());
        let width = |e: &[(String, &str, Vec<Action>)]| -> usize {
            e.iter()
                .map(|(k, l, _)| k.chars().count() + 1 + l.chars().count() + 1)
                .sum::<usize>()
                + 1
        };
        let room = cols.saturating_sub(4);
        // On a narrow grid the arrows, Tab and Home/End go first: they explain themselves.
        if width(&entries) > room {
            entries.retain(|e| e.1 != "Move");
        }
        // Then whole entries from the end, Help kept: never half an entry.
        while width(&entries) > room && entries.len() > 1 {
            let at = entries
                .iter()
                .rposition(|e| e.1 != "Help")
                .unwrap_or(entries.len() - 1);
            entries.remove(at);
        }
        let total = width(&entries).min(room);
        let mut x = 2 + (room - total) / 2;
        let end = x + total;
        cv.put(x, rows - 1, ' ', line);
        x += 1;
        for (keys, label, _) in &entries {
            if x >= end {
                break;
            }
            let key = Style::new(Role::White, Role::ListBg);
            x += cv.text_max(x, rows - 1, keys, key, end - x);
            if x < end {
                x += cv.text(x, rows - 1, "-", line);
            }
            if x < end {
                x += cv.text_max(x, rows - 1, label, line, end - x);
            }
            if x < end {
                x += cv.text(x, rows - 1, " ", line);
            }
        }
    }
}

/// Legend entries for a screen: (keys, label, actions covered), grouped by label.
pub fn legend(keymap: &Keymap, section: Section) -> Vec<(String, &'static str, Vec<Action>)> {
    const ORDER: &[&str] = &[
        "Choose",
        "Move",
        "Select",
        "Save",
        "Erase",
        "Clear",
        "Back",
        "Finish (3×)",
    ];
    let eff = keymap.effective(section);
    let mut groups: Vec<(String, &'static str, Vec<Action>)> = Vec::new();
    let opts: Vec<&(Action, Vec<Chord>)> = eff
        .iter()
        .filter(|(a, _)| a.option_number().is_some())
        .collect();
    if let (Some(first), Some(last)) = (opts.first(), opts.last()) {
        let keys = format!("{}-{}", short(first.1[0]), short(last.1[0]));
        groups.push((keys, "Choose", opts.iter().map(|(a, _)| *a).collect()));
    }
    for (a, chords) in eff.iter().filter(|(a, _)| a.option_number().is_none()) {
        let k = short(chords[0]);
        match groups.iter_mut().find(|g| g.1 == a.label()) {
            Some(g) => {
                let glue = k.chars().count() == 1
                    && g.0.chars().last().is_some_and(|c| "↑↓←→".contains(c));
                if !glue {
                    g.0.push(' ');
                }
                g.0.push_str(&k);
                g.2.push(*a);
            }
            None => groups.push((k, a.label(), vec![*a])),
        }
    }
    groups.sort_by_key(|g| ORDER.iter().position(|l| *l == g.1).unwrap_or(ORDER.len()));
    groups
}

pub fn short(c: Chord) -> String {
    if c.mods == crate::input::Mods::NONE {
        match c.key {
            Key::Up => return "↑".into(),
            Key::Down => return "↓".into(),
            Key::Left => return "←".into(),
            Key::Right => return "→".into(),
            Key::Backspace => return "Bksp".into(),
            _ => {}
        }
    }
    if c.key == Key::Tab && c.mods == crate::input::Mods::SHIFT {
        return "⇧Tab".into();
    }
    c.to_string()
}
