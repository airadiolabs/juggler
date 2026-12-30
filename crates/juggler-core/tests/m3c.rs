//! Milestone 3c fixtures (SPEC section 21): floating, the timing scheduler, runtime testing and
//! daylight saving.

use juggler_core::clock::{Breaknote, Clock, ClockPos, PosRules};
use juggler_core::engine::{Outcome, Range, RunOptions, Unscheduled, Which, schedule, unschedule};
use juggler_core::floating::{FloatCat, FloatDrop, FloatRules};
use juggler_core::library::Song;
use juggler_core::log::{Entry, GeneratedHour, Placed};
use juggler_core::policy::{Category, Depth};
use juggler_core::rules::context::{Timeline, hour_start};
use juggler_core::rules::{PriorityList, RuleId, RuleRef};
use juggler_core::themes::SpecialSet;
use juggler_core::timed;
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

fn code() -> ClockCode {
    ClockCode::parse("SP").unwrap()
}

/// Categories H, I, P and R on pass 1 (I on 2), depth 5 each; four 3:00 songs in each.
/// Breaknote 1 is a stopset of no length; breaknote 2 is not a stopset.
fn station() -> StationState {
    let mut st = StationState::default();
    for (c, pass) in [('H', 1), ('I', 2), ('P', 1), ('R', 1)] {
        st.policy.categories.insert(
            cat(c),
            Category {
                code: cat(c),
                name: c.into(),
                display_order: 0,
                pass: Some(pass),
            },
        );
        st.policy
            .set_mut(1)
            .depth
            .insert(LevelKey::new(cat(c), 1), Depth::Count(5));
        for k in 1..=4u32 {
            let n = (c as u32) * 100 + k;
            let s = Song::new(
                id(n),
                &format!("T{n}"),
                &format!("A{n}"),
                cat(c),
                1,
                Runtime(180),
            );
            st.stacks.entry(s.key()).or_default().push(s.id);
            st.library.insert(s.id, s);
        }
    }
    for (n, stopset) in [(1, true), (2, false)] {
        st.breaknotes.insert(
            n,
            Breaknote {
                id: n,
                text: format!("B{n}"),
                runtime: Runtime(0),
                stopset,
            },
        );
    }
    st.clocks
        .insert(code(), Clock::new(code(), "Floating", Vec::new()));
    st
}

fn float_rules(st: &mut StationState, f: impl FnOnce(&mut FloatRules)) {
    let c = st.clocks.get_mut(&code()).unwrap();
    f(&mut c.floating);
}

fn quota(n: u8) -> FloatCat {
    FloatCat {
        quota: n,
        ..FloatCat::default()
    }
}

/// An hour of positions; a number above 0 is a song already there.
fn hour(st: &mut StationState, h: u8, items: &[(ClockPos, u32)]) {
    let mut gh = GeneratedHour::plain(code(), &[]);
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
        &mut SeededRng::new(5),
    );
    st.apply(&r.changes);
    assert!(st.verify().is_empty(), "{:?}", st.verify());
    r
}

fn songs(st: &StationState, h: u8) -> Vec<Option<char>> {
    st.log[&DateHour::new(monday(), h)]
        .entries
        .iter()
        .map(|e| e.song.map(|(s, _)| st.library[&s].category.as_char()))
        .collect()
}

fn music(c: char) -> ClockPos {
    ClockPos::Music {
        cat: cat(c),
        level: Some(1),
    }
}

const F: ClockPos = ClockPos::Float;

// ------------------------------------------------------------------ floating

#[test]
fn floating_validates_minimum_songs_apart() {
    let mut st = station();
    float_rules(&mut st, |f| {
        f.cats.insert(
            cat('H'),
            FloatCat {
                quota: 1,
                min_apart: Some(3),
                ..FloatCat::default()
            },
        );
    });
    // The previous hour ends with an H song.
    hour(&mut st, 8, &[(music('H'), 7201)]);
    hour(&mut st, 9, &[(F, 0); 16]);
    run(&mut st, 9, 9);
    let got = songs(&st, 9);
    assert_eq!(&got[..4], &[None, None, None, Some('H')], "{got:?}");
    assert_eq!(got.iter().flatten().count(), 1);
}

