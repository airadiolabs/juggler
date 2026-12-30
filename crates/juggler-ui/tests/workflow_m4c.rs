//! Milestone 4c exit, scripted: one person gives songs alternate categories on the song card by
//! keyboard, schedules a week, and finds each song scheduled only in the assignment its grid
//! gives for the hour.

use juggler_core::clock::ClockPos;
use juggler_core::{CatCode, Date, LevelKey, SongId, StationState};
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 5).unwrap() // a Monday
}

fn csv(dir: &std::path::Path) -> std::path::PathBuf {
    let mut s = String::from("id,title,artist1,category,level,runtime\n");
    for n in 1..=12 {
        s.push_str(&format!("{n},Power {n},Power Artist {n},A,1,3:30\n"));
    }
    for n in 101..=130 {
        s.push_str(&format!("{n},Second {n},Second Artist {n},B,1,3:30\n"));
    }
    let p = dir.join("songs.csv");
    std::fs::write(&p, s).unwrap();
    p
}

fn home(h: &mut Harness) {
    while h.app.top_title() != "Main menu" {
        h.key("Esc");
    }
}

#[test]
fn alternate_categories_by_keyboard_alone() {
    let dir = std::env::temp_dir().join(format!("juggler-workflow-m4c-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = csv(&dir);
    let mut h = Harness::new(StationState::default(), today());
    h.render_each = Some((80, 25));
    let cat = |c| CatCode::new(c).unwrap();

    // Power (A) and Secondary (B) on the same pass, as advised.
    h.keys(&["2", "1"]);
    h.categories(&[("A", "Power", "1", "3"), ("B", "Secondary", "1", "3")]);
    home(&mut h);
    h.keys(&["5", "2", "1", "Down"]);
    h.typed(file.to_str().unwrap());
    h.key("F2");
    assert_eq!(h.st().library.len(), 42, "{}", h.text());
    home(&mut h);

    // Grid 1, "Weekday daytime": Monday to Friday, 06:00–19:59 marked.
    h.keys(&["2", "3", "7", "Insert"]);
    h.typed("Weekday daytime");
    h.key("Enter");
    for _ in 0..6 {
        h.key("Right");
    }
    for _ in 0..14 {
        h.keys(&["Space", "Right"]);
    }
    for _ in 0..4 {
        h.keys(&["Down", "F8"]);
    }
    h.key("F2");
    let g = &h.st().daypart_grids[&1];
    assert!(g.restricted[0][6] && g.restricted[4][19] && !g.restricted[0][20]);
    assert!(!g.restricted[5][12], "Saturday stays blank");
    home(&mut h);

    // Songs 101–103: Power (A1) outside weekday daytime (song card, Alt-A).
    for n in ["101", "102", "103"] {
        h.keys(&["1", "2"]);
        h.typed(n);
        h.keys(&["F2", "Enter", "Alt-A"]);
        assert!(h.app.top_title().starts_with("Alternate"), "{}", h.text());
        h.typed("A");
        h.key("Tab");
        h.typed("1");
        h.key("Tab");
        h.typed("1");
        h.key("F2");
        home(&mut h);
    }
    let a1 = LevelKey::new(cat('A'), 1);
    for n in [101, 102, 103] {
        let id = SongId::new(&n.to_string()).unwrap();
        assert_eq!(h.st().library[&id].alternate.map(|a| a.key()), Some(a1));
        assert!(h.st().stacks[&a1].contains(&id));
    }
    assert!(h.st().verify().is_empty(), "{:?}", h.st().verify());

    // Clock AB: A1, B1 four times; everywhere.
    h.keys(&["3", "1", "Insert"]);
    h.typed("AB");
    h.keys(&["Enter", "Enter"]);
    h.typed("Power and secondary");
    h.key("Enter");
    // Each End-Insert lands above the last row, so the last row is typed first.
    for pos in ["B1", "A1", "B1", "A1", "B1", "A1", "B1", "A1"] {
        h.keys(&["End", "Insert", "Enter", "Ctrl-U"]);
        h.typed(pos);
        h.key("Enter");
    }
    h.key("F2");
    h.keys(&["Esc", "3"]);
    h.typed(&"AB".repeat(24));
    for _ in 0..6 {
        h.keys(&["Down", "F8"]);
    }
    h.key("F2");
    home(&mut h);

    h.keys(&["4", "1", "F10"]);
    assert!(h.text().contains("Done:"), "{}", h.text());

    // Every play of 101–103 is in the assignment its grid gives for the hour.
    let st = h.st().clone();
    assert!(st.verify().is_empty(), "{:?}", st.verify());
    let (mut as_power, mut as_second) = (0, 0);
    for (at, hour) in &st.log {
        for e in &hour.entries {
            let (ClockPos::Music { cat: c, level }, Some((id, _))) = (e.pos, e.song) else {
                continue;
            };
            let s = &st.library[&id];
            if s.alternate.is_none() {
                continue;
            }
            let want = s.key_at(&st, *at);
            assert_eq!(LevelKey::new(c, level.unwrap_or(1)), want, "{id} at {at}");
            if want == a1 {
                as_power += 1;
            } else {
                as_second += 1;
            }
        }
    }
    assert!(
        as_power > 10 && as_second > 10,
        "{as_power} as Power, {as_second} as Secondary"
    );
    home(&mut h);
    let _ = std::fs::remove_dir_all(&dir);
}
