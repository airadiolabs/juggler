//! One station is one SQLite file. [`open`] loads the whole working set into memory on the
//! calling thread, then hands the connection to a writer thread. The UI sends change sets
//! with [`ChangeSink::submit`], which never blocks; the writer applies them in transactions
//! and reports back through the `notify` callback.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;

use juggler_core::{ChangeSet, StationState};
use rusqlite::{Connection, OpenFlags};

pub mod earlier;
pub mod export;
pub mod files;
pub mod import;
pub mod mapping;
pub mod print;
pub mod rules_text;
mod schema;
pub mod security;
pub mod stations;

use schema::{apply, load, prepare};

/// `PRAGMA application_id` of a station file: "JGLR".
pub const APPLICATION_ID: i32 = 0x4A47_4C52;
/// The application ID of station files written before the rename (Q-163). Such a file is still a
/// station file; opening it for writing gives it the current ID.
pub const EARLIER_APPLICATION_ID: i32 = 0x5350_4C53;
/// Current schema version (`PRAGMA user_version`).
pub const SCHEMA_VERSION: i32 = 19;

/// Change sets submitted while one transaction is open are committed together, so a burst
/// of edits costs one fsync. Each set still lands whole or not at all.
const MAX_GROUP: usize = 256;

#[derive(Debug)]
pub enum StoreError {
    Sqlite(rusqlite::Error),
    NotAStationFile(PathBuf),
    TooNew {
        found: i32,
    },
    Io(std::io::Error),
    WriterGone,
    /// Another program has the file open (SPEC section 22). If it shares the station, how to
    /// join it.
    InUse(Option<Shared>),
}

/// How to reach the program that owns a station file, from its lock file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    pub addr: String,
    pub token: Option<String>,
}

impl Shared {
    fn encode(&self) -> String {
        format!(
            "share={}\ntoken={}\n",
            self.addr,
            self.token.as_deref().unwrap_or("")
        )
    }
    pub(crate) fn parse(s: &str) -> Option<Shared> {
        let mut addr = None;
        let mut token = None;
        for l in s.lines() {
            match l.split_once('=') {
                Some(("share", v)) if !v.is_empty() => addr = Some(v.to_string()),
                Some(("token", v)) if !v.is_empty() => token = Some(v.to_string()),
                _ => {}
            }
        }
        Some(Shared { addr: addr?, token })
    }
}

/// The lock file beside a station file.
pub fn lock_path(station: &Path) -> PathBuf {
    let mut p = station.as_os_str().to_owned();
    p.push("-lock");
    PathBuf::from(p)
}

/// Where the owner says how to join a shared station. It sits beside the lock file rather than
/// in it: on Windows a locked file cannot be read by other programs.
pub fn share_path(station: &Path) -> PathBuf {
    let mut p = station.as_os_str().to_owned();
    p.push("-share");
    PathBuf::from(p)
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Sqlite(e) => write!(f, "database error: {e}"),
            StoreError::NotAStationFile(p) => {
                write!(f, "{} is not a JUGGLER station file", p.display())
            }
            StoreError::TooNew { found } => {
                write!(
                    f,
                    "station file schema {found} is newer than this program ({SCHEMA_VERSION})"
                )
            }
            StoreError::Io(e) => write!(f, "{e}"),
            StoreError::WriterGone => write!(f, "the writer thread stopped"),
            StoreError::InUse(None) => write!(
                f,
                "the station is open in another JUGGLER, which does not share it (start it with --share)"
            ),
            StoreError::InUse(Some(s)) => write!(
                f,
                "the station is open in another JUGGLER, shared on {}",
                s.addr
            ),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        StoreError::Sqlite(e)
    }
}

/// What the writer reports. `Committed(n)` means every set with sequence number ≤ n is on
/// disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreEvent {
    Committed(u64),
    Failed(u64, String),
    /// A backup asked for with [`ChangeSink::backup`] is written, or why not.
    BackedUp(Result<PathBuf, String>),
    /// The station was replaced by a backup ([`ChangeSink::restore`]): the restored state.
    Restored(Result<Box<StationState>, String>),
}

/// Where the UI sends committed edits. Implemented by [`Writer`] and by test doubles.
pub trait ChangeSink {
    /// Queue a change set and return its sequence number. Never blocks.
    fn submit(&mut self, set: ChangeSet) -> u64;
    /// Write everything queued and stop. The one place the UI may wait (SPEC section 3).
    fn flush(&mut self);
    /// Back up the station as saved, after everything already submitted; the result comes
    /// back as [`StoreEvent::BackedUp`]. False if this sink cannot (SPEC section 24).
    fn backup(&mut self, _plan: files::BackupPlan) -> bool {
        false
    }
    /// Replace the station with an unpacked backup, after everything already submitted; the
    /// result comes back as [`StoreEvent::Restored`]. False if this sink cannot.
    fn restore(&mut self, _from: PathBuf) -> bool {
        false
    }
}

enum Msg {
    Apply(u64, ChangeSet),
    Backup(files::BackupPlan),
    Replace(PathBuf),
    Close,
}

