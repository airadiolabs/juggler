//! Milestone 4d exit, scripted: one person makes a Directory by Title for one category and a
//! Directory by Artists for all songs, edits a copy of a format (a new item, a filter, a new
//! name), files the reports, and prints the station's clocks and rules to files, using the
//! keyboard alone.

use juggler_core::clock::{Clock, ClockPos};
use juggler_core::directory::{Input, Item, render, standard};
use juggler_core::library::Song;
use juggler_core::policy::Category;
use juggler_core::{CatCode, ClockCode, Date, Runtime, SongId, StationState, Weekday};
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 5).unwrap()
}

/// Power (A) and Secondary (B), twelve and thirty songs, a clock in every hour and the standard
/// report formats, as a new station file has them.
fn station() -> StationState {
    let mut st = StationState::default();
    st.info.call_letters = "WRPT".into();
    let cat = |c| CatCode::new(c).unwrap();
    for (c, name) in [('A', "Power"), ('B', "Secondary")] {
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
    let mut add = |n: u32, title: String, artist: String, c: char| {
        let s = Song::new(
            SongId::new(&n.to_string()).unwrap(),
            &title,
            &artist,
            cat(c),
            1,
            Runtime(210),
        );
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    };
    for n in 1..=12 {
        add(n, format!("Power {n}"), format!("Power Artist {n}"), 'A');
    }
    for n in 101..=130 {
        add(n, format!("Second {n}"), format!("Second Artist {n}"), 'B');
    }
    let ab = ClockCode::parse("AB").unwrap();
    let music = |c| ClockPos::Music {
        cat: cat(c),
        level: Some(1),
    };
    st.clocks.insert(
        ab,
        Clock::new(ab, "Power and secondary", vec![music('A'), music('B')]),
    );
    for day in Weekday::ALL {
        for hour in 0..24 {
            st.assignment.cells.insert((day, hour), ab);
        }
    }
    for (i, f) in standard().into_iter().enumerate() {
        st.report_formats.insert(i as u8 + 1, f);
    }
    st
}

fn home(h: &mut Harness) {
    while h.app.top_title() != "Main menu" {
        h.key("Esc");
    }
}

#[test]
fn reports_by_keyboard_alone() {
    let dir = std::env::temp_dir().join(format!("juggler-workflow-m4d-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = Harness::new(station(), today());
    h.render_each = Some((100, 30));
    h.app.env_mut().dir = dir.clone();

    // Reports: row 7 (Directory by Title) for category A; row 4 (Artists, brief) for all songs.
    h.key("8");
    assert_eq!(h.app.top_title(), "Reports", "{}", h.text());
    for _ in 0..6 {
        h.key("Down");
    }
    h.typed("A");
    for _ in 0..3 {
        h.key("Up");
    }
    h.typed("*");
    assert!(h.text().contains("Directory by Title"), "{}", h.text());

    // F9, View: both reports on screen.
    h.keys(&["F9", "Enter"]);
    let shown = h.text();
    assert!(shown.contains("Power 1"), "{shown}");
    h.key("Esc");
    assert_eq!(h.app.top_title(), "Reports");

    // F9, File: one text file each in reports/ beside the station.
    h.keys(&["F9", "Down", "Enter"]);
    assert!(h.text().contains("Filed 2 reports"), "{}", h.text());
    let title = std::fs::read_to_string(dir.join("reports/directory-by-title-2026-10-05.txt"))
        .expect("Directory by Title filed");
    assert!(title.contains("Power 12") && !title.contains("Second"));
    assert!(title.contains("Grand Total: 12"), "{title}");
    let artists =
        std::fs::read_to_string(dir.join("reports/directory-by-artists-brief-2026-10-05.txt"))
            .expect("Directory by Artists filed");
    assert!(artists.contains("Grand Total: 42"), "{artists}");

    // Copy Directory by ID (row 9) onto row 20.
    for _ in 0..5 {
        h.key("Down");
    }
    h.key("Alt-C");
    for _ in 0..19 {
        h.key("Down");
    }
    h.key("Enter");
    assert!(h.text().contains("Copied onto row 20"), "{}", h.text());

    // A new name (Parameters/name).
    h.keys(&["F4", "Down", "Down", "Down", "Down", "Enter", "Ctrl-U"]);
    h.typed("Secondary by ID");
    h.key("F2");
    // A new item: the category name on line 2, column 10, length 20.
    h.keys(&["F4", "Enter"]);
    for _ in 0..Item::ALL
        .iter()
        .position(|i| *i == Item::CategoryName)
        .unwrap()
    {
        h.key("Down");
    }
    h.typed("2");
    h.key("Tab");
    h.typed("10");
    h.key("Tab");
    h.typed("20");
    h.key("F2");
    assert!(h.text().contains("Format saved"), "{}", h.text());
    // A filter: titles starting "Second".
    h.keys(&["F4", "Down", "Down", "Enter"]);
    for _ in 0..5 {
        h.key("Down");
    }
    h.typed("Second");
    h.key("F2");
    assert!(h.text().contains("Filter saved"), "{}", h.text());
    // The row shows the filter mark in its column.
    let text = h.text();
    let row = text
        .lines()
        .find(|l| l.contains("Secondary by ID"))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(row.contains("# Secondary by ID"), "{row}");

    let f = h.st().report_formats[&20].clone();
    assert_eq!(f.name, "Secondary by ID");
    assert!(f.items.iter().any(|p| p.item == Item::CategoryName));
    assert_eq!(
        h.st().report_formats[&9].name,
        "Directory by ID",
        "the original stays"
    );
    let text = render(h.st(), &f, &Input::All, today());
    assert!(text.contains("Grand Total: 30"), "{text}");
    assert!(
        text.contains("Secondary") && !text.contains("Power"),
        "{text}"
    );

    // Utilities → Print setup: the rules, then the clocks, to files.
    home(&mut h);
    h.keys(&["5", "3"]);
    assert_eq!(h.app.top_title(), "Print setup", "{}", h.text());
    let rules = dir.join("rules.txt");
    h.keys(&["F9", "Ctrl-U"]);
    h.typed(rules.to_str().unwrap());
    h.key("Enter");
    let clocks = dir.join("clocks.txt");
    h.keys(&["Space", "F9", "Ctrl-U"]);
    h.typed(clocks.to_str().unwrap());
    h.key("Enter");
    let text = std::fs::read_to_string(&rules).expect("rules printed");
    assert!(
        text.contains("[[policy]]") && text.contains("[policy_grid]"),
        "{text}"
    );
    let text = std::fs::read_to_string(&clocks).expect("clocks printed");
    assert!(
        text.contains("code = \"AB\"") && text.contains("\"A1\""),
        "{text}"
    );
    home(&mut h);
    let _ = std::fs::remove_dir_all(&dir);
}
