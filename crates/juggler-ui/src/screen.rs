//! What a screen is, and what it may ask of the app.
//!
//! A screen handles one key at a time against in-memory state and draws itself into the body of
//! the grid. It never blocks: committed edits go to the store's queue through [`Ctx::commit`],
//! and long work (a scheduling run, reading or writing a file) goes to a job that reports back
//! as an event.

use std::any::Any;
use std::fmt;
use std::sync::{Arc, Mutex};

use juggler_core::engine::Progress;
use juggler_core::{ChangeSet, Date, StationState};
use juggler_store::ChangeSink;

use crate::app::{Event, SaveState};
use crate::grid::Canvas;
use crate::input::KeyInput;
use crate::keymap::{Action, Keymap, Section};

/// Where a screen draws: the rows between the title bar and the status line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

pub struct Draw<'a, 'g> {
    pub cv: Canvas<'g>,
    pub st: &'a StationState,
    pub area: Rect,
    pub keymap: &'a Keymap,
    pub today: Date,
    /// The others on a shared station (SPEC section 22).
    pub others: &'a [juggler_core::share::Seat],
}

/// What a screen needs to know about sharing (SPEC section 22).
#[derive(Debug, Default)]
pub struct ShareCx {
    /// Shared, as owner or joined: commits are passed on.
    pub(crate) on: bool,
    pub(crate) others: Vec<juggler_core::share::Seat>,
    /// Change sets committed during this event, with their sequence numbers.
    pub(crate) out: Vec<(u64, juggler_core::ChangeSet)>,
    /// An area a menu option is entering.
    pub(crate) entering: Option<juggler_core::share::Area>,
    /// The user this program joined as; none for the owner, who has every right (SPEC
    /// section 34).
    pub(crate) me: Option<String>,
}

/// What a modal returns to the screen that asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    Text(String),
    Picked(usize),
}

/// What a screen asks the app to do after a key.
pub enum Nav {
    Stay,
    Push(Box<dyn Screen>),
    Pop,
    Replace(Box<dyn Screen>),
    Quit,
    /// A yes/no prompt: F2 confirms, Esc cancels (SPEC section 4).
    Confirm {
        text: String,
        id: u32,
    },
    /// A one-line text prompt.
    Prompt {
        label: String,
        value: String,
        max: usize,
        id: u32,
    },
    /// Choose one of a list.
    Pick {
        title: String,
        items: Vec<String>,
        cursor: usize,
        id: u32,
    },
    /// From a modal: close it and give the answer to the screen below.
    Answer(u32, Answer),
    /// Work on this station from now on, closing the one in use (SPEC section 24).
    Open(Box<Opened>),
}

/// A station opened for work, ready for the app to take over.
pub struct Opened {
    pub path: std::path::PathBuf,
    pub station: StationState,
    pub sink: Box<dyn ChangeSink + Send>,
    pub share: crate::app::Share,
}

/// Opens station files for the station list. The binary supplies it: it owns the store, the
/// station list file and sharing. Called on a job thread, never on the input path.
pub trait Opener: Send + Sync {
    fn open(&self, path: &std::path::Path) -> Result<Opened, String>;
    /// Join a shared station with a password (SPEC section 34).
    fn join(&self, _addr: &str, _user: &str, _password: &str) -> Result<Opened, String> {
        Err("Joining is not available here".into())
    }
}

impl fmt::Debug for Nav {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Nav::Stay => f.write_str("Stay"),
            Nav::Push(s) => write!(f, "Push({})", s.title()),
            Nav::Pop => f.write_str("Pop"),
            Nav::Replace(s) => write!(f, "Replace({})", s.title()),
            Nav::Quit => f.write_str("Quit"),
            Nav::Confirm { id, .. } => write!(f, "Confirm({id})"),
            Nav::Prompt { id, .. } => write!(f, "Prompt({id})"),
            Nav::Pick { id, .. } => write!(f, "Pick({id})"),
            Nav::Answer(id, a) => write!(f, "Answer({id}, {a:?})"),
            Nav::Open(o) => write!(f, "Open({})", o.path.display()),
        }
    }
}

