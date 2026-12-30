//! The manual scheduler's split screen: X types the other date in place in the
//! upper right, F2 or Enter loads it, read only beside today's schedule.

use juggler_core::clock::{Clock, ClockPos};
use juggler_core::library::Song;
use juggler_core::policy::Category;
use juggler_core::{CatCode, ClockCode, Date, Runtime, SongId, StationState, Weekday};
use juggler_ui::testing::Harness;

fn station() -> StationState {
    let mut st = StationState::default();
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
    for n in 1..=40 {
        let s = Song::new(
            SongId::new(&n.to_string()).unwrap(),
            &format!("Power {n}"),
            &format!("Artist {n}"),
            a,
            1,
            Runtime(210),
        );
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    }
    let ab = ClockCode::parse("AB").unwrap();
    let music = ClockPos::Music {
        cat: a,
        level: Some(1),
    };
    st.clocks
        .insert(ab, Clock::new(ab, "Power", vec![music, music, music]));
    for day in Weekday::ALL {
        for hour in 0..24 {
            st.assignment.cells.insert((day, hour), ab);
        }
    }
    st
}

#[test]
fn split_screen_types_the_date_in_place() {
    let mut h = Harness::new(station(), Date::from_ymd(2026, 10, 5).unwrap());
    h.render_each = Some((80, 25));
    // Schedule a week from today, then open tomorrow in the manual scheduler.
    h.keys(&["4", "1", "F10"]);
    assert!(h.text().contains("Done:"), "{}", h.text());
    h.keys(&["Esc", "Esc", "4", "2", "F10", "Ctrl-U"]);
    h.typed("2026-10-06");
    h.key("Enter");
    assert!(
        h.app.top_title().contains("2026-10-06"),
        "{}",
        h.app.top_title()
    );

    // X: the field in the upper right suggests the same hour a day earlier.
    h.key("X");
    assert_eq!(h.app.top_title(), "Manual scheduler split screen");
    let text = h.text();
    assert!(text.contains("Mon 2026-10-05:00"), "{text}");
    assert!(text.contains("Tue 2026-10-06"), "{text}");
    // Type another hour: 5 AM.
    h.keys(&["Ctrl-U"]);
    h.typed("2026-10-05:05");
    h.key("F2");
    let text = h.text();
    assert!(text.contains("read only"), "{text}");
    assert!(text.contains("Top of hour 5:00A"), "{text}");
    assert!(text.contains("│"), "{text}");
    assert!(
        text.contains("Go to"),
        "the split screen's keys at the foot: {text}"
    );

    // Esc: the normal screen.
    h.key("Esc");
    assert!(
        h.app.top_title().starts_with("Manual scheduler for"),
        "{}",
        h.app.top_title()
    );
    // Esc before loading also returns.
    h.keys(&["X", "Esc"]);
    assert!(
        h.app.top_title().starts_with("Manual scheduler for"),
        "{}",
        h.app.top_title()
    );
}

/// Four-hour mode: the format in the title, the columns ruled apart.
#[test]
fn four_hour_mode_names_its_format() {
    let mut h = Harness::new(station(), Date::from_ymd(2026, 10, 5).unwrap());
    h.render_each = Some((80, 25));
    h.keys(&["4", "1", "F10", "Esc", "Esc", "4", "2", "4"]);
    assert_eq!(h.app.top_title(), "4-hour mode, #1 artist");
    let text = h.text();
    assert!(
        text.contains("Clk AB Pol 1 Dpt 0") && text.contains("│"),
        "{text}"
    );
    h.key("F8");
    assert!(
        h.app.top_title().starts_with("4-hour mode, #2"),
        "{}",
        h.app.top_title()
    );
    h.key("Esc");
    assert!(h.app.top_title().starts_with("Manual scheduler for"));
}
