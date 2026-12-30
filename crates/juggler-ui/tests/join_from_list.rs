//! Opening a shared station that has users from the station list (SPEC section 34): the list
//! offers the Join screen, the password joins it, and Esc there goes back to the list.

use std::path::Path;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use juggler_core::users::{Rights, User};
use juggler_core::{Change, ChangeSet, Date, StationInfo};
use juggler_store::ChangeSink;
use juggler_store::stations::{Registry, registry_path};
use juggler_ui::app::{Event, Share};
use juggler_ui::screen::{Opened, Opener};
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 12).unwrap()
}

/// Opens as the real program does: a station someone shares is joined, without a password.
struct TestOpener {
    queue: Arc<Mutex<Vec<Event>>>,
    journal: std::path::PathBuf,
}

impl TestOpener {
    fn join_with(&self, addr: &str, user: &str, pw: Option<&str>) -> Result<Opened, String> {
        let q = self.queue.clone();
        let j = juggler_share::join(
            addr,
            user,
            None,
            pw,
            &self.journal,
            Arc::new(move |e| q.lock().unwrap().push(Event::Joined(e))),
        )
        .map_err(|e| format!("joining {addr}: {e}"))?;
        let claim = j.link.claimer();
        Ok(Opened {
            path: addr.into(),
            station: j.station,
            sink: Box::new(j.link),
            share: Share::Joined {
                session: j.session,
                seats: j.seats,
                claim: Box::new(claim),
                unacked: Vec::new(),
            },
        })
    }
}

impl Opener for TestOpener {
    fn open(&self, path: &Path) -> Result<Opened, String> {
        match juggler_store::open(path, |_| {}) {
            Ok(_) => Err("not shared".into()),
            Err(juggler_store::StoreError::InUse(Some(s))) => self.join_with(&s.addr, "Bob", None),
            Err(e) => Err(e.to_string()),
        }
    }
    fn join(&self, addr: &str, user: &str, password: &str) -> Result<Opened, String> {
        self.join_with(addr, user, Some(password))
    }
}

#[test]
fn the_station_list_asks_for_the_password() {
    let data = std::env::temp_dir().join(format!("juggler-join-list-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let path = data.join("WSHR.juggler");

    // The owner: a station with user Bob, held open and shared on loopback.
    let (mut st, mut w) = juggler_store::open(&path, |_| {}).unwrap();
    let bob = User {
        name: "Bob".into(),
        hash: juggler_store::security::hash_password("spin").unwrap(),
        rights: Rights::ALL,
    };
    let mut cs = ChangeSet::one(Change::SetStationInfo(StationInfo {
        call_letters: "WSHR".into(),
        slogan: "Shared".into(),
    }));
    cs.push(Change::PutUser {
        name: "bob".into(),
        user: Some(bob),
    });
    st.apply(&cs);
    w.submit(cs);
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let listener = juggler_share::listen(
        "127.0.0.1:0",
        None,
        true,
        Arc::new(move |e| {
            let _ = tx.lock().unwrap().send(Some(e));
        }),
    )
    .unwrap();
    w.advertise(Some(&juggler_store::Shared {
        addr: listener.addr.to_string(),
        token: None,
    }))
    .unwrap();
    let owner_st = Arc::new(st);
    let owner = std::thread::spawn(move || {
        let mut hub = juggler_share::Hub::new("Owner");
        while let Ok(Some(ev)) = rx.recv() {
            let _ = hub.handle(ev, &owner_st);
        }
    });
    let mut reg = Registry::default();
    reg.entry(&path).calls = "WSHR".into();
    reg.save(&registry_path(&data)).unwrap();

    // Bob's program: the station list.
    let mut h = Harness::new(Default::default(), today());
    h.render_each = Some((100, 30));
    let opener = Arc::new(TestOpener {
        queue: h.jobs.queue.clone(),
        journal: data.join("bob.journal"),
    });
    {
        let env = h.app.env_mut();
        env.data = data.clone();
        env.opener = Some(opener);
    }
    h.app.start_on_list();
    h.pump_jobs();
    assert!(h.text().contains("WSHR"), "{}", h.text());
    let wait = |h: &mut Harness, what: &str, done: &dyn Fn(&Harness) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !done(h) {
            h.pump_jobs();
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {what}: {}",
                h.text()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    };

    // Enter: the owner wants a password, so the Join screen opens over the list.
    h.key("Enter");
    wait(&mut h, "the Join screen", &|h| {
        h.app.top_title() == "Join a shared station"
    });
    // Esc goes back to the list, not out of the program.
    h.key("Esc");
    assert_eq!(h.app.top_title(), "Stations", "{}", h.text());
    h.key("Enter");
    wait(&mut h, "the Join screen again", &|h| {
        h.app.top_title() == "Join a shared station"
    });
    // The login name is filled in and the cursor waits in the password; Bob's user name
    // differs, so he changes it first.
    h.keys(&["Shift-Tab", "Ctrl-U"]);
    h.typed("Bob");
    h.key("Tab");
    h.typed("spin");
    assert!(!h.text().contains("spin"), "masked: {}", h.text());
    h.key("F2");
    wait(&mut h, "the joined station", &|h| {
        h.app.top_title() == "Main menu"
    });
    assert_eq!(h.st().info.call_letters, "WSHR");
    assert!(h.st().users.values().all(|u| u.hash.is_empty()));
    drop(listener);
    drop(w);
    let _ = owner;
    let _ = std::fs::remove_dir_all(&data);
}
