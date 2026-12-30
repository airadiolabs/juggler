//! The headless pipeline end to end, through the real binary and a real station file:
//! setup → songs → schedule → histmap → unschedule → schedule again.

use std::path::{Path, PathBuf};
use std::process::Command;

use juggler_core::engine::{Range, RunOptions, schedule};
use juggler_core::histmap::{Display, Selection, history_map};
use juggler_core::*;

const SETUP: &str = r##"
[station]
call_letters = "WFIX"

[[category]]
code = "H"
name = "Hot"
pass = 1
depth = { 1 = 1 }
kick = { tue = "4@0", wed = "4@0", thu = "4@0", fri = "4@0", sat = "2@0" }

[[clock]]
code = "HH"
name = "Two hot"
positions = ["H1", "H1"]

[assignment]
all = "HH"
sun = "HH HH HH HH HH . . . . . . . HH HH HH HH HH HH HH HH HH HH HH HH"
mon = "HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH . . . . . ."
tue = "HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH . . . . . ."
wed = "HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH . . . . . ."
thu = "HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH . . . . . ."
fri = "HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH HH . . . . . ."
"##;

fn songs() -> String {
    let mut s = String::from("id,title,artist1,category,level,runtime\n");
    for n in 1..=9 {
        s.push_str(&format!("{n},Song {n},Artist {n},H,1,3:30\n"));
    }
    s
}

/// The binary with a data folder of its own, so no test touches the real one (or moves it, Q-163).
/// A test that sets `XDG_DATA_HOME` itself overrides this.
fn bin() -> Command {
    let data = std::env::temp_dir().join(format!("juggler-headless-data-{}", std::process::id()));
    let mut c = Command::new(env!("CARGO_BIN_EXE_juggler"));
    c.env("XDG_DATA_HOME", data);
    c
}