/// Handle to the writer thread.
pub struct Writer {
    tx: Sender<Msg>,
    next_seq: u64,
    thread: Option<JoinHandle<Result<(), StoreError>>>,
    /// The lock file, locked for as long as the writer lives: one owner per station file.
    #[allow(dead_code)]
    lock: std::fs::File,
    station: PathBuf,
}

impl ChangeSink for Writer {
    fn submit(&mut self, set: ChangeSet) -> u64 {
        self.next_seq += 1;
        // An unbounded channel: send only fails if the writer has stopped, which the writer
        // has already reported as a failure event.
        let _ = self.tx.send(Msg::Apply(self.next_seq, set));
        self.next_seq
    }

    fn flush(&mut self) {
        let _ = self.tx.send(Msg::Close);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }

    fn backup(&mut self, plan: files::BackupPlan) -> bool {
        self.tx.send(Msg::Backup(plan)).is_ok()
    }

    fn restore(&mut self, from: PathBuf) -> bool {
        self.tx.send(Msg::Replace(from)).is_ok()
    }
}

impl Writer {
    /// Say beside the lock file that the station is shared, so a program opening the same file
    /// can join instead (Q-111). `None` stops saying it.
    pub fn advertise(&mut self, shared: Option<&Shared>) -> Result<(), StoreError> {
        let path = share_path(&self.station);
        let Some(s) = shared else {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(StoreError::Io(e)),
                _ => Ok(()),
            };
        };
        // Written whole, then renamed into place: a reader never sees half of it.
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".partial");
        let tmp = PathBuf::from(tmp);
        std::fs::write(&tmp, s.encode()).map_err(StoreError::Io)?;
        std::fs::rename(&tmp, &path).map_err(StoreError::Io)
    }

    /// Flush and stop, reporting a writer error if there was one.
    pub fn close(mut self) -> Result<(), StoreError> {
        let _ = self.tx.send(Msg::Close);
        match self.thread.take().map(|t| t.join()) {
            Some(Ok(r)) => r,
            Some(Err(_)) => Err(StoreError::WriterGone),
            None => Ok(()),
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.flush();
    }
}

/// Open a station file, creating it if it does not exist, and start its writer thread.
pub fn open(
    path: impl AsRef<Path>,
    notify: impl FnMut(StoreEvent) + Send + 'static,
) -> Result<(StationState, Writer), StoreError> {
    let path = path.as_ref();
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(StoreError::Io)?;
    }
    // One owner per station file (SPEC section 22).
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path(path))
        .map_err(StoreError::Io)?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            let text = std::fs::read_to_string(share_path(path)).unwrap_or_default();
            return Err(StoreError::InUse(Shared::parse(&text)));
        }
        Err(std::fs::TryLockError::Error(e)) => return Err(StoreError::Io(e)),
    }
    // A note left by an owner that is gone no longer says anything.
    let _ = std::fs::remove_file(share_path(path));
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    prepare(&conn, path)?;
    let state = load(&conn)?;
    let (tx, rx) = mpsc::channel();
    let station = path.to_path_buf();
    let thread = std::thread::Builder::new()
        .name("juggler-writer".into())
        .spawn(move || writer_loop(conn, rx, notify, station))
        .map_err(StoreError::Io)?;
    Ok((
        state,
        Writer {
            tx,
            next_seq: 0,
            thread: Some(thread),
            lock,
            station: path.to_path_buf(),
        },
    ))
}