#[test]
fn not_next_to_across_stopsets() {
    for (across, want) in [(false, 2), (true, 3)] {
        let mut st = station();
        float_rules(&mut st, |f| {
            f.cats.insert(
                cat('I'),
                FloatCat {
                    quota: 1,
                    not_next: vec![cat('H')],
                    ..FloatCat::default()
                },
            );
            f.next_across = across;
        });
        hour(
            &mut st,
            9,
            &[
                (music('H'), 7201),
                (ClockPos::Breaknote(1), 0),
                (F, 0),
                (F, 0),
            ],
        );
        run(&mut st, 9, 9);
        let got = songs(&st, 9);
        assert_eq!(got[want], Some('I'), "across {across}: {got:?}");
    }
}

#[test]
fn floating_rules_drop_in_order_unless_unbreakable() {
    for (drop, placed) in [(FloatDrop::First, true), (FloatDrop::Unbreakable, false)] {
        let mut st = station();
        float_rules(&mut st, |f| {
            f.cats.insert(
                cat('P'),
                FloatCat {
                    quota: 1,
                    max_sweep: Some(1),
                    ..FloatCat::default()
                },
            );
            f.sweep = drop;
        });
        hour(&mut st, 9, &[(music('P'), 8001), (F, 0)]);
        let r = run(&mut st, 9, 9);
        assert_eq!(songs(&st, 9)[1].is_some(), placed, "{drop:?}");
        if placed {
            let a = &r.audit.iter().find(|(s, _)| s.1 == 1).unwrap().1;
            assert_eq!(a.fallback.as_deref(), Some("floating, sweep dropped"));
        }
    }
}

#[test]
fn songs_are_tried_at_every_valid_position_first() {
    let mut st = station();
    float_rules(&mut st, |f| {
        f.cats.insert(cat('R'), quota(2));
    });
    st.policy.set_mut(1).priorities.insert(
        cat('R'),
        PriorityList {
            unbreakable: vec![RuleRef::new(RuleId::ClockPattern)],
            breakable: vec![],
        },
    );
    // The top song of the stack wants pattern 2, the next pattern 1.
    let top = st.stacks[&LevelKey::new(cat('R'), 1)][0];
    let next = st.stacks[&LevelKey::new(cat('R'), 1)][1];
    st.library.get_mut(&top).unwrap().pattern = Some("2".into());
    st.library.get_mut(&next).unwrap().pattern = Some("1".into());
    hour(&mut st, 9, &[(F, 0), (F, 0)]);
    let h = st.log.get_mut(&DateHour::new(monday(), 9)).unwrap();
    h.entries[0].rules.pattern = Some((1, None));
    h.entries[1].rules.pattern = Some((2, None));
    let r = run(&mut st, 9, 9);
    let at = |i: usize| {
        st.log[&DateHour::new(monday(), 9)].entries[i]
            .song
            .unwrap()
            .0
    };
    // The top song fails position 1 and goes to position 2; the next song then takes 1.
    assert_eq!(at(1), top);
    assert_eq!(at(0), next);
    let first = &r.audit.iter().find(|(s, _)| s.1 == 1).unwrap().1;
    assert_eq!(first.outcome, Outcome::Placed(top));
}

#[test]
fn unbreakable_failures_end_the_category_for_the_hour() {
    let mut st = station();
    float_rules(&mut st, |f| {
        f.cats.insert(cat('R'), quota(2));
    });
    st.policy.set_mut(1).priorities.insert(
        cat('R'),
        PriorityList {
            unbreakable: vec![RuleRef::new(RuleId::MinSeparation)],
            breakable: vec![],
        },
    );
    st.policy
        .set_mut(1)
        .rules
        .min_separation
        .insert(LevelKey::new(cat('R'), 1), 6 * 3600);
    // Every R song played in the previous hour.
    hour(
        &mut st,
        8,
        &[
            (music('R'), 8201),
            (music('R'), 8202),
            (music('R'), 8203),
            (music('R'), 8204),
        ],
    );
    hour(&mut st, 9, &[(F, 0), (F, 0)]);
    run(&mut st, 9, 9);
    assert_eq!(songs(&st, 9), vec![None, None]);
}

