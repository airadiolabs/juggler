//! Edit artist name/notes: the artists window, then the artist's information.

use juggler_core::library::Song;
use juggler_core::{CatCode, Date, Runtime, SongId, StationState};
use juggler_ui::testing::Harness;

#[test]
fn rename_an_artist_from_its_information_screen() {
    let mut st = StationState::default();
    for (n, artist) in [(1, "ELP"), (2, "ELP"), (3, "Yes")] {
        let s = Song::new(
            SongId::new(&n.to_string()).unwrap(),
            &format!("Song {n}"),
            artist,
            CatCode::new('H').unwrap(),
            1,
            Runtime(200),
        );
        st.library.insert(s.id, s);
    }
    // ELP is a special artist in policy 2 only: three days and twelve hours.
    st.policy.sets[1]
        .rules
        .special_artist
        .insert("ELP".into(), 3 * 86_400 + 12 * 3600);
    let mut h = Harness::new(st, Date::from_ymd(2026, 10, 5).unwrap());
    h.render_each = Some((80, 25));

    // Library → Library management utilities → Edit artist name/notes.
    h.keys(&["1", "9", "5"]);
    assert_eq!(h.app.top_title(), "Artists");
    assert!(h.text().contains("then press Enter"), "{}", h.text());
    h.key("Enter");
    assert_eq!(h.app.top_title(), "Artist information");
    let text = h.text();
    assert!(
        text.contains("Special artist") && text.contains("Yes"),
        "{text}"
    );
    assert!(text.contains("Policy 1"), "{text}");
    h.key("F4");
    assert!(h.text().contains(" 3 12"), "{}", h.text());

    // Type over the name; F2 renames it on both songs and keeps the special artist setting.
    h.key("Ctrl-U");
    h.typed("E.L.P.");
    h.key("F2");
    assert!(h.text().contains("on 2 songs"), "{}", h.text());
    let st = h.st();
    assert_eq!(
        st.library
            .values()
            .filter(|s| s.artist1 == "E.L.P.")
            .count(),
        2
    );
    assert!(
        st.policy.sets[1]
            .rules
            .special_artist
            .contains_key("E.L.P.")
    );
    assert!(!st.policy.sets[1].rules.special_artist.contains_key("ELP"));

    // Esc returns to the window with the cursor on the renamed artist.
    h.keys(&["Esc", "Enter"]);
    assert!(h.text().contains("E.L.P."), "{}", h.text());
}
