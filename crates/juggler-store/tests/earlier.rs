//! Q-163: the data folder and station files from before the rename are moved on first start.

use juggler_store::earlier::adopt;
use juggler_store::stations::{Registry, registry_path};

fn home(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("juggler-earlier-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A station written by the earlier build: the earlier application ID and extension.
fn earlier_station(path: &std::path::Path, calls: &str) {
    let (st, w) = juggler_store::open(path, |_| {}).unwrap();
    w.close().unwrap();
    drop(st);
    let c = rusqlite::Connection::open(path).unwrap();
    c.pragma_update(
        None,
        "application_id",
        juggler_store::EARLIER_APPLICATION_ID,
    )
    .unwrap();
    c.execute("UPDATE station SET call_letters = ?1", [calls])
        .unwrap();
}

#[test]
fn moves_the_folder_the_files_and_the_list() {
    let h = home("move");
    let old = h.join("splus");
    std::fs::create_dir_all(old.join("stations")).unwrap();
    std::fs::create_dir_all(old.join("backups")).unwrap();
    earlier_station(&old.join("station.splus"), "WONE");
    earlier_station(&old.join("stations/WTWO.splus"), "WTWO");
    std::fs::write(old.join("backups/WONE-2026-10-16-1708.splus-backup"), b"x").unwrap();
    let outside = h.join("elsewhere.splus");
    earlier_station(&outside, "WOUT");
    let mut list = Registry::default();
    for p in [
        old.join("station.splus"),
        old.join("stations/WTWO.splus"),
        outside.clone(),
    ] {
        list.entry(&p);
    }
    list.save(&registry_path(&old)).unwrap();

    let new = adopt(&h).unwrap().expect("moved");
    assert_eq!(new, h.join("juggler"));
    assert!(!old.exists());
    assert!(new.join("station.juggler").is_file());
    assert!(new.join("stations/WTWO.juggler").is_file());
    assert!(!new.join("station.splus").exists());
    // Backups keep their name and are still listed.
    assert_eq!(
        juggler_store::files::backups(&new.join("backups"), Some("WONE")).len(),
        1
    );
    // The list follows; a station outside the folder is left where it is.
    let paths: Vec<_> = Registry::load(&registry_path(&new))
        .unwrap()
        .entries
        .into_iter()
        .map(|e| e.path)
        .collect();
    assert_eq!(
        paths,
        [
            new.join("station.juggler"),
            new.join("stations/WTWO.juggler"),
            outside.clone()
        ]
    );
    // Both still open, and opening gives them the current application ID.
    for p in [new.join("station.juggler"), outside] {
        let (st, w) = juggler_store::open(&p, |_| {}).unwrap();
        w.close().unwrap();
        drop(st);
        let id: i32 = rusqlite::Connection::open(&p)
            .unwrap()
            .query_row("PRAGMA application_id", [], |r| r.get(0))
            .unwrap();
        assert_eq!(id, juggler_store::APPLICATION_ID);
    }
    // A second start has nothing to do.
    assert_eq!(adopt(&h).unwrap(), None);
}

#[test]
fn refuses_while_a_station_is_open() {
    let h = home("open");
    let old = h.join("splus");
    std::fs::create_dir_all(&old).unwrap();
    let s = old.join("station.splus");
    earlier_station(&s, "WONE");
    let (_st, w) = juggler_store::open(&s, |_| {}).unwrap();
    assert!(adopt(&h).unwrap_err().contains("open in another JUGGLER"));
    assert!(s.is_file() && !h.join("juggler").exists());
    w.close().unwrap();
}
