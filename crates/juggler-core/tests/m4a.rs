//! Milestone 4a fixtures (SPEC section 24): what the first open of a day does.

use juggler_core::engine::{Range, RunOptions, schedule};
use juggler_core::startup::{LAST_USED, gap_warning, startup};
use juggler_core::*;

fn d(m: u32, day: u32) -> Date {
    Date::from_ymd(2026, m, day).unwrap()
}

/// A tiny scheduled station: one category, one clock every hour, 2026-10-01 to 2026-10-03.
fn station() -> StationState {
    use juggler_core::clock::{Clock, ClockPos};
    use juggler_core::library::Song;
    use juggler_core::policy::{Category, Depth};
    let mut st = StationState::default();
    let a = CatCode::new('A').unwrap();
    st.policy.categories.insert(
        a,
        Category {
            code: a,
            name: "A".into(),
            display_order: 0,
            pass: Some(1),
        },
    );
    st.policy
        .set_mut(1)
        .depth
        .insert(LevelKey::new(a, 1), Depth::Count(3));
    for n in 1..=10 {
        let s = Song::new(
            SongId::new(&n.to_string()).unwrap(),
            "T",
            "A",
            a,
            1,
            Runtime(200),
        );
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    }
    let code = ClockCode::parse("AA").unwrap();
    let pos = ClockPos::Music {
        cat: a,
        level: Some(1),
    };
    st.clocks.insert(code, Clock::new(code, "A", vec![pos; 2]));
    for w in Weekday::ALL {
        for h in 0..24 {
            st.assignment.cells.insert((w, h), code);
        }
    }
    let r = schedule(
        &st,
        Range::new(DateHour::new(d(10, 1), 0), DateHour::new(d(10, 3), 23)).unwrap(),
        &RunOptions::default(),
        &mut SeededRng::new(1),
    );
    st.apply(&r.changes);
    st
}

#[test]
fn the_roll_removes_what_fell_out_of_the_window() {
    let mut st = station();
    st.settings.insert("days_back".into(), "28".into());
    st.settings.insert(LAST_USED.into(), "2026-10-29".into());
    assert!(st.snapshots.keys().any(|(day, _)| *day == d(10, 1)));
    let (cs, _) = startup(&st, d(10, 30));
    st.apply(&cs);
    assert!(st.verify().is_empty());
    assert!(
        !st.log.keys().any(|at| at.date == d(10, 1)),
        "10-01 rolled out"
    );
    assert!(st.log.keys().any(|at| at.date == d(10, 2)), "10-02 stays");
    assert!(!st.audits.keys().any(|s| s.0.date == d(10, 1)));
    assert!(st.audits.keys().any(|s| s.0.date == d(10, 2)));
    assert!(!st.snapshots.keys().any(|(day, _)| *day == d(10, 1)));
    assert!(!st.kick_records.iter().any(|(_, day)| *day == d(10, 1)));
    assert_eq!(
        st.settings.get(LAST_USED).map(String::as_str),
        Some("2026-10-30")
    );
    // A second open the same day does nothing.
    assert!(startup(&st, d(10, 30)).0.is_empty());
}

#[test]
fn a_long_gap_warns_before_rolling() {
    let mut st = StationState::default();
    assert_eq!(gap_warning(&st, d(10, 30)), None, "never used");
    st.settings.insert(LAST_USED.into(), "2026-10-20".into());
    assert!(gap_warning(&st, d(10, 30)).unwrap().contains("10 days ago"));
    st.settings.insert(LAST_USED.into(), "2026-10-25".into());
    assert_eq!(gap_warning(&st, d(10, 30)), None);
    st.settings.insert(LAST_USED.into(), "2026-11-02".into());
    assert!(gap_warning(&st, d(10, 30)).unwrap().contains("after today"));
}
