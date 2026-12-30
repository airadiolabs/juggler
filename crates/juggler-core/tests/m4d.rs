//! Milestone 4d fixtures (SPEC section 27): reports about the library.

use juggler_core::directory::{Input, Item, Placed, ReportFormat, render, standard};
use juggler_core::library::{Alternate, FutureMove, Song};
use juggler_core::policy::Category;
use juggler_core::*;

fn cat(c: char) -> CatCode {
    CatCode::new(c).unwrap()
}

fn id(n: u32) -> SongId {
    SongId::new(&n.to_string()).unwrap()
}

fn today() -> Date {
    Date::from_ymd(2026, 10, 5).unwrap()
}

fn song(n: u32, title: &str, artist: &str, c: char, level: u8) -> Song {
    Song::new(id(n), title, artist, cat(c), level, Runtime(200))
}

/// Category A, levels 1–3, and category B.
fn station() -> StationState {
    let mut st = StationState::default();
    st.info.call_letters = "WXYZ".into();
    for c in ['A', 'B'] {
        st.policy.categories.insert(
            cat(c),
            Category {
                code: cat(c),
                name: format!("Cat {c}"),
                display_order: 0,
                pass: Some(1),
            },
        );
    }
    let mut songs = vec![
        song(1, "Zebra", "Mona", 'A', 1),
        song(2, "Apple", "Mona", 'A', 1),
        song(3, "Kite", "Abel", 'A', 2),
        song(4, "Lamp", "Ziggy", 'A', 3),
        song(5, "Bell", "Carl", 'B', 1),
        song(6, "Duet", "Abel", 'B', 1),
    ];
    songs[5].artist2 = Some("Mona".into());
    songs[4].sound_codes = "XY".into();
    songs[0].sound_codes = "X".into();
    for s in songs {
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    }
    st
}

fn named(name: &str) -> ReportFormat {
    standard().into_iter().find(|f| f.name == name).unwrap()
}

fn body(text: &str) -> Vec<&str> {
    text.lines().collect()
}

#[test]
fn sort_and_totals() {
    let st = station();
    let f = named("Directory by Category");
    let text = render(&st, &f, &Input::Category(cat('A')), today());
    assert_eq!(
        text.matches('\u{c}').count(),
        2,
        "three levels, three pages:\n{text}"
    );
    let pos = |s: &str| text.find(s).unwrap_or_else(|| panic!("{s} in\n{text}"));
    // Level 1: Mona's Apple before Mona's Zebra; then level 2, then 3.
    assert!(pos("Apple") < pos("Zebra") && pos("Zebra") < pos("Kite") && pos("Kite") < pos("Lamp"));
    assert_eq!(text.matches("Sub Total: 2").count(), 1);
    assert_eq!(text.matches("Sub Total: 1").count(), 2);
    assert!(text.trim_end().ends_with("Grand Total: 4"), "{text}");
}

#[test]
fn grouping_puts_a_duet_under_both() {
    let st = station();
    let text = render(
        &st,
        &named("Directory by Artists (Brief)"),
        &Input::All,
        today(),
    );
    assert_eq!(text.matches("Duet").count(), 2, "{text}");
    let names: Vec<&str> = body(&text)
        .into_iter()
        .filter(|l| l.starts_with("Mona") || l.starts_with("Abel/") || l.starts_with("Abel "))
        .collect();
    // Mona alone, Mona/Abel: two artist heads; Abel, Abel/Mona: two more; each once.
    assert_eq!(
        text.lines().filter(|l| l.trim_end() == "Mona").count(),
        1,
        "{text}"
    );
    assert_eq!(
        text.lines().filter(|l| l.trim_end() == "Mona/Abel").count(),
        1,
        "{text}"
    );
    assert_eq!(
        text.lines().filter(|l| l.trim_end() == "Abel/Mona").count(),
        1,
        "{text}"
    );
    assert!(!names.is_empty());
    assert!(text.contains("Grand Total: 7"), "{text}");
}

