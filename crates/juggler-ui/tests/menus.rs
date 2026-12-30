//! Menus: Left and Right cross between the two columns of a menu, to the same row.

use juggler_core::{Date, StationState};
use juggler_ui::testing::Harness;

/// The hint line: the highlighted option said in full.
fn hint(h: &Harness) -> String {
    h.text()
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_string()
}

#[test]
fn left_and_right_cross_the_menu_columns() {
    let mut h = Harness::new(
        StationState::default(),
        Date::from_ymd(2026, 10, 5).unwrap(),
    );
    h.render_each = Some((80, 25));
    // Main menu: 1–5 on the left, 6–9 on the right. From 2, Right is 7, Left back to 2.
    h.keys(&["Down", "Right"]);
    assert!(hint(&h).starts_with("Print the log"), "{}", h.text());
    h.key("Left");
    assert!(hint(&h).starts_with("Music policy"), "{}", h.text());
    // From 5, the right column has no fifth row: Right goes to its last option, 9.
    h.keys(&["Down", "Down", "Down", "Right"]);
    assert!(hint(&h).starts_with("Backup"), "{}", h.text());
    // Right on the right column stays; Enter opens it.
    h.key("Right");
    assert!(hint(&h).starts_with("Backup"), "{}", h.text());
}
