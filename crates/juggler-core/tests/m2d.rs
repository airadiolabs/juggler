//! Milestone 2d fixtures (SPEC section 17): browse, the conditional changer and the analyses.

use juggler_core::browse::{self, Item, Request};
use juggler_core::changer::{self, Op};
use juggler_core::library::Song;
use juggler_core::policy::Category;
use juggler_core::*;

fn cat(c: char) -> CatCode {
    CatCode::new(c).unwrap()
}

fn id(n: u32) -> SongId {
    SongId::new(&n.to_string()).unwrap()
}

fn rt(s: &str) -> Runtime {
    Runtime::parse(s).unwrap()
}

fn today() -> Date {
    Date::from_ymd(2026, 10, 5).unwrap()
}

/// A station with categories A and B and the given songs, each on its level's stack.
fn station(songs: Vec<Song>) -> StationState {
    let mut st = StationState::default();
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
    for s in songs {
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    }
    st
}

fn song(n: u32, c: char, runtime: &str) -> Song {
    Song::new(
        id(n),
        &format!("Title {n}"),
        &format!("Artist {n}"),
        cat(c),
        1,
        rt(runtime),
    )
}

fn req(rows: &[(Item, &str, Option<u8>)]) -> Request {
    Request {
        rows: rows
            .iter()
            .map(|(i, m, s)| (*i, m.to_string(), *s))
            .collect(),
        descending: false,
    }
}

fn run(st: &StationState, r: &Request) -> Vec<u32> {
    browse::run(st, r, None)
        .unwrap()
        .iter()
        .map(|i| i.as_str().parse().unwrap())
        .collect()
}

// ---------------------------------------------------------------- browse

#[test]
fn browse_example_mood_range_and_short_runtime_sorted() {
    // Mood 2–4 and runtime under 3:30, sorted by mood then runtime.
    let mut songs = Vec::new();
    for (n, mood, r) in [
        (1, Some(3), "3:10"),
        (2, Some(2), "3:20"),
        (3, Some(4), "2:50"),
        (4, Some(5), "3:00"),
        (5, Some(3), "2:40"),
        (6, None, "3:00"),
        (7, Some(2), "3:30"),
        (8, Some(1), "2:00"),
    ] {
        let mut s = song(n, 'A', r);
        s.mood = mood;
        songs.push(s);
    }
    let st = station(songs);
    let r = req(&[
        (Item::Mood, "2~4", Some(1)),
        (Item::Runtime, "<3:30", Some(2)),
    ]);
    assert_eq!(run(&st, &r), vec![2, 5, 1, 3]);
    let mut d = r.clone();
    d.descending = true;
    assert_eq!(run(&st, &d), vec![3, 1, 5, 2]);
}

#[test]
fn browse_operators() {
    let mut songs = Vec::new();
    for (n, codes, grid, level, r) in [
        (1, "AC", None, 1, "3:00"),
        (2, "B", Some(4), 2, "4:00"),
        (3, "BAX", None, 3, "4:01"),
        (4, "A", Some(2), 1, "2:59"),
        (5, "", None, 2, "3:30"),
    ] {
        let mut s = song(n, 'A', r);
        s.sound_codes = codes.into();
        s.daypart_grid = grid;
        s.level = level;
        songs.push(s);
    }
    let st = station(songs);
    assert_eq!(
        run(&st, &req(&[(Item::Runtime, "3:00~4:00", None)])),
        vec![1, 2, 5]
    );
    assert_eq!(
        run(&st, &req(&[(Item::SoundCodes, "A;B", None)])),
        vec![1, 2, 3, 4]
    );
    assert_eq!(run(&st, &req(&[(Item::SoundCodes, "A+B", None)])), vec![3]);
    assert_eq!(
        run(&st, &req(&[(Item::SoundCodes, "*", None)])),
        vec![1, 2, 3, 4]
    );
    assert_eq!(run(&st, &req(&[(Item::SoundCodes, "\\*", None)])), vec![5]);
    assert_eq!(
        run(&st, &req(&[(Item::SoundCodes, "\\A", None)])),
        vec![2, 5]
    );
    assert_eq!(
        run(&st, &req(&[(Item::DaypartGrid, "\\*", None)])),
        vec![1, 3, 5]
    );
    assert_eq!(
        run(&st, &req(&[(Item::Level, "^2", None)])),
        vec![1, 2, 4, 5]
    );
    assert_eq!(run(&st, &req(&[(Item::Runtime, ">4:00", None)])), vec![3]);
    // A comparison never matches an empty field.
    assert_eq!(
        run(&st, &req(&[(Item::DaypartGrid, "<9", None)])),
        vec![2, 4]
    );
}

