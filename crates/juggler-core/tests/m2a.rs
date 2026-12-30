//! Milestone 2a fixtures (SPEC section 14): policies, level proportions, packets, percentage
//! back and dayparted song handling.

use juggler_core::clock::{Clock, ClockPos};
use juggler_core::daypart::DaypartGrid;
use juggler_core::engine::{Range, RunOptions, Which, schedule, test_song, unschedule};
use juggler_core::library::Song;
use juggler_core::log::{Entry, GeneratedHour, Placed};
use juggler_core::policy::{Category, Dayparted, Depth, PropKind, Proportion};
use juggler_core::rules::context::Timeline;
use juggler_core::rules::{PriorityList, RuleId, RuleRef};
use juggler_core::*;

fn sunday() -> Date {
    Date::from_ymd(2026, 10, 4).unwrap()
}

fn a() -> CatCode {
    CatCode::new('A').unwrap()
}

fn id(n: u32) -> SongId {
    SongId::new(&n.to_string()).unwrap()
}

fn ids(v: &[u32]) -> Vec<SongId> {
    v.iter().map(|n| id(*n)).collect()
}

fn key(level: u8) -> LevelKey {
    LevelKey::new(a(), level)
}

/// Category A; `songs` are (number, level, packet); each level's stack is the songs of that
/// level in the order given. Depth 1 on every level that has songs. One clock "AA" with
/// `positions`, assigned to Sunday at `hours`.
fn station(
    songs: &[(u32, u8, Option<u16>)],
    positions: &[Option<u8>],
    hours: &[u8],
) -> StationState {
    let mut st = StationState::default();
    st.policy.categories.insert(
        a(),
        Category {
            code: a(),
            name: "A".into(),
            display_order: 1,
            pass: Some(1),
        },
    );
    for &(n, level, packet) in songs {
        let mut s = Song::new(
            id(n),
            &format!("Song {n}"),
            &format!("Artist {n}"),
            a(),
            level,
            Runtime(200),
        );
        s.packet = packet;
        st.library.insert(id(n), s);
        st.stacks.entry(key(level)).or_default().push(id(n));
        st.policy
            .set_mut(1)
            .depth
            .insert(key(level), Depth::Count(1));
    }
    let code = ClockCode::parse("AA").unwrap();
    st.clocks.insert(
        code,
        Clock {
            rules: Vec::new(),
            artists: Vec::new(),
            policy: None,
            code,
            name: "A".into(),
            positions: positions
                .iter()
                .map(|&level| ClockPos::Music { cat: a(), level })
                .collect(),
            floating: Default::default(),
            edited: None,
        },
    );
    for &h in hours {
        st.assignment.cells.insert((Weekday::Sun, h), code);
    }
    st
}

fn run(st: &mut StationState, from: u8, to: u8) {
    let range = Range::new(DateHour::new(sunday(), from), DateHour::new(sunday(), to)).unwrap();
    let r = schedule(st, range, &RunOptions::default(), &mut SeededRng::new(7));
    st.apply(&r.changes);
    assert!(st.verify().is_empty(), "{:?}", st.verify());
}

fn songs_at(st: &StationState, hour: u8) -> Vec<Option<SongId>> {
    st.log[&DateHour::new(sunday(), hour)]
        .entries
        .iter()
        .map(|e| e.song.map(|s| s.0))
        .collect()
}

/// Song 2 played at Sunday 09:00 and Minimum Separation 3:00 is unbreakable, so song 2 fails
/// an unbreakable rule at 10:00.
fn song_2_fails_here(st: &mut StationState) {
    let code = ClockCode::parse("AA").unwrap();
    st.log.insert(
        DateHour::new(sunday(), 9),
        GeneratedHour {
            artists: Vec::new(),
            policy: None,
            clock: code,
            entries: vec![Entry {
                rules: Default::default(),
                pos: ClockPos::Music {
                    cat: a(),
                    level: Some(1),
                },
                song: Some((id(2), Placed::Manual)),
                dropped: None,
            }],
        },
    );
    let p = st.policy.set_mut(1);
    p.rules.min_separation.insert(key(1), 3 * 3600);
    p.priorities.insert(
        a(),
        PriorityList {
            unbreakable: vec![RuleRef::new(RuleId::MinSeparation)],
            breakable: vec![],
        },
    );
}

