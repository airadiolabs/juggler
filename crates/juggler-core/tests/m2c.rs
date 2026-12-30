//! Milestone 2c fixtures (SPEC section 16): clock position rules, the fallback point, exact
//! times with Add/Drop, assignment grids, no-repeat and recycle.

use juggler_core::clock::{Breaknote, Clock, ClockPos, PosRules, parse_position};
use juggler_core::engine::{Range, RunOptions, schedule};
use juggler_core::library::Song;
use juggler_core::policy::{Category, Depth};
use juggler_core::rules::{PriorityList, RuleId, RuleRef};
use juggler_core::*;

fn sunday() -> Date {
    Date::from_ymd(2026, 10, 4).unwrap()
}

fn cat(c: char) -> CatCode {
    CatCode::new(c).unwrap()
}

fn id(n: u32) -> SongId {
    SongId::new(&n.to_string()).unwrap()
}

/// A station with categories A and S (pass 1), depth 1 on every level that has songs, and
/// a stopset breaknote #1 of no length.
struct Fx {
    st: StationState,
}

impl Fx {
    fn new() -> Fx {
        let mut st = StationState::default();
        for (i, c) in ['A', 'S'].into_iter().enumerate() {
            st.policy.categories.insert(
                cat(c),
                Category {
                    code: cat(c),
                    name: c.into(),
                    display_order: i as u16,
                    pass: Some(1),
                },
            );
        }
        st.breaknotes.insert(
            1,
            Breaknote {
                id: 1,
                text: "Stopset".into(),
                runtime: Runtime(0),
                stopset: true,
            },
        );
        Fx { st }
    }

    fn song(&mut self, n: u32, c: char, level: u8, f: impl FnOnce(&mut Song)) {
        let mut s = Song::new(
            id(n),
            &format!("T{n}"),
            &format!("A{n}"),
            cat(c),
            level,
            Runtime(200),
        );
        f(&mut s);
        let key = s.key();
        self.st.stacks.entry(key).or_default().push(s.id);
        self.st.library.insert(s.id, s);
        self.st.policy.set_mut(1).depth.insert(key, Depth::Count(1));
    }

    /// A clock from position texts, assigned in grid 1 at Sunday `hours`.
    fn clock(&mut self, code: &str, positions: &[&str], hours: &[u8]) {
        let code = ClockCode::parse(code).unwrap();
        let (positions, rules): (Vec<ClockPos>, Vec<PosRules>) =
            positions.iter().map(|p| parse_position(p).unwrap()).unzip();
        self.st.clocks.insert(
            code,
            Clock {
                code,
                name: "c".into(),
                positions,
                rules,
                artists: vec!["A2".into()],
                policy: None,
                floating: Default::default(),
                edited: None,
            },
        );
        for &h in hours {
            self.st.assignment.cells.insert((Weekday::Sun, h), code);
        }
    }

    fn list(&mut self, c: char, unbreakable: &[RuleId], breakable: &[RuleId]) {
        self.st.policy.set_mut(1).priorities.insert(
            cat(c),
            PriorityList {
                unbreakable: unbreakable.iter().map(|r| RuleRef::new(*r)).collect(),
                breakable: breakable.iter().map(|r| RuleRef::new(*r)).collect(),
            },
        );
    }

    fn run(&mut self, date: Date, from: u8, to: u8) -> juggler_core::engine::RunResult {
        let range = Range::new(DateHour::new(date, from), DateHour::new(date, to)).unwrap();
        let r = schedule(
            &self.st,
            range,
            &RunOptions::default(),
            &mut SeededRng::new(3),
        );
        self.st.apply(&r.changes);
        assert!(self.st.verify().is_empty(), "{:?}", self.st.verify());
        r
    }

    fn songs_at(&self, date: Date, hour: u8) -> Vec<Option<SongId>> {
        self.st.log[&DateHour::new(date, hour)]
            .entries
            .iter()
            .filter(|e| matches!(e.pos, ClockPos::Music { .. }))
            .map(|e| e.song.map(|s| s.0))
            .collect()
    }
}

