//! Milestone 2a exit, scripted: starting from a CSV with packets, one person sets up a second
//! policy, assigns it to some hours and schedules a week using the keyboard alone. Every key
//! goes through the real keymap and screens, and every screen is drawn at 80 × 25 after every
//! key.

use juggler_core::policy::{Dayparted, Depth};
use juggler_core::{CatCode, Date, DateHour, LevelKey, StationState};
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 5).unwrap() // a Monday
}

fn csv(dir: &std::path::Path) -> std::path::PathBuf {
    let mut s = String::from("id,title,artist1,category,level,runtime,packet\n");
    for n in 1..=12 {
        s.push_str(&format!("{n},Hot {n},Artist {n},H,1,3:{:02},\n", 10 + n));
    }
    for n in 101..=140 {
        // Packet 5 (diggable) holds three songs, packet 2005 (not diggable) two.
        let packet = match n {
            101..=103 => "5",
            110..=111 => "2005",
            _ => "",
        };
        s.push_str(&format!(
            "{n},Gold {n},Gold Artist {},G,1,3:30,{packet}\n",
            n % 20
        ));
    }
    let p = dir.join("songs.csv");
    std::fs::write(&p, s).unwrap();
    p
}

#[test]
fn set_up_a_second_policy_and_schedule_a_week_by_keyboard_alone() {
    let dir = std::env::temp_dir().join(format!("juggler-workflow-m2a-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = csv(&dir);
    let mut h = Harness::new(StationState::default(), today());
    h.render_each = Some((80, 25));
    let (hot, gold) = (CatCode::new('H').unwrap(), CatCode::new('G').unwrap());

    // Music policy → Categories, policy 1: H (pass 1, depth 3) and G (pass 2, depth 25%).
    h.keys(&["2", "1"]);
    h.categories(&[("H", "Hot", "1", "3"), ("G", "Gold", "2", "25%")]);
    // Alt-D, the dayparted window; G is first (categories sort G, H): to the bottom.
    h.keys(&["Alt-D", "Home", "Space", "F2"]);
    assert_eq!(
        h.st().policy.set(1).dayparted.get(&gold),
        Some(&Dayparted::GoToBottom)
    );
    h.keys(&["Esc", "Esc"]);

    // Utilities → Import the CSV with its packets.
    h.keys(&["5", "2", "1", "Down"]);
    h.typed(file.to_str().unwrap());
    h.key("F2");
    assert_eq!(h.st().library.len(), 52, "{}", h.text());
    h.keys(&["Esc", "Esc", "Esc"]);

    // Library → Packets lists the five packeted songs.
    h.keys(&["1", "6"]);
    let text = h.text();
    assert!(text.contains("Packet management"), "{text}");
    assert_eq!(text.matches("Gold Artist").count(), 5, "{text}");
    h.keys(&["Esc", "Esc"]);

    // Clocks: a stopset breaknote, clock AA = H1 G1 #1 H1 G1, AA in every hour.
    h.keys(&["3", "5", "Insert"]);
    h.typed("Stopset");
    h.keys(&["Tab", "Ctrl-U"]);
    h.typed("2:00");
    h.keys(&["Tab", " ", "F2", "Esc"]);
    h.keys(&["1", "Insert"]);
    h.typed("AA");
    h.keys(&["Enter", "Enter"]);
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
    h.keys(&["F2", "Esc", "3"]);
    h.typed(&"AA".repeat(24));
    for _ in 0..6 {
        h.keys(&["Down", "F8"]);
    }
    h.keys(&["F2", "Esc"]);
    assert_eq!(h.st().assignment.cells.len(), 168);

    // Music policy → Policy assignments: name policy 2, copy policy 1 to it, and give it the
    // hours 00–05 every day.
    h.keys(&["2", "8"]);
    assert_eq!(h.app.top_title(), "Policy assignments");
    h.key("F5");
    h.key("Tab");
    h.typed("Nights");
    h.key("F2");
    assert_eq!(h.st().policy.set(2).name, "Nights");
    h.keys(&["Alt-C", "Enter", "Down", "Enter"]);
    assert_eq!(h.app.top_title(), "Confirm");
    h.key("F2");
    assert_eq!(h.st().policy.set(2).depth, h.st().policy.set(1).depth);
    h.typed("222222");
    for _ in 0..6 {
        h.keys(&["Down", "F8"]);
    }
    h.key("F2");
    let monday_2 = DateHour::new(today(), 2);
    assert_eq!(h.st().policy.number_at(monday_2), 2);
    assert_eq!(h.st().policy.number_at(DateHour::new(today(), 10)), 1);

    // Categories, F4 to policy 2: G digs 50% at night. Policy 1 was identical and is assigned,
    // so the save offers to copy the change there; Esc keeps policy 1 as it is.
    h.keys(&["1", "F4"]);
    assert!(h.text().contains("Policy 2 Nights"), "{}", h.text());
    // G's row, in place: code, name, proportion, then level 1's search depth.
    h.keys(&["Home", "Right", "Right", "Right", "Ctrl-U"]);
    h.typed("50%");
    h.key("F2");
    assert_eq!(h.app.top_title(), "Confirm");
    h.keys(&["Esc", "Esc", "Esc"]);
    assert_eq!(h.app.top_title(), "Main menu");
    let g1 = LevelKey::new(gold, 1);
    assert_eq!(h.st().policy.set(2).depth[&g1], Depth::Percent(50));
    assert_eq!(h.st().policy.set(1).depth[&g1], Depth::Percent(25));
    assert_eq!(
        h.st().policy.set(1).depth[&LevelKey::new(hot, 1)],
        Depth::Count(3)
    );

    // Schedulers → Day scheduler: a week from today.
    h.keys(&["4", "1"]);
    h.key("F10");
    assert!(h.text().contains("Done:"), "{}", h.text());
    let st = h.st();
    assert_eq!(st.log.len(), 7 * 24);
    assert!(st.verify().is_empty(), "{:?}", st.verify());
    // G has 37 stack positions: 40 songs, less 5 in packets, plus 2 packets. Policy 2 digs
    // 50% of them at night (19), policy 1 25% by day (9).
    assert_eq!(st.audits[&(monday_2, 1)].depth, 19);
    assert_eq!(st.audits[&(DateHour::new(today(), 10), 1)].depth, 9);
    let placed = st
        .log
        .values()
        .flat_map(|h| &h.entries)
        .filter(|e| e.song.is_some())
        .count();
    assert_eq!(placed, 7 * 24 * 4, "every music position filled");
}
