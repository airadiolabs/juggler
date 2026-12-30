//! The clock list shows the day each clock was last edited.

use juggler_core::clock::{Clock, ClockPos};
use juggler_core::policy::Category;
use juggler_core::{CatCode, ClockCode, Date, StationState};
use juggler_ui::testing::Harness;

#[test]
fn saving_a_clock_dates_it() {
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
    let aa = ClockCode::parse("AA").unwrap();
    let music = ClockPos::Music {
        cat: a,
        level: Some(1),
    };
    st.clocks
        .insert(aa, Clock::new(aa, "Main", vec![music, music]));
    let today = Date::from_ymd(2026, 10, 17).unwrap();
    let mut h = Harness::new(st, today);
    h.render_each = Some((80, 25));
    h.keys(&["3", "1"]);
    assert!(h.text().contains("Edited"), "{}", h.text());
    assert!(
        !h.text().contains("2026-10-17"),
        "never edited: {}",
        h.text()
    );
    h.keys(&["Enter", "F2"]);
    assert_eq!(h.st().clocks[&aa].edited, Some(today));
    assert!(h.text().contains("2026-10-17"), "{}", h.text());
}
