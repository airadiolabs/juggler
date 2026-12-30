//! Milestone 5d fixtures (SPEC section 31): triplets, the schedule summary, the clock analysis and
//! a special artist's play history.

use juggler_core::clock::{Breaknote, Clock, ClockPos};
use juggler_core::engine::{Audit, Outcome, Tested};
use juggler_core::library::Song;
use juggler_core::log::{Entry, GeneratedHour, Placed};
use juggler_core::policy::Category;
use juggler_core::policytools::*;
use juggler_core::rules::{EnergySettings, RuleId, RuleRef};
use juggler_core::*;

fn energy(min: u8, max: u8, down: u8, up: u8, row: [u8; 5]) -> EnergySettings {
    EnergySettings {
        max_in_row: row.map(Some),
        total_min: min,
        total_max: max,
        step_up: up,
        step_down: down,
    }
}

#[test]
fn energy_and_mood_triplets_match_the_worked_example() {
    // The example carries in-a-row limits that its printed rows leave out (Q-144).
    let t = triplets(&energy(7, 13, 2, 3, [1, 1, 2, 2, 1]));
    assert_eq!(t.len(), 57);
    assert_eq!(t[0], [1, 2, 4]);
    assert_eq!(t[56], [5, 4, 4]);
    let (counts, pct) = optimum(&t);
    assert_eq!(counts, [16, 29, 51, 49, 26]);
    assert_eq!(pct, [9, 16, 29, 28, 15]);
    let t = triplets(&energy(9, 12, 2, 4, [1, 1, 1, 2, 2]));
    assert_eq!(t.len(), 37);
    let (counts, pct) = optimum(&t);
    assert_eq!(counts, [8, 18, 27, 33, 25]);
    assert_eq!(pct, [7, 16, 24, 29, 22]);
    // Value 4 at most once in a row.
    let mut e = energy(7, 13, 2, 3, [3; 5]);
    e.max_in_row[3] = Some(1);
    assert!(
        triplets(&e)
            .iter()
            .all(|t| !t.windows(2).any(|w| w == [4, 4]))
    );
    let text = triplet_report(1, "Energy", &energy(7, 13, 2, 3, [1, 1, 2, 2, 1]));
    assert!(
        text.iter()
            .any(|l| l.contains("Optimal percentage") && l.contains("29%"))
    );
}

fn cat(c: char) -> CatCode {
    CatCode::new(c).unwrap()
}

#[test]
fn schedule_summary_counts_each_song_once() {
    let mut st = StationState::default();
    st.policy.categories.insert(
        cat('A'),
        Category {
            code: cat('A'),
            name: "Power".into(),
            display_order: 0,
            pass: Some(2),
        },
    );
    let id = |n: u32| SongId::new(&n.to_string()).unwrap();
    let artist = RuleRef::new(RuleId::ArtistSeparation);
    let mood = RuleRef::new(RuleId::Mood);
    let day = Date::from_ymd(2026, 10, 12).unwrap();
    let tested = |n: u32, fails: Vec<RuleRef>| Tested {
        song: id(n),
        failures: fails.into_iter().map(|r| (r, false)).collect(),
        overdue: false,
    };
    let a = Audit {
        pass: 2,
        key: Some(LevelKey::new(cat('A'), 1)),
        depth: 5,
        tested: vec![
            tested(1, vec![artist, mood]),
            tested(2, vec![artist]),
            tested(3, vec![mood]),
            tested(4, vec![]),
        ],
        dropped: None,
        outcome: Outcome::Placed(id(4)),
        overridden: false,
        fallback: None,
        earlier: vec![],
    };
    st.audits.insert((DateHour::new(day, 9), 0), a);
    let text = schedule_summary(&st, day, day).join("\n");
    assert!(text.contains("Summary for scheduling pass 2"), "{text}");
    let line = |name: &str| {
        text.lines()
            .find(|l| l.starts_with(name))
            .unwrap_or_else(|| panic!("{name} in {text}"))
            .split_whitespace()
            .last()
            .unwrap()
            .to_string()
    };
    assert_eq!(line("Artist Separation"), "2");
    assert_eq!(line("Mood"), "1");
    assert_eq!(line("Total Rejections"), "3");
    assert_eq!(line("Scheduled Not Dropping Rules"), "1");
    assert!(text.contains("Level 1    1"), "{text}");
}

#[test]
fn clock_analysis_counts() {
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
    }
    st.breaknotes.insert(
        1,
        Breaknote {
            id: 1,
            text: "Spots".into(),
            runtime: Runtime(120),
            stopset: true,
        },
    );
    let m = |l| ClockPos::Music {
        cat: cat('A'),
        level: Some(l),
    };
    let c = Clock::new(
        ClockCode::parse("AA").unwrap(),
        "Test",
        vec![
            m(1),
            m(2),
            m(1),
            ClockPos::Breaknote(1),
            ClockPos::Float,
            ClockPos::Twofer,
        ],
    );
    let k = clock_counts(&st, &c);
    assert_eq!((k.music, k.events, k.total()), (5, 1, 6));
    assert_eq!((k.floating, k.twofer, k.stopsets), (1, 1, 1));
    assert_eq!(k.cats[&'A'], [2, 1, 0, 0]);
    let text = clock_report(&st, &c).join("\n");
    assert!(text.contains("Total        6"), "{text}");
}

#[test]
fn special_artist_play_history() {
    let mut st = StationState::default();
    let s = Song::new(
        SongId::new("7").unwrap(),
        "Hit",
        "Ann",
        cat('A'),
        1,
        Runtime(200),
    );
    st.library.insert(s.id, s);
    for d in [10, 11, 12] {
        let mut gh = GeneratedHour::plain(ClockCode::parse("AA").unwrap(), &[]);
        gh.entries.push(Entry {
            pos: ClockPos::Music {
                cat: cat('A'),
                level: Some(1),
            },
            rules: Default::default(),
            song: Some((SongId::new("7").unwrap(), Placed::Automatic)),
            dropped: None,
        });
        st.log
            .insert(DateHour::new(Date::from_ymd(2026, 10, d).unwrap(), 9), gh);
    }
    let plays = artist_plays(&st, "Ann");
    assert_eq!(plays.len(), 3);
    assert_eq!(plays[0].at.date, Date::from_ymd(2026, 10, 12).unwrap());
    assert_eq!(plays[0].turnover, Some(1440));
    assert_eq!(plays[2].turnover, None);
    let text = artist_play_report(&st, "Ann").join("\n");
    assert!(text.contains("Average turnover: 1Dy  0Hr  0Mn"), "{text}");
}
