//! Milestone 3d fixtures (SPEC section 22) over loopback: an owner loop with a [`Hub`], and
//! joined programs.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use juggler_core::library::Song;
use juggler_core::policy::Category;
use juggler_core::share::{Area, Kind};
use juggler_core::{CatCode, Change, ChangeSet, Runtime, SongId, StationState};
use juggler_share::client::journal_path;
use juggler_share::{Hub, ToClient, ToOwner, join, listen};
use juggler_store::ChangeSink;

fn station() -> StationState {
    let mut st = StationState::default();
    let a = CatCode::new('A').unwrap();
    st.policy.categories.insert(
        a,
        Category {
            code: a,
            name: "A".into(),
            display_order: 0,
            pass: Some(1),
        },
    );
    for n in 1..=5 {
        let s = Song::new(
            SongId::new(&n.to_string()).unwrap(),
            &format!("Title {n}"),
            &format!("Artist {n}"),
            a,
            1,
            Runtime(200),
        );
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    }
    st
}

fn retitle(st: &StationState, n: u32, title: &str) -> ChangeSet {
    let mut s = st.library[&SongId::new(&n.to_string()).unwrap()].clone();
    s.title = title.into();
    ChangeSet::one(Change::PutSong(Box::new(s)))
}

/// An owner: a loop thread with a hub; the "store" saves at once. Returns the state it holds.
struct Owner {
    state: Arc<Mutex<Arc<StationState>>>,
    stop: Sender<Option<ToOwner>>,
    listener: Option<juggler_share::Listener>,
    addr: String,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Owner {
    fn start(st: StationState, addr: &str, token: Option<&str>) -> Owner {
        let (tx, rx) = channel::<Option<ToOwner>>();
        let post_tx = Mutex::new(tx.clone());
        let post: juggler_share::host::Post = Arc::new(move |ev| {
            let _ = post_tx.lock().unwrap().send(Some(ev));
        });
        let listener = listen(addr, token.map(str::to_string), false, post).unwrap();
        let state = Arc::new(Mutex::new(Arc::new(st)));
        let shared = state.clone();
        let thread = std::thread::spawn(move || {
            let mut hub = Hub::new("owner");
            let mut seq = 0;
            while let Ok(Some(ev)) = rx.recv() {
                let st = shared.lock().unwrap().clone();
                if let Some((session, their, set)) = hub.handle(ev, &st) {
                    let mut guard = shared.lock().unwrap();
                    Arc::make_mut(&mut guard).apply(&set);
                    seq += 1;
                    hub.taken(session, their, set, seq);
                    hub.saved(seq, None);
                }
            }
            // Dropping the hub closes every connection.
        });
        Owner {
            addr: listener.addr.to_string(),
            listener: Some(listener),
            state,
            stop: tx,
            thread: Some(thread),
        }
    }

    fn state(&self) -> StationState {
        (**self.state.lock().unwrap()).clone()
    }

    fn stop(mut self) -> StationState {
        self.listener.take();
        let _ = self.stop.send(None);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.state()
    }
}

/// A joined program: its station, kept as a joined app would.
struct Client {
    station: StationState,
    unacked: Vec<(u64, ChangeSet)>,
    link: juggler_share::Link,
    rx: Receiver<ToClient>,
    saved: u64,
}

impl Client {
    fn join(
        addr: &str,
        user: &str,
        token: Option<&str>,
        journal: &std::path::Path,
    ) -> Result<Client, String> {
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let j = join(
            addr,
            user,
            token,
            None,
            journal,
            Arc::new(move |e| {
                let _ = tx.lock().unwrap().send(e);
            }),
        )?;
        Ok(Client {
            station: j.station,
            unacked: Vec::new(),
            link: j.link,
            rx,
            saved: 0,
        })
    }

    fn commit(&mut self, cs: ChangeSet) -> u64 {
        self.station.apply(&cs);
        let n = self.link.submit(cs.clone());
        self.unacked.push((n, cs));
        n
    }