#[test]
fn browse_text_fields_category_and_errors() {
    let mut a = song(1, 'A', "3:00");
    a.title = "Love Hangover".into();
    a.artist1 = "Phil Collins".into();
    let mut b = song(2, 'B', "3:00");
    b.title = "Crimson and Clover".into();
    b.artist2 = Some("Phil Collins".into());
    b.level = 2;
    let mut c = song(3, 'B', "3:00");
    c.title = "Love's Theme".into();
    let st = station(vec![a, b, c]);
    assert_eq!(run(&st, &req(&[(Item::Title, "Love *", None)])), vec![1]);
    assert_eq!(
        run(&st, &req(&[(Item::Title, "*love*", None)])),
        vec![1, 2, 3]
    );
    assert_eq!(run(&st, &req(&[(Item::Artist, "P C", None)])), vec![1, 2]);
    assert_eq!(run(&st, &req(&[(Item::Artist1, "P C", None)])), vec![1]);
    assert_eq!(run(&st, &req(&[(Item::Category, "B2", None)])), vec![2]);
    assert_eq!(run(&st, &req(&[(Item::Category, "B", None)])), vec![2, 3]);
    assert_eq!(
        run(&st, &req(&[(Item::Category, "A;B2", None)])),
        vec![1, 2]
    );
    // Sorting on title, then the fallback on ID.
    assert_eq!(run(&st, &req(&[(Item::Title, "", Some(1))])), vec![2, 1, 3]);
    assert!(browse::run(&st, &req(&[(Item::Runtime, "~", None)]), None).is_err());
    assert!(browse::run(&st, &req(&[(Item::Mood, "x", None)]), None).is_err());
}

#[test]
fn rebrowse_runs_over_the_list_only() {
    let songs = (1..=6).map(|n| song(n, 'A', "3:00")).collect();
    let st = station(songs);
    let within = [id(5), id(2), id(9)];
    let got = browse::run(&st, &req(&[(Item::Runtime, "*", None)]), Some(&within)).unwrap();
    // The list's order is kept when nothing sorts; a song not in the library drops out.
    assert_eq!(got, vec![id(5), id(2)]);
}

#[test]
fn request_text_round_trips() {
    let r = Request {
        rows: vec![
            (Item::Mood, "2~4".into(), Some(1)),
            (Item::Title, "".into(), Some(2)),
            (Item::SoundCodes, "A;b+C".into(), None),
        ],
        descending: true,
    };
    let t = r.encode();
    assert_eq!(Request::parse(&t).unwrap(), r);
}

// ---------------------------------------------------------------- conditional changer

#[test]
fn add_a_sound_code_to_long_songs() {
    // Add L to every song longer than five minutes.
    let mut songs = Vec::new();
    for (n, codes, r) in [
        (1, "AB", "5:12"),
        (2, "ABCDE", "5:30"),
        (3, "L", "6:00"),
        (4, "AB", "4:59"),
    ] {
        let mut s = song(n, 'A', r);
        s.sound_codes = codes.into();
        songs.push(s);
    }
    let mut st = station(songs);
    let list = browse::run(&st, &req(&[(Item::Runtime, ">5:00", None)]), None).unwrap();
    assert_eq!(list, vec![id(1), id(2), id(3)]);
    let op = Op::Add(vec![(Item::SoundCodes, "L".into())]);
    let (cs, n) = changer::change(&st, &list, &op, today()).unwrap();
    assert_eq!(n, 2);
    st.apply(&cs);
    assert_eq!(st.library[&id(1)].sound_codes, "ABL");
    assert_eq!(st.library[&id(2)].sound_codes, "ABCDL");
    assert_eq!(st.library[&id(3)].sound_codes, "L");
    assert_eq!(st.library[&id(4)].sound_codes, "AB");
    assert_eq!(st.library[&id(1)].last_edited, Some(today()));
    assert_eq!(st.library[&id(3)].last_edited, None);
}

