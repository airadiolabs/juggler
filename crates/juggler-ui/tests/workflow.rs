//! Milestone 1c exit, scripted: starting from an empty station file and a CSV, one person
//! schedules a week and edits a day using the keyboard alone. Every key goes through the real
//! keymap and screens, and every screen is drawn at 80 × 25 after every key.

use juggler_core::clock::ClockPos;
use juggler_core::log::Placed;
use juggler_core::{CatCode, Date, DateHour, LevelKey, StationState};
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 5).unwrap() // a Monday
}

fn csv(dir: &std::path::Path) -> std::path::PathBuf {
    let mut s = String::from("id,title,artist1,category,level,runtime,energy\n");
    for n in 1..=12 {
        s.push_str(&format!(
            "{n},Hot {n},Artist {n},H,1,3:{:02},{}\n",
            10 + n,
            1 + n % 5
        ));
    }
    for n in 101..=140 {
        s.push_str(&format!(
            "{n},Gold {n},Gold Artist {},G,1,3:30,{}\n",
            n % 20,
            1 + n % 5
        ));
    }
    let p = dir.join("songs.csv");
    std::fs::write(&p, s).unwrap();
    p
}

#[test]
fn schedule_a_week_and_edit_a_day_by_keyboard_alone() {
    let dir = std::env::temp_dir().join(format!("juggler-workflow-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = csv(&dir);
    let mut h = Harness::new(StationState::default(), today());
    h.render_each = Some((80, 25));

    // Music policy → Categories: H (pass 1, depth 3) and G (pass 2, depth 25%).
    h.keys(&["2", "1"]);
    h.categories(&[("H", "Hot", "1", "3"), ("G", "Gold", "2", "25%")]);
    assert_eq!(h.st().policy.categories.len(), 2);
    assert_eq!(
        h.st().policy.categories[&CatCode::new('G').unwrap()].pass,
        Some(2)
    );
    h.keys(&["Esc", "Esc"]);

    // Utilities → Import the CSV.
    h.keys(&["5", "2", "1", "Down"]);
    h.typed(file.to_str().unwrap());
    h.key("F2");
    assert_eq!(h.st().library.len(), 52, "{}", h.text());
    assert!(h.text().contains("52 added"), "{}", h.text());
    h.keys(&["Esc", "Esc", "Esc"]);

    // Clocks → Breaknotes: a stopset.
    h.keys(&["3", "5", "Insert"]);
    h.typed("Stopset");
    h.key("Tab");
    h.keys(&["Ctrl-U"]);
    h.typed("2:00");
    h.keys(&["Tab", " ", "F2"]);
    assert!(h.st().breaknotes[&1].stopset);
    h.key("Esc");

    // Clocks → Clocks: AA = H1 G1 #1 H1 G1.
    h.keys(&["1", "Insert"]);
    h.typed("AA");
    h.key("Enter");
    h.key("Enter"); // the name row
    h.typed("Main");
    h.key("Enter");
    for pos in ["H1", "G1", "#", "H1", "G1"] {
        h.keys(&["Home", "Insert"]);
        if pos == "#" {
            h.keys(&["Down", "Enter", "Enter"]);
        } else {
            h.keys(&["Enter", "Ctrl-U"]);
            h.typed(pos);
            h.key("Enter");
        }
    }
    h.key("F2");
    let aa = juggler_core::ClockCode::parse("AA").unwrap();
    let positions: Vec<String> = h.st().clocks[&aa]
        .positions
        .iter()
        .map(|p| p.to_string())
        .collect();
    assert_eq!(positions, vec!["H1", "G1", "#1", "H1", "G1"]);
    assert_eq!(h.st().clocks[&aa].name, "Main");
    h.key("Esc");

    // Clocks → Clock assignments: AA in every hour of Monday, then F8 down the week.
    h.key("3");
    h.typed(&"AA".repeat(24));
    for _ in 0..6 {
        h.keys(&["Down", "F8"]);
    }
    h.key("F2");
    assert_eq!(h.st().assignment.cells.len(), 168);
    h.key("Esc"); // F2 already returned to the Clocks menu

    // Music policy → Artist rules → Artist/title/album separation: G's artist 1 hour;
    // Priorities: G gets it unbreakable.
    h.keys(&["2", "5", "1"]);
    assert_eq!(h.app.top_title(), "Artist/title/album separation");
    h.typed("1"); // row G (categories sorted: G, H), the artist's hours
    h.key("F2");
    assert_eq!(
        h.st().policy.set(1).rules.artist[0].get(&CatCode::new('G').unwrap()),
        Some(&3600)
    );
    h.keys(&["Esc", "2", "Tab"]); // F2 returned to the Artist rules menu
    insert_rule(
        &mut h,
        &[],
        juggler_core::rules::RuleRef::new(juggler_core::rules::RuleId::ArtistSeparation),
    );
    h.key("F2");
    let g = CatCode::new('G').unwrap();
    assert_eq!(
        h.st().policy.set(1).priorities[&g].unbreakable.len(),
        1,
        "{:?}",
        h.st().policy.set(1).priorities
    );
    assert_eq!(
        h.st().policy.set(1).priorities[&g].unbreakable[0].to_string(),
        "artist"
    );
    h.key("Esc"); // F2 already returned to the Music policy menu

    // Schedulers → Day scheduler: a week from today; F10 runs it (the job runs inline here).
    h.keys(&["4", "1"]);
    let text = h.text();
    assert!(
        text.contains("First unscheduled day  Mon 2026-10-05"),
        "{text}"
    );
    h.key("F10");
    let text = h.text();
    assert!(text.contains("Done:"), "{text}");
    let st = h.st();
    assert_eq!(st.log.len(), 7 * 24);
    let placed = st
        .log
        .values()
        .flat_map(|h| &h.entries)
        .filter(|e| e.song.is_some())
        .count();
    assert_eq!(placed, 7 * 24 * 4, "every music position filled");
    assert_eq!(st.runs.len(), 1);
    assert!(st.verify().is_empty(), "{:?}", st.verify());
    h.keys(&["Esc", "Esc"]);

    // Schedulers → Manual scheduler on today: place a candidate, unschedule one, swap two.
    h.keys(&["4", "2"]);
    assert!(
        h.app.top_title().starts_with("Manual scheduler"),
        "{}",
        h.app.top_title()
    );
    let first = DateHour::new(today(), 0);
    let before = h.st().log[&first].clone();
    h.key("K"); // candidates for H1, most rested
    h.key("Down");
    h.key("Enter");
    h.key("Down"); // G1
    h.key("U");
    h.keys(&["Down", "J", "Down", "J"]); // H1 at 04 swapped with G1 at 05 (music view skips #1)
    h.key("F2");
    let after = h.st().log[&first].clone();
    assert_eq!(
        after.entries[0].song.unwrap().1,
        Placed::Manual,
        "{after:?}"
    );
    assert_ne!(after.entries[0].song, before.entries[0].song);
    assert!(after.entries[1].song.is_none(), "unscheduled, slot kept");
    assert_eq!(
        after.entries[3].song.unwrap().0,
        before.entries[4].song.unwrap().0
    );
    assert_eq!(
        after.entries[4].song.unwrap().0,
        before.entries[3].song.unwrap().0
    );
    assert_eq!(after.entries[3].song.unwrap().1, Placed::Swapped);
    assert!(matches!(after.entries[2].pos, ClockPos::Breaknote(1)));
    // The hand-placed song went to the bottom of its stack (Q-12).
    let placed = after.entries[0].song.unwrap().0;
    assert_eq!(
        h.st().stacks[&LevelKey::new(CatCode::new('H').unwrap(), 1)].last(),
        Some(&placed)
    );
    assert!(h.st().verify().is_empty(), "{:?}", h.st().verify());

    // The test bar and the rest of the day's tools draw without trouble.
    h.keys(&[
        "?",
        "F8",
        "Alt-4",
        "F6",
        "F6",
        "F6",
        "V",
        "F4",
        "F3",
        "Alt-F3",
        "Ctrl-End",
        "Ctrl-Home",
        "?",
    ]);
    // Leave: nothing unsaved, so Esc goes straight back.
    h.key("Esc");
    assert_eq!(h.app.top_title(), "Schedulers");

    // Not scheduled, audit trail and history map open on the result.
    h.key("3");
    assert!(h.text().contains("2026-10-05"), "{}", h.text());
    // The audit trails, newest day first; Enter shows the day's trail.
    h.keys(&["Esc", "5", "Enter"]);
    assert!(h.text().contains("scheduled"), "{}", h.text());
    // Analysis → Historical analysis → History map.
    h.keys(&["Esc", "Esc", "Esc", "6", "1", "1"]);
    h.key("Tab");
    h.typed("H");
    h.key("F2");
    assert_eq!(h.app.top_title(), "History map");
    h.keys(&["Esc", "Esc", "Esc", "Esc"]);

    // Utilities → Repeat hours: the sixth of the eight periods copies Monday's 10 and
    // 11 o'clock hours to a later Tuesday; the first period's date is cleared.
    h.keys(&["5", "4", "Ctrl-U"]);
    assert_eq!(h.app.top_title(), "Repeat hours");
    for _ in 0..20 {
        h.key("Tab");
    }
    for (i, v) in ["2026-10-05", "10-11", "2026-10-20", "10"]
        .iter()
        .enumerate()
    {
        if i > 0 {
            h.key("Tab");
        }
        h.typed(v);
    }
    h.key("F2");
    assert!(h.text().contains("Repeated"), "{}", h.text());
    let at = |hour| DateHour::new(Date::from_ymd(2026, 10, 20).unwrap(), hour);
    assert!(h.st().log.get(&at(10)).is_some_and(|g| g.has_songs()));
    assert!(h.st().log.get(&at(11)).is_some_and(|g| g.has_songs()));
    h.keys(&["Esc", "Esc"]);
    assert!(h.app.quitting(), "Esc from the main menu quits");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Priorities → Insert: pick `r` from the Rules window, which lists the rules not on the list
/// yet (`have`), markers first, then by name.
fn insert_rule(
    h: &mut Harness,
    have: &[juggler_core::rules::RuleRef],
    r: juggler_core::rules::RuleRef,
) {
    let list = juggler_core::rules::PriorityList {
        unbreakable: have.to_vec(),
        breakable: Vec::new(),
    };
    let at = juggler_ui::screens::policy::rules_window(&list)
        .iter()
        .position(|x| *x == r)
        .expect("in the Rules window");
    h.key("Insert");
    for _ in 0..at {
        h.key("Down");
    }
    h.key("Enter");
}
