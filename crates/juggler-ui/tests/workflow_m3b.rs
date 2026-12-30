//! Milestone 3b exit, scripted: one person defines a theme, gives it to songs with the
//! conditional changer, builds a clock of theme and twofer positions, sets the pass order and
//! schedules a twofer week, using the keyboard alone.

use juggler_core::browse::Item;
use juggler_core::clock::ClockPos;
use juggler_core::{Date, StationState};
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 5).unwrap() // a Monday
}

fn csv(dir: &std::path::Path) -> std::path::PathBuf {
    let mut s = String::from("id,title,artist1,category,level,runtime\n");
    // Ten Hot artists with three songs each.
    for n in 1..=30 {
        s.push_str(&format!(
            "{n},Hot {n},Artist {},H,1,3:{:02}\n",
            n % 10,
            10 + n
        ));
    }
    for n in 101..=140 {
        s.push_str(&format!("{n},Gold {n},Gold Artist {n},G,1,3:30\n"));
    }
    let p = dir.join("songs.csv");
    std::fs::write(&p, s).unwrap();
    p
}

#[test]
fn a_twofer_week_by_keyboard_alone() {
    let dir = std::env::temp_dir().join(format!("juggler-workflow-m3b-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = csv(&dir);
    let mut h = Harness::new(StationState::default(), today());
    h.render_each = Some((80, 25));

    // Categories and songs.
    h.keys(&["2", "1"]);
    h.categories(&[("H", "Hot", "1", "5"), ("G", "Gold", "2", "25%")]);
    h.keys(&["Esc", "Esc", "5", "2", "1", "Down"]);
    h.typed(file.to_str().unwrap());
    h.key("F2");
    assert_eq!(h.st().library.len(), 70, "{}", h.text());
    h.keys(&["Esc", "Esc", "Esc"]);

    // A theme for the twofer seeds.
    h.keys(&["1", "7", "Insert"]);
    h.typed("Twofer artists");
    h.key("Enter");
    assert_eq!(h.st().themes.len(), 1);
    let theme = *h.st().themes.keys().next().unwrap();
    h.keys(&["Esc", "Esc"]); // themes, then the Library menu

    // Every Hot song gets it: browse category H, then the conditional changer's Add.
    h.keys(&["1", "4", "Down"]);
    h.typed("H");
    h.key("F2");
    assert!(h.text().contains("1 of 30"), "{}", h.text());
    h.keys(&["F10", "1"]);
    let field = Item::ALL
        .iter()
        .filter(|i| juggler_core::changer::changeable(**i))
        .position(|i| *i == Item::Themes)
        .unwrap();
    for _ in 0..field {
        h.key("Tab");
    }
    h.typed(&theme.to_string());
    h.keys(&["F2", "F2"]);
    let tagged = h
        .st()
        .library
        .values()
        .filter(|s| s.themes.contains(&theme))
        .count();
    assert_eq!(tagged, 30, "{}", h.text());
    h.keys(&["Esc", "Esc", "Esc", "Esc"]);

    // Twofer/theme: H level 1 is group 1 for both schedulers (rows G then H).
    h.keys(&["2", "7"]);
    assert!(
        h.app.top_title().starts_with("Twofer/theme"),
        "{}",
        h.text()
    );
    h.key("Down");
    h.typed("1"); // a full one-letter cell moves on to the next
    h.keys(&["Right", "Right"]);
    h.typed("1");
    h.key("F2");
    let sp = &h.st().policy.set(1).special;
    let h1 = juggler_core::LevelKey::new(juggler_core::CatCode::new('H').unwrap(), 1);
    assert_eq!(sp.theme.groups.get(&h1), Some(&1), "{sp:?}");
    assert_eq!(sp.twofer.groups.get(&h1), Some(&1), "{sp:?}");
    h.keys(&["Esc", "Esc"]);

    // Clock TT: theme, twofer, gold, three times; assigned everywhere.
    h.keys(&["3", "1", "Insert"]);
    h.typed("TT");
    h.keys(&["Enter", "Enter"]);
    h.typed("Twofers");
    h.key("Enter");
    let seed = format!("@{theme}");
    // Each End-Insert lands above the last row, so the last row is typed first.
    let mut order = vec!["G1"];
    for _ in 0..3 {
        order.extend([seed.as_str(), "!", "G1"]);
    }
    order.pop();
    for pos in order {
        h.keys(&["End", "Insert", "Enter", "Ctrl-U"]);
        h.typed(pos);
        h.key("Enter");
    }
    h.key("F2");
    let clock = &h.st().clocks[&juggler_core::ClockCode::parse("TT").unwrap()];
    assert_eq!(clock.positions.len(), 9, "{}", h.text());
    assert_eq!(
        clock.positions[1],
        ClockPos::Twofer,
        "{:?}",
        clock.positions
    );
    assert_eq!(
        clock
            .positions
            .iter()
            .filter(|p| **p == ClockPos::Twofer)
            .count(),
        3
    );
    h.keys(&["Esc", "3"]);
    h.typed(&"TT".repeat(24));
    for _ in 0..6 {
        h.keys(&["Down", "F8"]);
    }
    h.keys(&["F2", "Esc"]);

    // Pass order: themes on 1, twofers on 2 (rows G, H, themes, twofers).
    h.keys(&["4", "1", "F3", "Down", "Down"]);
    h.typed("1");
    h.key("Down");
    h.typed("2");
    h.key("F2");
    assert_eq!(
        h.st().settings.get("pass_theme").map(String::as_str),
        Some("1")
    );
    assert_eq!(
        h.st().settings.get("pass_twofer").map(String::as_str),
        Some("2")
    );
    h.key("F10");
    assert!(h.text().contains("Done:"), "{}", h.text());

    // Every theme position holds a themed song; every filled twofer repeats the artist of
    // the song before it, with another song.
    let st = h.st().clone();
    let (mut seeds, mut twofers) = (0, 0);
    for hour in st.log.values() {
        let mut prev = None;
        for e in &hour.entries {
            match (e.pos, e.song) {
                (ClockPos::Theme(_), Some((id, _))) => {
                    assert!(st.library[&id].themes.contains(&theme));
                    seeds += 1;
                }
                (ClockPos::Twofer, Some((id, _))) => {
                    let p = &st.library[&prev.unwrap()];
                    let s = &st.library[&id];
                    assert_ne!(s.id, p.id);
                    assert!(
                        s.has_artist(&p.artist1),
                        "{} after {}",
                        s.artist1,
                        p.artist1
                    );
                    twofers += 1;
                }
                _ => {}
            }
            if e.pos.is_music() {
                prev = e.song.map(|s| s.0);
            }
        }
    }
    assert!(
        seeds > 100 && twofers > 100,
        "{seeds} seeds, {twofers} twofers"
    );
    h.keys(&["Esc", "Esc"]);
    let _ = std::fs::remove_dir_all(&dir);
}
