//! Category/level distribution: Enter on a code in a library statistics window shows
//! how its songs spread over the categories and levels.

use juggler_core::library::Song;
use juggler_core::policy::Category;
use juggler_core::{CatCode, Date, Runtime, SongId, StationState};
use juggler_ui::testing::Harness;

#[test]
fn energy_two_across_the_categories() {
    let mut st = StationState::default();
    for (c, name) in [('H', "Hot"), ('G', "Gold")] {
        let code = CatCode::new(c).unwrap();
        st.policy.categories.insert(
            code,
            Category {
                code,
                name: name.into(),
                display_order: 0,
                pass: Some(1),
            },
        );
    }
    st.settings.insert("energy_name_2".into(), "Soft".into());
    // H: four songs, two of them energy 2 (levels 1 and 2). G: four songs, one energy 2.
    for n in 1..=8u32 {
        let (c, level) = if n <= 4 {
            ('H', 1 + (n % 2) as u8)
        } else {
            ('G', 1)
        };
        let mut s = Song::new(
            SongId::new(&n.to_string()).unwrap(),
            &format!("Song {n}"),
            &format!("Artist {n}"),
            CatCode::new(c).unwrap(),
            level,
            Runtime(200),
        );
        s.energy = Some(if [1, 2, 5].contains(&n) { 2 } else { 4 });
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    }
    let mut h = Harness::new(st, Date::from_ymd(2026, 10, 5).unwrap());
    h.render_each = Some((80, 25));
    // Analysis → Library statistics → Segue coding → Energy; F7 freshens; energy 2 is row two.
    h.keys(&["6", "3", "1", "1", "F7", "Down", "Enter"]);
    assert_eq!(
        h.app.top_title(),
        "Category/level distribution",
        "{}",
        h.text()
    );
    let text = h.text();
    assert!(text.contains("Energy") && text.contains("2 Soft"), "{text}");
    let row = |name: &str| {
        text.lines()
            .find(|l| l.contains(name))
            .unwrap_or_else(|| panic!("{text}"))
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert!(row(" H Hot").contains("│ 1 1 2 4 50%"), "{}", row(" H Hot"));
    assert!(row(" G Gold").contains("│ 1 1 4 25%"), "{}", row(" G Gold"));
    assert!(text.contains("Codes in library:"), "{text}");
    h.key("Esc");
    assert_eq!(h.app.top_title(), "Energy analysis");
}
