//! Milestone 4a exit, scripted: one person adds a second station by keyboard, switches to it,
//! backs it up, changes it, restores it and finds it as it was, and archives the first; the
//! startup roll removes what fell out of the log window.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use juggler_core::log::GeneratedHour;
use juggler_core::{Change, ChangeSet, ClockCode, Date, DateHour, StationInfo};
use juggler_store::stations::{Registry, new_station_path, registry_path};
use juggler_store::{ChangeSink, StoreEvent, files};
use juggler_ui::app::{Event, Share};
use juggler_ui::screen::{Opened, Opener};
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 30).unwrap()
}

/// Opens real station files, posting store events where the harness delivers them.
struct TestOpener {
    queue: Arc<Mutex<Vec<Event>>>,
    data: PathBuf,
}

impl Opener for TestOpener {
    fn open(&self, path: &Path) -> Result<Opened, String> {
        let q = self.queue.clone();
        let (st, w) = juggler_store::open(path, move |e| {
            q.lock().unwrap().push(match e {
                StoreEvent::Committed(n) => Event::Saved(n),
                StoreEvent::Failed(n, why) => Event::SaveFailed(n, why),
                other => Event::Store(other),
            })
        })
        .map_err(|e| e.to_string())?;
        let file = registry_path(&self.data);
        let mut reg = Registry::load(&file)?;
        reg.used(
            path,
            &st.info.call_letters,
            &st.info.slogan,
            "2026-10-30 09:00",
        );
        reg.save(&file)?;
        Ok(Opened {
            path: path.to_path_buf(),
            station: st,
            sink: Box::new(w),
            share: Share::Alone,
        })
    }
}

/// Wait for something the writer thread reports.
fn pump_until(h: &mut Harness, what: &str, done: impl Fn(&Harness) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        h.pump_jobs();
        if done(h) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}: {}",
            h.text()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn stations_backup_and_restore_by_keyboard_alone() {
    let data = std::env::temp_dir().join(format!("juggler-workflow-m4a-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();

    // Station WAAA, last used yesterday, with an hour from 40 days ago and one from 10 days ago.
    let a = new_station_path(&data, "WAAA");
    {
        let (_, mut w) = juggler_store::open(&a, |_| {}).unwrap();
        let mut cs = ChangeSet::one(Change::SetStationInfo(StationInfo {
            call_letters: "WAAA".into(),
            slogan: "First".into(),
        }));
        let hour = GeneratedHour::plain(ClockCode::parse("AA").unwrap(), &[]);
        for days in [40, 10] {
            cs.push(Change::PutHour {
                at: DateHour::new(today().add_days(-days), 9),
                hour: hour.clone(),
            });
        }
        cs.push(Change::PutSetting {
            key: "last_used".into(),
            value: today().add_days(-1).to_string(),
        });
        w.submit(cs);
        w.close().unwrap();
    }
    let mut reg = Registry::default();
    reg.entry(&a).calls = "WAAA".into();
    reg.save(&registry_path(&data)).unwrap();

    let mut h = Harness::new(Default::default(), today());
    h.render_each = Some((100, 30));
    let opener = Arc::new(TestOpener {
        queue: h.jobs.queue.clone(),
        data: data.clone(),
    });
    {
        let env = h.app.env_mut();
        env.data = data.clone();
        env.opener = Some(opener);
    }
    // `juggler stations`: the list, read by a job.
    h.app.start_on_list();
    h.pump_jobs();
    assert!(h.text().contains("WAAA"), "{}", h.text());

    // Open WAAA: the startup roll removes the hour from 40 days ago and keeps the other.
    h.key("Enter");
    assert_eq!(h.app.top_title(), "Main menu", "{}", h.text());
    assert_eq!(h.st().info.call_letters, "WAAA");
    assert!(!h.st().log.keys().any(|at| at.date == today().add_days(-40)));
    assert!(h.st().log.keys().any(|at| at.date == today().add_days(-10)));
    assert_eq!(
        h.st().settings.get("last_used").map(String::as_str),
        Some("2026-10-30")
    );

    // Utilities → Stations: add a blank station WBBB and open it.
    h.keys(&["5", "6"]);
    assert_eq!(h.app.top_title(), "Stations", "{}", h.text());
    h.keys(&["Insert", "Enter"]);
    h.typed("WBBB");
    h.key("Enter");
    assert!(h.text().contains("Added WBBB"), "{}", h.text());
    h.keys(&["End", "Enter"]);
    assert_eq!(h.st().info.call_letters, "WBBB", "{}", h.text());
    assert_eq!(h.app.top_title(), "Main menu");

    // Back it up (main menu 9 → 1).
    h.keys(&["9", "1"]);
    pump_until(&mut h, "the backup", |h| h.text().contains("Backed up to"));
    assert!(h.st().settings.contains_key("last_backup"));
    let backups = files::backups(&data.join("backups"), Some("WBBB"));
    assert_eq!(backups.len(), 1, "{backups:?}");
    h.key("Esc");

    // Change it: a slogan in the station parameters.
    h.keys(&["5", "1", "Tab"]);
    h.typed("Changed");
    h.key("F2");
    assert_eq!(h.st().info.slogan, "Changed", "{}", h.text());
    while h.app.top_title() != "Main menu" {
        h.key("Esc");
    }

    // Restore the backup: the slogan is gone again.
    h.keys(&["9", "3"]);
    assert!(h.text().contains("WBBB-"), "{}", h.text());
    h.key("Enter");
    assert!(h.text().contains("Replace this station"), "{}", h.text());
    h.key("F2");
    pump_until(&mut h, "the restore", |h| h.text().contains("Restored"));
    assert_eq!(h.st().info.slogan, "");
    assert_eq!(h.st().info.call_letters, "WBBB");
    assert_eq!(h.app.top_title(), "Main menu");

    // Archive the first station, once its old writer has let go of it.
    let deadline = Instant::now() + Duration::from_secs(10);
    while files::in_use(&a) {
        assert!(Instant::now() < deadline, "WAAA still held");
        std::thread::sleep(Duration::from_millis(10));
    }
    h.keys(&["5", "6"]);
    assert!(h.text().contains("WAAA"), "{}", h.text());
    h.keys(&["Home", "F5", "F2"]);
    assert!(h.text().contains("Archived WAAA"), "{}", h.text());
    assert!(files::archive_path(&a).exists() && !a.exists());
    // The open station cannot be archived.
    h.keys(&["End", "F5", "F2"]);
    assert!(h.text().contains("open here"), "{}", h.text());
    let reg = Registry::load(&registry_path(&data)).unwrap();
    assert!(reg.entries[0].archived && !reg.entries[1].archived);
    h.keys(&["Esc", "Esc", "Esc"]);
    let _ = std::fs::remove_dir_all(&data);
}
