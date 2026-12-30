//! Note reports: a window over the Library management utilities menu. Enter tags
//! a report, Delete untags it, the Yes/No adds the second line, F9 views or files them.

use juggler_core::library::Song;
use juggler_core::notes::Note;
use juggler_core::{CatCode, Date, Runtime, SongId, StationState};
use juggler_ui::testing::Harness;

#[test]
fn tag_note_reports_and_view_them() {
    let mut st = StationState::default();
    let mut s = Song::new(
        SongId::new("7").unwrap(),
        "Desire",
        "Band",
        CatCode::new('N').unwrap(),
        1,
        Runtime(200),
    );
    s.notes = vec![2];
    st.library.insert(s.id, s);
    for (id, text) in [(1, "Produced in Memphis"), (2, "First single")] {
        st.notes.insert(
            id,
            Note {
                id,
                text: text.into(),
                ..Note::default()
            },
        );
    }
    let mut h = Harness::new(st, Date::from_ymd(2026, 10, 5).unwrap());
    h.render_each = Some((80, 25));

    // Library → Library management utilities → Note reports.
    h.keys(&["1", "9", "4"]);
    assert_eq!(h.app.top_title(), "Note reports");
    let text = h.text();
    assert!(text.contains("Songs for each note"), "{text}");
    assert!(
        text.contains("Library management utilities"),
        "over the menu: {text}"
    );

    // Nothing tagged: F9 says so.
    h.key("F9");
    assert!(h.text().contains("Tag a report"), "{}", h.text());

    // Tag the first and third, then untag the first.
    h.keys(&["Enter", "Down", "Down", "Enter", "Up", "Up", "Delete"]);
    assert!(h.text().contains("✓ Songs for each note"), "{}", h.text());
    assert!(!h.text().contains("✓ Notes sorted alpha"), "{}", h.text());

    // The second line: Yes.
    h.keys(&["Down", "Down", "Down", "Down", "Space"]);
    assert!(h.text().contains("status ? Yes"), "{}", h.text());

    // F9 → View: the songs for each note, with the second line.
    h.keys(&["F9", "Enter"]);
    let text = h.text();
    assert!(
        text.contains("First single") && text.contains("Desire"),
        "{text}"
    );
    assert!(!text.contains("Produced in Memphis"), "on no song: {text}");
    assert!(text.contains("start"), "{text}");
    h.key("Esc");
    assert_eq!(h.app.top_title(), "Note reports");

    // F5: every note, where they are edited and killed.
    h.key("F5");
    assert_eq!(h.app.top_title(), "Notes");
    assert!(h.text().contains("Produced in Memphis"), "{}", h.text());
}
