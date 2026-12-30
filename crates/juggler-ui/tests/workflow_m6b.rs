//! Milestone 6b exit, scripted: Ann adds two users by keyboard (herself as supervisor, Bob as a
//! scheduler without the policy right) and shares the station; Bob joins with his password,
//! schedules a day, and is refused a clock change, which reaches neither station.

use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use juggler_core::clock::{Clock, ClockPos};
use juggler_core::library::Song;
use juggler_core::policy::{Category, Depth};
use juggler_core::*;
use juggler_ui::app::{App, Event, Mode, Share};
use juggler_ui::testing::Harness;
use juggler_ui::{Env, Keymap, Theme};

fn today() -> Date {
    Date::from_ymd(2026, 10, 12).unwrap()
}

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
    for n in 1..=20u32 {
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
    let m = ClockPos::Music {
        cat: a,
        level: Some(1),
    };
    st.clocks.insert(code, Clock::new(code, "Hits", vec![m; 3]));
    for d in Weekday::ALL {
        for h in 0..24 {
            st.assignment.cells.insert((d, h), code);
        }
    }
    st
}

/// Run the owner's and the joined program's loops until `done`.
fn pump(
    ann: &mut Harness,
    bob: &mut Harness,
    to_ann: &Receiver<juggler_share::ToOwner>,
    to_bob: &Receiver<juggler_share::ToClient>,
    done: impl Fn(&Harness, &Harness) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(ann, bob) {
        while let Ok(e) = to_ann.try_recv() {
            ann.app.handle(Event::Owner(e), &mut ann.effects);
            ann.saved();
        }
        while let Ok(e) = to_bob.try_recv() {
            bob.app.handle(Event::Joined(e), &mut bob.effects);
        }
        ann.pump_jobs();
        bob.pump_jobs();
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn users_and_rights_by_keyboard() {
    let mut ann = Harness::new(station(), today());
    ann.render_each = Some((100, 30));

    // Utilities → Users: Ann (the first user is a supervisor), then Bob.
    ann.keys(&["5", "7", "Insert"]);
    assert_eq!(ann.app.top_title(), "New user", "{}", ann.text());
    ann.typed("Ann");
    ann.key("Tab");
    ann.typed("boss");
    ann.key("Tab");
    ann.typed("boss");
    assert!(ann.text().contains("****"), "the password is masked");
    assert!(!ann.text().contains("boss"), "{}", ann.text());
    ann.key("F2");
    assert_eq!(ann.app.top_title(), "Users", "{}", ann.text());
    ann.key("Insert");
    ann.typed("Bob");
    ann.key("Tab");
    ann.typed("spin");
    ann.key("Tab");
    ann.typed("spin");
    ann.key("F2");
    let users = &ann.st().users;
    assert_eq!(users.len(), 2);
    assert!(users["ann"].rights.supervisor && users["ann"].hash.starts_with("$argon2id$"));
    assert!(users["bob"].rights.schedule && !users["bob"].rights.policy);
    // The last supervisor cannot go.
    ann.keys(&["Home", "Delete", "F2"]);
    assert!(ann.text().contains("last supervisor"), "{}", ann.text());
    while ann.app.top_title() != "Main menu" {
        ann.key("Esc");
    }

    // Ann shares; Bob joins with his password.
    let (tx, to_ann) = channel();
    let tx = Mutex::new(tx);
    let listener = juggler_share::listen(
        "127.0.0.1:0",
        None,
        true,
        Arc::new(move |e| {
            let _ = tx.lock().unwrap().send(e);
        }),
    )
    .unwrap();
    ann.app
        .set_share(Share::Owner(juggler_share::Hub::new("Ann")));
    let addr = listener.addr.to_string();
    let (btx, to_bob) = channel();
    let btx = Mutex::new(btx);
    let journal = std::env::temp_dir().join(format!("juggler-m6b-{}", std::process::id()));
    let joining = std::thread::spawn(move || {
        juggler_share::join(
            &addr,
            "Bob",
            None,
            Some("spin"),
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
    let j = joining.join().unwrap().expect("Bob joins");
    assert!(j.station.users.values().all(|u| u.hash.is_empty()));
    let mut bob = Harness::new(StationState::default(), today());
    bob.render_each = Some((100, 30));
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

    // Bob schedules a day: Ann's station gets it.
    bob.keys(&["4", "1", "F10"]);
    assert!(bob.text().contains("Done:"), "{}", bob.text());
    pump(&mut ann, &mut bob, &to_ann, &to_bob, |a, _| {
        a.st().log.contains_key(&DateHour::new(today(), 23))
    });
    bob.keys(&["Esc", "Esc"]);

    // Bob renames the clock: refused here, so nothing goes to Ann.
    bob.keys(&["3", "1", "Enter", "Ctrl-U"]);
    bob.typed("Mine");
    bob.key("F2");
    assert!(
        bob.text().contains("You need the policy right"),
        "{}",
        bob.text()
    );
    let aa = ClockCode::parse("AA").unwrap();
    assert_eq!(bob.st().clocks[&aa].name, "Hits");
    pump(&mut ann, &mut bob, &to_ann, &to_bob, |_, _| true);
    assert_eq!(ann.st().clocks[&aa].name, "Hits");
    drop(listener);
}