#[test]
fn quota_fills_some_positions_and_leaves_the_rest() {
    let mut st = station();
    float_rules(&mut st, |f| {
        f.cats.insert(cat('R'), quota(3));
        f.cats.insert(cat('I'), quota(2));
    });
    hour(&mut st, 9, &[(F, 0); 5]);
    // Pass 1 (R) takes three; pass 2 (I) the two left.
    run(&mut st, 9, 9);
    let got = songs(&st, 9);
    assert_eq!(
        got.iter().filter(|c| **c == Some('R')).count(),
        3,
        "{got:?}"
    );
    assert_eq!(
        got.iter().filter(|c| **c == Some('I')).count(),
        2,
        "{got:?}"
    );
    // Unscheduling from pass 2 clears I's floating songs and keeps R's.
    let cs = unschedule(&st, monday(), monday(), Which::FromPass(2)).unwrap();
    st.apply(&cs);
    assert!(st.verify().is_empty());
    let got = songs(&st, 9);
    assert_eq!(got.iter().flatten().count(), 3);
    assert!(got.iter().flatten().all(|c| *c == 'R'));
}

#[test]
fn random_order_is_seeded() {
    let mk = || {
        let mut st = station();
        float_rules(&mut st, |f| {
            f.cats.insert(
                cat('R'),
                FloatCat {
                    quota: 2,
                    random: true,
                    ..FloatCat::default()
                },
            );
        });
        hour(&mut st, 9, &[(F, 0); 8]);
        run(&mut st, 9, 9);
        songs(&st, 9)
    };
    assert_eq!(mk(), mk());
}

#[test]
fn floating_rules_round_trip_and_clock_text() {
    let mut f = FloatRules::default();
    f.cats.insert(
        cat('R'),
        FloatCat {
            quota: 3,
            max_sweep: Some(2),
            min_apart: Some(1),
            not_next: vec![cat('I'), cat('H')],
            random: true,
        },
    );
    f.cats.insert(cat('P'), quota(1));
    f.sweep = FloatDrop::Unbreakable;
    f.apart_across = false;
    assert_eq!(FloatRules::parse(&f.encode()).unwrap(), f);
    assert_eq!(f.total_quota(), 4);
    assert_eq!(FloatRules::parse("").unwrap(), FloatRules::default());
    for t in ["*", "#"] {
        assert_eq!(ClockPos::parse(t).unwrap().to_string(), t);
    }
    assert_eq!(ClockPos::parse("#7").unwrap(), ClockPos::Breaknote(7));
    assert!(ClockPos::Float.is_music() && ClockPos::Timing.is_music());
}

// ------------------------------------------------------------------ timing

#[test]
fn timing_plots_acceptable_runtimes() {
    // 16:00 open, four timing positions, 10 seconds each way.
    assert_eq!(
        timed::acceptable(960, 4, 10, 10),
        vec![(950, 970), (475, 485), (317, 323), (238, 242)]
    );
    assert!(timed::fits(960, 4, 10, 10, 240));
    assert!(!timed::fits(960, 4, 10, 10, 250));
}

/// Timing settings: every H and R level-1 song in group 1, with the timing scheduler on pass 3.
fn timing(st: &mut StationState) {
    st.policy.set_mut(1).special.timing = SpecialSet {
        groups: [
            (LevelKey::new(cat('H'), 1), 1),
            (LevelKey::new(cat('R'), 1), 1),
        ]
        .into_iter()
        .collect(),
        list_from: None,
        rules_from: None,
    };
    st.settings.insert("pass_timing".into(), "3".into());
    st.settings.insert("seconds_under".into(), "10".into());
    st.settings.insert("seconds_over".into(), "10".into());
}

fn set_runtime(st: &mut StationState, n: u32, secs: u32) {
    st.library.get_mut(&id(n)).unwrap().runtime = Runtime(secs);
}

