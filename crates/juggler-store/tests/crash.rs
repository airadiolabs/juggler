//! A committed write survives kill -9 of the writing process.
//!
//! The test re-runs its own binary as a child that commits settings as fast as it can and
//! prints each sequence number once the writer acknowledges it. The parent kills the child with
//! SIGKILL mid-stream, reopens the file and checks that every acknowledged write is there.
//! SIGKILL is a Unix signal, so the test runs on Linux and macOS.
#![cfg(unix)]

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use juggler_core::{Change, ChangeSet};

const CHILD_ENV: &str = "JUGGLER_CRASH_CHILD_PATH";

#[test]
fn committed_writes_survive_kill_9() {
    if let Ok(path) = std::env::var(CHILD_ENV) {
        child(&path);
        return;
    }
    let dir = std::env::temp_dir().join(format!("juggler-crash-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("station.juggler");
    let _ = std::fs::remove_file(&path);

    for round in 0..3 {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "committed_writes_survive_kill_9",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD_ENV, &path)
            .env("JUGGLER_CRASH_ROUND", round.to_string())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut acked = Vec::new();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let start = Instant::now();
        while acked.len() < 200 && start.elapsed() < Duration::from_secs(30) {
            match lines.next() {
                Some(Ok(l)) if l.starts_with("acked ") => acked.push(l[6..].to_string()),
                Some(_) => {}
                None => break,
            }
        }
        unsafe { libc::kill(child.id() as i32, libc::SIGKILL) };
        let _ = child.wait();
        assert!(
            acked.len() >= 200,
            "child acknowledged only {} writes",
            acked.len()
        );
        eprintln!(
            "round {round}: killed child after {} acknowledged writes",
            acked.len()
        );

        let (state, writer) = juggler_store::open(&path, |_| {}).expect("reopen after kill -9");
        writer.close().unwrap();
        for key in &acked {
            assert!(
                state.settings.contains_key(key),
                "round {round}: acknowledged write {key} lost"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn child(path: &str) {
    let round = std::env::var("JUGGLER_CRASH_ROUND").unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let (_state, mut writer) = juggler_store::open(path, move |ev| {
        let _ = tx.send(ev);
    })
    .unwrap();
    let mut keys = std::collections::HashMap::new();
    // Runs until the parent kills it.
    let mut n = 0u64;
    loop {
        n += 1;
        let key = format!("r{round}-k{n}");
        let seq = juggler_store::ChangeSink::submit(
            &mut writer,
            ChangeSet::one(Change::PutSetting {
                key: key.clone(),
                value: n.to_string(),
            }),
        );
        keys.insert(seq, key);
        while let Ok(ev) = rx.try_recv() {
            if let juggler_store::StoreEvent::Committed(s) = ev {
                // Every set up to s is committed.
                let mut done: Vec<u64> = keys.keys().copied().filter(|k| *k <= s).collect();
                done.sort_unstable();
                for k in done {
                    println!("acked {}", keys.remove(&k).unwrap());
                }
            }
        }
        if n.is_multiple_of(64) {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
