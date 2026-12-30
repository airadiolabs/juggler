//! Milestone 4b fixtures (SPEC section 25): Harmony, future moves, category artists and
//! recycled plays.

use juggler_core::clock::{ClockPos, PosRules};
use juggler_core::engine::{Range, RunOptions, Which, schedule, test_song, unschedule};
use juggler_core::library::{Chord, FutureMove, KeyChord, Song};
use juggler_core::log::{Entry, GeneratedHour, Placed};
use juggler_core::policy::{Category, Depth};
use juggler_core::rules::context::Timeline;
use juggler_core::rules::{PriorityList, RuleId, RuleRef};
use juggler_core::themes::SpecialSet;
use juggler_core::*;

fn cat(c: char) -> CatCode {
    CatCode::new(c).unwrap()
}

fn id(n: u32) -> SongId {
    SongId::new(&n.to_string()).unwrap()
}

fn monday() -> Date {
    Date::from_ymd(2026, 10, 5).unwrap()
}

fn chord(s: &str) -> Chord {
    Chord::parse(s).unwrap()
}

/// Category A (pass 1) and N (no pass), songs 1–6 in A.
fn station() -> StationState {
    let mut st = StationState::default();
    for (c, pass) in [('A', Some(1)), ('N', None)] {
        st.policy.categories.insert(
            cat(c),
            Category {
                code: cat(c),
                name: c.into(),
                display_order: 0,
                pass,
            },
        );
        st.policy
            .set_mut(1)
            .depth
            .insert(LevelKey::new(cat(c), 1), Depth::Count(6));
    }
    for n in 1..=6 {
        let s = Song::new(
            id(n),
            &format!("T{n}"),
            &format!("Artist {n}"),
            cat('A'),
            1,
            Runtime(180),
        );
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    }
    st
}

fn hour(st: &mut StationState, h: u8, items: &[(ClockPos, u32)]) {
    let mut gh = GeneratedHour::plain(ClockCode::parse("SP").unwrap(), &[]);
    for (pos, n) in items {
        gh.entries.push(Entry {
            pos: *pos,
            rules: PosRules::default(),
            song: (*n > 0).then(|| (id(*n), Placed::Automatic)),
            dropped: None,
        });
    }
    st.log.insert(DateHour::new(monday(), h), gh);
}

fn music() -> ClockPos {
    ClockPos::Music {
        cat: cat('A'),
        level: Some(1),
    }
}

fn list(st: &mut StationState, unbreakable: &[RuleId]) {
    st.policy.set_mut(1).priorities.insert(
        cat('A'),
        PriorityList {
            unbreakable: unbreakable.iter().map(|r| RuleRef::new(*r)).collect(),
            breakable: vec![],
        },
    );
}

#[test]
fn harmony_follows_the_circle_of_fifths() {
    let c = chord("CM");
    for (next, perfect, reasonable) in [
        ("CM", true, true),
        ("Am", true, true),
        ("GM", false, true),
        ("FM", false, true),
        ("Cm", false, true),
        ("DM", false, false),
        ("Em", false, false),
    ] {
        assert_eq!(c.perfect(chord(next)), perfect, "C into {next}");
        assert_eq!(c.reasonable(chord(next)), reasonable, "C into {next}");
    }
    assert_eq!(chord("am").to_string(), "Am");
    assert_eq!(chord("c#").to_string(), "C#M");
    assert!(Chord::parse("H").is_err());
    let k = KeyChord::parse("FM C#m").unwrap().unwrap();
    assert_eq!(k.to_string(), "FM C#m");
    assert_eq!(KeyChord::parse("").unwrap(), None);
}

#[test]
fn harmony_on_a_list_reads_the_neighbours() {
    let mut st = station();
    list(&mut st, &[RuleId::PerfectHarmony]);
    let key = |s: &str| KeyChord::parse(s).unwrap();
    st.library.get_mut(&id(1)).unwrap().key_chord = key("FM CM");
    st.library.get_mut(&id(2)).unwrap().key_chord = key("Am Am");
    st.library.get_mut(&id(3)).unwrap().key_chord = key("DM DM");
    // Song 4 has no key/chord.
    hour(&mut st, 9, &[(music(), 1), (music(), 0)]);
    let tl = Timeline::new(&st);
    let slot = (DateHour::new(monday(), 9), 1);
    let fails = |n: u32| test_song(&st, &tl, slot, cat('A'), &st.library[&id(n)]);
    assert!(fails(2).is_empty(), "C into A minor is perfect");
    assert_eq!(fails(3).len(), 1, "C into D major is not");
    assert!(fails(4).is_empty(), "no key/chord skips the rule");
}

