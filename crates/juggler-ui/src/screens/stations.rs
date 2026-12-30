//! The station list and the startup warning (SPEC section 24). Everything that
//! touches a file runs as a job; the list stays usable meanwhile (rules 1–2).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use juggler_core::{Change, ChangeSet, StationState};
use juggler_store::files;
use juggler_store::stations::{Entry, Registry, new_station_path, registry_path};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, JobId, JobUpdate, Nav, Opened, Screen};
use crate::screens::centered;
use crate::widgets::{BODY, DIM, ListState, WARN, dialog, draw_list, fit};

pub fn open_list(cx: &mut Ctx) -> Nav {
    if cx.shared() {
        cx.say("A shared station stays open: quit and start again to work on another");
        return Nav::Stay;
    }
    Nav::Push(Box::new(StationList::start(cx)))
}

/// What a list job hands back.
enum Done {
    Loaded(Registry, Vec<bool>),
    Changed(Registry, Vec<bool>, String),
    Opened(Box<Opened>),
    /// Shared with users: join it with a password, at this address (SPEC section 34).
    Password(String),
    Failed(String),
}

/// One job result, taken once.
struct Slot(Mutex<Option<Done>>);

fn done(d: Done) -> JobUpdate {
    JobUpdate::Done(Arc::new(Slot(Mutex::new(Some(d)))))
}

/// Which entries point at something usable.
fn validity(reg: &Registry) -> Vec<bool> {
    reg.entries
        .iter()
        .map(|e| {
            if e.archived {
                files::archive_path(&e.path).exists()
            } else {
                files::peek(&e.path).is_ok()
            }
        })
        .collect()
}

const ADD: u32 = 900;
const BLANK: u32 = 901;
const EXISTING: u32 = 902;
const DELETE: u32 = 903;
const DELETE_AGAIN: u32 = 904;
const ARCHIVE: u32 = 905;
const UNARCHIVE: u32 = 906;

#[derive(Debug)]
pub struct StationList {
    reg: Option<Registry>,
    valid: Vec<bool>,
    list: ListState,
    carrying: bool,
    job: Option<JobId>,
}

impl StationList {
    /// The list, read from its file by a job.
    pub fn start(cx: &mut Ctx) -> StationList {
        let mut s = StationList {
            reg: None,
            valid: Vec::new(),
            list: ListState::default(),
            carrying: false,
            job: None,
        };
        let file = registry_path(&cx.env.data);
        s.run(
            cx,
            Box::new(move || match Registry::load(&file) {
                Ok(r) => {
                    let v = validity(&r);
                    Done::Loaded(r, v)
                }
                Err(e) => Done::Failed(e),
            }),
        );
        s
    }

    fn run(&mut self, cx: &mut Ctx, work: Box<dyn FnOnce() -> Done + Send>) {
        self.job = Some(cx.spawn(Box::new(move |post| post(done(work())))));
    }

    fn current(&self) -> Option<&Entry> {
        self.reg.as_ref()?.entries.get(self.list.cursor)
    }

    /// Change the list and its files in a job, then save the list.
    fn change(
        &mut self,
        cx: &mut Ctx,
        what: impl FnOnce(&mut Registry) -> Result<String, String> + Send + 'static,
    ) {
        let Some(mut reg) = self.reg.clone() else {
            return;
        };
        let file = registry_path(&cx.env.data);
        self.run(
            cx,
            Box::new(
                move || match what(&mut reg).and_then(|m| reg.save(&file).map(|_| m)) {
                    Ok(m) => {
                        let v = validity(&reg);
                        Done::Changed(reg, v, m)
                    }
                    Err(e) => Done::Failed(e),
                },
            ),
        );
    }