#[test]
fn clock_opener_mood_sound_and_artist() {
    let mut f = Fx::new();
    f.song(1, 'A', 1, |_| {});
    f.song(2, 'A', 1, |s| {
        s.opener = Some("O".into());
        s.mood = Some(4);
        s.sound_codes = "W".into();
    });
    f.st.policy
        .set_mut(1)
        .depth
        .insert(LevelKey::new(cat('A'), 1), Depth::Count(2));
    for (rule, pos) in [
        (RuleId::ClockOpener, "A1{op=O}"),
        (RuleId::ClockMood, "A1{mo=3+}"),
        (RuleId::ClockSoundCodes, "A1{sc=W}"),
        (RuleId::ClockArtist, "A1{ar=0}"),
    ] {
        let mut g = Fx { st: f.st.clone() };
        g.clock("AA", &[pos], &[10]);
        g.list('A', &[rule], &[]);
        g.run(sunday(), 10, 10);
        assert_eq!(g.songs_at(sunday(), 10), [Some(id(2))], "{rule:?}");
    }
    // NOT *: a song with no opener at all.
    let mut g = Fx { st: f.st.clone() };
    g.st.library.get_mut(&id(1)).unwrap().opener = None;
    g.st.stacks
        .insert(LevelKey::new(cat('A'), 1), vec![id(2), id(1)]);
    g.clock("AA", &["A1{op=!*}"], &[10]);
    g.list('A', &[RuleId::ClockOpener], &[]);
    g.run(sunday(), 10, 10);
    assert_eq!(g.songs_at(sunday(), 10), [Some(id(1))]);
}

#[test]
fn combined_pattern_method() {
    let mut f = Fx::new();
    f.song(1, 'A', 1, |s| s.pattern = Some("3".into()));
    f.song(2, 'A', 1, |s| s.pattern = Some("2".into()));
    f.st.policy
        .set_mut(1)
        .depth
        .insert(LevelKey::new(cat('A'), 1), Depth::Count(2));
    f.clock("AA", &["A1{pa=5}"], &[10]);
    f.list('A', &[RuleId::ClockPattern], &[]);
    let mut normal = Fx { st: f.st.clone() };
    normal.run(sunday(), 10, 10);
    assert_eq!(
        normal.songs_at(sunday(), 10),
        [None],
        "Normal: pattern 5 exactly"
    );
    f.st.settings
        .insert("pattern_method".into(), "combined".into());
    f.run(sunday(), 10, 10);
    assert_eq!(
        f.songs_at(sunday(), 10),
        [Some(id(2))],
        "Combined: 5 is 1 or 2"
    );
}

#[test]
fn search_through_levels_with_the_fallback_point() {
    let mut f = Fx::new();
    f.song(1, 'A', 1, |_| {});
    f.song(2, 'A', 2, |s| s.opener = Some("O".into()));
    f.song(3, 'A', 3, |s| s.opener = Some("O".into()));
    f.clock("AA", &["A*{op=O}"], &[10]);
    // Clock Opener above the fallback point: level 1's song fails it.
    f.list(
        'A',
        &[],
        &[
            RuleId::ClockOpener,
            RuleId::FallbackPoint,
            RuleId::YesterdaySong,
        ],
    );
    let r = f.run(sunday(), 10, 10);
    assert_eq!(f.songs_at(sunday(), 10), [Some(id(2))]);
    let (_, a) = &r.audit[0];
    assert_eq!(a.fallback.as_deref(), Some("level 2"));
    assert_eq!(a.earlier.len(), 1, "level 1's song is kept in the audit");
    assert_eq!(a.key, Some(LevelKey::new(cat('A'), 2)));
}

#[test]
fn category_fallback_and_pattern_fallback() {
    let mut f = Fx::new();
    f.song(1, 'A', 1, |s| s.pattern = Some("2".into()));
    f.song(2, 'S', 1, |s| s.opener = Some("O".into()));
    let unbreakable = [RuleId::ClockOpener, RuleId::ClockPattern];
    // Category fallback: A1 fails Clock Opener (unbreakable); S1 takes the position.
    let mut g = Fx { st: f.st.clone() };
    g.clock("AA", &["A1{op=O;fb=S1}"], &[10]);
    g.list('A', &unbreakable, &[RuleId::FallbackPoint]);
    let r = g.run(sunday(), 10, 10);
    assert_eq!(g.songs_at(sunday(), 10), [Some(id(2))]);
    assert_eq!(r.audit[0].1.fallback.as_deref(), Some("fallback S1"));
    // Pattern fallback: pattern 3 asked, 2 accepted after the fallback point.
    let mut g = Fx { st: f.st.clone() };
    g.clock("AA", &["A1{pa=3/2}"], &[10]);
    g.list('A', &unbreakable, &[RuleId::FallbackPoint]);
    g.run(sunday(), 10, 10);
    assert_eq!(g.songs_at(sunday(), 10), [Some(id(1))]);
    // Without the marker on the list there is no fallback.
    let mut g = Fx { st: f.st.clone() };
    g.clock("AA", &["A1{pa=3/2}"], &[10]);
    g.list('A', &unbreakable, &[]);
    g.run(sunday(), 10, 10);
    assert_eq!(g.songs_at(sunday(), 10), [None]);
}

