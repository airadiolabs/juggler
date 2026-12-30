//! Milestone 2b fixtures that need the whole engine (SPEC section 15).

use juggler_core::clock::{Clock, ClockPos};
use juggler_core::engine::{Range, RunOptions, schedule};
use juggler_core::library::Song;
use juggler_core::log::{Entry, GeneratedHour, Placed};
use juggler_core::policy::{Category, Depth};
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

/// Category A with songs 1 and 2 in that stack order, depth 2, one position at Sunday 10:00.
/// Song 1 played Saturday at `played` past midnight. Yesterday Song 1:15 and Maximum
/// Separation `max` on level 1; the list has the override marker above Yesterday Song.
fn run(played: u32, max: u32) -> SongId {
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
    let key = LevelKey::new(a(), 1);
    for n in [1, 2] {
        let s = Song::new(
            id(n),
            &format!("S{n}"),
            &format!("A{n}"),
            a(),
            1,
            Runtime(180),
        );
        st.library.insert(id(n), s);
        st.stacks.entry(key).or_default().push(id(n));
    }
    let p = st.policy.set_mut(1);
    p.depth.insert(key, Depth::Count(2));
    p.rules.yesterday.insert(a(), 75 * 60);
    p.rules.max_separation.insert(key, max);
    p.priorities.insert(
        a(),
        PriorityList {
            unbreakable: vec![],
            breakable: vec![
                RuleRef::new(RuleId::MaxSeparationOverride),
                RuleRef::new(RuleId::YesterdaySong),
            ],
        },
    );
    let code = ClockCode::parse("AA").unwrap();
    let pos = ClockPos::Music {
        cat: a(),
        level: Some(1),
    };
    st.clocks.insert(
        code,
        Clock {
            rules: Vec::new(),
            artists: Vec::new(),
            policy: None,
            code,
            name: "A".into(),
            positions: vec![pos],
            floating: Default::default(),
            edited: None,
        },
    );
    st.assignment.cells.insert((Weekday::Sun, 10), code);
    // Saturday's play of song 1, as the only position of its hour.
    let sat = DateHour::new(sunday().add_days(-1), (played / 3600) as u8);
    let mut entries = Vec::new();
    if !played.is_multiple_of(3600) {
        let n = 1;
        st.breaknotes.insert(
            n,
            juggler_core::clock::Breaknote {
                id: n,
                text: "fill".into(),
                runtime: Runtime(played % 3600),
                stopset: false,
            },
        );
        entries.push(Entry {
            rules: Default::default(),
            pos: ClockPos::Breaknote(n),
            song: None,
            dropped: None,
        });
    }
    entries.push(Entry {
        rules: Default::default(),
        pos,
        song: Some((id(1), Placed::Manual)),
        dropped: None,
    });
    st.log.insert(
        sat,
        GeneratedHour {
            artists: Vec::new(),
            policy: None,
            clock: code,
            entries,
        },
    );
    let at = DateHour::new(sunday(), 10);
    let r = schedule(
        &st,
        Range::new(at, at).unwrap(),
        &RunOptions::default(),
        &mut SeededRng::new(1),
    );
    st.apply(&r.changes);
    let audit = &st.audits[&(at, 0)];
    let placed = st.log[&at].entries[0].song.unwrap().0;
    if placed == id(1) {
        assert!(audit.overridden, "{audit:?}");
        assert_eq!(audit.dropped, Some(RuleRef::new(RuleId::YesterdaySong)));
        let rounds = juggler_core::engine::audit_rounds(audit, &st.policy.set(1).priorities[&a()]);
        assert!(
            rounds.join("\n").contains("maximum separation override"),
            "{rounds:?}"
        );
    }
    placed
}

#[test]
fn maximum_separation_override_fixture() {
    // Song 1 played Saturday 10:30, 23:30 ago, and fails Yesterday Song at Sunday 10:00. With a
    // 20-hour maximum separation it is overdue and Yesterday Song is below the marker: it is
    // scheduled ahead of song 2, which fails nothing.
    assert_eq!(run(10 * 3600 + 1800, 20 * 3600), id(1));
    // With 24 hours it is not overdue, so song 2 is scheduled.
    assert_eq!(run(10 * 3600 + 1800, 24 * 3600), id(2));
}