#[test]
fn delete_and_replace() {
    let mut songs = Vec::new();
    for (n, mood, ending, codes) in [(1, 1, "F", "AB"), (2, 2, "C", "")] {
        let mut s = song(n, 'A', "3:00");
        s.mood = Some(mood);
        s.ending = Some(ending.into());
        s.sound_codes = codes.into();
        songs.push(s);
    }
    let mut st = station(songs);
    let all = [id(1), id(2)];
    let (cs, n) = changer::change(
        &st,
        &all,
        &Op::Delete {
            fields: vec![(Item::Mood, "1".into())],
            history: false,
        },
        today(),
    )
    .unwrap();
    assert_eq!(n, 1);
    st.apply(&cs);
    assert_eq!(st.library[&id(1)].mood, None);
    assert_eq!(st.library[&id(2)].mood, Some(2));
    let (cs, _) = changer::change(
        &st,
        &all,
        &Op::Replace(vec![
            (Item::Ending, "F".into(), "FA".into()),
            (Item::SoundCodes, "*".into(), "X".into()),
        ]),
        today(),
    )
    .unwrap();
    st.apply(&cs);
    assert_eq!(st.library[&id(1)].ending.as_deref(), Some("FA"));
    assert_eq!(st.library[&id(2)].ending.as_deref(), Some("C"));
    assert_eq!(st.library[&id(1)].sound_codes, "X");
    // `*` on an empty field matches nothing.
    assert_eq!(st.library[&id(2)].sound_codes, "");
    // Delete `*` clears the field.
    let (cs, _) = changer::change(
        &st,
        &all,
        &Op::Delete {
            fields: vec![(Item::Ending, "*".into())],
            history: false,
        },
        today(),
    )
    .unwrap();
    st.apply(&cs);
    assert!(st.library.values().all(|s| s.ending.is_none()));
}

#[test]
fn changer_refusals() {
    let st = station(vec![song(1, 'A', "3:00")]);
    let all = [id(1)];
    for op in [
        Op::Add(vec![(Item::Title, "X".into())]),
        Op::Add(vec![(Item::Artist1, "X".into())]),
        Op::Delete {
            fields: vec![(Item::Category, "*".into())],
            history: false,
        },
        Op::Add(vec![(Item::Mood, "7".into())]),
        Op::Add(vec![(Item::Category, "Z".into())]),
        Op::Add(vec![(Item::Artist2, "Nobody At All".into())]),
        Op::Replace(vec![(Item::Mood, "1".into(), "".into())]),
    ] {
        assert!(changer::change(&st, &all, &op, today()).is_err(), "{op:?}");
    }
}

#[test]
fn changing_category_moves_the_song_and_artist2_must_exist() {
    let mut b = song(2, 'B', "3:00");
    b.artist1 = "Chic".into();
    let mut st = station(vec![song(1, 'A', "3:00"), b]);
    let (cs, _) = changer::change(
        &st,
        &[id(1)],
        &Op::Add(vec![
            (Item::Category, "B".into()),
            (Item::Artist2, "chic".into()),
        ]),
        today(),
    )
    .unwrap();
    st.apply(&cs);
    assert_eq!(st.library[&id(1)].category, cat('B'));
    assert_eq!(st.library[&id(1)].artist2.as_deref(), Some("Chic"));
    assert!(st.stacks[&LevelKey::new(cat('A'), 1)].is_empty());
    assert_eq!(st.stacks[&LevelKey::new(cat('B'), 1)], vec![id(2), id(1)]);
}

