//! Milestone 4a fixtures (SPEC section 24): backups, restores, and station files.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use juggler_core::{Change, ChangeSet, StationInfo, StationState};
use juggler_store::files::{self, BackupPlan};
use juggler_store::stations::{Registry, new_station_path};
use juggler_store::{ChangeSink, StoreEvent, Writer, open};

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("juggler-files-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn opened(path: &std::path::Path) -> (StationState, Writer, Receiver<StoreEvent>) {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let (st, w) = open(path, move |e| {
        let _ = tx.lock().unwrap().send(e);
    })
    .unwrap();
    (st, w, rx)
}

fn setting(k: &str, v: &str) -> ChangeSet {
    ChangeSet::one(Change::PutSetting {
        key: k.into(),
        value: v.into(),
    })
}

fn wait<T>(rx: &Receiver<StoreEvent>, pick: impl Fn(StoreEvent) -> Option<T>) -> T {
    loop {
        let e = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("a store event");
        if let Some(t) = pick(e) {
            return t;
        }
    }
}

fn plan(dir: &std::path::Path, stamp: &str, keep: usize) -> BackupPlan {
    BackupPlan {
        dir: dir.to_path_buf(),
        calls: "WFIX".into(),
        stamp: stamp.into(),
        keep,
    }
}

#[test]
fn a_backup_holds_every_edit_before_it_and_a_restore_brings_it_back() {
    let d = tmp("backup");
    let station = d.join("station.juggler");
    let (_, mut w, rx) = opened(&station);
    w.submit(ChangeSet::one(Change::SetStationInfo(StationInfo {
        call_letters: "WFIX".into(),
        slogan: "Fixed".into(),
    })));
    // Submitted just before the backup: it is in it.
    w.submit(setting("a", "before"));
    assert!(w.backup(plan(&d.join("backups"), "2026-10-10-0900", 5)));
    let file = wait(&rx, |e| match e {
        StoreEvent::BackedUp(r) => Some(r.unwrap()),
        _ => None,
    });
    assert!(
        file.ends_with("WFIX-2026-10-10-0900.juggler-backup"),
        "{file:?}"
    );
    w.submit(setting("a", "after"));
    w.submit(setting("b", "only after"));
    // Restore: unpack, check, replace through the writer.
    let u = files::unpack(&file, &station).unwrap();
    assert_eq!(u.peek.calls, "WFIX");
    assert!(w.restore(u.path));
    let st = wait(&rx, |e| match e {
        StoreEvent::Restored(r) => Some(r.unwrap()),
        _ => None,
    });
    assert_eq!(st.settings.get("a").map(String::as_str), Some("before"));
    assert!(!st.settings.contains_key("b"));
    // Edits after the restore land in the restored station.
    w.submit(setting("c", "after restore"));
    w.close().unwrap();
    let (back, w, _) = opened(&station);
    w.close().unwrap();
    assert_eq!(back.settings.get("a").map(String::as_str), Some("before"));
    assert_eq!(
        back.settings.get("c").map(String::as_str),
        Some("after restore")
    );
    assert_eq!(back.info.call_letters, "WFIX");
}

#[test]
fn only_the_newest_backups_are_kept() {
    let d = tmp("keep");
    let station = d.join("station.juggler");
    let (_, mut w, rx) = opened(&station);
    let dir = d.join("backups");
    for stamp in ["2026-10-08-0900", "2026-10-09-0900", "2026-10-10-0900"] {
        w.backup(plan(&dir, stamp, 2));
        wait(&rx, |e| match e {
            StoreEvent::BackedUp(r) => Some(r.unwrap()),
            _ => None,
        });
        // Distinct modification times.
        std::thread::sleep(Duration::from_millis(20));
    }
    w.close().unwrap();
    let left: Vec<String> = files::backups(&dir, Some("WFIX"))
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        left,
        vec![
            "WFIX-2026-10-10-0900.juggler-backup",
            "WFIX-2026-10-09-0900.juggler-backup"
        ]
    );
}

#[test]
fn a_backup_from_a_newer_program_is_refused() {
    let d = tmp("newer");
    let station = d.join("station.juggler");
    let (_, w, _) = opened(&station);
    w.close().unwrap();
    // A station file claiming a later schema.
    let future = d.join("future.juggler");
    std::fs::copy(&station, &future).unwrap();
    let c = rusqlite_free_bump(&future);
    assert!(c);
    let packed = d.join("future.juggler-backup");
    files::compress(&future, &packed).unwrap();
    let e = files::unpack(&packed, &station).unwrap_err();
    assert!(e.starts_with("Incompatible data"), "{e}");
}