    /// Handle what has arrived, as the app's loop does (Q-112).
    fn pump_until(&mut self, done: impl Fn(&Client) -> bool) -> Vec<ToClient> {
        let mut seen = Vec::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !done(self) {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let Ok(ev) = self.rx.recv_timeout(left) else {
                panic!("timed out; seen {seen:?}");
            };
            match &ev {
                ToClient::Remote(cs) => {
                    self.station.apply(cs);
                    for (_, u) in &self.unacked {
                        self.station.apply(u);
                    }
                }
                ToClient::Applied(n) => self.unacked.retain(|u| u.0 > *n),
                ToClient::Saved(n) => self.saved = self.saved.max(*n),
                _ => {}
            }
            seen.push(ev);
        }
        seen
    }
}

fn tmp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("juggler-share-{name}-{}", std::process::id()))
}

#[test]
fn the_wire_carries_a_station_and_its_changes_unchanged() {
    let mut st = station();
    let cs = retitle(&st, 1, "Ünïcode ✓");
    st.apply(&cs);
    let mut buf = Vec::new();
    juggler_share::write_frame(&mut buf, &st).unwrap();
    juggler_share::write_frame(&mut buf, &cs).unwrap();
    let mut r = buf.as_slice();
    let back: StationState = juggler_share::read_frame(&mut r).unwrap();
    let back_cs: ChangeSet = juggler_share::read_frame(&mut r).unwrap();
    assert_eq!(back, st);
    assert_eq!(back_cs, cs);
}

#[test]
fn changes_reach_everyone_in_the_owners_order() {
    let owner = Owner::start(station(), "127.0.0.1:0", None);
    let dir = tmp("order");
    let mut a = Client::join(&owner.addr, "Ann", None, &journal_path(&dir, "a")).unwrap();
    let mut b = Client::join(&owner.addr, "Bob", None, &journal_path(&dir, "b")).unwrap();
    // Ann retitles song 1; Bob sees it arrive.
    let n = a.commit(retitle(&a.station, 1, "Ann's"));
    a.pump_until(|c| c.saved >= n);
    b.pump_until(|c| c.station.library[&SongId::new("1").unwrap()].title == "Ann's");
    // Both change song 2 at once: whoever the owner took last wins, everywhere.
    let na = a.commit(retitle(&a.station, 2, "from Ann"));
    let nb = b.commit(retitle(&b.station, 2, "from Bob"));
    a.pump_until(|c| c.saved >= na);
    b.pump_until(|c| c.saved >= nb);
    std::thread::sleep(Duration::from_millis(300));
    let final_owner = owner.state();
    let want = &final_owner.library[&SongId::new("2").unwrap()].title;
    for c in [&mut a, &mut b] {
        // Drain anything left.
        while let Ok(ev) = c.rx.recv_timeout(Duration::from_millis(100)) {
            if let ToClient::Remote(cs) = ev {
                c.station.apply(&cs);
                for (_, u) in &c.unacked {
                    c.station.apply(u);
                }
            } else if let ToClient::Applied(n) = ev {
                c.unacked.retain(|u| u.0 > n);
            }
        }
        assert_eq!(&c.station.library[&SongId::new("2").unwrap()].title, want);
        assert_eq!(c.station, final_owner);
    }
    owner.stop();
}

#[test]
fn a_conflicting_area_entered_at_the_same_moment_is_refused() {
    let owner = Owner::start(station(), "127.0.0.1:0", None);
    let dir = tmp("claim");
    let a = Client::join(&owner.addr, "Ann", None, &journal_path(&dir, "a")).unwrap();
    let b = Client::join(&owner.addr, "Bob", None, &journal_path(&dir, "b")).unwrap();
    (a.link.claimer())(Some(Area::new(Kind::Edit, "Library")), None);
    // Wait until Bob hears Ann is in the Library.
    let mut seen = Vec::new();
    while !seen.iter().any(|e| matches!(e, ToClient::Seats(s) if s.iter().any(|x| x.user == "Ann" && x.area.is_some()))) {
        seen.push(b.rx.recv_timeout(Duration::from_secs(5)).unwrap());
    }
    // Bob claims the day scheduler anyway (as if both pressed the key at once).
    (b.link.claimer())(Some(Area::new(Kind::Schedule, "Day scheduler")), None);
    let mut refused = None;
    while refused.is_none() {
        if let ToClient::Refused(why) = b.rx.recv_timeout(Duration::from_secs(5)).unwrap() {
            refused = Some(why);
        }
    }
    assert!(refused.unwrap().starts_with("Deny:"));
    owner.stop();
}