fn long_break(st: &mut StationState, n: u32, secs: u32) -> ClockPos {
    st.breaknotes.insert(
        n,
        Breaknote {
            id: n,
            text: "Talk".into(),
            runtime: Runtime(secs),
            stopset: false,
        },
    );
    ClockPos::Breaknote(n)
}

#[test]
fn the_timing_scheduler_times_the_hour() {
    let mut st = station();
    timing(&mut st);
    // 44:00 of talk, four timing positions: 16:00 to fill.
    let talk = long_break(&mut st, 10, 44 * 60);
    // Two 8:00 songs time it; the 3:00 songs never fit.
    set_runtime(&mut st, 7201, 480);
    set_runtime(&mut st, 7202, 480);
    hour(
        &mut st,
        9,
        &[
            (talk, 0),
            (ClockPos::Timing, 0),
            (ClockPos::Timing, 0),
            (ClockPos::Timing, 0),
            (ClockPos::Timing, 0),
        ],
    );
    run(&mut st, 9, 9);
    let h = &st.log[&DateHour::new(monday(), 9)];
    let total: u32 = h
        .entries
        .iter()
        .map(|e| match (e.pos, e.song) {
            (ClockPos::Breaknote(n), _) => st.breaknotes[&n].runtime.0,
            (_, Some((s, _))) => st.library[&s].runtime.0,
            _ => 0,
        })
        .sum();
    assert!((3590..=3610).contains(&total), "{total}: {h:?}");
    assert_eq!(h.entries.iter().filter(|e| e.song.is_some()).count(), 2);
}

#[test]
fn a_timed_hour_leaves_timing_positions_empty() {
    let mut st = station();
    timing(&mut st);
    let talk = long_break(&mut st, 10, 3595);
    hour(&mut st, 9, &[(talk, 0), (ClockPos::Timing, 0)]);
    let r = run(&mut st, 9, 9);
    assert_eq!(songs(&st, 9), vec![None, None]);
    let a = &r.audit.iter().find(|(s, _)| s.1 == 1).unwrap().1;
    assert_eq!(a.outcome, Outcome::Unscheduled(Unscheduled::Timed));
    assert_eq!(a.pass, 3);
}

#[test]
fn timing_aims_at_an_exact_time_first() {
    let mut st = station();
    timing(&mut st);
    for n in [7201, 7202, 7203, 7204] {
        set_runtime(&mut st, n, 480);
    }
    let mark = long_break(&mut st, 10, 0);
    let talk = long_break(&mut st, 11, 44 * 60);
    hour(
        &mut st,
        9,
        &[
            (ClockPos::Timing, 0),
            (ClockPos::Timing, 0),
            (mark, 0),
            (talk, 0),
        ],
    );
    // The mark should start at 16:00.
    st.log.get_mut(&DateHour::new(monday(), 9)).unwrap().entries[2]
        .rules
        .exact = Some(960);
    let at = DateHour::new(monday(), 9);
    // Before the first song, the plan sees 16:00 open for two positions.
    let p = timed::plan(&st, &Timeline::new(&st), (at, 0), |_| true);
    assert_eq!((p.open(), p.k), (960, 2));
    run(&mut st, 9, 9);
    assert_eq!(songs(&st, 9)[..2], [Some('H'), Some('H')]);
    let tl = Timeline::new(&st);
    assert_eq!(tl.time((at, 2)).0 - hour_start(at), 960);
}

// ------------------------------------------------------------------ runtime testing

#[test]
fn runtime_testing_predicts_with_the_window_average() {
    // 9:00 open, two positions, 30 seconds each way, average 4:00.
    let ok = |r| timed::runtime_ok(540, 2, r, 30, 30, 240);
    assert!(!ok(360), "6:00 leaves 3:00 for one song");
    assert!(ok(525), "8:45 times the hour");
    assert!(ok(285), "4:45 leaves 4:15");
    assert!(!ok(240), "4:00 leaves 5:00");
    // The last position must time the hour itself.
    assert!(!timed::runtime_ok(540, 1, 285, 30, 30, 240));
}

