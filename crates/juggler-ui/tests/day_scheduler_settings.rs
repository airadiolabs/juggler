//! The Day scheduler's kick and shuffle settings, laid out (//! 410): a kick is typed as "#" and "at" under its weekday, a weekly shuffle as an hour in its
//! weekday's column, one a row.

use juggler_core::policy::Category;
use juggler_core::rotation::Kick;
use juggler_core::*;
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
    st
}

fn harness() -> Harness {
    Harness::new(station(), Date::from_ymd(2026, 10, 12).unwrap())
}

#[test]
fn a_kick_is_a_count_and_an_hour_under_its_weekday() {
    let mut h = harness();
    // Schedulers → Day scheduler; Kick is the sixth field.
    h.keys(&["4", "1", "Tab", "Tab", "Tab", "Tab", "Tab", "Enter"]);
    assert_eq!(h.app.top_title(), "Kick settings");
    // Tuesday: a count with no hour is refused.
    h.keys(&["Right", "Right"]);
    h.typed("4");
    h.key("F2");
    assert_eq!(h.app.top_title(), "Kick settings");
    assert!(h.text().contains("A kick needs both"), "{}", h.text());
    // The cursor goes to the missing hour; typing it completes the kick.
    h.typed("0");
    h.key("F2");
    assert_eq!(h.app.top_title(), "Day scheduler");
    let a = CatCode::new('A').unwrap();
    assert_eq!(
        h.st().kicks.get(&(a, Weekday::Tue)),
        Some(&Kick { count: 4, hour: 0 })
    );
}

#[test]
fn a_category_shuffles_on_one_weekday_at_most() {
    let mut h = harness();
    // Shuffle is the fifth field.
    h.keys(&["4", "1", "Tab", "Tab", "Tab", "Tab", "Enter"]);
    assert_eq!(h.app.top_title(), "Shuffle settings");
    // Monday at 5 and Tuesday at 6: two weekly shuffles in a row are refused.
    h.key("Right");
    h.typed("5");
    h.key("Right");
    h.typed("6");
    h.key("F2");
    assert_eq!(h.app.top_title(), "Shuffle settings");
    assert!(
        h.text().contains("One weekly shuffle a row"),
        "{}",
        h.text()
    );
    // Clearing Tuesday leaves Monday at 5.
    h.key("Ctrl-U");
    h.key("F2");
    assert_eq!(h.app.top_title(), "Day scheduler");
    let key = LevelKey::new(CatCode::new('A').unwrap(), 1);
    assert_eq!(h.st().shuffles[&key].weekly, Some((Weekday::Mon, 5)));
}

#[test]
fn segue_across_stopsets_lists_its_rules_by_name() {
    let mut h = harness();
    h.keys(&["4", "1", "F4"]);
    assert_eq!(h.app.top_title(), "Segue across stopsets");
    // Beats per minute is first and Harmony fourth; each saves to its own rule.
    h.key(" ");
    h.keys(&["Tab", "Tab", "Tab", " ", "F2"]);
    let a = h.st().policy.set(1).rules.segue_across_stopsets;
    assert!(a.bpm && a.harmony, "{a:?}");
    assert!(!a.energy && !a.era && !a.media, "{a:?}");
}
