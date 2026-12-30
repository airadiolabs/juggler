//! Milestone 5b exit, scripted: one person enters chart positions and a research score on the
//! card, moves a song to another category through a custom field order, and prints the Playlist
//! and the Category Change Report, using the keyboard alone.

use juggler_core::clock::ClockPos;
use juggler_core::directory::standard;
use juggler_core::library::Song;
use juggler_core::log::{Entry, GeneratedHour, Placed};
use juggler_core::policy::Category;
use juggler_core::{CatCode, ClockCode, Date, DateHour, Runtime, SongId, StationState};
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 12).unwrap()
}

fn id(n: u32) -> SongId {
    SongId::new(&n.to_string()).unwrap()
}

/// Power (A) and Secondary (B); songs 1–3 in A since October 1; song 1 played twice since.
fn station() -> StationState {
    let mut st = StationState::default();
    st.info.call_letters = "WCHT".into();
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
    for n in 1..=3 {
        let mut s = Song::new(
            id(n),
            &format!("Hit {n}"),
            &format!("Singer {n}"),
            cat('A'),
            1,
            Runtime(200),
        );
        s.date_added = Date::from_ymd(2026, 10, 1);
        s.entered = s.date_added;
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    }
    for d in [5, 8] {
        let mut gh = GeneratedHour::plain(ClockCode::parse("AA").unwrap(), &[]);
        gh.entries.push(Entry {
            pos: ClockPos::Music {
                cat: cat('A'),
                level: Some(1),
            },
            rules: Default::default(),
            song: Some((id(1), Placed::Automatic)),
            dropped: None,
        });
        st.log
            .insert(DateHour::new(Date::from_ymd(2026, 10, d).unwrap(), 9), gh);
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

fn card(h: &mut Harness, n: &str) {
    h.keys(&["1", "2"]);
    h.typed(n);
    h.keys(&["F2", "Enter"]);
    assert!(h.app.top_title().starts_with("Song card"), "{}", h.text());
}

#[test]
fn chart_research_and_history_by_keyboard_alone() {
    let mut h = Harness::new(station(), today());
    h.render_each = Some((100, 30));

    // Chart positions: song 2 is number 1 this week, song 1 number 2 (last week 1).
    card(&mut h, "2");
    h.key("Alt-C");
    assert!(
        h.app.top_title().starts_with("Chart information"),
        "{}",
        h.text()
    );
    h.typed("1");
    h.key("F2");
    home(&mut h);
    card(&mut h, "1");
    h.key("Alt-C");
    h.typed("2");
    h.key("Tab");
    h.typed("1");
    h.key("F2");
    assert_eq!(h.st().library[&id(1)].chart.this_week, Some(2));
    assert_eq!(h.st().library[&id(1)].chart.last_week, Some(1));

    // A research score: row 2, column 1, 71.3 kept as 71.5.
    h.key("Alt-R");
    assert!(h.app.top_title().starts_with("Research"), "{}", h.text());
    for _ in 0..6 {
        h.key("Tab");
    }
    h.typed("71.3");
    h.key("F2");
    assert_eq!(h.st().library[&id(1)].research.rows[1].scores[0], Some(143));
    home(&mut h);

    // A field order of title then category, used for this session.
    h.keys(&["1", "9", "2", "Insert"]);
    h.typed("Moves");
    h.key("Enter");
    assert!(h.app.top_title().starts_with("Field order"), "{}", h.text());
    h.keys(&["Down", "Insert", "Down", "Down", "Down", "Insert", "F2"]);
    assert!(
        h.st().settings["field_order_1"].ends_with("|title,category"),
        "{:?}",
        h.st().settings
    );
    h.key("Enter");
    assert!(
        h.text().contains("until the program closes"),
        "{}",
        h.text()
    );
    home(&mut h);

    // On the card, Tab goes title → category → title: song 1 moves to B.
    card(&mut h, "1");
    h.keys(&["Tab", "Tab", "Tab", "Ctrl-U"]);
    h.typed("B");
    h.key("F2");
    let s = &h.st().library[&id(1)];
    assert_eq!(s.category, CatCode::new('B').unwrap(), "{}", h.text());
    assert_eq!(s.entered, Some(today()));
    assert_eq!(s.history.len(), 1);
    assert_eq!(s.history[0].plays, 2);
    assert!(h.st().verify().is_empty(), "{:?}", h.st().verify());
    home(&mut h);

    // Reports: the Category Change Report (row 15) and the Playlist (row 16), all songs.
    h.key("8");
    for _ in 0..14 {
        h.key("Down");
    }
    h.typed("*");
    h.key("Down");
    h.typed("*");
    h.keys(&["F9", "Enter"]);
    let shown = h.text();
    assert!(shown.contains("C a t e g o r y   C h a n g e"), "{shown}");
    // Scroll to the end: the Playlist lists song 2 first.
    h.key("Ctrl-End");
    let shown = h.text();
    let at = shown.rfind("Playlist").expect(&shown);
    let playlist = &shown[at..];
    let first = playlist.find("Hit 2").expect("song 2 on the playlist");
    let second = playlist.find("Hit 1").expect("song 1 on the playlist");
    assert!(first < second, "{playlist}");
    assert!(!playlist.contains("Hit 3"), "{playlist}");
    home(&mut h);
}