#[test]
fn delete_play_history_unschedules_everywhere() {
    use juggler_core::clock::ClockPos;
    use juggler_core::log::{GeneratedHour, Placed};
    let mut st = station(vec![song(1, 'A', "3:00"), song(2, 'A', "3:00")]);
    let pos = ClockPos::Music {
        cat: cat('A'),
        level: Some(1),
    };
    for d in [-3, 0, 2] {
        let mut h = GeneratedHour::plain(ClockCode::parse("AA").unwrap(), &[pos, pos]);
        h.entries[0].song = Some((id(1), Placed::Automatic));
        h.entries[1].song = Some((id(2), Placed::Automatic));
        st.log.insert(DateHour::new(today().add_days(d), 9), h);
    }
    let (cs, _) = changer::change(
        &st,
        &[id(1)],
        &Op::Delete {
            fields: vec![],
            history: true,
        },
        today(),
    )
    .unwrap();
    st.apply(&cs);
    for h in st.log.values() {
        assert_eq!(h.entries[0].song, None);
        assert!(h.entries[1].song.is_some());
    }
}

// ---------------------------------------------------------------- analyses

mod analyses {
    use super::*;
    use juggler_core::analysis::{self, Range, Rank, Span, Stat, Turnover};
    use juggler_core::clock::{Clock, ClockPos, parse_position};
    use juggler_core::daypart::DaypartGrid;
    use juggler_core::log::{GeneratedHour, Placed};
    use juggler_core::policy::{PropKind, Proportion};

    fn monday() -> Date {
        today() // 2026-10-05 is a Monday
    }

    fn day_range(d: Date) -> Range {
        Range {
            from: DateHour::new(d, 0),
            to: DateHour::new(d, 23),
            span: Span::Wrap,
        }
    }

    /// Clock AA (A1 A1 B #1) everywhere.
    fn with_clock(st: &mut StationState) {
        let code = ClockCode::parse("AA").unwrap();
        let (positions, rules) = ["A1", "A1", "B", "#1"]
            .iter()
            .map(|p| parse_position(p).unwrap())
            .unzip();
        st.clocks.insert(
            code,
            Clock {
                code,
                name: "c".into(),
                positions,
                rules,
                artists: vec![],
                policy: None,
                floating: Default::default(),
                edited: None,
            },
        );
        for d in Weekday::ALL {
            for h in 0..24 {
                st.assignment.cells.insert((d, h), code);
            }
        }
    }

    #[test]
    fn effective_songs_and_turnover_arithmetic() {
        // 94 songs, 7 in 2 packets, 9.8% dayparted.
        let t = Turnover {
            key: LevelKey::new(cat('G'), 1),
            recycled: false,
            songs: 94,
            in_packets: 7,
            packets: 2,
            dayparted: 0.098,
            requests: 0.0,
            hours: 24,
        };
        assert_eq!(t.positions(), 89);
        assert_eq!(format!("{:.1}", t.effective()), "80.3");
        assert_eq!(t.turnover_minutes(), None);
        // 48 effective songs at 2 requests an hour: one day.
        let t = Turnover {
            songs: 48,
            in_packets: 0,
            packets: 0,
            dayparted: 0.0,
            requests: 48.0,
            hours: 24,
            ..t
        };
        assert_eq!(t.per_hour(), 2.0);
        assert_eq!(t.per_day(), 48.0);
        assert_eq!(t.turnover_minutes(), Some(24 * 60));
    }

