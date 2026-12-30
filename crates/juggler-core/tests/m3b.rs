//! Milestone 3b fixtures (SPEC section 20): themes, the theme and twofer schedulers.

use juggler_core::browse::{self, Item, Request};
use juggler_core::changer::{self, Op};
use juggler_core::clock::{ClockPos, PosRules};
use juggler_core::engine::{Range, RunOptions, schedule};
use juggler_core::library::Song;
use juggler_core::log::{Entry, GeneratedHour, Placed};
use juggler_core::policy::Category;
use juggler_core::rules::{PriorityList, RuleId, RuleRef};
use juggler_core::themes::{self, Scheduler, SpecialSet, Theme};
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

/// (ID, category, artist 1, artist 2, themes)
type SongRow<'a> = (u32, char, &'a str, Option<&'a str>, &'a [u16]);

/// Categories A and B (no pass of their own unless set); songs as listed.
fn station() -> StationState {
    let mut st = StationState::default();
    for c in ['A', 'B'] {
        st.policy.categories.insert(
            cat(c),
            Category {
                code: cat(c),
                name: c.into(),
                display_order: 0,
                pass: None,
            },
        );
    }
    let songs: &[SongRow] = &[
        (1, 'A', "X", None, &[5]),
        (2, 'A', "W", None, &[5]),
        (3, 'B', "U", None, &[5]),
        (4, 'B', "U2", None, &[5]),
        (5, 'A', "V", None, &[6]),
        (6, 'A', "V2", None, &[6]),
        (11, 'A', "X", Some("Y"), &[]),
        (12, 'A', "X", None, &[7]),
        (13, 'A', "Y", None, &[]),
        (14, 'A', "Z", None, &[]),
    ];
    for (n, c, artist, a2, th) in songs {
        let mut s = Song::new(id(*n), &format!("T{n}"), artist, cat(*c), 1, Runtime(180));
        s.artist2 = a2.map(str::to_string);
        s.themes = th.to_vec();
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    }
    for t in [5, 6, 7] {
        st.themes.insert(
            t,
            Theme {
                id: t,
                name: format!("Theme {t}"),
            },
        );
    }
    let p = st.policy.set_mut(1);
    p.special.theme = SpecialSet {
        groups: [
            (LevelKey::new(cat('A'), 1), 1),
            (LevelKey::new(cat('B'), 1), 2),
        ]
        .into_iter()
        .collect(),
        list_from: Some(cat('A')),
        rules_from: None,
    };
    p.special.twofer = SpecialSet {
        groups: [(LevelKey::new(cat('A'), 1), 1)].into_iter().collect(),
        list_from: Some(cat('A')),
        rules_from: None,
    };
    st.settings.insert("pass_theme".into(), "1".into());
    st.settings.insert("pass_twofer".into(), "2".into());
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

fn run(st: &mut StationState, from: u8, to: u8) -> juggler_core::engine::RunResult {
    let r = schedule(
        st,
        Range::new(DateHour::new(monday(), from), DateHour::new(monday(), to)).unwrap(),
        &RunOptions::default(),
        &mut SeededRng::new(3),
    );
    st.apply(&r.changes);
    assert!(st.verify().is_empty(), "{:?}", st.verify());
    r
}

fn song_at(st: &StationState, h: u8, i: usize) -> Option<u32> {
    st.log[&DateHour::new(monday(), h)].entries[i]
        .song
        .map(|(s, _)| s.as_str().parse().unwrap())
}

fn music(c: char) -> ClockPos {
    ClockPos::Music {
        cat: cat(c),
        level: Some(1),
    }
}

/// A's list: minimum separation, then (optionally) the fallback point; 3 hours for A1.
fn list(st: &mut StationState, marker: bool) {
    let mut breakable = vec![RuleRef::new(RuleId::MinSeparation)];
    if marker {
        breakable.push(RuleRef::new(RuleId::FallbackPoint));
    }
    let p = st.policy.set_mut(1);
    p.priorities.insert(
        cat('A'),
        PriorityList {
            unbreakable: vec![],
            breakable,
        },
    );
    p.rules
        .min_separation
        .insert(LevelKey::new(cat('A'), 1), 3 * 3600);
}

#[test]
fn theme_groups_fall_back_in_order() {
    let mut st = station();
    list(&mut st, true);
    // Songs 1 and 2 (group 1) played an hour ago.
    hour(&mut st, 8, &[(music('A'), 1), (music('A'), 2)]);
    hour(&mut st, 9, &[(ClockPos::Theme(Some(5)), 0)]);
    let r = run(&mut st, 9, 9);
    let placed = song_at(&st, 9, 0).unwrap();
    assert!([3, 4].contains(&placed), "{placed}");
    let a = &r.audit.iter().find(|(s, _)| s.0.hour == 9).unwrap().1;
    assert_eq!(a.fallback.as_deref(), Some("group 2"), "{a:?}");
    // The placed song moved to the back of its own stack.
    assert_eq!(
        st.stacks[&LevelKey::new(cat('B'), 1)].last(),
        Some(&id(placed))
    );
}

#[test]
fn without_a_fallback_point_the_groups_combine() {
    let mut st = station();
    list(&mut st, false);
    hour(&mut st, 8, &[(music('A'), 1), (music('A'), 2)]);
    hour(&mut st, 9, &[(ClockPos::Theme(Some(5)), 0)]);
    let r = run(&mut st, 9, 9);
    // The most rested of all four: 3 and 4 never played.
    assert!([3, 4].contains(&song_at(&st, 9, 0).unwrap()));
    let a = &r.audit.iter().find(|(s, _)| s.0.hour == 9).unwrap().1;
    assert_eq!(a.fallback.as_deref(), Some("all groups"), "{a:?}");
}

#[test]
fn rolling_themes_take_turns() {
    let mut st = station();
    st.settings.insert("rolling_themes".into(), "5,5,6".into());
    hour(&mut st, 10, &[(ClockPos::Theme(None), 0); 6]);
    run(&mut st, 10, 10);
    let themes: Vec<u16> = (0..6)
        .map(|i| {
            let n = song_at(&st, 10, i).expect("filled");
            st.library[&id(n)].themes[0]
        })
        .collect();
    assert_eq!(themes, vec![5, 5, 6, 5, 5, 6]);
}

#[test]
fn twofers_repeat_either_artist_of_the_preceding_song() {
    let mut st = station();
    // Artist separation would forbid it; the twofer scheduler drops artist rules.
    st.policy.set_mut(1).priorities.insert(
        cat('A'),
        PriorityList {
            unbreakable: vec![RuleRef::new(RuleId::ArtistSeparation)],
            breakable: vec![],
        },
    );
    st.policy.set_mut(1).rules.artist[0].insert(cat('A'), 3 * 3600);
    hour(&mut st, 11, &[(music('A'), 11), (ClockPos::Twofer, 0)]);
    // After an empty position, nothing to repeat.
    hour(&mut st, 12, &[(music('B'), 0), (ClockPos::Twofer, 0)]);
    run(&mut st, 11, 12);
    let t = song_at(&st, 11, 1).expect("a twofer");
    assert!([1, 12, 13].contains(&t), "{t}");
    assert_eq!(song_at(&st, 12, 1), None);
}

#[test]
fn themes_before_twofers_before_categories() {
    let mut st = station();
    st.policy.categories.get_mut(&cat('A')).unwrap().pass = Some(3);
    st.policy.set_mut(1).depth.insert(
        LevelKey::new(cat('A'), 1),
        juggler_core::policy::Depth::Count(1),
    );
    hour(
        &mut st,
        13,
        &[
            (ClockPos::Theme(Some(7)), 0),
            (ClockPos::Twofer, 0),
            (music('A'), 0),
        ],
    );
    run(&mut st, 13, 13);
    assert_eq!(song_at(&st, 13, 0), Some(12));
    let t = song_at(&st, 13, 1).expect("a twofer of X");
    assert!(st.library[&id(t)].has_artist("X"), "{t}");
    assert!(song_at(&st, 13, 2).is_some());
}

#[test]
fn themes_in_browse_the_changer_and_deletion() {
    let mut st = station();
    let run = |st: &StationState, m: &str| {
        browse::run(
            st,
            &Request {
                rows: vec![(Item::Themes, m.into(), None)],
                descending: false,
            },
            None,
        )
        .unwrap()
    };
    assert_eq!(run(&st, "6"), vec![id(5), id(6)]);
    let some = [id(13), id(14)];
    let (cs, n) = changer::change(
        &st,
        &some,
        &Op::Add(vec![(Item::Themes, "7".into())]),
        monday(),
    )
    .unwrap();
    assert_eq!(n, 2);
    st.apply(&cs);
    assert_eq!(run(&st, "7"), vec![id(12), id(13), id(14)]);
    let cs = themes::delete(&st, 7);
    st.apply(&cs);
    assert!(!st.themes.contains_key(&7));
    assert!(run(&st, "7").is_empty());
    // The special settings round-trip as text.
    let set = &st.policy.set(1).special.theme;
    assert_eq!(SpecialSet::parse(&set.encode()).unwrap(), *set);
    assert_eq!(themes::pass(&st, Scheduler::Twofer), Some(2));
    // Theme positions in their text form.
    for t in ["@5", "@?", "!"] {
        assert_eq!(ClockPos::parse(t).unwrap().to_string(), t);
    }
    assert!(ClockPos::parse("@1000").is_err());
}
