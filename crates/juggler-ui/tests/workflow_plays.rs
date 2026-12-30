//! The play export, scripted (SPEC section 32): one person schedules a day and exports every
//! song played as CSV, using the keyboard alone.

use juggler_core::clock::{Clock, ClockPos};
use juggler_core::library::Song;
use juggler_core::policy::{Category, Depth};
use juggler_core::*;
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 12).unwrap()
}

fn station() -> StationState {
    let mut st = StationState::default();
    st.info.call_letters = "WPLY".into();
    let a = CatCode::new('A').unwrap();
    st.policy.categories.insert(
        a,
        Category {
            code: a,
            name: "Power".into(),
            display_order: 0,
            pass: Some(1),
        },
    );
    st.policy
        .set_mut(1)
        .depth
        .insert(LevelKey::new(a, 1), Depth::Count(10));
    for n in 1..=10u32 {
        let mut s = Song::new(
            SongId::new(&n.to_string()).unwrap(),
            &format!("Song {n}"),
            &format!("Artist {n}"),
            a,
            1,
            Runtime(200),
        );
        s.extra.set(1, &format!("Writer {n}")).unwrap();
        s.extra.set(2, "Big Publishing").unwrap();
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    }
    let aa = ClockCode::parse("AA").unwrap();
    let m = ClockPos::Music {
        cat: a,
        level: Some(1),
    };
    st.clocks.insert(aa, Clock::new(aa, "Two", vec![m, m]));
    for day in Weekday::ALL {
        for hour in 0..24 {
            st.assignment.cells.insert((day, hour), aa);
        }
    }
    st
}

#[test]
fn plays_export_by_keyboard_alone() {
    let dir = std::env::temp_dir().join(format!("juggler-workflow-plays-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = Harness::new(station(), today());
    h.render_each = Some((100, 30));
    h.keys(&["4", "1", "F10"]);
    assert!(h.text().contains("Done:"), "{}", h.text());
    h.keys(&["Esc", "Esc"]);

    // Utilities → Export: today, into the directory, plays.
    h.keys(&["5", "2", "2", "Tab", "Tab", "Tab", "Ctrl-U"]);
    h.typed(dir.to_str().unwrap());
    h.keys(&["Tab", "Space", "F2"]);
    assert!(h.text().contains("Wrote"), "{}", h.text());
    let path = dir.join("plays-WPLY-2026-10-12-2026-10-12.csv");
    let text = std::fs::read_to_string(&path).expect("the play export");
    let rows: Vec<&str> = text.lines().collect();
    assert_eq!(rows.len(), 1 + 48, "24 hours of two songs");
    assert!(rows[0].starts_with("date,air_time,song_id,title,artist1"));
    assert!(rows[1].starts_with("2026-10-12,00:00:00,"), "{}", rows[1]);
    assert!(rows[1].contains("Big Publishing"), "{}", rows[1]);
    let _ = std::fs::remove_dir_all(&dir);
}