#[test]
fn suppress_and_split_codes() {
    let st = station();
    let text = render(&st, &named("Directory by Sound Code"), &Input::All, today());
    assert_eq!(text.matches("Bell").count(), 2, "{text}");
    assert_eq!(text.matches("Zebra").count(), 1, "{text}");
    assert!(!text.contains("Kite"), "{text}");
    assert!(text.contains("Grand Total: 3"), "{text}");
}

#[test]
fn empty_lines_are_left_out() {
    let mut st = station();
    st.library.get_mut(&id(1)).unwrap().future_moves = vec![FutureMove {
        date: Some(today().add_days(10)),
        plays: None,
        since: today(),
        cat: cat('B'),
        level: 1,
        packet: None,
    }];
    let mut f = ReportFormat::blank("Moves");
    let p = |item, line, col, len, sort| Placed {
        item,
        line,
        col,
        len,
        sort,
    };
    f.items = vec![
        p(Item::Id, 1, 1, 7, Some(1)),
        p(Item::Title, 1, 10, 20, None),
        p(Item::Move1Date, 2, 10, 10, None),
        p(Item::Move1Clp, 2, 22, 7, None),
    ];
    let text = render(&st, &f, &Input::All, today());
    let lines: Vec<&str> = body(&text);
    // Six songs, one with a second line, and the total.
    assert_eq!(lines.len(), 8, "{text}");
    assert!(text.contains("2026-10-15  B1"), "{text}");
}

#[test]
fn inputs() {
    let mut st = station();
    st.daypart_grids.insert(
        1,
        juggler_core::daypart::DaypartGrid {
            id: 1,
            name: "Grid".into(),
            restricted: [[false; 24]; 7],
        },
    );
    let cs = juggler_core::report::set_alternate(
        &st,
        id(5),
        Some(Alternate {
            cat: cat('A'),
            level: 1,
            grid: 1,
        }),
        today(),
    )
    .unwrap();
    st.apply(&cs);
    let mut f = named("Directory by ID");
    let text = render(&st, &f, &Input::Category(cat('A')), today());
    assert!(
        text.contains("Bell") && text.contains("Grand Total: 5"),
        "{text}"
    );
    f.levels.insert(LevelKey::new(cat('A'), 2));
    f.levels.insert(LevelKey::new(cat('B'), 1));
    let text = render(&st, &f, &Input::Selected, today());
    assert!(text.contains("Kite") && text.contains("Duet") && text.contains("Grand Total: 3"));
    let text = render(&st, &f, &Input::List(vec![id(4), id(2)]), today());
    assert!(text.contains("Lamp") && text.contains("Apple") && text.contains("Grand Total: 2"));
    // A filter narrows the input; a category input overrides the filter's category.
    f.filter = juggler_core::browse::Request::parse("title=|K\ncat=|B\n").unwrap();
    let text = render(&st, &f, &Input::Category(cat('A')), today());
    assert!(
        text.contains("Kite") && text.contains("Grand Total: 1"),
        "{text}"
    );
}

#[test]
fn header_variables() {
    let st = station();
    let mut f = ReportFormat::blank("H");
    f.header[0] = "@M/@D/@Y @KKK page @PP".into();
    f.items = vec![Placed {
        item: Item::Id,
        line: 1,
        col: 1,
        len: 7,
        sort: Some(1),
    }];
    let text = render(&st, &f, &Input::All, today());
    assert_eq!(text.lines().next(), Some("10/05/26 WXY page  1"), "{text}");
}

#[test]
fn text_form_round_trips() {
    for f in standard() {
        f.check().unwrap_or_else(|e| panic!("{}: {e}", f.name));
        assert_eq!(ReportFormat::parse(&f.encode()).unwrap(), f, "{}", f.name);
    }
    assert_eq!(standard().len(), 16);
}
