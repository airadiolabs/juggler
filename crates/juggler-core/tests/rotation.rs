//! Golden rotation fixtures A, B and C (SPEC section 11).
//!
//! One category of nine songs, numbered 1–9 in stack order; a clock with two positions for that
//! category; search depth 1; an empty priority list; pass order 1. A week from Sunday to
//! Saturday. The expected log follows a pointer model: a pointer starts at 0; each filled
//! position plays song (pointer mod 9) + 1 and advances the pointer; an hour with no clock does
//! not advance it; a kick of k advances it by k before the first position of its hour.

use juggler_core::clock::{Clock, ClockPos};
use juggler_core::engine::{Range, RunOptions, schedule};
use juggler_core::histmap::{Display, Map, Selection, cell, history_map};
use juggler_core::library::Song;
use juggler_core::policy::{Category, Depth};
use juggler_core::rotation::Kick;
use juggler_core::*;

fn sunday() -> Date {
    let d = Date::from_ymd(2026, 10, 4).unwrap();
    assert_eq!(d.weekday(), Weekday::Sun);
    d
}

fn h() -> CatCode {
    CatCode::new('H').unwrap()
}

/// Build the fixture station. `no_clock` lists (weekday, first hour, last hour) left empty in
/// the assignment grid; `kicks` lists (weekday, count) kicks at hour 0.
fn station(no_clock: &[(Weekday, u8, u8)], kicks: &[(Weekday, u8)]) -> StationState {
    let mut st = StationState::default();
    let key = LevelKey::new(h(), 1);
    st.policy.categories.insert(
        h(),
        Category {
            code: h(),
            name: "Hot".into(),
            display_order: 1,
            pass: Some(1),
        },
    );
    st.policy.set_mut(1).depth.insert(key, Depth::Count(1));
    let mut stack = Vec::new();
    for n in 1..=9 {
        let id = SongId::new(&n.to_string()).unwrap();
        st.library.insert(
            id,
            Song::new(
                id,
                &format!("Song {n}"),
                &format!("Artist {n}"),
                h(),
                1,
                Runtime(210),
            ),
        );
        stack.push(id);
    }
    st.stacks.insert(key, stack);
    let code = ClockCode::parse("HH").unwrap();
    let pos = ClockPos::Music {
        cat: h(),
        level: Some(1),
    };
    st.clocks.insert(
        code,
        Clock {
            rules: Vec::new(),
            artists: Vec::new(),
            policy: None,
            code,
            name: "Two hot".into(),
            positions: vec![pos, pos],
            floating: Default::default(),
            edited: None,
        },
    );
    for day in Weekday::ALL {
        for hour in 0..24 {
            let empty = no_clock
                .iter()
                .any(|&(d, a, b)| d == day && (a..=b).contains(&hour));
            if !empty {
                st.assignment.cells.insert((day, hour), code);
            }
        }
    }
    for &(day, count) in kicks {
        st.kicks.insert((h(), day), Kick { count, hour: 0 });
    }
    st
}

/// The pointer model: expected songs for every generated hour of the week.
fn model(st: &StationState) -> Vec<(DateHour, Vec<u32>)> {
    let mut p = 0u32;
    let mut out = Vec::new();
    for day in 0..7 {
        let date = sunday().add_days(day);
        for hour in 0..24u8 {
            if let Some(k) = st.kicks.get(&(h(), date.weekday()))
                && k.hour == hour
            {
                p += k.count as u32;
            }
            if st.assignment.get(date.weekday(), hour).is_some() {
                out.push((DateHour::new(date, hour), vec![p % 9 + 1, (p + 1) % 9 + 1]));
                p += 2;
            }
        }
    }
    out
}

fn run(st: &StationState) -> StationState {
    let range = Range::new(
        DateHour::new(sunday(), 0),
        DateHour::new(sunday().add_days(6), 23),
    )
    .unwrap();
    let result = schedule(st, range, &RunOptions::default(), &mut SeededRng::new(1));
    let mut after = st.clone();
    after.apply(&result.changes);
    assert!(after.verify().is_empty(), "{:?}", after.verify());
    after
}