#[test]
fn diggable_packet_offers_its_next_song() {
    let mut st = station(
        &[
            (2, 1, Some(10)),
            (3, 1, Some(10)),
            (1, 1, None),
            (4, 1, None),
        ],
        &[Some(1)],
        &[10],
    );
    song_2_fails_here(&mut st);
    run(&mut st, 10, 10);
    assert_eq!(songs_at(&st, 10), [Some(id(3))]);
    assert_eq!(st.stacks[&key(1)], ids(&[1, 4, 2, 3]));
}

#[test]
fn non_diggable_packet_offers_only_its_front_song() {
    let mut st = station(
        &[
            (2, 1, Some(2010)),
            (3, 1, Some(2010)),
            (1, 1, None),
            (4, 1, None),
        ],
        &[Some(1)],
        &[10],
    );
    song_2_fails_here(&mut st);
    run(&mut st, 10, 10);
    assert_eq!(songs_at(&st, 10), [None]);
    assert_eq!(st.stacks[&key(1)], ids(&[2, 3, 1, 4]));
}

#[test]
fn target_plays_keep_a_song_at_the_front_of_its_packet() {
    let mut st = station(
        &[
            (2, 1, Some(10)),
            (3, 1, Some(10)),
            (1, 1, None),
            (4, 1, None),
        ],
        &[Some(1)],
        &[10, 11, 12, 13],
    );
    st.library.get_mut(&id(2)).unwrap().packet_target = 2;
    run(&mut st, 10, 10);
    assert_eq!(st.stacks[&key(1)], ids(&[1, 4, 2, 3]));
    assert_eq!(st.packet_plays.get(&id(2)), Some(&1));
    run(&mut st, 11, 13);
    let played: Vec<_> = (10..=13).map(|h| songs_at(&st, h)[0]).collect();
    assert_eq!(played, [Some(id(2)), Some(id(1)), Some(id(4)), Some(id(2))]);
    assert_eq!(st.stacks[&key(1)], ids(&[1, 4, 3, 2]));
    assert!(st.packet_plays.is_empty());
}

#[test]
fn unscheduling_restores_packet_plays() {
    let mut st = station(
        &[(2, 1, Some(10)), (3, 1, Some(10)), (1, 1, None)],
        &[Some(1)],
        &[10, 11],
    );
    st.library.get_mut(&id(2)).unwrap().packet_target = 3;
    let before = st.clone();
    run(&mut st, 10, 11);
    assert_eq!(st.packet_plays.get(&id(2)), Some(&1));
    let first_log = st.log.clone();
    let cs = unschedule(&st, sunday(), sunday(), Which::FromPass(1)).unwrap();
    st.apply(&cs);
    assert_eq!(st.stacks, before.stacks);
    assert!(st.packet_plays.is_empty());
    run(&mut st, 10, 11);
    assert_eq!(st.log, first_log);
}

#[test]
fn percentage_back_fixture() {
    let songs: Vec<_> = (1..=10).map(|n| (n, 1, None)).collect();
    let mut st = station(&songs, &[Some(1)], &[10]);
    st.library.get_mut(&id(1)).unwrap().percent_back = 50;
    run(&mut st, 10, 10);
    assert_eq!(st.stacks[&key(1)], ids(&[2, 3, 4, 5, 6, 1, 7, 8, 9, 10]));
}

#[test]
fn percentage_back_scales_minimum_separation() {
    let mut st = station(&[(1, 1, None), (2, 1, None)], &[Some(1)], &[10]);
    song_2_fails_here(&mut st);
    st.log.insert(
        DateHour::new(sunday(), 10),
        GeneratedHour::plain(
            ClockCode::parse("AA").unwrap(),
            &[ClockPos::Music {
                cat: a(),
                level: Some(1),
            }],
        ),
    );
    let slot = (DateHour::new(sunday(), 10), 0);
    let tl = Timeline::new(&st);
    // Played an hour before; setting 3:00.
    assert!(!test_song(&st, &tl, slot, a(), &st.library[&id(2)]).is_empty());
    st.library.get_mut(&id(2)).unwrap().percent_back = 30; // 3:00 × 30% = 0:54
    let tl = Timeline::new(&st);
    assert!(test_song(&st, &tl, slot, a(), &st.library[&id(2)]).is_empty());
}

