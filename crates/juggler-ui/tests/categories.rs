//! The categories screen edits in place: codes, names, proportions and depths are
//! typed into the rows; a code cleared with Space deletes an empty category.

use juggler_core::library::Song;
use juggler_core::policy::{Depth, PropKind};
use juggler_core::{CatCode, Date, LevelKey, Runtime, SongId, StationState};
use juggler_ui::testing::Harness;

#[test]
fn categories_are_typed_in_place() {
    let mut st = StationState::default();
    let s = Song::new(
        SongId::new("1").unwrap(),
        "Song",
        "Artist",
        CatCode::new('H').unwrap(),
        1,
        Runtime(200),
    );
    st.stacks.entry(s.key()).or_default().push(s.id);
    st.library.insert(s.id, s);
    let mut h = Harness::new(st, Date::from_ymd(2026, 10, 5).unwrap());
    h.render_each = Some((80, 25));
    h.keys(&["2", "1"]);
    assert_eq!(h.app.top_title(), "Categories");

    // S: a name with a space, turnover proportions 2# 1# 1#, and depths by count and percentage.
    h.typed("S");
    h.typed("Secondary gold");
    h.key("Right");
    for cell in ["2#", "30%", "1", "30%", "1", "15#"] {
        h.typed(cell);
        h.key("Right");
    }
    h.keys(&["Down", "Home"]);
    h.typed("Hhot");
    h.key("F2");
    assert_eq!(h.app.top_title(), "Music policy", "{}", h.text());
    let cat = |c| CatCode::new(c).unwrap();
    let st = h.st();
    assert_eq!(st.policy.categories[&cat('S')].name, "Secondary gold");
    assert_eq!(st.policy.categories[&cat('H')].name, "hot");
    let set = st.policy.set(1);
    let p = set.proportions[&cat('S')];
    assert_eq!((p.kind, p.levels), (PropKind::Turnover, [2, 1, 1]));
    assert_eq!(set.depth[&LevelKey::new(cat('S'), 1)], Depth::Percent(30));
    assert_eq!(set.depth[&LevelKey::new(cat('S'), 3)], Depth::Count(15));

    // The rows show what was typed, with H's one song counted.
    h.key("1");
    let text = h.text();
    assert!(text.contains("H hot"), "{text}");
    assert!(text.contains("S Secondary gold   │  2#   30%"), "{text}");
    assert!(text.contains("Total     1"), "{text}");

    // H has a song: clearing its code is refused. S is empty: Space over its code deletes it.
    h.keys(&["Ctrl-Home", "Home", "Space", "F2"]);
    assert!(h.text().contains("still has 1 songs"), "{}", h.text());
    assert_eq!(h.app.top_title(), "Categories");
    h.typed("H");
    h.keys(&["Down", "Home", "Space", "F2"]);
    assert_eq!(h.app.top_title(), "Music policy", "{}", h.text());
    assert!(!h.st().policy.categories.contains_key(&cat('S')));
    assert!(!h.st().policy.set(1).proportions.contains_key(&cat('S')));
}

/// Alt-D opens the dayparted song handling window over the levels: a field beside each
/// category, Space changes it, F2 saves and offers it to the policies set the same.
#[test]
fn dayparted_song_handling_window() {
    use juggler_core::policy::{Category, Dayparted};
    let mut st = StationState::default();
    let cat = |c| CatCode::new(c).unwrap();
    for (c, name) in [('A', "Power"), ('B', "Recurrent")] {
        st.policy.categories.insert(
            cat(c),
            Category {
                code: cat(c),
                name: name.into(),
                display_order: 0,
                pass: Some(1),
            },
        );
    }
    // Policy 2 is on the air one hour a week and has the categories set the same.
    st.policy.grid.cells[0][3] = 2;
    let mut h = Harness::new(st, Date::from_ymd(2026, 10, 5).unwrap());
    h.render_each = Some((80, 25));
    h.keys(&["2", "1", "Alt-D"]);
    let text = h.text();
    assert!(text.contains("Dayparted song handling"), "{text}");
    assert!(text.contains("····Stay at the top"), "{text}");

    // B: Space twice, Go to the bottom then Random back. A: Right once, Go to the bottom.
    h.keys(&["Down", "Space", "Space", "Up", "Right"]);
    let text = h.text();
    assert!(
        text.contains("Random back") && text.contains("Go to the bottom"),
        "{text}"
    );
    h.key("F2");
    assert!(
        h.text().contains("Copy the change there too"),
        "{}",
        h.text()
    );
    h.key("F2");
    assert_eq!(
        h.app.top_title(),
        "Categories",
        "the window closes, the screen stays"
    );
    assert!(
        !h.text().contains("Dayparted song handling"),
        "{}",
        h.text()
    );
    for p in [1, 2] {
        let set = h.st().policy.set(p);
        assert_eq!(set.dayparted.get(&cat('A')), Some(&Dayparted::GoToBottom));
        assert_eq!(set.dayparted.get(&cat('B')), Some(&Dayparted::RandomBack));
    }

    // Esc leaves the window without saving.
    h.keys(&["Alt-D", "Space", "Esc"]);
    assert_eq!(
        h.st().policy.set(1).dayparted.get(&cat('A')),
        Some(&Dayparted::GoToBottom)
    );
    assert_eq!(h.app.top_title(), "Categories");
}