    fn open_current(&mut self, cx: &mut Ctx, unarchive: bool) -> Nav {
        let Some(e) = self.current().cloned() else {
            return Nav::Stay;
        };
        let Some(opener) = cx.env.opener.clone() else {
            cx.say("Opening another station is not available here");
            return Nav::Stay;
        };
        let file = registry_path(&cx.env.data);
        let name = label(&e);
        self.run(
            cx,
            Box::new(move || {
                if unarchive {
                    if let Err(err) = files::unarchive(&e.path) {
                        return Done::Failed(err);
                    }
                    if let Ok(mut reg) = Registry::load(&file) {
                        reg.entry(&e.path).archived = false;
                        let _ = reg.save(&file);
                    }
                }
                match opener.open(&e.path) {
                    Ok(o) => Done::Opened(Box::new(o)),
                    Err(err) => match files::shared(&e.path) {
                        Some(s) if err.contains("name and password") => Done::Password(s.addr),
                        _ => Done::Failed(err),
                    },
                }
            }),
        );
        cx.say(format!("Opening {name}…"));
        Nav::Stay
    }
}

fn label(e: &Entry) -> String {
    if e.calls.is_empty() {
        e.path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    } else {
        e.calls.clone()
    }
}

/// Create a blank station with these call letters.
fn create_blank(path: &Path, calls: &str) -> Result<(), String> {
    use juggler_store::ChangeSink;
    let (_, mut w) = juggler_store::open(path, |_| {}).map_err(|e| e.to_string())?;
    w.submit(ChangeSet::one(Change::SetStationInfo(
        juggler_core::StationInfo {
            call_letters: calls.into(),
            slogan: String::new(),
        }
        .clamped(),
    )));
    w.close().map_err(|e| e.to_string())
}

/// Was a backup of `calls` taken today, in the default backup directory?
fn backed_up_today(data: &Path, calls: &str, today: juggler_core::Date) -> bool {
    let dir = data.join("backups");
    files::backups(&dir, Some(calls)).iter().any(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.contains(&today.to_string()))
    })
}