#[test]
fn runtime_testing_on_a_list() {
    let mut st = station();
    st.settings.insert("seconds_under".into(), "30".into());
    st.settings.insert("seconds_over".into(), "30".into());
    st.policy.set_mut(1).priorities.insert(
        cat('R'),
        PriorityList {
            unbreakable: vec![RuleRef::new(RuleId::RuntimeTesting)],
            breakable: vec![],
        },
    );
    // 51:00 of talk then two R positions: 9:00 open. R songs are 5:00, 4:00, 4:00, 8:50, so
    // the window averages 5:27: 5:00 first would leave 4:00, too short; 4:00 leaves 5:00.
    set_runtime(&mut st, 8201, 300);
    set_runtime(&mut st, 8202, 240);
    set_runtime(&mut st, 8203, 240);
    set_runtime(&mut st, 8204, 530);
    let talk = long_break(&mut st, 10, 51 * 60);
    hour(&mut st, 9, &[(talk, 0), (music('R'), 0), (music('R'), 0)]);
    // An hour already timed: the R position stays empty.
    let full = long_break(&mut st, 11, 3590);
    hour(&mut st, 10, &[(full, 0), (music('R'), 0)]);
    let r = run(&mut st, 9, 10);
    let h = &st.log[&DateHour::new(monday(), 9)];
    let total: u32 = 51 * 60
        + h.entries[1..]
            .iter()
            .filter_map(|e| e.song)
            .map(|(s, _)| st.library[&s].runtime.0)
            .sum::<u32>();
    assert_eq!(total, 3600);
    assert_eq!(h.entries[1].song.unwrap().0, id(8202));
    assert_eq!(songs(&st, 10), vec![None, None]);
    let a = &r
        .audit
        .iter()
        .find(|(s, _)| s.0.hour == 10 && s.1 == 1)
        .unwrap()
        .1;
    assert_eq!(a.outcome, Outcome::Unscheduled(Unscheduled::Timed));
}

// ------------------------------------------------------------------ daylight saving

#[test]
fn daylight_saving_empties_and_doubles_hours() {
    let mut st = station();
    let mut c = Clock::new(code(), "Plain", vec![music('R'), ClockPos::Breaknote(2)]);
    c.rules[1].exact = Some(1800);
    st.clocks.insert(code(), c);
    for h in 0..24 {
        for d in [Weekday::Sun, Weekday::Mon] {
            st.assignment.cells.insert((d, h), code());
        }
    }
    let spring = Date::from_ymd(2026, 3, 29).unwrap();
    let fall = Date::from_ymd(2026, 10, 25).unwrap();
    assert!(juggler_core::dst::check_sunday(spring).is_ok());
    assert_eq!(
        juggler_core::dst::check_sunday(monday()),
        Err("This is not a Sunday, make sure you've entered the correct date".into())
    );
    st.settings.insert("dst_spring".into(), spring.to_string());
    st.settings.insert("dst_fall".into(), fall.to_string());
    let hour_of = |st: &StationState, d, h| st.generate_hour(DateHour::new(d, h)).unwrap();
    assert!(hour_of(&st, spring, 2).entries.is_empty());
    assert_eq!(hour_of(&st, spring, 3).entries.len(), 2);
    let doubled = hour_of(&st, fall, 1);
    assert_eq!(doubled.entries.len(), 4);
    assert_eq!(doubled.entries[3].rules.exact, Some(5400));
    assert_eq!(hour_of(&st, fall, 2).entries.len(), 2);
    // Another hour, by setting.
    st.settings.insert("dst_fall_hour".into(), "2".into());
    assert_eq!(hour_of(&st, fall, 1).entries.len(), 2);
    assert_eq!(hour_of(&st, fall, 2).entries.len(), 4);
    // The day scheduler generates through it.
    let r = schedule(
        &st,
        Range::new(DateHour::new(fall, 0), DateHour::new(fall, 3)).unwrap(),
        &RunOptions::default(),
        &mut SeededRng::new(1),
    );
    st.apply(&r.changes);
    assert_eq!(st.log[&DateHour::new(fall, 2)].entries.len(), 4);
    assert_eq!(
        st.log[&DateHour::new(fall, 2)]
            .entries
            .iter()
            .filter(|e| e.song.is_some())
            .count(),
        2
    );
}