fn songs_at(st: &StationState, at: DateHour) -> Vec<u32> {
    st.log[&at]
        .entries
        .iter()
        .map(|e| e.song.unwrap().0.as_str().parse().unwrap())
        .collect()
}

fn first_song_each_day(st: &StationState) -> Vec<u32> {
    (0..7)
        .map(|d| {
            let date = sunday().add_days(d);
            let (_, hour) = st
                .log
                .range(DateHour::new(date, 0)..=DateHour::new(date, 23))
                .next()
                .unwrap();
            hour.entries[0].song.unwrap().0.as_str().parse().unwrap()
        })
        .collect()
}

fn check_every_position(before: &StationState, after: &StationState) {
    let want = model(before);
    assert_eq!(after.log.len(), want.len(), "generated hours");
    for (at, songs) in &want {
        assert_eq!(&songs_at(after, *at), songs, "{at}");
    }
}

/// The history map JSON for the category must match the pointer model's plays.
fn check_history_map(before: &StationState, after: &StationState) {
    let (from, to) = (sunday(), sunday().add_days(6));
    let got = history_map(
        after,
        &Selection::Category {
            cat: h(),
            level: Some(1),
        },
        from,
        to,
        Display::Combined,
    );
    let mut rows = Vec::new();
    let want = model(before);
    let mut d = to;
    while d >= from {
        let mut row = [0u16; 24];
        for (at, songs) in want.iter().filter(|(at, _)| at.date == d) {
            row[at.hour as usize] += songs.len() as u16;
        }
        rows.push((d, row));
        d = d.add_days(-1);
    }
    let stack_order = after.stacks[&LevelKey::new(h(), 1)].clone();
    let expected = juggler_core::histmap::HistoryMap {
        from,
        to,
        display: Display::Combined,
        maps: vec![Map {
            songs: stack_order,
            rows,
            restricted: None,
        }],
    };
    assert_eq!(got.to_json(), expected.to_json());
    // And per song, individually: song n's map has exactly the model's plays of n.
    let one = history_map(
        after,
        &Selection::Song(SongId::new("1").unwrap()),
        from,
        to,
        Display::Individual,
    );
    let plays_of_1 = want
        .iter()
        .flat_map(|(_, s)| s)
        .filter(|&&n| n == 1)
        .count();
    let cells: usize = one.maps[0]
        .rows
        .iter()
        .flat_map(|(_, r)| r)
        .map(|&n| n as usize)
        .sum();
    assert_eq!(cells, plays_of_1);
    assert!(one.to_json().contains('*'));
    assert_eq!(cell(10), '#');
}

#[test]
fn fixture_a_all_hours_no_kicks() {
    let st = station(&[], &[]);
    let after = run(&st);
    assert_eq!(first_song_each_day(&after), vec![1, 4, 7, 1, 4, 7, 1]);
    check_every_position(&st, &after);
    check_history_map(&st, &after);
    // The pair in Sunday's hour 0 returns in Monday's hour 3.
    assert_eq!(songs_at(&after, DateHour::new(sunday(), 0)), vec![1, 2]);
    assert_eq!(
        songs_at(&after, DateHour::new(sunday().add_days(1), 3)),
        vec![1, 2]
    );
}

#[test]
fn fixture_b_hours_without_clock() {
    let mut holes = vec![(Weekday::Sun, 5, 11)];
    for d in [
        Weekday::Mon,
        Weekday::Tue,
        Weekday::Wed,
        Weekday::Thu,
        Weekday::Fri,
    ] {
        holes.push((d, 18, 23));
    }
    let st = station(&holes, &[]);
    let after = run(&st);
    assert_eq!(first_song_each_day(&after), vec![1, 8, 8, 8, 8, 8, 8]);
    check_every_position(&st, &after);
    check_history_map(&st, &after);
}

