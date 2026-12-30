//! Backup and restore (SPEC section 24). The writer makes a backup in order with
//! the edits; finding and unpacking backups runs as a job.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use juggler_core::{Change, ChangeSet, StationState};
use juggler_store::files::{self, BackupPlan, Unpacked};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, JobId, JobUpdate, Nav, Screen};
use crate::screens::centered;
use crate::widgets::{BODY, DIM, Field, Form, Kind, ListState, dialog, draw_list, panel};

/// Station settings.
pub const LAST_BACKUP: &str = "last_backup";
pub const BACKUP_DIR: &str = "backup_dir";
pub const BACKUP_KEEP: &str = "backup_keep";
pub const KEEP_DEFAULT: usize = 5;

fn dir(cx: &Ctx) -> PathBuf {
    cx.st()
        .settings
        .get(BACKUP_DIR)
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| cx.env.data.join("backups"))
}

fn keep(st: &StationState) -> usize {
    st.settings
        .get(BACKUP_KEEP)
        .and_then(|k| k.parse().ok())
        .filter(|k| (1..=99).contains(k))
        .unwrap_or(KEEP_DEFAULT)
}

/// `YYYY-MM-DD-HHMM` from the wall clock's `YYYY-MM-DDTHH:MM:SS`.
pub fn stamp(now: &str) -> String {
    let date: String = now.chars().take(10).collect();
    let time: String = now.chars().skip(11).take(5).filter(|c| *c != ':').collect();
    format!("{date}-{time}")
}

pub fn back_up_now(cx: &mut Ctx) -> Nav {
    let plan = BackupPlan {
        dir: dir(cx),
        calls: cx.st().info.call_letters.clone(),
        stamp: stamp(&(cx.env.now)()),
        keep: keep(cx.st()),
    };
    if cx.backup(plan) {
        cx.say("Backing up…");
    } else {
        cx.say("Back up on the computer that owns the station");
    }
    Nav::Stay
}

pub fn options(cx: &mut Ctx) -> Nav {
    let d = dir(cx).to_string_lossy().into_owned();
    let k = keep(cx.st()).to_string();
    Nav::Push(Box::new(Options {
        form: Form::new(vec![
            Field::new("Back up to directory", Kind::Text(60), &d),
            Field::new("Backups kept per station", Kind::Digits(2), &k),
        ]),
    }))
}

pub fn restore(cx: &mut Ctx) -> Nav {
    let d = dir(cx);
    let mut s = RestoreList {
        dir: d.clone(),
        found: None,
        list: ListState::default(),
        job: None,
        unpacked: None,
    };
    s.job = Some(cx.spawn(Box::new(move |post| {
        let found: Vec<(PathBuf, String)> = files::backups(&d, None)
            .into_iter()
            .map(|p| {
                let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                (p, format!("{name:<44} {:>8} KB", size.div_ceil(1024)))
            })
            .collect();
        post(JobUpdate::Done(Arc::new(Mutex::new(Some(Found::List(
            found,
        ))))));
    })));
    Nav::Push(Box::new(s))
}

#[derive(Debug)]
pub struct Options {
    form: Form,
}

impl Screen for Options {
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Backup options".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let keep = self.form.get(1);
                if !keep.parse::<usize>().is_ok_and(|k| (1..=99).contains(&k)) {
                    cx.say("Keep 1–99 backups");
                    return Nav::Stay;
                }
                let mut cs = ChangeSet::default();
                for (key, v) in [(BACKUP_DIR, self.form.get(0)), (BACKUP_KEEP, keep)] {
                    cs.push(Change::PutSetting {
                        key: key.into(),
                        value: v.trim().to_string(),
                    });
                }
                cx.commit(cs);
                Nav::Pop
            }
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        // A screen-wide panel: its name is already the frame's badge, so it is drawn bare.
        let r = d.area;
        panel(&mut d.cv, r, "Backup options");
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 28);
    }
}

enum Found {
    List(Vec<(PathBuf, String)>),
    Unpacked(Result<Unpacked, String>),
}

const RESTORE: u32 = 950;

pub struct RestoreList {
    dir: PathBuf,
    found: Option<Vec<(PathBuf, String)>>,
    list: ListState,
    job: Option<JobId>,
    unpacked: Option<Unpacked>,
}

impl std::fmt::Debug for RestoreList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RestoreList({})", self.dir.display())
    }
}

impl Screen for RestoreList {
    fn section(&self) -> Section {
        Section::List
    }
    fn title(&self) -> String {
        "Restore".into()
    }
    fn status(&self, _: &StationState) -> String {
        if self.job.is_some() {
            return "Working…".into();
        }
        format!(
            "Backups in {}, newest first. Enter restores one",
            self.dir.display()
        )
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let n = self.found.as_ref().map(|f| f.len()).unwrap_or(0);
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Open) if self.job.is_none() && n > 0 => {
                // The station is replaced: nobody else may be on it (Q-117).
                if !cx.others().is_empty() {
                    cx.say("Restoring needs the station to itself: everyone else must leave first");
                    return Nav::Stay;
                }
                let Some(station) = cx.env.station_path.clone() else {
                    cx.say("Restore works on a station opened from a file");
                    return Nav::Stay;
                };
                let from = self.found.as_ref().unwrap()[self.list.cursor].0.clone();
                self.job = Some(cx.spawn(Box::new(move |post| {
                    let r = files::unpack(&from, &station);
                    post(JobUpdate::Done(Arc::new(Mutex::new(Some(
                        Found::Unpacked(r),
                    )))));
                })));
                Nav::Stay
            }
            Some(a) => {
                self.list.act(a, n);
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        if Some(id) != self.job {
            return Nav::Stay;
        }
        let JobUpdate::Done(any) = u else {
            return Nav::Stay;
        };
        self.job = None;
        let Some(f) = any
            .downcast_ref::<Mutex<Option<Found>>>()
            .and_then(|m| m.lock().ok()?.take())
        else {
            return Nav::Stay;
        };
        match f {
            Found::List(l) => self.found = Some(l),
            Found::Unpacked(Err(e)) => cx.say(e),
            Found::Unpacked(Ok(u)) => {
                let name = self.found.as_ref().unwrap()[self.list.cursor]
                    .1
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_string();
                let convert = if u.peek.schema < juggler_store::SCHEMA_VERSION {
                    " It was made by an older JUGGLER and will be converted."
                } else {
                    ""
                };
                let text = format!(
                    "Replace this station with {} from {name}?{convert} Everything since that backup is lost",
                    if u.peek.calls.is_empty() {
                        "the backup".to_string()
                    } else {
                        u.peek.calls.clone()
                    }
                );
                self.unpacked = Some(u);
                return Nav::Confirm { text, id: RESTORE };
            }
        }
        Nav::Stay
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        let Some(u) = self.unpacked.take() else {
            return Nav::Stay;
        };
        if id == RESTORE && a == Answer::Yes && cx.restore(u.path.clone()) {
            cx.say("Restoring…");
        } else {
            let _ = std::fs::remove_file(&u.path);
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let Some(found) = &self.found else {
            let r = centered(d.area, 40, 3);
            dialog(&mut d.cv, r, None);
            d.cv.text(r.x + 2, r.y + 1, "Looking for backups…", BODY);
            return;
        };
        draw_list(
            &mut d.cv,
            d.area,
            "Backup                                            Size",
            &self.list,
            found.len().max(1),
            &|i| match found.get(i) {
                Some((_, line)) => (line.clone(), BODY),
                None => ("No backups in this directory".into(), DIM),
            },
        );
    }
}
