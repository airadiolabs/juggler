//! Milestone 2e exit, scripted: one person designs an automation format and writes a week of
//! automation files using the keyboard alone; through the API a client reads a day's log and
//! posts its as-run while keys are being typed, and both are handled in arrival order.

use std::collections::BTreeSet;
use std::sync::mpsc::channel;

use juggler_api::Call;
use juggler_core::asrun::{Play, SongRef};
use juggler_core::clock::ClockPos;
use juggler_core::log::Placed;
use juggler_core::{Date, DateHour, StationState};
use juggler_ui::Event;
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 5).unwrap() // a Monday
}

fn csv(dir: &std::path::Path) -> std::path::PathBuf {
    let mut s = String::from("id,title,artist1,category,level,runtime,address\n");
    for n in 1..=30 {
        s.push_str(&format!(
            "{n},Hot {n},Artist {n},H,1,3:{:02},CUT{n:04}\n",
            10 + n
        ));
    }
    for n in 101..=140 {
        s.push_str(&format!("{n},Gold {n},Gold Artist {n},G,1,3:30,\n"));
    }
    let p = dir.join("songs.csv");
    std::fs::write(&p, s).unwrap();
    p
}

#[test]
fn automation_files_and_the_api_by_keyboard_and_events() {
    let dir = std::env::temp_dir().join(format!("juggler-workflow-m2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = csv(&dir);
    let mut h = Harness::new(StationState::default(), today());
    h.app.set_dir(dir.clone());
    h.render_each = Some((80, 25));

    // Setup and a scheduled week, as in the earlier exits.
    h.keys(&["2", "1"]);
    h.categories(&[("H", "Hot", "1", "5"), ("G", "Gold", "2", "25%")]);
    h.keys(&["Esc", "Esc", "5", "2", "1", "Down"]);
    h.typed(file.to_str().unwrap());
    h.key("F2");
    assert_eq!(h.st().library.len(), 70, "{}", h.text());
    h.keys(&["Esc", "Esc", "Esc", "3", "1", "Insert"]);
    h.typed("AA");
    h.keys(&["Enter", "Enter"]);
    h.typed("Clock");
    h.key("Enter");
    for pos in ["H1", "G1", "H1", "G1"] {
        h.keys(&["End", "Insert", "Enter", "Ctrl-U"]);
        h.typed(pos);
        h.key("Enter");
    }
    h.keys(&["F2", "Esc", "3"]);
    h.typed(&"AA".repeat(24));
    for _ in 0..6 {
        h.keys(&["Down", "F8"]);
    }
    h.keys(&["F2", "Esc", "4", "1", "F10"]);
    assert!(h.text().contains("Done:"), "{}", h.text());
    h.keys(&["Esc", "Esc"]);
    let dates: BTreeSet<Date> = h.st().log.keys().map(|a| a.date).collect();
    let (first, last) = (*dates.first().unwrap(), *dates.last().unwrap());
    assert!(dates.len() >= 7, "{dates:?}");

    // Print the log → F4, format 3, song design: hour, min:sec, automation ID, title.
    h.key("7");
    assert_eq!(h.app.top_title(), "Print the log");
    h.keys(&["F4", "Down", "Down", "Enter", "Enter"]);
    assert_eq!(h.app.top_title(), "Song design, format 3");
    let set = |h: &mut Harness, row: usize, at: &[&str; 3]| {
        h.key("Ctrl-Home");
        for _ in 0..row {
            h.key("Down");
        }
        h.keys(&["Shift-Tab", "Shift-Tab"]); // the line column
        for (i, v) in at.iter().enumerate() {
            h.typed(v);
            if i < 2 {
                h.key("Tab");
            }
        }
    };
    set(&mut h, 30, &["1", "1", "2"]); // air time hour
    set(&mut h, 31, &["1", "3", "5"]); // air time min/sec
    set(&mut h, 1, &["1", "9", "10"]); // automation ID
    set(&mut h, 3, &["1", "20", "30"]); // title
    h.key("F2");
    // Saved, back on the format's parts over the Log formats menu.
    h.keys(&["Esc", "Esc"]);
    assert_eq!(h.app.top_title(), "Print the log", "{}", h.text());
    let f3 = &h.st().log_formats.sets[3];
    assert_eq!(f3.song.len(), 4, "{f3:?}");
    // The whole week, format 3, automation files under the station's directory.
    h.key("Ctrl-U");
    h.typed(&first.to_string());
    h.keys(&["Tab", "Tab", "Ctrl-U"]);
    h.typed(&last.to_string());
    h.keys(&["Tab", "Tab", "Tab", "3", "Tab"]);
    h.typed("auto/@YYYY@M@D.MUS");
    h.key("F9");
    assert!(h.text().contains("automation files"), "{}", h.text());
    let st = h.st().clone();
    assert_eq!(
        st.settings.get("automation_file").map(String::as_str),
        Some("auto/@YYYY@M@D.MUS")
    );
    for d in &dates {
        let (y, m, dd) = d.ymd();
        let path = dir.join(format!("auto/{y:04}{m:02}{dd:02}.MUS"));
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        let lines: Vec<&str> = text.lines().collect();
        let songs: Vec<_> = st
            .log
            .range(DateHour::new(*d, 0)..=DateHour::new(*d, 23))
            .flat_map(|(_, h)| h.entries.iter().filter_map(|e| e.song))
            .collect();
        assert_eq!(lines.len(), songs.len(), "{path:?}");
        let s = &st.library[&songs[0].0];
        let auto = s.address.clone().unwrap_or_else(|| s.id.to_string());
        assert_eq!(
            lines[0],
            format!("1200:00 {auto:<10} {}", s.title),
            "{path:?}"
        );
    }
    h.key("Esc");

    // The API, through the event loop, with keys typed around it. The manual scheduler holds
    // unsaved edits on Monday while a client reads Monday's log and posts Tuesday's as-run.
    h.keys(&["4", "2", "Down", "U"]);
    let send = |h: &mut Harness, call: Call| {
        h.app.handle(Event::Api(call), &mut h.effects);
    };
    let (tx, rx) = channel();
    send(&mut h, Call::Snapshot(tx));
    let snap = rx.try_recv().expect("answered at once, in order");
    assert_eq!(snap.log.len(), st.log.len());
    let tue = today().add_days(1);
    let nine = DateHour::new(tue, 9);
    let aired: Vec<_> = snap.log[&nine]
        .entries
        .iter()
        .filter_map(|e| e.song.map(|s| s.0))
        .collect();
    // The last song of 9 AM did not air; song 30 aired instead of the first.
    let mut plays: Vec<Play> = aired[..aired.len() - 1]
        .iter()
        .enumerate()
        .map(|(i, id)| Play {
            date: tue,
            secs: 9 * 3600 + i as u32 * 200,
            song: SongRef::Id(id.to_string()),
        })
        .collect();
    plays[0].song = SongRef::Address("CUT0030".into());
    let (tx, rx) = channel();
    send(&mut h, Call::AsRun(plays.clone(), tx));
    h.key("Down"); // keys after the request still go to the manual scheduler
    // Applied at once in memory; the client hears back when the store says it is on disk.
    assert!(
        rx.try_recv().is_err(),
        "no reply before the change is saved"
    );
    h.app.handle(Event::Saved(u64::MAX), &mut h.effects);
    let sum = rx.try_recv().unwrap().expect("Tuesday is not being edited");
    assert_eq!((sum.placed, sum.removed), (1, 1));
    let after = h.st().clone();
    let music: Vec<_> = after.log[&nine]
        .entries
        .iter()
        .filter(|e| matches!(e.pos, ClockPos::Music { .. }))
        .map(|e| e.song)
        .collect();
    assert_eq!(music.len(), aired.len() - 1);
    assert_eq!(
        music[0].map(|(i, p)| (i.to_string(), p)),
        Some(("30".to_string(), Placed::Reconciled))
    );
    // Monday is open with an unsaved edit: its as-run is refused, nothing changes.
    let (tx, rx) = channel();
    let monday = vec![Play {
        date: today(),
        secs: 9 * 3600,
        song: SongRef::Id("1".into()),
    }];
    send(&mut h, Call::AsRun(monday, tx));
    assert_eq!(rx.try_recv().unwrap().unwrap_err().status, 409);
    assert_eq!(*h.st(), after);
    // The manual scheduler still has its edit and saves it.
    h.key("F2");
    assert!(h.st().log.iter().any(|(at, hr)| {
        at.date == today()
            && hr
                .entries
                .iter()
                .any(|e| matches!(e.pos, ClockPos::Music { .. }) && e.song.is_none())
    }));
    h.keys(&["Esc", "Esc"]);
    let _ = std::fs::remove_dir_all(&dir);
}