#[test]
fn future_moves_happen_at_startup() {
    let mut st = station();
    st.settings.insert("last_used".into(), "2026-10-04".into());
    // Song 1 moves to N1 on a date already reached; song 2 after two plays.
    st.library.get_mut(&id(1)).unwrap().future_moves = vec![FutureMove {
        date: Some(monday()),
        plays: None,
        since: monday(),
        cat: cat('N'),
        level: 1,
        packet: None,
    }];
    st.library.get_mut(&id(2)).unwrap().future_moves = vec![FutureMove {
        date: None,
        plays: Some(2),
        since: monday(),
        cat: cat('N'),
        level: 1,
        packet: None,
    }];
    // One play of song 2 so far.
    hour(&mut st, 9, &[(music(), 2)]);
    let (cs, moved) = juggler_core::startup::startup(&st, monday());
    assert_eq!(moved, 1);
    st.apply(&cs);
    assert!(st.verify().is_empty(), "{:?}", st.verify());
    assert_eq!(st.library[&id(1)].category, cat('N'));
    assert!(st.library[&id(1)].future_moves.is_empty());
    assert_eq!(st.stacks[&LevelKey::new(cat('N'), 1)].last(), Some(&id(1)));
    assert_eq!(st.library[&id(2)].category, cat('A'), "one play of two");
    // A second play: the next day's startup moves it.
    hour(&mut st, 10, &[(music(), 2)]);
    let tomorrow = monday().add_days(1);
    let (cs, moved) = juggler_core::startup::startup(&st, tomorrow);
    assert_eq!(moved, 1);
    let mut moved_st = st.clone();
    moved_st.apply(&cs);
    assert_eq!(moved_st.library[&id(2)].category, cat('N'));
    // Unscheduling a play takes it back: the move waits again.
    st.log.remove(&DateHour::new(monday(), 10));
    let (cs, moved) = juggler_core::startup::startup(&st, tomorrow);
    assert_eq!(moved, 0);
    st.apply(&cs);
    assert_eq!(st.library[&id(2)].category, cat('A'));
    // The text form round-trips.
    let m = &moved_st.library.values().next().unwrap().future_moves;
    assert_eq!(
        FutureMove::parse_all(&FutureMove::encode_all(m)).unwrap(),
        *m
    );
}

#[test]
fn a_category_artist_position_gets_the_named_artist() {
    let mut st = station();
    st.library.get_mut(&id(3)).unwrap().artist1 = "X".into();
    st.library.get_mut(&id(5)).unwrap().artist1 = "X".into();
    // Artist separation is unbreakable; the twofer scheduler drops it (Q-121).
    list(&mut st, &[RuleId::ArtistSeparation]);
    st.policy.set_mut(1).rules.artist[0].insert(cat('A'), 3 * 3600);
    st.policy.set_mut(1).special.twofer = SpecialSet {
        groups: [(LevelKey::new(cat('A'), 1), 1)].into_iter().collect(),
        list_from: Some(cat('A')),
        rules_from: None,
    };
    st.settings.insert("pass_twofer".into(), "2".into());
    hour(
        &mut st,
        9,
        &[(ClockPos::Artist, 0), (ClockPos::Twofer, 0), (music(), 0)],
    );
    let h = st.log.get_mut(&DateHour::new(monday(), 9)).unwrap();
    h.artists = vec!["X".into()];
    h.entries[0].rules.artist = Some(0);
    let r = schedule(
        &st,
        Range::new(DateHour::new(monday(), 9), DateHour::new(monday(), 9)).unwrap(),
        &RunOptions::default(),
        &mut SeededRng::new(1),
    );
    st.apply(&r.changes);
    let at = |st: &StationState, i: usize| {
        st.log
            .get(&DateHour::new(monday(), 9))
            .and_then(|h| h.entries[i].song)
            .map(|s| s.0)
    };
    let first = at(&st, 0).expect("an X song");
    let second = at(&st, 1).expect("a twofer of X");
    assert!(st.library[&first].has_artist("X"));
    assert!(st.library[&second].has_artist("X") && second != first);
    // Unscheduling the twofer pass clears it.
    let cs = unschedule(&st, monday(), monday(), Which::FromPass(2)).unwrap();
    st.apply(&cs);
    assert_eq!(at(&st, 0), None);
}

#[test]
fn recycled_plays_and_separation() {
    let mut st = station();
    list(&mut st, &[RuleId::MinSeparation]);
    st.policy
        .set_mut(1)
        .rules
        .min_separation
        .insert(LevelKey::new(cat('A'), 1), 24 * 3600);
    st.recycle.on = true;
    st.recycle.cats.insert(cat('A'));
    st.recycle.from = (9, 14);
    st.recycle.into = (2, 5);
    // Song 1 played at 03:00, in the recycle-into hours.
    hour(&mut st, 3, &[(music(), 1)]);
    hour(&mut st, 4, &[(music(), 0)]);
    hour(&mut st, 16, &[(music(), 0)]);
    let fails = |st: &StationState, h: u8| {
        let tl = Timeline::new(st);
        test_song(
            st,
            &tl,
            (DateHour::new(monday(), h), 0),
            cat('A'),
            &st.library[&id(1)],
        )
    };
    st.recycle.protect_outside = false;
    assert!(fails(&st, 16).is_empty(), "ignore recycled music");
    st.recycle.protect_outside = true;
    assert_eq!(fails(&st, 16).len(), 1, "protect against recycled music");
    st.recycle.respect_during = false;
    assert!(
        fails(&st, 4).is_empty(),
        "ignore separation while recycling"
    );
    st.recycle.respect_during = true;
    assert_eq!(fails(&st, 4).len(), 1, "respect separation while recycling");
}
