//! Milestone 5a exit, scripted: one person imports a chart playlist through the column mapping
//! screen, gives a song a label and a composer on the card, deletes a category's songs and
//! reads the available ID numbers, using the keyboard alone.

use juggler_core::library::Song;
use juggler_core::policy::Category;
use juggler_core::{CatCode, Date, Runtime, SongId, StationState};
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 12).unwrap()
}

/// Categories B (current) and G (gold); gold songs 1, 2, 3, 7 and 10.
fn station() -> StationState {
    let mut st = StationState::default();
    for (c, name) in [('B', "Current"), ('G', "Gold")] {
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
    for n in [1, 2, 3, 7, 10] {
        let s = Song::new(
            SongId::new(&n.to_string()).unwrap(),
            &format!("Gold {n}"),
            &format!("Gold Artist {n}"),
            CatCode::new('G').unwrap(),
            1,
            Runtime(200),
        );
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    }
    st
}

const CHART: &str = "ARTIST,TITLE,LABEL,YEAR,PLAYS
NOVA REED,MIDNIGHT TRAIN,HARBOR,2026,109
JUNO PARK F/ODE,GOLDEN HOUR,RIVERSIDE/EPIC,2025,52
SAM VALE,SIDE TO SIDE F/MIKA ROSS,REPUBLIC,2016,2
NOVA REED,\"STILL, HERE\",HARBOR,2026,40
";

fn home(h: &mut Harness) {
    while h.app.top_title() != "Main menu" {
        h.key("Esc");
    }
}

#[test]
fn library_import_and_tools_by_keyboard_alone() {
    let dir = std::env::temp_dir().join(format!("juggler-workflow-m5a-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("chart.csv");
    std::fs::write(&file, CHART).unwrap();
    let mut h = Harness::new(station(), today());
    h.render_each = Some((100, 30));
    let id = |n: u32| SongId::new(&n.to_string()).unwrap();

    // Utilities → Import: the file is not in our layout, so the column mapping opens.
    h.keys(&["5", "2", "1", "Down"]);
    h.typed(file.to_str().unwrap());
    h.key("F2");
    assert_eq!(h.app.top_title(), "Column mapping", "{}", h.text());
    let shown = h.text();
    assert!(
        shown.contains("LABEL") && shown.contains("label"),
        "{shown}"
    );
    // F2 before the defaults are given says what is missing.
    h.key("F2");
    assert!(h.text().contains("give a first ID"), "{}", h.text());
    // Defaults: category B, runtime 3:30, IDs from 1001, featured artists to artist 2.
    for _ in 0..5 {
        h.key("Down");
    }
    h.typed("B");
    h.keys(&["Down", "Down"]);
    h.typed("3:30");
    h.key("Down");
    h.typed("1001");
    h.keys(&["Down", "Space", "F2"]);
    assert_eq!(h.app.top_title(), "Import", "{}", h.text());
    assert!(h.text().contains("4 added"), "{}", h.text());
    let s = &h.st().library[&id(1003)];
    assert_eq!(s.title, "SIDE TO SIDE");
    assert_eq!(s.artist2.as_deref(), Some("MIKA ROSS"));
    assert_eq!(s.extra.get(5), "REPUBLIC");
    assert!(h.st().verify().is_empty(), "{:?}", h.st().verify());
    // The mapping is kept for the next file with these columns.
    assert!(
        h.st()
            .settings
            .keys()
            .any(|k| k.starts_with("import_map:artist,title,label"))
    );
    home(&mut h);

    // Song 1001: a composer and a new label in Additional information (F6 on the card).
    h.keys(&["1", "2"]);
    h.typed("1001");
    h.keys(&["F2", "Enter", "F6"]);
    assert!(
        h.app.top_title().starts_with("Additional information"),
        "{}",
        h.text()
    );
    h.key("Tab");
    h.typed("Nova Reed; Ann Writer");
    for _ in 0..4 {
        h.key("Tab");
    }
    h.key("Ctrl-U");
    h.typed("Harbor UK");
    h.key("F2");
    let s = &h.st().library[&id(1001)];
    assert_eq!(s.extra.get(1), "Nova Reed; Ann Writer");
    assert_eq!(s.extra.get(5), "Harbor UK");
    home(&mut h);

    // Library → Delete songs: all of category B.
    h.keys(&["1", "5"]);
    assert_eq!(h.app.top_title(), "Delete songs", "{}", h.text());
    h.key("F6");
    h.typed("B");
    h.key("Enter");
    assert!(h.text().contains("MIDNIGHT TRAIN"), "{}", h.text());
    h.keys(&["F2", "F2"]);
    assert!(h.text().contains("Deleted 4 songs"), "{}", h.text());
    assert_eq!(h.st().library.len(), 5);
    assert!(
        h.st()
            .policy
            .categories
            .contains_key(&CatCode::new('B').unwrap())
    );
    assert!(h.st().verify().is_empty(), "{:?}", h.st().verify());
    h.key("Esc");

    // Library management utilities → Available ID numbers: 1–3, 7 and 10 are used.
    h.keys(&["9", "3"]);
    let shown = h.text();
    assert!(
        shown.contains("4–6") && shown.contains("8–9") && shown.contains("above 10"),
        "{shown}"
    );
    home(&mut h);
    let _ = std::fs::remove_dir_all(&dir);
}