fn restricted_song_1(st: &mut StationState, handling: Dayparted) {
    let mut grid = DaypartGrid {
        id: 1,
        name: "No 10".into(),
        restricted: [[false; 24]; 7],
    };
    grid.restricted[Weekday::Sun.index()][10] = true;
    st.daypart_grids.insert(1, grid);
    st.library.get_mut(&id(1)).unwrap().daypart_grid = Some(1);
    let p = st.policy.set_mut(1);
    p.priorities.insert(
        a(),
        PriorityList {
            unbreakable: vec![RuleRef::new(RuleId::DaypartRestriction)],
            breakable: vec![],
        },
    );
    p.dayparted.insert(a(), handling);
}

#[test]
fn dayparted_go_to_the_bottom_fixture() {
    let mut st = station(
        &[(1, 1, None), (2, 1, None), (3, 1, None)],
        &[Some(1)],
        &[10],
    );
    restricted_song_1(&mut st, Dayparted::GoToBottom);
    run(&mut st, 10, 10);
    assert_eq!(songs_at(&st, 10), [Some(id(2))]);
    assert_eq!(st.stacks[&key(1)], ids(&[3, 1, 2]));
}

#[test]
fn dayparted_stay_at_the_top() {
    let mut st = station(
        &[(1, 1, None), (2, 1, None), (3, 1, None)],
        &[Some(1)],
        &[10],
    );
    restricted_song_1(&mut st, Dayparted::StayAtTop);
    run(&mut st, 10, 10);
    assert_eq!(st.stacks[&key(1)], ids(&[1, 3, 2]));
}

#[test]
fn dayparted_random_back_lands_in_the_back_80_percent() {
    let songs: Vec<_> = (1..=11).map(|n| (n, 1, None)).collect();
    let mut st = station(&songs, &[Some(1)], &[10]);
    restricted_song_1(&mut st, Dayparted::RandomBack);
    run(&mut st, 10, 10);
    let s = &st.stacks[&key(1)];
    let at = s.iter().position(|x| *x == id(1)).unwrap();
    // Ten others when it moved: positions 2 to 10, before song 2 went to the bottom.
    assert!((2..=9).contains(&at), "{s:?}");
}

#[test]
fn proportion_fixture_through_the_engine() {
    let mut songs = Vec::new();
    for (level, from) in [(1u8, 100u32), (2, 200), (3, 300)] {
        for n in 0..10 {
            songs.push((from + n, level, None));
        }
    }
    let mut st = station(&songs, &[None; 10], &[10]);
    st.policy.set_mut(1).proportions.insert(
        a(),
        Proportion {
            kind: PropKind::Percent,
            levels: [60, 30, 10],
        },
    );
    run(&mut st, 10, 10);
    let levels: Vec<u8> = songs_at(&st, 10)
        .into_iter()
        .map(|s| st.library[&s.unwrap()].level)
        .collect();
    assert_eq!(levels, [1, 2, 1, 1, 2, 1, 3, 1, 2, 1]);
}

#[test]
fn blank_level_without_proportions_is_level_1() {
    let mut st = station(&[(1, 1, None), (2, 2, None)], &[None, None], &[10]);
    run(&mut st, 10, 10);
    let levels: Vec<u8> = songs_at(&st, 10)
        .into_iter()
        .map(|s| st.library[&s.unwrap()].level)
        .collect();
    assert_eq!(levels, [1, 1]);
}

#[test]
fn each_hour_uses_its_own_policy() {
    let mut st = station(
        &[(1, 1, None), (2, 1, None), (3, 1, None)],
        &[Some(1)],
        &[10, 11, 12],
    );
    // Policy 2 has no depth for A1, so its hour stays unscheduled.
    st.policy.grid.cells[Weekday::Sun.index()][11] = 2;
    run(&mut st, 10, 12);
    assert_eq!(songs_at(&st, 10), [Some(id(1))]);
    assert_eq!(songs_at(&st, 11), [None]);
    assert_eq!(songs_at(&st, 12), [Some(id(2))]);
}

#[test]
fn kick_moves_a_packet_as_one() {
    use juggler_core::rotation::Kick;
    let mut st = station(
        &[
            (1, 1, None),
            (2, 1, Some(10)),
            (3, 1, Some(10)),
            (4, 1, None),
        ],
        &[Some(1)],
        &[10],
    );
    st.policy.set_mut(1).depth.insert(key(1), Depth::Count(0));
    st.kicks
        .insert((a(), Weekday::Sun), Kick { count: 2, hour: 10 });
    run(&mut st, 10, 10);
    assert_eq!(st.stacks[&key(1)], ids(&[4, 1, 2, 3]));
}