#[test]
fn use_policy_and_status() {
    let mut f = Fx::new();
    for n in 1..=4 {
        f.song(n, 'A', 1, |_| {});
    }
    f.clock(
        "AA",
        &["A1", "A1{st=unsch}", "A1{st=add1}", "A1{st=fixed}"],
        &[10],
    );
    f.run(sunday(), 10, 10);
    let got = f.songs_at(sunday(), 10);
    assert!(got[0].is_some() && got[3].is_some(), "{got:?}");
    assert!(
        got[1].is_none() && got[2].is_none(),
        "Unscheduled and Add stay empty"
    );
    // A clock's use-policy overrides the grid: policy 2 has no depth here.
    let mut g = Fx::new();
    g.song(1, 'A', 1, |_| {});
    g.clock("AA", &["A1"], &[11]);
    g.st.clocks
        .get_mut(&ClockCode::parse("AA").unwrap())
        .unwrap()
        .policy = Some(2);
    g.run(sunday(), 11, 11);
    assert_eq!(g.songs_at(sunday(), 11), [None]);
}

#[test]
fn exact_time_drops_and_adds() {
    // Runtimes 200 s. Too long: three songs before a 6:00 marker start it at 10:00; drop the
    // Drop positions, lowest order first, until it starts by 6:30.
    let mut f = Fx::new();
    for n in 1..=8 {
        f.song(n, 'A', 1, |_| {});
    }
    f.clock(
        "AA",
        &["A1{st=drop2}", "A1{st=drop1}", "A1", "#1{at=6:00}", "A1"],
        &[10],
    );
    let r = f.run(sunday(), 10, 10);
    assert_eq!(r.counters.dropped, 2);
    let h = &f.st.log[&DateHour::new(sunday(), 10)];
    assert_eq!(h.entries.len(), 3, "{h:?}");
    assert!(h.entries[0].rules.status == Default::default());
    // Too short: one song before a 10:00 marker; Add positions fill until it starts by 9:30.
    let mut g = Fx::new();
    for n in 1..=8 {
        g.song(n, 'A', 1, |_| {});
    }
    g.clock(
        "AA",
        &["A1", "A1{st=add2}", "A1{st=add1}", "#1{at=10:00}"],
        &[10],
    );
    g.run(sunday(), 10, 10);
    assert_eq!(
        g.songs_at(sunday(), 10)
            .iter()
            .filter(|s| s.is_some())
            .count(),
        3
    );
}

#[test]
fn assignment_grids_rotation_and_dates() {
    let mut f = Fx::new();
    f.song(1, 'A', 1, |_| {});
    f.song(2, 'S', 1, |_| {});
    f.clock("AA", &["A1"], &[10]);
    // Grid 2 holds clock SS at Sunday and Monday 10.
    let ss = ClockCode::parse("SS").unwrap();
    f.st.clocks.insert(
        ss,
        Clock::new(ss, "s", vec![parse_position("S1").unwrap().0]),
    );
    let mut g2 = juggler_core::clock::Assignment::default();
    g2.cells.insert((Weekday::Sun, 10), ss);
    g2.cells.insert((Weekday::Mon, 10), ss);
    f.st.grids.more.insert(2, g2);
    for day in [Weekday::Mon, Weekday::Tue] {
        f.st.assignment
            .cells
            .insert((day, 10), ClockCode::parse("AA").unwrap());
    }
    // Rotation 1, 2 from Sunday: Sunday uses grid 1, Monday grid 2.
    f.st.grids.rotation = vec![1, 2];
    f.st.grids.anchor = sunday();
    let at = |d: Date| f.st.clock_at(DateHour::new(d, 10)).unwrap();
    assert_eq!(at(sunday()).as_str(), "AA");
    assert_eq!(at(sunday().add_days(1)).as_str(), "SS");
    assert_eq!(at(sunday().add_days(2)).as_str(), "AA");
    // A dated override wins.
    f.st.grids.dates.insert(sunday(), 2);
    assert_eq!(
        f.st.clock_at(DateHour::new(sunday(), 10)).unwrap().as_str(),
        "SS"
    );
    f.run(sunday(), 10, 10);
    assert_eq!(f.st.log[&DateHour::new(sunday(), 10)].clock.as_str(), "SS");
}

