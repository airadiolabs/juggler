//! Milestone 5b fixtures (SPEC section 29): chart information, research and category history.

use juggler_core::browse::{Request, run};
use juggler_core::directory::{Input, render, standard};
use juggler_core::library::{Song, parse_score, score_text};
use juggler_core::log::{Entry, GeneratedHour, Placed};
use juggler_core::policy::Category;
use juggler_core::report::track_moves;
use juggler_core::*;

fn cat(c: char) -> CatCode {
    CatCode::new(c).unwrap()
}

fn id(n: u32) -> SongId {
    SongId::new(&n.to_string()).unwrap()
}

fn day(n: u32) -> Date {
    Date::from_ymd(2026, 10, n).unwrap()
}

fn station() -> StationState {
    let mut st = StationState::default();
    st.info.call_letters = "WXYZ".into();
    for c in ['A', 'B'] {
        st.policy.categories.insert(
            cat(c),
            Category {
                code: cat(c),
                name: c.into(),
                display_order: 0,
                pass: Some(1),
            },
        );
    }
    for n in 1..=3 {
        let mut s = Song::new(
            id(n),
            &format!("Song {n}"),
            &format!("Artist {n}"),
            cat('A'),
            1,
            Runtime(200),
        );
        s.date_added = Some(day(1));
        st.apply(&track_moves(
            &st,
            ChangeSet::one(Change::PutSong(Box::new(s))),
            day(1),
        ));
    }
    st
}

/// Song `n` played once in hour `h` of `d`.
fn play(st: &mut StationState, d: Date, h: u8, n: u32) {
    let mut gh = GeneratedHour::plain(ClockCode::parse("AA").unwrap(), &[]);
    gh.entries.push(Entry {
        pos: juggler_core::clock::ClockPos::Music {
            cat: cat('A'),
            level: Some(1),
        },
        rules: Default::default(),
        song: Some((id(n), Placed::Automatic)),
        dropped: None,
    });
    st.log.insert(DateHour::new(d, h), gh);
}

fn moved(st: &mut StationState, n: u32, to: char, today: Date) {
    let mut s = st.library[&id(n)].clone();
    s.category = cat(to);
    // A producer that knows nothing of history: track_moves keeps it.
    s.history.clear();
    s.entered = None;
    let cs = track_moves(st, ChangeSet::one(Change::PutSong(Box::new(s))), today);
    st.apply(&cs);
}

#[test]
fn chart_fields() {
    let mut st = station();
    let mut s = st.library[&id(1)].clone();
    s.chart.set(0, "7").unwrap();
    s.chart.set(6, "1968").unwrap();
    s.chart.set(8, "Add").unwrap();
    assert!(s.chart.set(5, "13").is_err(), "peak month 1–12");
    assert!(
        s.chart.set(9, "Heavyweight").is_err(),
        "rotation 6 characters"
    );
    let back = juggler_core::library::Chart::parse(&s.chart.encode()).unwrap();
    assert_eq!(back, s.chart);
    st.library.insert(s.id, s);
    let req = Request::parse("this_week=|<11\n").unwrap();
    assert_eq!(run(&st, &req, None).unwrap(), vec![id(1)]);
}

#[test]
fn research_scores() {
    assert_eq!(parse_score("89.3").map(score_text).as_deref(), Some("89.5"));
    assert_eq!(parse_score("7478").map(score_text).as_deref(), Some("100"));
    assert_eq!(parse_score("0.2").map(score_text).as_deref(), Some("0.5"));
    let mut st = station();
    for (n, score) in [(1, "75"), (2, "70"), (3, "65.5")] {
        let mut s = st.library[&id(n)].clone();
        s.research.rows[1].scores[0] = parse_score(score);
        st.library.insert(s.id, s);
    }
    let req = Request::parse("research21=|>70\n").unwrap();
    assert_eq!(run(&st, &req, None).unwrap(), vec![id(1)]);
}

#[test]
fn category_history() {
    let mut st = station();
    for (d, h) in [(2, 9), (3, 9), (4, 9)] {
        play(&mut st, day(d), h, 1);
    }
    moved(&mut st, 1, 'B', day(5));
    let s = &st.library[&id(1)];
    assert_eq!(s.entered, Some(day(5)));
    assert_eq!(s.history.len(), 1);
    let a = s.history[0];
    assert_eq!(
        (a.cat, a.level, a.entered, a.plays),
        (cat('A'), 1, Some(day(1)), 3)
    );
    // Saving without a move keeps the history; five more moves keep the latest four.
    let mut same = st.library[&id(1)].clone();
    same.title = "Song one".into();
    same.history.clear();
    st.apply(&track_moves(
        &st,
        ChangeSet::one(Change::PutSong(Box::new(same))),
        day(6),
    ));
    assert_eq!(st.library[&id(1)].history.len(), 1);
    for (k, to) in ['A', 'B', 'A', 'B'].into_iter().enumerate() {
        moved(&mut st, 1, to, day(7 + k as u32));
    }
    let h = &st.library[&id(1)].history;
    assert_eq!(h.len(), 4);
    assert_eq!(h[0].entered, Some(day(9)));
    assert_eq!(h[3].entered, Some(day(5)), "the oldest assignment is gone");
}

#[test]
fn category_change_report() {
    let mut st = station();
    for (d, h) in [(2, 9), (3, 9), (4, 9)] {
        play(&mut st, day(d), h, 1);
    }
    moved(&mut st, 1, 'B', day(5));
    let f = standard()
        .into_iter()
        .find(|f| f.name == "Category Change Report")
        .unwrap();
    let text = render(&st, &f, &Input::List(vec![id(1)]), day(5));
    let lines: Vec<&str> = text.lines().collect();
    let i = lines.iter().position(|l| l.starts_with("B1")).expect(&text);
    assert!(lines[i].contains("2026-10-05"), "{text}");
    assert!(
        lines[i + 1].contains("A1")
            && lines[i + 1].contains("2026-10-01")
            && lines[i + 1].trim_end().ends_with('3'),
        "{text}"
    );
}

#[test]
fn playlist() {
    let mut st = station();
    for (n, tw) in [(1, "2"), (2, "1"), (3, "")] {
        let mut s = st.library[&id(n)].clone();
        s.chart.set(0, tw).unwrap();
        st.library.insert(s.id, s);
    }
    let f = standard()
        .into_iter()
        .find(|f| f.name == "Playlist")
        .unwrap();
    let text = render(&st, &f, &Input::All, day(5));
    // Variables keep their width, so the call letters fill seven columns.
    let first = text.lines().next().unwrap();
    assert!(
        first.contains("WXYZ") && first.contains("Playlist"),
        "{text}"
    );
    let one = text.find("Song 2").expect(&text);
    let two = text.find("Song 1").expect(&text);
    assert!(one < two, "{text}");
    assert!(!text.contains("Song 3"), "{text}");
    assert!(text.contains("Grand Total: 2"));
    for f in standard() {
        assert_eq!(
            juggler_core::directory::ReportFormat::parse(&f.encode()).unwrap(),
            f
        );
    }
}
