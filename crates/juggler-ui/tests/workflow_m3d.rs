//! Milestone 3d exit, scripted: two people work on one station at once by keyboard. Ann owns
//! and shares it; Bob joins over loopback. Ann adds a song in the Library and Bob sees it
//! arrive; Bob is refused the day scheduler while Ann is in the Library and runs it once she
//! leaves; the keys of each are handled in order while the other's changes arrive.

use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use juggler_core::clock::{Clock, ClockPos};
use juggler_core::library::Song;
use juggler_core::policy::{Category, Depth};
use juggler_core::{CatCode, ClockCode, Date, LevelKey, Runtime, SongId, StationState, Weekday};
use juggler_ui::app::{App, Event, Mode, Share};
use juggler_ui::testing::Harness;
use juggler_ui::{Env, Keymap, Theme};

fn today() -> Date {
    Date::from_ymd(2026, 10, 5).unwrap()
}

/// A small station ready to schedule: one category of 40 songs, one clock everywhere.
fn station() -> StationState {
    let mut st = StationState::default();
    let a = CatCode::new('A').unwrap();
    st.policy.categories.insert(
        a,
        Category {
            code: a,
            name: "Hits".into(),
            display_order: 0,
            pass: Some(1),
        },
    );
    st.policy
        .set_mut(1)
        .depth
        .insert(LevelKey::new(a, 1), Depth::Count(5));
    for n in 1..=40 {
        let s = Song::new(
            SongId::new(&n.to_string()).unwrap(),
            &format!("Hit {n}"),
            &format!("Artist {n}"),
            a,
            1,
            Runtime(210),
        );
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    }
    let code = ClockCode::parse("AA").unwrap();
    let pos = ClockPos::Music {
        cat: a,
        level: Some(1),
    };
    st.clocks
        .insert(code, Clock::new(code, "Hits", vec![pos; 12]));
    for d in Weekday::ALL {
        for h in 0..24 {
            st.assignment.cells.insert((d, h), code);
        }
    }
    st
}

struct Two {
    ann: Harness,
    bob: Harness,
    to_ann: Receiver<juggler_share::ToOwner>,
    to_bob: Receiver<juggler_share::ToClient>,
    _listener: juggler_share::Listener,
}