#[test]
fn no_repeat_is_automatic_and_unbreakable() {
    let mut f = Fx::new();
    f.song(1, 'A', 1, |_| {});
    f.song(2, 'A', 1, |_| {});
    f.clock("AA", &["A1", "A1", "A1"], &[10]);
    // Sunday 10:00 is period A.
    f.st.no_repeat.on = true;
    f.st.no_repeat.cells[Weekday::Sun.index()][10] = 1;
    let r = f.run(sunday(), 10, 10);
    assert_eq!(
        f.songs_at(sunday(), 10),
        [Some(id(1)), Some(id(2)), None],
        "two songs, three positions, one period"
    );
    let (_, a) = r.audit.last().unwrap();
    assert!(
        a.tested[0]
            .failures
            .iter()
            .any(|f| f.0.rule == RuleId::NoRepeat && f.1),
        "{a:?}"
    );
}

#[test]
fn recycle_puts_the_from_range_on_top_and_restores() {
    let mut f = Fx::new();
    for n in 1..=6 {
        f.song(n, 'A', 1, |_| {});
    }
    f.clock("AA", &["A1"], &[]);
    let aa = ClockCode::parse("AA").unwrap();
    for day in [Weekday::Sat, Weekday::Sun] {
        for h in 0..24 {
            f.st.assignment.cells.insert((day, h), aa);
        }
    }
    let saturday = sunday().add_days(-1);
    f.run(saturday, 9, 10); // plays songs 1 and 2
    assert_eq!(f.songs_at(saturday, 9), [Some(id(1))]);
    f.st.recycle = juggler_core::rotation::Recycle {
        on: true,
        cats: [cat('A')].into(),
        from: (9, 10),
        into: (0, 1),
        ..Default::default()
    };
    let before = f.st.stacks[&LevelKey::new(cat('A'), 1)].clone();
    f.run(sunday(), 0, 1);
    // Yesterday's 9–10 songs come back first, in the order they played.
    assert_eq!(f.songs_at(sunday(), 0), [Some(id(1))]);
    assert_eq!(f.songs_at(sunday(), 1), [Some(id(2))]);
    // Restore: the stack is as it was before the into range.
    assert_eq!(f.st.stacks[&LevelKey::new(cat('A'), 1)], before);
}

#[test]
fn repeat_hours_copies_songs_in_order() {
    use juggler_core::report::{RepeatPeriod, repeat_hours};
    let mut f = Fx::new();
    for n in 1..=6 {
        f.song(n, 'A', 1, |_| {});
    }
    f.clock("AA", &["A1", "#1", "A1"], &[10, 11]);
    f.st.assignment
        .cells
        .insert((Weekday::Mon, 0), ClockCode::parse("AA").unwrap());
    f.run(sunday(), 10, 11);
    let monday = sunday().add_days(1);
    let cs = repeat_hours(
        &f.st,
        &[RepeatPeriod {
            from: DateHour::new(sunday(), 10),
            to: DateHour::new(sunday(), 10),
            target: DateHour::new(monday, 0),
        }],
        false,
    );
    f.st.apply(&cs);
    assert_eq!(f.songs_at(monday, 0), f.songs_at(sunday(), 10));
    assert!(f.st.verify().is_empty());
}

#[test]
fn fallback_point_goes_among_the_breakable_rules() {
    let above = PriorityList {
        unbreakable: vec![RuleRef::new(RuleId::FallbackPoint)],
        breakable: vec![],
    };
    assert!(above.validate().is_err());
    let below = PriorityList {
        unbreakable: vec![],
        breakable: vec![RuleRef::new(RuleId::FallbackPoint)],
    };
    assert_eq!(below.validate(), Ok(()));
}