/// Raise a station file's schema version by one, with the store's own connection rules.
fn rusqlite_free_bump(path: &std::path::Path) -> bool {
    let (_, w) = open(path, |_| {}).unwrap();
    w.close().unwrap();
    // The writer keeps the version; set it through SQLite's header: byte 60, big-endian.
    let mut bytes = std::fs::read(path).unwrap();
    let v = i32::from_be_bytes(bytes[60..64].try_into().unwrap()) + 1;
    bytes[60..64].copy_from_slice(&v.to_be_bytes());
    std::fs::write(path, bytes).unwrap();
    for s in ["-wal", "-shm"] {
        let mut p = path.as_os_str().to_owned();
        p.push(s);
        let _ = std::fs::remove_file(PathBuf::from(p));
    }
    files::peek(path).unwrap().schema == juggler_store::SCHEMA_VERSION + 1
}

#[test]
fn stations_are_copied_archived_unarchived_and_deleted() {
    let d = tmp("list");
    let a = new_station_path(&d, "WAAA");
    let (_, mut w, _) = opened(&a);
    w.submit(ChangeSet::one(Change::SetStationInfo(StationInfo {
        call_letters: "WAAA".into(),
        slogan: "First".into(),
    })));
    w.close().unwrap();
    assert_eq!(files::peek(&a).unwrap().calls, "WAAA");
    // A copy, under a fresh name.
    let b = new_station_path(&d, "WAAA");
    assert_ne!(a, b);
    files::copy(&a, &b).unwrap();
    assert_eq!(files::peek(&b).unwrap().slogan, "First");
    // While open, it can be neither archived nor deleted.
    let (_, held, _) = opened(&a);
    assert!(files::archive(&a).is_err());
    assert!(files::delete(&a).is_err());
    held.close().unwrap();
    let gz = files::archive(&a).unwrap();
    assert!(gz.exists() && !a.exists());
    files::unarchive(&a).unwrap();
    assert!(a.exists() && !gz.exists());
    assert_eq!(files::peek(&a).unwrap().calls, "WAAA");
    files::delete(&b).unwrap();
    assert!(!b.exists());
    // The list keeps its order through a save and a load.
    let file = d.join("stations.toml");
    let mut reg = Registry::default();
    reg.used(&a, "WAAA", "First", "2026-10-10 09:00");
    reg.entry(&d.join("other.juggler")).calls = "WOTH".into();
    reg.entries.swap(0, 1);
    reg.save(&file).unwrap();
    let back = Registry::load(&file).unwrap();
    assert_eq!(back, reg);
    assert_eq!(back.entries[1].last_used, "2026-10-10 09:00");
    assert!(
        Registry::load(&d.join("missing.toml"))
            .unwrap()
            .entries
            .is_empty()
    );
}

/// A version 16 station gets the two later standard formats on its first free rows from 15
/// (SPEC section 29).
#[test]
fn version_16_gets_the_later_standard_formats() {
    let path = std::env::temp_dir().join(format!("juggler-v16-{}.juggler", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let (_, w) = juggler_store::open(&path, |_| {}).unwrap();
    w.close().unwrap();
    {
        // As a version 16 file: fourteen standard formats and the user's own on row 15.
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
"ALTER TABLE song DROP COLUMN chart;
             ALTER TABLE song DROP COLUMN research;
             ALTER TABLE song DROP COLUMN research_note;
             ALTER TABLE song DROP COLUMN entered;
             ALTER TABLE song DROP COLUMN history;
             DROP TABLE user;
             ALTER TABLE clock DROP COLUMN edited;
             DELETE FROM report_format WHERE n > 14;
             INSERT INTO report_format (n, body) VALUES (15, 'name=Mine\nparams=62,0,0,0,0,0,0,asc\n');
             PRAGMA user_version = 16;",
        )
        .unwrap();
    }
    let (st, w) = juggler_store::open(&path, |_| {}).unwrap();
    w.close().unwrap();
    assert_eq!(st.report_formats[&15].name, "Mine");
    assert_eq!(st.report_formats[&16].name, "Category Change Report");
    assert_eq!(st.report_formats[&17].name, "Playlist");
    assert_eq!(st.report_formats.len(), 17);
    let _ = std::fs::remove_file(&path);
}

/// A clock's last-edited day is kept in the station file.
#[test]
fn a_clocks_edited_day_survives_reopening() {
    use juggler_core::clock::Clock;
    use juggler_core::{ClockCode, Date};
    let path = tmp("clock-edited").join("station.juggler");
    let (_, mut w, _rx) = opened(&path);
    let aa = ClockCode::parse("AA").unwrap();
    let mut c = Clock::new(aa, "Main", Vec::new());
    c.edited = Some(Date::from_ymd(2026, 10, 17).unwrap());
    w.submit(ChangeSet::one(Change::PutClock(c.clone())));
    w.close().unwrap();
    let (st, w, _rx) = opened(&path);
    w.close().unwrap();
    assert_eq!(st.clocks[&aa], c);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}