pub type JobId = u64;

/// Reports from a job.
#[derive(Clone)]
pub enum JobUpdate {
    Progress(Progress),
    Done(Arc<dyn Any + Send + Sync>),
}

impl fmt::Debug for JobUpdate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            JobUpdate::Progress(p) => write!(f, "Progress({p:?})"),
            JobUpdate::Done(_) => f.write_str("Done"),
        }
    }
}

pub type Post = Arc<dyn Fn(Event) + Send + Sync>;
pub type Job = Box<dyn FnOnce(&dyn Fn(JobUpdate)) + Send>;

/// Runs jobs away from the input path.
pub trait Jobs {
    fn spawn(&self, id: JobId, job: Job);
}

/// One thread per job; updates are posted back into the event loop.
pub struct ThreadJobs {
    pub post: Post,
}

impl Jobs for ThreadJobs {
    fn spawn(&self, id: JobId, job: Job) {
        let post = self.post.clone();
        let _ = std::thread::Builder::new()
            .name(format!("juggler-job-{id}"))
            .spawn(move || {
                job(&|u| post(Event::Job(id, u)));
            });
    }
}

/// Runs a job to completion on the spot and queues its updates, for tests and benchmarks:
/// the queue is delivered as events after the key that started it.
#[derive(Clone, Default)]
pub struct InlineJobs {
    pub queue: Arc<Mutex<Vec<Event>>>,
}

impl Jobs for InlineJobs {
    fn spawn(&self, id: JobId, job: Job) {
        let q = self.queue.clone();
        job(&|u| q.lock().unwrap().push(Event::Job(id, u)));
    }
}

/// Things the UI may not get by itself: today's date, the wall clock for run records, and a
/// seed for the reorder screen's shuffle. The binary supplies them; tests fix them.
#[derive(Clone)]
pub struct Env {
    pub today: Date,
    pub now: Arc<dyn Fn() -> String + Send + Sync>,
    pub seed: u64,
    /// The station file's directory: relative automation file names live under it.
    pub dir: std::path::PathBuf,
    /// `$XDG_DATA_HOME/juggler`: the station list, new stations and backups (SPEC section 24).
    pub data: std::path::PathBuf,
    /// The open station file, if the program opened one.
    pub station_path: Option<std::path::PathBuf>,
    /// How the station list opens stations; none in tests that do not need it.
    pub opener: Option<Arc<dyn Opener>>,
    /// The policy the policy screens open on: the one last shown.
    pub policy: u8,
    /// A custom field order chosen with Enter for this session (Q-139).
    pub field_order: Option<u8>,
}

impl fmt::Debug for Env {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Env({})", self.today)
    }
}

impl Env {
    pub fn fixed(today: Date) -> Env {
        Env {
            today,
            now: Arc::new(|| "2026-01-01T00:00:00".into()),
            seed: 1,
            dir: ".".into(),
            // Nothing can be read or written under this, so every test run sees the same empty
            // station list and backups; tests that need files set their own directory.
            data: "/dev/null/juggler-data".into(),
            station_path: None,
            opener: None,
            policy: 1,
            field_order: None,
        }
    }
}

/// What a screen can reach while handling a key.
pub struct Ctx<'a> {
    pub(crate) station: &'a mut Arc<StationState>,
    pub(crate) sink: &'a mut dyn ChangeSink,
    pub(crate) save: &'a mut SaveState,
    pub keymap: &'a Keymap,
    pub(crate) jobs: &'a dyn Jobs,
    pub(crate) message: &'a mut String,
    pub env: &'a mut Env,
    pub(crate) next_job: &'a mut JobId,
    pub(crate) share: &'a mut ShareCx,
}