#[test]
fn fixture_c_kicks() {
    let mut holes = vec![(Weekday::Sun, 5, 11)];
    for d in [
        Weekday::Mon,
        Weekday::Tue,
        Weekday::Wed,
        Weekday::Thu,
        Weekday::Fri,
    ] {
        holes.push((d, 18, 23));
    }
    let kicks = [
        (Weekday::Tue, 4),
        (Weekday::Wed, 4),
        (Weekday::Thu, 4),
        (Weekday::Fri, 4),
        (Weekday::Sat, 2),
    ];
    let st = station(&holes, &kicks);
    let after = run(&st);
    assert_eq!(first_song_each_day(&after), vec![1, 8, 3, 7, 2, 6, 8]);
    check_every_position(&st, &after);
    check_history_map(&st, &after);
    assert_eq!(after.kick_records.len(), 5);
}

#[test]
fn search_window_holds_exactly_depth_songs() {
    // The "earliest repeat is 7 hours" fixture needs rules that pick deeper songs;
    // it lands with milestone 1b. Here: the window is the first D songs of the stack.
    let mut st = station(&[], &[]);
    st.policy
        .set_mut(1)
        .depth
        .insert(LevelKey::new(h(), 1), Depth::Count(2));
    let range = Range::new(DateHour::new(sunday(), 0), DateHour::new(sunday(), 23)).unwrap();
    let r = schedule(&st, range, &RunOptions::default(), &mut SeededRng::new(1));
    assert_eq!(r.audit.len(), 48);
    assert!(
        r.audit
            .iter()
            .all(|(_, a)| a.depth == 2 && a.tested.len() == 1)
    );
}

#[test]
fn q15_kick_does_not_fire_in_an_hour_without_a_request() {
    // Sunday 05–11 has no clock (fixture B); a kick there finds no request and does not fire.
    let st = station(&[(Weekday::Sun, 5, 11)], &[(Weekday::Sun, 0)]);
    let mut st = st;
    st.kicks
        .insert((h(), Weekday::Sun), Kick { count: 4, hour: 6 });
    let after = run(&st);
    assert!(after.kick_records.is_empty(), "{:?}", after.kick_records);
    check_every_position(&station(&[(Weekday::Sun, 5, 11)], &[]), &after);
}

#[test]
fn q18_shuffle_reorders_only_its_level() {
    use juggler_core::rotation::ShuffleSetting;
    let mut st = station(&[], &[]);
    // A second level the clock never asks for, with its own shuffle at Sunday 00.
    let key2 = LevelKey::new(h(), 2);
    let mut level2 = Vec::new();
    for n in 20..40 {
        let id = SongId::new(&n.to_string()).unwrap();
        st.library
            .insert(id, Song::new(id, "T", "A", h(), 2, Runtime(200)));
        level2.push(id);
    }
    st.stacks.insert(key2, level2.clone());
    st.shuffles.insert(
        key2,
        ShuffleSetting {
            weekly: Some((Weekday::Sun, 0)),
            once: None,
            once_fired: None,
        },
    );
    let after = run(&st);
    // Level 1 rotates exactly as the pointer model says; level 2 was shuffled, top 75% only.
    check_every_position(&station(&[], &[]), &after);
    let shuffled = &after.stacks[&key2];
    assert_ne!(shuffled, &level2);
    assert_eq!(shuffled[15..], level2[15..], "the bottom 25% stays put");
    assert_eq!(after.shuffle_records.iter().next().map(|r| r.0), Some(key2));
}

#[test]
fn q06_blank_level_means_level_1() {
    let mut st = station(&[], &[]);
    let code = ClockCode::parse("HH").unwrap();
    for p in st.clocks.get_mut(&code).unwrap().positions.iter_mut() {
        *p = ClockPos::Music {
            cat: h(),
            level: None,
        };
    }
    // A populated level 2 no longer makes the blank level unresolvable.
    let id = SongId::new("99").unwrap();
    st.library
        .insert(id, Song::new(id, "T", "A", h(), 2, Runtime(200)));
    st.stacks.insert(LevelKey::new(h(), 2), vec![id]);
    let after = run(&st);
    check_every_position(&station(&[], &[]), &after);
}