#[test]
fn a_wrong_token_is_refused() {
    let owner = Owner::start(station(), "127.0.0.1:0", Some("right"));
    let dir = tmp("token");
    let e = Client::join(&owner.addr, "Eve", Some("wrong"), &journal_path(&dir, "e"))
        .err()
        .unwrap();
    assert!(e.contains("token"), "{e}");
    assert!(Client::join(&owner.addr, "Ann", Some("right"), &journal_path(&dir, "a")).is_ok());
    owner.stop();
}

#[test]
fn without_the_owner_edits_go_to_the_journal_and_arrive_on_the_next_join() {
    let dir = tmp("journal");
    let _ = std::fs::remove_dir_all(&dir);
    let owner = Owner::start(station(), "127.0.0.1:0", None);
    let addr = owner.addr.clone();
    let journal = journal_path(&dir, &addr);
    let mut a = Client::join(&addr, "Ann", None, &journal).unwrap();
    let held = owner.stop();
    let mut lost = false;
    while !lost {
        lost = matches!(
            a.rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            ToClient::Lost(_)
        );
    }
    // Saved, on this disk.
    let n = a.commit(retitle(&a.station, 3, "while away"));
    a.pump_until(|c| c.saved >= n);
    assert!(journal.exists());
    drop(a);
    // The owner comes back on the same address; joining sends the journal first.
    let owner = Owner::start(held, &addr, None);
    let a = Client::join(&addr, "Ann", None, &journal).unwrap();
    assert_eq!(
        a.station.library[&SongId::new("3").unwrap()].title,
        "while away"
    );
    assert_eq!(
        owner.state().library[&SongId::new("3").unwrap()].title,
        "while away"
    );
    assert!(!journal.exists());
    drop(a);
    owner.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Users and rights on a shared station (SPEC section 34): passwords to join, hashes kept by the
/// owner, and a set that breaks the user's rights ends the session without being applied.
#[test]
fn users_join_with_passwords_and_rights() {
    use juggler_core::users::{Rights, User};
    let mut st = station();
    for (name, pw, rights) in [
        ("Ann", "boss", Rights::ALL),
        (
            "Bob",
            "spin",
            Rights {
                schedule: true,
                ..Rights::default()
            },
        ),
    ] {
        st.users.insert(
            juggler_core::users::key(name),
            User {
                name: name.into(),
                hash: juggler_store::security::hash_password(pw).unwrap(),
                rights,
            },
        );
    }
    let owner = Owner::start(st, "127.0.0.1:0", None);
    let dir = std::env::temp_dir().join(format!("juggler-users-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let try_join = |user: &str, pw: Option<&str>| {
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        join(
            &owner.addr,
            user,
            None,
            pw,
            &journal_path(&dir, &format!("{user}-{}", pw.unwrap_or("-"))),
            Arc::new(move |e| {
                let _ = tx.lock().unwrap().send(e);
            }),
        )
        .map(|j| (j, rx))
    };
    let e = try_join("Bob", None).err().expect("no password");
    assert!(e.contains("name and password"), "{e}");
    let e = try_join("Bob", Some("wrong"))
        .err()
        .expect("wrong password");
    assert!(e.contains("wrong name or password"), "{e}");
    let e = try_join("Nobody", Some("spin"))
        .err()
        .expect("unknown user");
    assert!(e.contains("wrong name or password"), "{e}");
    let (mut bob, rx) = try_join("bob", Some("spin")).expect("names ignore case");
    // No password hash reaches a joined program.
    assert!(bob.station.users.values().all(|u| u.hash.is_empty()));
    assert_eq!(bob.station.users.len(), 2);
    // Bob may not change songs: the owner refuses and ends his session.
    let set = retitle(&bob.station, 1, "Sneaky");
    bob.link.submit(set);
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let why = loop {
        match rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())) {
            Ok(ToClient::Lost(why)) => break why,
            Ok(_) => {}
            Err(_) => panic!("the owner did not end the session"),
        }
    };
    assert!(why.contains("library right"), "{why}");
    let st = owner.stop();
    assert_eq!(st.library[&SongId::new("1").unwrap()].title, "Title 1");
    let _ = std::fs::remove_dir_all(&dir);
}