impl Ctx<'_> {
    pub fn st(&self) -> &StationState {
        self.station
    }

    /// A shared snapshot of the state, for a job.
    pub fn snapshot(&self) -> Arc<StationState> {
        self.station.clone()
    }

    /// Ask the store for a backup after everything committed so far (SPEC section 24). False
    /// when this program cannot: a joined program backs up on the owner.
    pub fn backup(&mut self, plan: juggler_store::files::BackupPlan) -> bool {
        self.sink.backup(plan)
    }

    /// Ask the store to put an unpacked backup in the station's place.
    pub fn restore(&mut self, from: std::path::PathBuf) -> bool {
        self.sink.restore(from)
    }

    /// Shared, as its owner or joined.
    pub fn shared(&self) -> bool {
        self.share.on
    }

    /// Others on a shared station.
    pub fn others(&self) -> &[juggler_core::share::Seat] {
        &self.share.others
    }

    /// Apply a change set to memory at once and queue it for the store (rule 3).
    pub fn commit(&mut self, cs: ChangeSet) {
        if cs.is_empty() {
            return;
        }
        // A joined user changes only what their rights allow, so nothing is sent that the
        // owner would refuse (Q-154).
        if let Some(me) = &self.share.me
            && let Err(why) =
                juggler_core::users::allowed(juggler_core::users::rights_of(self.station, me), &cs)
        {
            *self.message = why;
            return;
        }
        // Category moves are recorded wherever they were made (Q-138).
        let cs = juggler_core::report::track_moves(self.station, cs, self.env.today);
        Arc::make_mut(self.station).apply(&cs);
        if self.share.on {
            let copy = cs.clone();
            self.save.submitted = self.sink.submit(cs);
            self.share.out.push((self.save.submitted, copy));
        } else {
            self.save.submitted = self.sink.submit(cs);
        }
        self.save.failed = None;
    }

    /// Enter an area, unless someone else's is in the way (Q-113).
    pub fn enter(&mut self, area: juggler_core::share::Area) -> Result<(), String> {
        if let Err((r, who)) = juggler_core::share::check(area.kind, &self.share.others) {
            return Err(r.message(who));
        }
        self.share.entering = Some(area);
        Ok(())
    }

    pub fn say(&mut self, msg: impl Into<String>) {
        *self.message = msg.into();
    }

    pub fn spawn(&mut self, job: Job) -> JobId {
        *self.next_job += 1;
        let id = *self.next_job;
        self.jobs.spawn(id, job);
        id
    }

    pub fn next_seed(&mut self) -> u64 {
        self.env.seed = self
            .env
            .seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.env.seed
    }
}

/// One screen.
pub trait Screen: fmt::Debug {
    fn section(&self) -> Section;
    fn title(&self) -> String;
    /// Handle one key. `action` is what the key means on this screen, if anything.
    fn key(&mut self, cx: &mut Ctx, action: Option<Action>, key: KeyInput) -> Nav;
    fn draw(&self, d: &mut Draw);
    /// Text for the left of the status line.
    fn status(&self, _st: &StationState) -> String {
        String::new()
    }
    /// A modal draws over the screen below it.
    fn modal(&self) -> bool {
        false
    }
    /// The answer to a modal this screen asked for.
    fn answer(&mut self, _cx: &mut Ctx, _id: u32, _a: Answer) -> Nav {
        Nav::Stay
    }
    /// A report from a job; every screen on the stack sees it.
    fn job(&mut self, _cx: &mut Ctx, _id: JobId, _u: &JobUpdate) -> Nav {
        Nav::Stay
    }
    /// A date this screen holds unsaved edits for (the manual scheduler).
    fn editing(&self) -> Option<juggler_core::Date> {
        None
    }
    /// For the few places that need the concrete screen (the doctor's report).
    fn as_any(&self) -> Option<&dyn Any> {
        None
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        None
    }
}