impl Two {
    /// Handle whatever has arrived on either side until `done`, as the two event loops would;
    /// Ann's store saves at once.
    fn pump_until(&mut self, what: &str, done: impl Fn(&Two) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let mut any = false;
            while let Ok(e) = self.to_ann.try_recv() {
                self.ann.app.handle(Event::Owner(e), &mut self.ann.effects);
                self.ann.saved();
                any = true;
            }
            while let Ok(e) = self.to_bob.try_recv() {
                self.bob.app.handle(Event::Joined(e), &mut self.bob.effects);
                any = true;
            }
            self.ann.pump_jobs();
            self.bob.pump_jobs();
            if done(self) {
                return;
            }
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            if !any {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

fn start() -> Two {
    let mut ann = Harness::new(station(), today());
    ann.render_each = Some((80, 25));
    let (tx, to_ann) = channel();
    let tx = Mutex::new(tx);
    let listener = juggler_share::listen(
        "127.0.0.1:0",
        None,
        false,
        Arc::new(move |e| {
            let _ = tx.lock().unwrap().send(e);
        }),
    )
    .unwrap();
    ann.app
        .set_share(Share::Owner(juggler_share::Hub::new("Ann")));

    // Bob joins on his own thread (joining waits for the station), while Ann's loop runs.
    let addr = listener.addr.to_string();
    let (btx, to_bob) = channel();
    let btx = Mutex::new(btx);
    let journal = std::env::temp_dir().join(format!("juggler-m3d-{}", std::process::id()));
    let joining = std::thread::spawn(move || {
        juggler_share::join(
            &addr,
            "Bob",
            None,
            None,
            &juggler_share::client::journal_path(&journal, &addr),
            Arc::new(move |e| {
                let _ = btx.lock().unwrap().send(e);
            }),
        )
    });
    while !joining.is_finished() {
        while let Ok(e) = to_ann.try_recv() {
            ann.app.handle(Event::Owner(e), &mut ann.effects);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let j = joining.join().unwrap().unwrap();
    let mut bob = Harness::new(StationState::default(), today());
    bob.render_each = Some((80, 25));
    let claim = j.link.claimer();
    bob.app = App::new(
        Keymap::classic(),
        Theme::classic(),
        j.station,
        Box::new(j.link),
        Box::new(bob.jobs.clone()),
        Env::fixed(today()),
        Mode::Normal,
    );
    bob.app.set_share(Share::Joined {
        session: j.session,
        seats: j.seats,
        claim: Box::new(claim),
        unacked: Vec::new(),
    });
    Two {
        ann,
        bob,
        to_ann,
        to_bob,
        _listener: listener,
    }
}

#[test]
fn two_people_on_one_station_by_keyboard() {
    let mut t = start();
    assert_eq!(t.ann.st(), t.bob.st());
    t.pump_until("Bob on Ann's list", |t| t.ann.app.others().len() == 1);
    assert!(
        t.ann.text().contains("J U G G L E R  M"),
        "{}",
        t.ann.text()
    );
    assert!(
        t.ann.text().contains("Bob: at the menus"),
        "{}",
        t.ann.text()
    );

    // Ann goes into the Library and adds song 41.
    t.ann.keys(&["1", "1"]);
    t.ann.typed("41");
    t.ann.key("Tab");
    t.ann.typed("New Hit");
    t.ann.key("Tab");
    t.ann.typed("New Artist");
    for _ in 0..3 {
        t.ann.key("Tab");
    }
    t.ann.typed("A");
    for _ in 0..3 {
        t.ann.key("Tab");
    }
    t.ann.typed("3:30");
    t.ann.key("F2");
    let id = SongId::new("41").unwrap();
    assert!(t.ann.st().library.contains_key(&id), "{}", t.ann.text());
    t.pump_until("the new song at Bob's", |t| {
        t.bob.st().library.contains_key(&id)
    });
    assert_eq!(t.bob.st().library[&id].title, "New Hit");
    t.pump_until("Ann in the Library at Bob's", |t| {
        t.bob.app.others().iter().any(|s| s.area.is_some())
    });
    assert!(t.bob.text().contains("Ann: Library"), "{}", t.bob.text());

    // Bob is refused the day scheduler: Ann is in the Library (Deny).
    t.bob.keys(&["4", "1"]);
    assert!(t.bob.text().contains("Deny:"), "{}", t.bob.text());
    assert_eq!(t.bob.app.top_title(), "Schedulers");

    // Ann leaves the Library; Bob gets in and schedules the week while Ann keeps typing.
    while t.ann.app.top_title() != "Main menu" {
        t.ann.key("Esc");
    }
    t.pump_until("Ann back at the menus", |t| {
        t.bob.app.others().iter().all(|s| s.area.is_none())
    });
    t.bob.key("1");
    assert_eq!(t.bob.app.top_title(), "Day scheduler", "{}", t.bob.text());
    t.pump_until("Bob in the day scheduler at Ann's", |t| {
        t.ann.app.others().iter().any(|s| s.area.is_some())
    });
    // Ann may not edit the library meanwhile (Shared), but may read.
    t.ann.key("1");
    assert!(t.ann.text().contains("Shared:"), "{}", t.ann.text());
    assert_eq!(t.ann.app.top_title(), "Main menu");
    t.bob.key("F10");
    assert!(t.bob.text().contains("Done:"), "{}", t.bob.text());
    let placed = t.bob.st().log.len();
    assert!(placed >= 24, "{placed} hours");
    // Ann's keys interleave with the arriving schedule: into Analysis and back, in order.
    t.ann.key("6");
    t.pump_until("the schedule at Ann's", |t| t.ann.st().log.len() == placed);
    assert_eq!(t.ann.app.top_title(), "Analysis");
    t.ann.key("Esc");
    assert_eq!(t.ann.app.top_title(), "Main menu");
    // Everyone ends with the owner's station; Bob's status says saved.
    t.pump_until("Bob's run saved", |t| t.bob.text().contains("saved"));
    assert_eq!(t.ann.st(), t.bob.st());
    t.bob.keys(&["Esc", "Esc", "Esc"]);
    t.ann.keys(&["Esc"]);
}