fn juggler(station: &Path, args: &[&str]) -> String {
    let out = bin()
        .arg("--station")
        .arg(station)
        .args(args)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        out.status.success(),
        "juggler {args:?} failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    stdout
}

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("juggler-cli-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn fixture_c_through_the_binary() {
    let dir = temp("fixture-c");
    let station = dir.join("station.juggler");
    let _ = std::fs::remove_file(&station);
    std::fs::write(dir.join("setup.toml"), SETUP).unwrap();
    std::fs::write(dir.join("songs.csv"), songs()).unwrap();

    juggler(
        &station,
        &["import", "setup", dir.join("setup.toml").to_str().unwrap()],
    );
    let out = juggler(
        &station,
        &["import", "songs", dir.join("songs.csv").to_str().unwrap()],
    );
    assert!(out.contains("9 added"), "{out}");
    let out = juggler(
        &station,
        &[
            "schedule",
            "--from",
            "2026-10-04",
            "--to",
            "2026-10-10",
            "--seed",
            "1",
        ],
    );
    assert!(out.contains("5 kicks"), "{out}");
    let hist = |station: &Path| {
        juggler(
            station,
            &[
                "histmap",
                "--category",
                "H",
                "--level",
                "1",
                "--from",
                "2026-10-04",
                "--to",
                "2026-10-10",
                "--json",
            ],
        )
    };
    let first = hist(&station);

    // The same run in memory, from the same inputs, gives the same map.
    let mut st = StationState::default();
    st.apply(&juggler_store_setup(&st));
    let sunday = Date::from_ymd(2026, 10, 4).unwrap();
    let saturday = sunday.add_days(6);
    let r = schedule(
        &st,
        Range::new(DateHour::new(sunday, 0), DateHour::new(saturday, 23)).unwrap(),
        &RunOptions::default(),
        &mut SeededRng::new(1),
    );
    st.apply(&r.changes);
    let want = history_map(
        &st,
        &Selection::Category {
            cat: CatCode::new('H').unwrap(),
            level: Some(1),
        },
        sunday,
        saturday,
        Display::Combined,
    );
    assert_eq!(first.trim(), want.to_json());

    // Fixture C's first song of each day, read back through the text map's first cells is
    // covered by the core fixtures; here: unschedule and reschedule give the identical map.
    juggler(
        &station,
        &["unschedule", "--from", "2026-10-04", "--to", "2026-10-10"],
    );
    let empty = hist(&station);
    let blank = format!("\"cells\":\"{}\"", " ".repeat(24));
    assert_eq!(
        empty.matches(&blank).count(),
        7,
        "every day is empty again: {empty}"
    );
    juggler(
        &station,
        &[
            "schedule",
            "--from",
            "2026-10-04",
            "--to",
            "2026-10-10",
            "--seed",
            "1",
        ],
    );
    assert_eq!(hist(&station), first);
    assert!(juggler(&station, &["verify"]).starts_with("ok:"));
    let audit = juggler(
        &station,
        &["audit", "--date", "2026-10-06", "--position", "00:1"],
    );
    assert!(
        audit.contains("2026-10-06:00 position 1 (H1, pass 1, depth 1)"),
        "{audit}"
    );
    assert!(
        audit.contains("scheduled 3"),
        "fixture C: Tuesday opens with song 3 after the kick:\n{audit}"
    );
    let csv = juggler(&station, &["export", "log", "--date", "2026-10-06"]);
    let lines: Vec<&str> = csv.lines().collect();
    assert!(
        lines[0].starts_with("date,hour,clock,position"),
        "{}",
        lines[0]
    );
    assert_eq!(lines.len(), 1 + 18 * 2, "Tuesday has 18 hours of two songs");
    assert!(
        lines[1].starts_with(
            "2026-10-06,0,HH,1,1,00:00:00,00:00:00,song,3,3,H1,H1,Song 3,Artist 3,3:30"
        ),
        "{}",
        lines[1]
    );
    let json = juggler(
        &station,
        &["export", "log", "--date", "2026-10-06", "--format", "json"],
    );
    assert!(
        json.starts_with("{\"date\":\"2026-10-06\",\"positions\":[{\"date\":\"2026-10-06\""),
        "{json}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Build the same station in memory, through the same import functions the binary uses.
fn juggler_store_setup(st: &StationState) -> ChangeSet {
    let mut cs = juggler_store_import_setup(st);
    let mut tmp = st.clone();
    tmp.apply(&cs);
    let songs = juggler_store::import::songs_csv(&tmp, &songs(), Date(0)).unwrap();
    cs.changes.extend(songs.changes.changes);
    cs
}

fn juggler_store_import_setup(st: &StationState) -> ChangeSet {
    juggler_store::import::setup_toml(st, SETUP).unwrap()
}

#[test]
fn import_reports_rejects_by_line_and_exit_code() {
    let dir = temp("rejects");
    let station = dir.join("station.juggler");
    let _ = std::fs::remove_file(&station);
    std::fs::write(dir.join("setup.toml"), SETUP).unwrap();
    std::fs::write(
        dir.join("songs.csv"),
        "id,title,artist1,category,level,runtime\n1,A,B,H,1,3:00\n2,A,B,Q,1,3:00\n",
    )
    .unwrap();
    juggler(
        &station,
        &["import", "setup", dir.join("setup.toml").to_str().unwrap()],
    );
    let out = bin()
        .arg("--station")
        .arg(&station)
        .args(["import", "songs", dir.join("songs.csv").to_str().unwrap()])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(3));
    assert!(
        text.contains("songs.csv:3: rejected: unknown category Q"),
        "{text}"
    );
    assert!(text.contains("1 added"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn http(addr: &str, req: &str) -> String {
    use std::io::{Read, Write};
    for _ in 0..100 {
        if let Ok(mut s) = std::net::TcpStream::connect(addr) {
            s.write_all(req.as_bytes()).unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            return out;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("no server on {addr}");
}

/// `juggler serve`: read a day's log, post its as-run, read the reconciled log back.
#[test]
fn serve_reads_the_log_and_takes_an_as_run() {
    let dir = temp("serve");
    let station = dir.join("station.juggler");
    let _ = std::fs::remove_file(&station);
    std::fs::write(dir.join("setup.toml"), SETUP).unwrap();
    std::fs::write(dir.join("songs.csv"), songs()).unwrap();
    juggler(
        &station,
        &["import", "setup", dir.join("setup.toml").to_str().unwrap()],
    );
    juggler(
        &station,
        &["import", "songs", dir.join("songs.csv").to_str().unwrap()],
    );
    juggler(
        &station,
        &[
            "schedule",
            "--from",
            "2026-10-05",
            "--to",
            "2026-10-05",
            "--seed",
            "3",
        ],
    );
    let addr = free_addr();
    let mut child = bin()
        .arg("--station")
        .arg(&station)
        .args(["serve", "--api", &addr, "--api-token", "t0ken"])
        .spawn()
        .unwrap();
    let get = |path: &str, auth: bool| {
        http(
            &addr,
            &format!(
                "GET {path} HTTP/1.1\r\nHost: x\r\n{}Connection: close\r\n\r\n",
                if auth {
                    "Authorization: Bearer t0ken\r\n"
                } else {
                    ""
                }
            ),
        )
    };
    assert!(get("/v1/health", false).starts_with("HTTP/1.1 401"));
    let log = get("/v1/log/2026-10-05?format=csv", true);
    assert!(log.starts_with("HTTP/1.1 200"), "{log}");
    // The first song of 9 AM aired; then song 9, which was not scheduled there.
    let first = log
        .lines()
        .find(|l| l.starts_with("2026-10-05,9,HH,1,"))
        .unwrap()
        .split(',')
        .nth(8)
        .unwrap()
        .to_string();
    let body = format!("date,time,id\n2026-10-05,09:00,{first}\n2026-10-05,09:03:30,9\n");
    let resp = http(
        &addr,
        &format!(
            "POST /v1/asrun HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer t0ken\r\nContent-Type: text/csv\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ),
    );
    assert!(resp.starts_with("HTTP/1.1 200"), "{resp}");
    let log = get("/v1/log/2026-10-05?format=csv", true);
    let nine: Vec<&str> = log
        .lines()
        .filter(|l| l.starts_with("2026-10-05,9,"))
        .collect();
    assert!(
        nine[1].contains(",9,") && nine[1].contains("reconciled"),
        "{nine:?}"
    );
    child.kill().unwrap();
    let _ = child.wait();
    // The reconciliation was written to the station file.
    let csv = juggler(&station, &["export", "log", "--date", "2026-10-05"]);
    assert!(csv.contains("reconciled"), "{csv}");
}

/// A free port below the ephemeral range, so no client connection from a test running beside
/// this one can be handed it before the server binds (as a port from `:0` can).
fn free_addr() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let base = std::process::id() * 37;
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let port = 20000 + (base + n * 13) % 10000;
        let addr = format!("127.0.0.1:{port}");
        if std::net::TcpListener::bind(&addr).is_ok() {
            return addr;
        }
    }
}

/// `juggler serve --share`: a second program on the same file is refused and told where to join;
/// a joined program's change is on disk once it is reported saved (SPEC section 22).
#[test]
fn serve_shares_the_station() {
    use juggler_store::ChangeSink;
    let dir = temp("share");
    let station = dir.join("station.juggler");
    let _ = std::fs::remove_file(&station);
    std::fs::write(dir.join("setup.toml"), SETUP).unwrap();
    std::fs::write(dir.join("songs.csv"), songs()).unwrap();
    juggler(
        &station,
        &["import", "setup", dir.join("setup.toml").to_str().unwrap()],
    );
    juggler(
        &station,
        &["import", "songs", dir.join("songs.csv").to_str().unwrap()],
    );
    let (api, share) = (free_addr(), free_addr());
    let mut child = bin()
        .arg("--station")
        .arg(&station)
        .args([
            "serve",
            "--api",
            &api,
            "--share",
            &share,
            "--share-token",
            "s3cret",
        ])
        .spawn()
        .unwrap();
    let lock = juggler_store::share_path(&station);
    for _ in 0..200 {
        if std::fs::read_to_string(&lock).is_ok_and(|t| t.contains("share=")) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    // A second program is refused, and told where the station is shared.
    let out = bin()
        .arg("--station")
        .arg(&station)
        .arg("verify")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains(&format!("shared on {share}")), "{err}");
    // Join, retitle song 1, wait until it is saved.
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    let mut j = juggler_share::join(
        &share,
        "Tester",
        Some("s3cret"),
        None,
        &dir.join("unsent.journal"),
        std::sync::Arc::new(move |e| {
            let _ = tx.lock().unwrap().send(e);
        }),
    )
    .unwrap();
    let mut song = j.station.library[&SongId::new("1").unwrap()].clone();
    song.title = "Retitled".into();
    let n = j
        .link
        .submit(ChangeSet::one(Change::PutSong(Box::new(song))));
    loop {
        match rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap() {
            juggler_share::ToClient::Saved(k) if k >= n => break,
            _ => {}
        }
    }
    child.kill().unwrap();
    let _ = child.wait();
    drop(j);
    let (st, w) = juggler_store::open(&station, |_| {}).unwrap();
    w.close().unwrap();
    assert_eq!(st.library[&SongId::new("1").unwrap()].title, "Retitled");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `juggler backup` then `juggler restore`: the station is as it was when backed up (SPEC 24).
#[test]
fn backup_and_restore_through_the_binary() {
    let dir = temp("backup");
    let station = dir.join("station.juggler");
    let _ = std::fs::remove_file(&station);
    std::fs::write(dir.join("setup.toml"), SETUP).unwrap();
    std::fs::write(dir.join("songs.csv"), songs()).unwrap();
    juggler(
        &station,
        &["import", "setup", dir.join("setup.toml").to_str().unwrap()],
    );
    let backups = dir.join("backups");
    let out = juggler(&station, &["backup", "--to", backups.to_str().unwrap()]);
    let file = out.trim().to_string();
    assert!(file.ends_with(".juggler-backup"), "{out}");
    // Songs arrive after the backup.
    juggler(
        &station,
        &["import", "songs", dir.join("songs.csv").to_str().unwrap()],
    );
    let (st, w) = juggler_store::open(&station, |_| {}).unwrap();
    w.close().unwrap();
    assert_eq!(st.library.len(), 9);
    assert!(st.settings.contains_key("last_backup"));
    let out = juggler(&station, &["restore", &file]);
    assert!(out.contains("restored WFIX"), "{out}");
    let (st, w) = juggler_store::open(&station, |_| {}).unwrap();
    w.close().unwrap();
    assert!(st.library.is_empty());
    assert_eq!(st.info.call_letters, "WFIX");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A song list in another layout imports with a mapping on the command line (SPEC section 28).
#[test]
fn import_songs_in_another_layout() {
    let dir = temp("mapped");
    let station = dir.join("station.juggler");
    let _ = std::fs::remove_file(&station);
    std::fs::write(dir.join("setup.toml"), SETUP).unwrap();
    std::fs::write(
        dir.join("chart.csv"),
        "ARTIST,TITLE,LABEL,YEAR,PLAYS\nANN F/BO,ONE,HARBOR,2026,9\nCY,TWO F/DEE,EPIC,2016,2\n",
    )
    .unwrap();
    juggler(
        &station,
        &["import", "setup", dir.join("setup.toml").to_str().unwrap()],
    );
    let chart = dir.join("chart.csv");
    let args = [
        "import",
        "songs",
        chart.to_str().unwrap(),
        "--map",
        "PLAYS=,YEAR=era",
        "--category",
        "H",
        "--runtime",
        "3:30",
        "--first-id",
        "501",
        "--featured",
    ];
    let out = bin()
        .arg("--station")
        .arg(&station)
        .args(args)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(text.contains("2 added"), "{text}");
    let (st, w) = juggler_store::open(&station, |_| {}).unwrap();
    w.close().unwrap();
    let s = &st.library[&SongId::new("502").unwrap()];
    assert_eq!(
        (s.title.as_str(), s.artist2.as_deref()),
        ("TWO", Some("DEE"))
    );
    assert_eq!(s.extra.get(5), "EPIC");
    assert_eq!(s.era.as_deref(), Some("2016"));
    // Without a category the mapping is refused.
    let out = bin()
        .arg("--station")
        .arg(&station)
        .args([
            "import",
            "songs",
            chart.to_str().unwrap(),
            "--first-id",
            "600",
        ])
        .output()
        .unwrap();
    assert_ne!(out.status.code(), Some(0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[cfg(target_os = "linux")]
fn install_desktop_puts_the_entry_and_icon_where_the_desktop_looks() {
    let home = temp("desktop");
    let out = bin()
        .env("XDG_DATA_HOME", &home)
        .arg("install-desktop")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let entry =
        std::fs::read_to_string(home.join("applications/com.airadiolabs.juggler.desktop")).unwrap();
    let exe = std::fs::canonicalize(env!("CARGO_BIN_EXE_juggler")).unwrap();
    assert!(
        entry.contains(&format!("Exec={}\n", exe.display())),
        "{entry}"
    );
    assert!(entry.contains("Icon=com.airadiolabs.juggler\n"), "{entry}");
    assert!(
        entry.contains("StartupWMClass=com.airadiolabs.juggler\n"),
        "{entry}"
    );
    let icon = std::fs::read_to_string(
        home.join("icons/hicolor/scalable/apps/com.airadiolabs.juggler.svg"),
    )
    .unwrap();
    assert!(icon.starts_with("<svg"), "{icon}");
    // Running it again replaces the files.
    let again = bin()
        .env("XDG_DATA_HOME", &home)
        .arg("install-desktop")
        .output()
        .unwrap();
    assert!(again.status.success(), "{again:?}");
    let _ = std::fs::remove_dir_all(&home);
}
