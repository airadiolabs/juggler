//! Milestone 2d exit, scripted: one person browses for songs, changes them with the conditional
//! changer, reconciles an hour, looks at it in four-hour and split views and reads projected
//! turnovers, using the keyboard alone. Every key goes through the real keymap and screens,
//! drawn at 80 × 25.

use juggler_core::clock::ClockPos;
use juggler_core::log::Placed;
use juggler_core::{Date, DateHour, SongId, StationState};
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 5).unwrap() // a Monday
}

fn csv(dir: &std::path::Path) -> std::path::PathBuf {
    let mut s = String::from("id,title,artist1,category,level,runtime\n");
    // Hot songs run 3:21 to 3:50: ten of them are longer than 3:40.
    for n in 1..=30 {
        s.push_str(&format!("{n},Hot {n},Artist {n},H,1,3:{:02}\n", 20 + n));
    }
    for n in 101..=140 {
        s.push_str(&format!("{n},Gold {n},Gold Artist {n},G,1,3:30\n"));
    }
    let p = dir.join("songs.csv");
    std::fs::write(&p, s).unwrap();
    p
}

fn id(n: u32) -> SongId {
    SongId::new(&n.to_string()).unwrap()
}

#[test]
fn browse_change_reconcile_views_and_turnovers_by_keyboard_alone() {
    let dir = std::env::temp_dir().join(format!("juggler-workflow-m2d-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = csv(&dir);
    let mut h = Harness::new(StationState::default(), today());
    h.render_each = Some((80, 25));

    // Categories, songs, clock AA everywhere, and a scheduled week.
    h.keys(&["2", "1"]);
    h.categories(&[("H", "Hot", "1", "5"), ("G", "Gold", "2", "25%")]);
    h.keys(&["Esc", "Esc"]);
    h.keys(&["5", "2", "1", "Down"]);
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

    // Browse: runtime over 3:40, the ten longest Hot songs.
    h.keys(&["1", "4"]);
    assert_eq!(h.app.top_title(), "Browse request");
    for _ in 0..10 {
        h.key("Down"); // to Runtime
    }
    h.typed(">3:40");
    h.key("F2");
    assert_eq!(
        h.app.top_title(),
        "Browse list: Custom browse",
        "{}",
        h.text()
    );
    assert!(h.text().contains("1 of 10"), "{}", h.text());
    // Save it, then add sound code L to every song on it with the changer.
    h.key("Alt-S");
    h.typed("Long songs");
    h.key("Enter");
    assert!(h.st().browse_lists.contains_key("Long songs"));
    h.keys(&["F10", "1"]);
    assert_eq!(h.app.top_title(), "Add what");
    for _ in 0..16 {
        h.key("Tab"); // to Sound codes
    }
    h.typed("L");
    h.key("F2");
    assert!(h.text().contains("Change 10 of the 10"), "{}", h.text());
    h.key("F2");
    let st = h.st().clone();
    for n in 1..=30 {
        let s = &st.library[&id(n)];
        assert_eq!(
            s.sound_codes == "L",
            n > 20,
            "song {n}: {:?}",
            s.sound_codes
        );
    }
    // Re-browse the list: sound code L and runtime under 3:45 leaves 21–24.
    h.keys(&["Esc", "F5", "F6"]);
    for _ in 0..10 {
        h.key("Down");
    }
    h.typed("<3:45");
    for _ in 0..10 {
        h.key("Down"); // to Sound codes
    }
    h.typed("L");
    h.key("F2");
    assert!(h.text().contains("1 of 4"), "{}", h.text());
    h.keys(&["Esc", "Esc", "Esc"]);

    // Manual scheduler, today: reconcile the first hour by typing IDs.
    h.keys(&["4", "2"]);
    assert!(h.app.top_title().starts_with("Manual scheduler"));
    h.key("R");
    // The cursor is on the first line of the day: move to the first music position.
    h.keys(&["Ctrl-Home", "Down"]);
    h.typed("105");
    h.key("Tab");
    h.typed("0");
    h.key("Tab");
    h.key("F2");
    let st = h.st().clone();
    let first = DateHour::new(today(), 0);
    let music: Vec<_> = st.log[&first]
        .entries
        .iter()
        .filter(|e| matches!(e.pos, ClockPos::Music { .. }))
        .map(|e| e.song)
        .collect();
    assert_eq!(music[0], Some((id(105), Placed::Manual)), "{music:?}");
    assert_eq!(music[1], None, "{music:?}");
    // Four-hour mode: 12 AM is the first column; U empties a position in 1 AM.
    h.keys(&["Esc", "4"]);
    assert!(h.text().contains("Clk AA"), "{}", h.text());
    h.keys(&["Right", "Down", "U", "F2"]);
    let one = DateHour::new(today(), 1);
    assert!(h.st().log[&one].entries.iter().any(|e| e.song.is_none()));
    // Split screen: yesterday at the same hour, read only.
    h.keys(&["Esc", "X", "Enter"]);
    assert!(h.text().contains("read only"), "{}", h.text());
    h.keys(&["Down", "Right", "F6", "Esc", "Esc"]);
    assert!(!h.app.top_title().starts_with("Manual scheduler"));
    h.key("Esc");

    // Projected turnovers: every category/level with songs; freshen over the default week.
    h.keys(&["6", "2"]);
    assert_eq!(h.app.top_title(), "Projected turnovers");
    let text = h.text();
    assert!(text.contains(" H 1 |") && text.contains(" G 1 |"), "{text}");
    h.keys(&["F7", "F2"]);
    assert!(h.text().contains("Freshened"), "{}", h.text());
    // The calculator: thirty more Hot songs turn over more slowly.
    h.key("Enter");
    assert_eq!(h.app.top_title(), "Rotation calculator");
    h.keys(&["Tab", "Ctrl-U"]);
    h.typed("60");
    h.key("F2");
    assert!(h.text().contains("days"), "{}", h.text());
    h.keys(&["Esc", "Esc", "Esc"]);

    // The frequency graph and the daypart distribution find songs by the selection fields
    // under Display: Hot songs, and one song by its ID.
    h.keys(&["6", "1", "2", "Down", "Down", "Down", "Down", "Down"]);
    h.typed("H");
    h.key("F2");
    assert!(h.text().contains("H1 Hot "), "{}", h.text());
    h.keys(&["Esc", "Esc", "3", "Down"]);
    h.typed("1");
    h.key("F2");
    assert!(h.text().contains("Hot 1"), "{}", h.text());
    h.keys(&["Esc", "Esc", "Esc", "Esc"]);

    // Library statistics through its menus: each analysis boxed.
    h.keys(&["6", "3", "1", "1"]);
    assert_eq!(h.app.top_title(), "Energy analysis");
    assert!(
        h.text().contains("Total songs in library 70"),
        "{}",
        h.text()
    );
    h.keys(&["Esc", "Esc", "3", "7"]);
    assert_eq!(h.app.top_title(), "Runtime analysis");
    assert!(h.text().contains("Weighted average"), "{}", h.text());
    // An artist across the categories, from the artist window.
    h.keys(&["Esc", "Esc", "2", "1", "Enter"]);
    assert_eq!(h.app.top_title(), "Category/level distribution");
    assert!(h.text().contains("Artist 1"), "{}", h.text());
    // Freshen computations keeps its range from the menu too.
    h.keys(&["Esc", "Esc", "Esc", "4", "F2"]);
    assert!(h.text().contains("Freshened"), "{}", h.text());
}