fn writer_loop(
    mut conn: Connection,
    rx: Receiver<Msg>,
    mut notify: impl FnMut(StoreEvent),
    station: PathBuf,
) -> Result<(), StoreError> {
    let mut group: Vec<(u64, ChangeSet)> = Vec::with_capacity(MAX_GROUP);
    let mut closing = false;
    // A backup or a restore waits for the edits queued before it (rule 10).
    let mut barrier: Option<Msg> = None;
    while !closing {
        match rx.recv() {
            Ok(Msg::Apply(seq, set)) => group.push((seq, set)),
            Ok(m @ (Msg::Backup(_) | Msg::Replace(_))) => barrier = Some(m),
            Ok(Msg::Close) | Err(_) => break,
        }
        while barrier.is_none() && group.len() < MAX_GROUP {
            match rx.try_recv() {
                Ok(Msg::Apply(seq, set)) => group.push((seq, set)),
                Ok(m @ (Msg::Backup(_) | Msg::Replace(_))) => barrier = Some(m),
                Ok(Msg::Close) | Err(mpsc::TryRecvError::Disconnected) => {
                    closing = true;
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        if !group.is_empty() {
            commit_group(&mut conn, &mut group, &mut notify);
        }
        match barrier.take() {
            Some(Msg::Backup(plan)) => {
                notify(StoreEvent::BackedUp(files::backup(&conn, &plan)));
            }
            Some(Msg::Replace(from)) => {
                let (c, result) = replace(conn, &from, &station);
                conn = c;
                notify(StoreEvent::Restored(result));
            }
            _ => {}
        }
    }
    // Close: anything still queued is written before the thread ends.
    while let Ok(Msg::Apply(seq, set)) = rx.try_recv() {
        group.push((seq, set));
    }
    if !group.is_empty() {
        commit_group(&mut conn, &mut group, &mut notify);
    }
    conn.close().map_err(|(_, e)| StoreError::Sqlite(e))
}

/// Put an unpacked backup in the station's place and load it. On failure the station is
/// reopened as it was.
fn replace(
    conn: Connection,
    from: &Path,
    station: &Path,
) -> (Connection, Result<Box<StationState>, String>) {
    let reopen = |p: &Path| {
        Connection::open_with_flags(
            p,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
    };
    // Close with the log checkpointed, so nothing of the old station stays in the -wal file.
    let _ = conn.pragma_update(None, "wal_checkpoint", "TRUNCATE");
    if let Err((c, e)) = conn.close() {
        return (c, Err(format!("closing the station: {e}")));
    }
    let side = |s: &str| {
        let mut p = station.as_os_str().to_owned();
        p.push(s);
        PathBuf::from(p)
    };
    let swapped = std::fs::rename(from, station).map_err(|e| e.to_string());
    let _ = std::fs::remove_file(side("-wal"));
    let _ = std::fs::remove_file(side("-shm"));
    let conn = match reopen(station) {
        Ok(c) => c,
        Err(e) => {
            // Nothing sensible to write to; report and keep a connection to the path.
            let c = Connection::open_in_memory().expect("an in-memory database");
            return (c, Err(format!("reopening the station: {e}")));
        }
    };
    if let Err(e) = swapped {
        return (conn, Err(format!("restoring: {e}")));
    }
    let loaded = prepare(&conn, station)
        .map_err(|e| e.to_string())
        .and_then(|_| load(&conn).map_err(|e| e.to_string()));
    (conn, loaded.map(Box::new))
}

fn commit_group(
    conn: &mut Connection,
    group: &mut Vec<(u64, ChangeSet)>,
    notify: &mut impl FnMut(StoreEvent),
) {
    let last = group.last().map(|(s, _)| *s).unwrap_or(0);
    let result = (|| {
        let tx = conn.transaction()?;
        for (_, set) in group.iter() {
            apply(&tx, set)?;
        }
        tx.commit()
    })();
    match result {
        Ok(()) => notify(StoreEvent::Committed(last)),
        Err(e) => {
            // The group is rolled back as a whole; retry each set alone so one bad set does
            // not take its neighbours with it.
            for (seq, set) in group.iter() {
                let one = (|| {
                    let tx = conn.transaction()?;
                    apply(&tx, set)?;
                    tx.commit()
                })();
                match one {
                    Ok(()) => notify(StoreEvent::Committed(*seq)),
                    Err(e2) => notify(StoreEvent::Failed(*seq, format!("{e2} (group: {e})"))),
                }
            }
        }
    }
    group.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use juggler_core::{Change, StationInfo};

    fn temp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("juggler-store-{}-{name}", std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn creates_writes_and_reloads() {
        let path = temp("reload.juggler");
        let (state, mut w) = open(&path, |_| {}).unwrap();
        // A new station is blank but for the standard report formats.
        assert_eq!(state.report_formats.len(), 16);
        let blank = StationState {
            report_formats: state.report_formats.clone(),
            ..StationState::default()
        };
        assert_eq!(state, blank);
        let info = StationInfo {
            call_letters: "WSPL".into(),
            slogan: "All the hits".into(),
        };
        w.submit(ChangeSet::one(Change::SetStationInfo(info.clone())));
        w.close().unwrap();
        let (state, w) = open(&path, |_| {}).unwrap();
        w.close().unwrap();
        assert_eq!(state.info, info);
    }

    #[test]
    fn acknowledges_in_order_and_flushes_on_close() {
        let path = temp("acks.juggler");
        let (tx, rx) = mpsc::channel();
        let (_, mut w) = open(&path, move |e| tx.send(e).unwrap()).unwrap();
        for n in 0..1000 {
            w.submit(ChangeSet::one(Change::PutSetting {
                key: format!("k{n}"),
                value: n.to_string(),
            }));
        }
        w.close().unwrap();
        let acks: Vec<StoreEvent> = rx.try_iter().collect();
        let mut last = 0;
        for a in &acks {
            match a {
                StoreEvent::Committed(s) => {
                    assert!(*s > last);
                    last = *s;
                }
                _ => panic!("{a:?}"),
            }
        }
        assert_eq!(last, 1000);
        let (state, w) = open(&path, |_| {}).unwrap();
        w.close().unwrap();
        assert_eq!(state.settings.len(), 1000);
    }

    #[test]
    fn refuses_foreign_sqlite_files() {
        let path = temp("foreign.db");
        Connection::open(&path)
            .unwrap()
            .execute_batch("CREATE TABLE t (x);")
            .unwrap();
        assert!(matches!(
            open(&path, |_| {}),
            Err(StoreError::NotAStationFile(_))
        ));
    }
}