impl Screen for StationList {
    fn section(&self) -> Section {
        Section::Stations
    }
    fn title(&self) -> String {
        "Stations".into()
    }
    fn status(&self, _: &StationState) -> String {
        if self.job.is_some() {
            return "Working…".into();
        }
        "Enter opens. Ins adds, Del deletes, F5 archives, Alt-M moves. Esc leaves".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let n = self.reg.as_ref().map(|r| r.entries.len()).unwrap_or(0);
        let busy = self.job.is_some();
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(
                Action::Up
                | Action::Down
                | Action::PageUp
                | Action::PageDown
                | Action::Home
                | Action::End,
            ) => {
                let from = self.list.cursor;
                self.list.act(a.unwrap(), n);
                if self.carrying
                    && !busy
                    && from != self.list.cursor
                    && let Some(reg) = self.reg.as_mut()
                {
                    let e = reg.entries.remove(from);
                    reg.entries.insert(self.list.cursor, e);
                }
                Nav::Stay
            }
            _ if busy => {
                cx.say("Wait: the last change is still being made");
                Nav::Stay
            }
            Some(Action::Carry) => {
                self.carrying = !self.carrying && n > 0;
                if !self.carrying {
                    self.change(cx, |_| Ok("Moved".into()));
                }
                Nav::Stay
            }
            Some(Action::Open) if self.carrying => {
                self.carrying = false;
                self.change(cx, |_| Ok("Moved".into()));
                Nav::Stay
            }
            Some(Action::Open) => match self.current() {
                Some(e) if e.archived => Nav::Confirm {
                    text: format!("{} is archived. Unarchive it and open it?", label(e)),
                    id: UNARCHIVE,
                },
                Some(_) if !self.valid.get(self.list.cursor).copied().unwrap_or(false) => {
                    cx.say("This entry is not a valid station file; Del removes it");
                    Nav::Stay
                }
                Some(_) => self.open_current(cx, false),
                None => Nav::Stay,
            },
            Some(Action::Insert) => {
                let mut items = vec!["A blank station".to_string()];
                if let Some(e) = self.current().filter(|e| !e.archived) {
                    items.push(format!("A copy of {}", label(e)));
                }
                items.push("An existing station file".to_string());
                Nav::Pick {
                    title: "Add a station".into(),
                    items,
                    cursor: 0,
                    id: ADD,
                }
            }
            Some(Action::Delete) => match self.current() {
                // Not a station file: removed at once.
                Some(e) if !self.valid.get(self.list.cursor).copied().unwrap_or(false) => {
                    let path = e.path.clone();
                    self.change(cx, move |reg| {
                        files::delete(&path)?;
                        if let Some(i) = reg.find(&path) {
                            reg.entries.remove(i);
                        }
                        Ok("Removed".into())
                    });
                    Nav::Stay
                }
                Some(e) => Nav::Confirm {
                    text: format!(
                        "Delete {} and its file {}? This cannot be undone without a backup",
                        label(e),
                        e.path.display()
                    ),
                    id: DELETE,
                },
                None => Nav::Stay,
            },
            Some(Action::Archive) => match self.current() {
                Some(e) if e.archived => {
                    cx.say("Already archived");
                    Nav::Stay
                }
                Some(e) => Nav::Confirm {
                    text: format!("Archive {}? It is compressed until next opened", label(e)),
                    id: ARCHIVE,
                },
                None => Nav::Stay,
            },
            _ => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        let data = cx.env.data.clone();
        let cur = self.current().cloned();
        match (id, a) {
            (ADD, Answer::Picked(0)) => {
                return Nav::Prompt {
                    label: "Call letters of the new station".into(),
                    value: String::new(),
                    max: juggler_core::station::CALL_LETTERS_MAX,
                    id: BLANK,
                };
            }
            (ADD, Answer::Picked(i)) if i == 1 && cur.as_ref().is_some_and(|e| !e.archived) => {
                let e = cur.unwrap();
                self.change(cx, move |reg| {
                    let to = new_station_path(&data, &label(&e));
                    files::copy(&e.path, &to)?;
                    let mut n = Entry::new(&to);
                    n.calls = e.calls.clone();
                    n.slogan = e.slogan.clone();
                    reg.entries.push(n);
                    Ok(format!("Copied to {}", to.display()))
                });
            }
            (ADD, Answer::Picked(_)) => {
                return Nav::Prompt {
                    label: "Station file".into(),
                    value: String::new(),
                    max: 200,
                    id: EXISTING,
                };
            }
            (BLANK, Answer::Text(calls)) => {
                let calls = calls.trim().to_uppercase();
                if calls.is_empty() {
                    return Nav::Stay;
                }
                self.change(cx, move |reg| {
                    let to = new_station_path(&data, &calls);
                    create_blank(&to, &calls)?;
                    let mut n = Entry::new(&to);
                    n.calls = calls.clone();
                    reg.entries.push(n);
                    Ok(format!("Added {calls}"))
                });
            }
            (EXISTING, Answer::Text(p)) => {
                let path = PathBuf::from(p.trim());
                self.change(cx, move |reg| {
                    let peek = files::peek(&path)?;
                    if reg.find(&path).is_some() {
                        return Err("That station is on the list already".into());
                    }
                    let mut n = Entry::new(&path);
                    n.calls = peek.calls;
                    n.slogan = peek.slogan;
                    reg.entries.push(n);
                    Ok("Added".into())
                });
            }
            (DELETE, Answer::Yes) => {
                let Some(e) = cur else { return Nav::Stay };
                if !e.archived && !backed_up_today(&data, &e.calls, cx.env.today) {
                    return Nav::Confirm {
                        text: format!(
                            "No backup of {} was taken today. Delete it anyway?",
                            label(&e)
                        ),
                        id: DELETE_AGAIN,
                    };
                }
                return self.answer(cx, DELETE_AGAIN, Answer::Yes);
            }
            (DELETE_AGAIN, Answer::Yes) => {
                let Some(e) = cur else { return Nav::Stay };
                if cx.env.station_path.as_deref() == Some(e.path.as_path()) {
                    cx.say("This station is open here");
                    return Nav::Stay;
                }
                self.change(cx, move |reg| {
                    if e.archived {
                        std::fs::remove_file(files::archive_path(&e.path))
                            .map_err(|x| x.to_string())?;
                    } else {
                        files::delete(&e.path)?;
                    }
                    if let Some(i) = reg.find(&e.path) {
                        reg.entries.remove(i);
                    }
                    Ok(format!("Deleted {}", label(&e)))
                });
            }
            (ARCHIVE, Answer::Yes) => {
                let Some(e) = cur else { return Nav::Stay };
                if cx.env.station_path.as_deref() == Some(e.path.as_path()) {
                    cx.say("This station is open here");
                    return Nav::Stay;
                }
                self.change(cx, move |reg| {
                    files::archive(&e.path)?;
                    reg.entry(&e.path).archived = true;
                    Ok(format!("Archived {}", label(&e)))
                });
            }
            (UNARCHIVE, Answer::Yes) => return self.open_current(cx, true),
            _ => {}
        }
        Nav::Stay
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        if Some(id) != self.job {
            return Nav::Stay;
        }
        let JobUpdate::Done(any) = u else {
            return Nav::Stay;
        };
        self.job = None;
        let Some(d) = any
            .downcast_ref::<Slot>()
            .and_then(|s| s.0.lock().ok()?.take())
        else {
            return Nav::Stay;
        };
        match d {
            Done::Loaded(r, v) => {
                self.reg = Some(r);
                self.valid = v;
            }
            Done::Changed(r, v, m) => {
                self.list.clamp(r.entries.len().max(1));
                self.reg = Some(r);
                self.valid = v;
                cx.say(m);
            }
            Done::Opened(o) => return Nav::Open(o),
            Done::Password(addr) => {
                return Nav::Push(crate::screens::users::join_from_list(
                    &addr,
                    &juggler_share::default_user(),
                ));
            }
            Done::Failed(e) => cx.say(e),
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let Some(reg) = &self.reg else {
            let r = centered(d.area, 40, 3);
            dialog(&mut d.cv, r, None);
            d.cv.text(r.x + 2, r.y + 1, "Reading the station list…", BODY);
            return;
        };
        let empty = reg.entries.is_empty();
        draw_list(
            &mut d.cv,
            d.area,
            "A  Calls     Slogan                    Last used         Location",
            &self.list,
            reg.entries.len().max(empty as usize),
            &|i| {
                let Some(e) = reg.entries.get(i) else {
                    return ("No stations yet: Ins adds one".into(), DIM);
                };
                let valid = self.valid.get(i).copied().unwrap_or(true);
                let mark = if self.carrying && i == self.list.cursor {
                    '»'
                } else if e.archived {
                    '*'
                } else {
                    ' '
                };
                let (calls, slogan) = if valid {
                    (label(e), e.slogan.clone())
                } else {
                    ("New".into(), "Not valid station data".into())
                };
                (
                    format!(
                        "{mark}  {:<8}  {:<24}  {:<16}  {}",
                        fit(&calls, 8),
                        fit(&slogan, 24),
                        fit(&e.last_used, 16),
                        e.path.display()
                    ),
                    if valid { BODY } else { WARN },
                )
            },
        );
    }
}

/// The startup warning: more than eight days since the last use, or a last use after today
///. F2 goes on and rolls the log window; Esc goes on without rolling, so nothing is
/// removed until the date is right.
#[derive(Debug)]
pub struct Startup {
    text: String,
}

impl Startup {
    pub fn new(text: String) -> Startup {
        Startup { text }
    }
}

impl Screen for Startup {
    fn section(&self) -> Section {
        Section::Confirm
    }
    fn title(&self) -> String {
        "Startup".into()
    }
    fn modal(&self) -> bool {
        true
    }
    fn status(&self, _: &StationState) -> String {
        "F2 rolls the log window and goes on; Esc goes on without rolling".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        match a {
            Some(Action::Commit) => {
                let (cs, moved) = juggler_core::startup::startup(cx.st(), cx.env.today);
                cx.commit(cs);
                if moved > 0 {
                    cx.say(format!("Future moves: {moved} songs moved"));
                }
                Nav::Pop
            }
            Some(Action::Back) => Nav::Pop,
            _ => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 66, 8);
        dialog(&mut d.cv, r, Some("Startup"));
        let mut y = r.y + 2;
        let mut line = String::new();
        for w in self.text.split(' ') {
            if line.chars().count() + w.chars().count() + 1 > (r.w - 4) {
                d.cv.text(r.x + 2, y, &line, BODY);
                y += 1;
                line.clear();
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(w);
        }
        d.cv.text(r.x + 2, y, &line, BODY);
    }
}