    #[test]
    fn percent_dayparted_and_requests_from_the_clocks() {
        // Two songs over one day, one restricted for 12 hours: 25%.
        let mut b = song(2, 'A', "3:00");
        b.daypart_grid = Some(1);
        let mut st = station(vec![song(1, 'A', "3:00"), b, song(3, 'B', "3:00")]);
        let mut restricted = [[false; 24]; 7];
        for d in restricted.iter_mut() {
            for h in d.iter_mut().take(12) {
                *h = true;
            }
        }
        st.daypart_grids.insert(
            1,
            DaypartGrid {
                id: 1,
                name: "No mornings".into(),
                restricted,
            },
        );
        with_clock(&mut st);
        let rows = analysis::projected(&st, &day_range(monday()));
        let a = rows
            .iter()
            .find(|t| t.key == LevelKey::new(cat('A'), 1))
            .unwrap();
        assert_eq!(a.songs, 2);
        assert!((a.dayparted - 0.25).abs() < 1e-9, "{}", a.dayparted);
        assert_eq!(a.requests, 48.0);
        assert_eq!(a.per_hour(), 2.0);
        // 1.5 effective songs at 2 an hour: 45 minutes.
        assert_eq!(a.turnover_minutes(), Some(45));
        // B has no proportions: its blank-level positions all go to level 1 (Q-06).
        let b1 = rows
            .iter()
            .find(|t| t.key == LevelKey::new(cat('B'), 1))
            .unwrap();
        assert_eq!(b1.requests, 24.0);
        let ex = analysis::exposure(&st, &day_range(monday()));
        assert!((ex[&LevelKey::new(cat('A'), 1)] - 2.0 / 3.0).abs() < 1e-9);
        assert!((ex[&LevelKey::new(cat('B'), 1)] - 1.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn blank_levels_split_by_proportions_and_recycled_hours_drop_out() {
        let mut b2 = song(4, 'B', "3:00");
        b2.level = 2;
        let mut st = station(vec![song(1, 'A', "3:00"), song(3, 'B', "3:00"), b2]);
        with_clock(&mut st);
        st.policy.set_mut(1).proportions.insert(
            cat('B'),
            Proportion {
                kind: PropKind::Percent,
                levels: [50, 50, 0],
            },
        );
        st.recycle.on = true;
        st.recycle.cats.insert(cat('A'));
        st.recycle.into = (0, 5);
        let rows = analysis::projected(&st, &day_range(monday()));
        let get = |c, l| {
            rows.iter()
                .find(|t| t.key == LevelKey::new(cat(c), l))
                .unwrap()
        };
        assert_eq!(get('B', 1).requests, 12.0);
        assert_eq!(get('B', 2).requests, 12.0);
        assert_eq!(get('A', 1).requests, 36.0);
        assert!(get('A', 1).recycled);
        assert!(!get('B', 1).recycled);
    }

    #[test]
    fn block_ranges_take_the_hours_on_each_date() {
        let r = Range {
            from: DateHour::new(monday(), 10),
            to: DateHour::new(monday().add_days(2), 14),
            span: Span::Block,
        };
        let hours = r.hours();
        assert_eq!(hours.len(), 15);
        assert_eq!(hours[5], DateHour::new(monday().add_days(1), 10));
        let w = Range {
            span: Span::Wrap,
            ..r
        };
        assert_eq!(w.hours().len(), 14 + 24 + 15);
    }

    #[test]
    fn weighted_percentages_follow_exposure() {
        let mut songs = Vec::new();
        for n in 1..=10 {
            let mut s = song(n, 'A', "3:00");
            s.energy = (n <= 5).then_some(1);
            songs.push(s);
        }
        for n in 11..=20 {
            let mut s = song(n, 'B', "3:00");
            s.energy = Some(1);
            songs.push(s);
        }
        let st = station(songs);
        let ex = [(LevelKey::new(cat('A'), 1), 1.0)].into_iter().collect();
        let rows = analysis::library_stats(&st, Stat::Energy, &ex);
        let one = rows.iter().find(|r| r.code == "1").unwrap();
        assert_eq!(one.count, 15);
        assert!((one.share - 0.75).abs() < 1e-9);
        assert!((one.weighted - 0.5).abs() < 1e-9);
        let none = rows.last().unwrap();
        assert_eq!((none.code.as_str(), none.count), ("", 5));
    }

    #[test]
    fn frequency_bars() {
        assert_eq!(analysis::bar(3, 8), "===");
        assert_eq!(analysis::bar(10, 8), "========*");
        assert_eq!(analysis::bar(10, 120), "=====");
        assert_eq!(analysis::bar(0, 8), "");
        assert_eq!(analysis::SCALES, [8, 15, 30, 60, 120, 240, 480]);
    }

    /// A log of hours with one five-minute song per position.
    fn log_with(st: &mut StationState, plays: &[(Date, u8, &[u32])]) {
        let pos = ClockPos::Music {
            cat: cat('A'),
            level: Some(1),
        };
        for (d, h, ids) in plays {
            let mut gh =
                GeneratedHour::plain(ClockCode::parse("AA").unwrap(), &vec![pos; ids.len()]);
            for (i, n) in ids.iter().enumerate() {
                gh.entries[i].song = Some((id(*n), Placed::Automatic));
            }
            st.log.insert(DateHour::new(*d, *h), gh);
        }
    }

    #[test]
    fn plays_ranked_and_distributed() {
        let mut s2 = song(2, 'A', "5:00");
        s2.artist2 = Some("Artist 1".into());
        let mut st = station(vec![song(1, 'A', "5:00"), s2, song(3, 'A', "5:00")]);
        for h in 6..10 {
            st.dayparts.cells[0][h] = 2;
        }
        let m = monday();
        log_with(&mut st, &[(m, 7, &[2]), (m, 8, &[2, 1])]);
        let all = [id(1), id(2), id(3)];
        let r = analysis::most_played(&st, &all, Rank::Ids, &day_range(m));
        let got: Vec<(String, u32)> = r.iter().map(|x| (x.name.clone(), x.plays)).collect();
        assert_eq!(got, vec![("2".into(), 2), ("1".into(), 1), ("3".into(), 0)]);
        let r = analysis::most_played(&st, &all, Rank::Artists, &day_range(m));
        assert_eq!(
            (r[0].name.as_str(), r[0].plays, r[0].songs),
            ("Artist 1", 3, 2)
        );
        let r = analysis::most_played(&st, &all, Rank::Artist1, &day_range(m));
        assert_eq!((r[0].name.as_str(), r[0].plays), ("Artist 2", 2));
        let dd = analysis::daypart_distribution(&st, &[id(2)], &day_range(m));
        assert_eq!(dd[0][1], 2);
        let f = analysis::frequency(&st, &all, (0, 23), m, m);
        assert_eq!(f, vec![(m, 3)]);
        let f = analysis::frequency(&st, &all, (8, 23), m, m);
        assert_eq!(f, vec![(m, 2)]);
    }

    #[test]
    fn rotation_history_strings() {
        let mut st = station(vec![song(1, 'A', "5:00")]);
        // Monday dayparts: 0–5 → 1, 6–9 → 2, 10–14 → 3, 15–19 → 4.
        for h in 0..24 {
            st.dayparts.cells[0][h] = match h {
                0..=5 => 1,
                6..=9 => 2,
                10..=14 => 3,
                15..=19 => 4,
                _ => 0,
            };
        }
        let m = monday();
        // Oldest to newest: dayparts 2, 3, 4, 1, 2 (hours 6, 10, 15, 20?, ...).
        log_with(
            &mut st,
            &[
                (m, 3, &[1]),
                (m, 7, &[1]),
                (m, 11, &[1]),
                (m, 16, &[1]),
                (m, 4, &[1]),
            ],
        );
        // Chronological: 3 (dp1), 4 (dp1), 7 (dp2), 11 (dp3), 16 (dp4): newest first 4 3 2 1 1.
        let rows = analysis::rotation_history(&st, Some(cat('A')), &day_range(m));
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        assert_eq!(analysis::rot_string(&r.dayparts), "43211 4");
        assert_eq!(r.per_daypart[0], 2);
        assert_eq!(r.total, 5);
        // Hours within daypart 1: 3 → 4th hour, 4 → 5th; newest first.
        assert_eq!(analysis::rot_string(&r.hours[0]), "54000 2");
        // Daypart 3 starts at 10: 11 is its second hour.
        assert_eq!(analysis::rot_string(&r.hours[2]), "20000 1");
        assert_eq!(analysis::rot_string(&[]), "00000 0");
    }

    #[test]
    fn title_and_artist_separation() {
        let mut s2 = song(2, 'A', "5:00");
        s2.artist1 = "Artist 1".into();
        let mut st = station(vec![song(1, 'A', "5:00"), s2]);
        let m = monday();
        // Song 1 at 6:00, 9:00 and 10:00; song 2 (same artist) at 9:05.
        log_with(&mut st, &[(m, 6, &[1]), (m, 9, &[1, 2]), (m, 10, &[1])]);
        let titles = analysis::title_analysis(&st, &day_range(m));
        let t1 = titles.iter().find(|r| r.id == Some(id(1))).unwrap();
        assert_eq!(t1.plays.len(), 3);
        assert_eq!(t1.min_sep, Some(3600));
        assert_eq!(t1.marks, Some((1, 2)));
        let t2 = titles.iter().find(|r| r.id == Some(id(2))).unwrap();
        assert_eq!((t2.min_sep, t2.marks), (None, None));
        assert_eq!(t2.plays[0].offset, 300);
        let artists = analysis::artist_analysis(&st, &day_range(m));
        let a = artists.iter().find(|r| r.name == "Artist 1").unwrap();
        assert_eq!(a.plays.len(), 4);
        // The 9:05 play comes within ten minutes of 9:00 and does not count toward min sep.
        assert_eq!(a.min_sep, Some(3600));
        assert_eq!(analysis::sep_text(3600 * 26 + 60 * 3), "1:02:03");
        let mut f = titles.clone();
        analysis::by_frequency(&mut f);
        assert_eq!(f[0].id, Some(id(1)));
    }

    #[test]
    fn tempo_averages_on_the_scale() {
        assert_eq!(analysis::tempo_average(&["SS", "MM"]), Some("SF"));
        assert_eq!(analysis::tempo_average(&["SS", "SM"]), Some("SM"));
        assert_eq!(analysis::tempo_average(&[]), None);
    }
}

mod report_text {
    use super::*;
    use juggler_core::analysis::{Range, Span, TimedPlay};
    use juggler_core::reports;

    #[test]
    fn play_times_and_overscheduled_hours() {
        let d = today();
        let p = |h, offset| TimedPlay {
            at: DateHour::new(d, h),
            offset,
        };
        assert_eq!(reports::play_time(&p(9, 12 * 60), false), "9:12A");
        assert_eq!(reports::play_time(&p(0, 60), false), "12:01M");
        assert_eq!(reports::play_time(&p(12, 0), false), "12:00N");
        assert_eq!(reports::play_time(&p(19, 3700), false), "7:59P>");
        assert_eq!(reports::play_time(&p(13, 0), true), "2026-10-05 1:00P");
    }

    #[test]
    fn deleted_songs_show_in_a_saved_list() {
        let st = station(vec![song(1, 'A', "3:00")]);
        let lines = reports::browse_list(&st, "Short songs", &[id(1), id(7)]);
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("1 ") && l.contains("Title 1"))
        );
        assert!(
            lines
                .iter()
                .any(|l| l.contains("7") && l.contains("This song has been deleted"))
        );
    }

    #[test]
    fn reports_render_without_a_log() {
        let st = station(vec![song(1, 'A', "3:00")]);
        let r = Range {
            from: DateHour::new(today(), 0),
            to: DateHour::new(today(), 23),
            span: Span::Wrap,
        };
        let all = reports::ArtistTitle {
            title_alpha: true,
            title_freq: true,
            artist_alpha: true,
            artist_freq: true,
            titles_by_artist: true,
            separate_days: true,
        };
        assert!(!reports::artist_title(&st, all, &r).is_empty());
        let rot = reports::rotation_history(&st, None, true, &r);
        assert!(rot.iter().any(|l| l.contains("00000 0")), "{rot:?}");
        let comp = reports::Composition {
            combined: true,
            per_code: reports::CompItem::ALL.to_vec(),
        };
        assert!(reports::composition(&st, &comp, &r).is_empty());
        let cp = reports::category_play(&st, None, true, true, today(), today());
        assert!(cp.iter().any(|l| l.contains("Category A")));
    }
}
