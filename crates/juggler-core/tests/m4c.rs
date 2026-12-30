//! Milestone 4c fixtures (SPEC section 26): alternate categories.

use juggler_core::clock::{ClockPos, PosRules};
use juggler_core::daypart::DaypartGrid;
use juggler_core::engine::{Range, RunOptions, schedule, test_song};
use juggler_core::library::{Alternate, Song};
use juggler_core::log::{Entry, GeneratedHour};
use juggler_core::policy::{Category, Depth};
use juggler_core::report::set_alternate;
use juggler_core::rules::context::Timeline;
use juggler_core::rules::{PriorityList, RuleId, RuleRef};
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

fn key(c: char) -> LevelKey {
    LevelKey::new(cat(c), 1)
}

/// A1 holds songs 1–4, B1 songs 5–8, depth 1 each; song 5's alternate is A1 outside Monday
/// 06:00–19:59, which grid 1 marks.
fn station() -> StationState {
    let mut st = StationState::default();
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
        st.policy.set_mut(1).depth.insert(key(c), Depth::Count(1));
    }
    for n in 1..=8 {
        let c = if n <= 4 { 'A' } else { 'B' };
        let s = Song::new(
            id(n),
            &format!("T{n}"),
            &format!("Artist {n}"),
            cat(c),
            1,
            Runtime(180),
        );
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    }
    let mut restricted = [[false; 24]; 7];
    for cell in &mut restricted[0][6..20] {
        *cell = true;
    }
    st.daypart_grids.insert(
        1,
        DaypartGrid {
            id: 1,
            name: "Monday daytime".into(),
            restricted,
        },
    );
    let cs = set_alternate(
        &st,
        id(5),
        Some(Alternate {
            cat: cat('A'),
            level: 1,
            grid: 1,
        }),
        monday(),
    )
    .unwrap();
    st.apply(&cs);
    st
}

fn hour(st: &mut StationState, h: u8, c: char) {
    let mut gh = GeneratedHour::plain(ClockCode::parse("SP").unwrap(), &[]);
    gh.entries.push(Entry {
        pos: ClockPos::Music {
            cat: cat(c),
            level: Some(1),
        },
        rules: PosRules::default(),
        song: None,
        dropped: None,
    });
    st.log.insert(DateHour::new(monday(), h), gh);
}

/// Song 5 on top of both its stacks.
fn on_top(st: &mut StationState) {
    for c in ['A', 'B'] {
        let s = st.stacks.get_mut(&key(c)).unwrap();
        s.retain(|x| *x != id(5));
        s.insert(0, id(5));
    }
}

fn run(st: &mut StationState, h: u8) -> Option<SongId> {
    let r = schedule(
        st,
        Range::new(DateHour::new(monday(), h), DateHour::new(monday(), h)).unwrap(),
        &RunOptions::default(),
        &mut SeededRng::new(1),
    );
    st.apply(&r.changes);
    assert!(st.verify().is_empty(), "{:?}", st.verify());
    st.log[&DateHour::new(monday(), h)].entries[0]
        .song
        .map(|s| s.0)
}

#[test]
fn a_song_stands_in_both_stacks() {
    let mut st = station();
    assert_eq!(st.stacks[&key('A')].last(), Some(&id(5)));
    assert!(st.verify().is_empty(), "{:?}", st.verify());
    // Missing from its alternate's stack: not sound.
    st.stacks
        .get_mut(&key('A'))
        .unwrap()
        .retain(|x| *x != id(5));
    assert!(!st.verify().is_empty());
    // The alternate may not be its own level; a packeted song may not take one.
    let st = station();
    let own = Alternate {
        cat: cat('B'),
        level: 1,
        grid: 1,
    };
    assert!(set_alternate(&st, id(5), Some(own), monday()).is_err());
    let mut packeted = st.clone();
    packeted.library.get_mut(&id(6)).unwrap().packet = Some(1);
    assert!(
        set_alternate(
            &packeted,
            id(6),
            Some(Alternate {
                cat: cat('A'),
                level: 1,
                grid: 1
            }),
            monday()
        )
        .is_err()
    );
    // Taking it away leaves the alternate's stack.
    let cs = set_alternate(&st, id(5), None, monday()).unwrap();
    let mut gone = st.clone();
    gone.apply(&cs);
    assert!(!gone.stacks[&key('A')].contains(&id(5)));
    assert!(gone.verify().is_empty());
}

#[test]
fn windows_take_the_songs_assigned_in_the_hour() {
    // 10:00: song 5 is B1's, so an A1 position passes over it.
    let mut st = station();
    on_top(&mut st);
    hour(&mut st, 10, 'A');
    assert_eq!(run(&mut st, 10), Some(id(1)));
    let mut st = station();
    on_top(&mut st);
    hour(&mut st, 10, 'B');
    assert_eq!(run(&mut st, 10), Some(id(5)));
    // 21:00: the reverse.
    let mut st = station();
    on_top(&mut st);
    hour(&mut st, 21, 'B');
    assert_eq!(run(&mut st, 21), Some(id(6)));
    let mut st = station();
    on_top(&mut st);
    hour(&mut st, 21, 'A');
    assert_eq!(run(&mut st, 21), Some(id(5)));
    // Placed from A1, it goes to the bottom of both stacks.
    assert_eq!(st.stacks[&key('A')].last(), Some(&id(5)));
    assert_eq!(st.stacks[&key('B')].last(), Some(&id(5)));
}

#[test]
fn rules_judge_the_song_as_assigned() {
    let mut st = station();
    for c in ['A', 'B'] {
        st.policy.set_mut(1).priorities.insert(
            cat(c),
            PriorityList {
                unbreakable: vec![RuleRef::new(RuleId::MinSeparation)],
                breakable: vec![],
            },
        );
    }
    // A1 keeps five hours apart; B1 does not care.
    st.policy
        .set_mut(1)
        .rules
        .min_separation
        .insert(key('A'), 5 * 3600);
    // Song 5 played at 18:00, as B1's.
    hour(&mut st, 18, 'B');
    st.log
        .get_mut(&DateHour::new(monday(), 18))
        .unwrap()
        .entries[0]
        .song = Some((id(5), juggler_core::log::Placed::Manual));
    hour(&mut st, 19, 'B');
    hour(&mut st, 21, 'A');
    let tl = Timeline::new(&st);
    let fails = |h: u8, c: char| {
        test_song(
            &st,
            &tl,
            (DateHour::new(monday(), h), 0),
            cat(c),
            &st.library[&id(5)],
        )
    };
    assert!(fails(19, 'B').is_empty(), "19:00 is B1's: no separation");
    assert_eq!(fails(21, 'A').len(), 1, "21:00 is A1's: five hours apart");
}
