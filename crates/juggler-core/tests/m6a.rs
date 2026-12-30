//! Milestone 6a fixtures (SPEC section 33): copying songs, clocks and hours across stations.

use juggler_core::clock::{Breaknote, Clock, ClockPos, PosRules};
use juggler_core::library::{Alternate, Song};
use juggler_core::log::{Entry, GeneratedHour, Placed};
use juggler_core::policy::Category;
use juggler_core::report::RepeatPeriod;
use juggler_core::transfer::*;
use juggler_core::*;

fn cat(c: char) -> CatCode {
    CatCode::new(c).unwrap()
}

fn id(n: u32) -> SongId {
    SongId::new(&n.to_string()).unwrap()
}

fn today() -> Date {
    Date::from_ymd(2026, 10, 12).unwrap()
}

fn station(cats: &[char], songs: &[(u32, char)]) -> StationState {
    let mut st = StationState::default();
    for c in cats {
        st.policy.categories.insert(
            cat(*c),
            Category {
                code: cat(*c),
                name: c.to_string(),
                display_order: 0,
                pass: Some(1),
            },
        );
    }
    for (n, c) in songs {
        let s = Song::new(
            id(*n),
            &format!("T{n}"),
            &format!("A{n}"),
            cat(*c),
            1,
            Runtime(200),
        );
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    }
    st
}

#[test]
fn copying_songs() {
    let mut src = station(&['A', 'C'], &[(1, 'A'), (2, 'C'), (3, 'A')]);
    {
        let s = src.library.get_mut(&id(1)).unwrap();
        s.notes = vec![4];
        s.alternate = Some(Alternate {
            cat: cat('C'),
            level: 1,
            grid: 1,
        });
        s.extra.set(5, "Harbor").unwrap();
    }
    let dst = station(&['A', 'B'], &[(3, 'B'), (9, 'B')]);
    let ids = [id(1), id(2), id(3)];
    let (cs, report) = copy_songs(&src, &dst, &ids, None, Conflict::Skip, today());
    let mut out = dst.clone();
    out.apply(&cs);
    let s = &out.library[&id(1)];
    assert!(s.notes.is_empty() && s.alternate.is_none());
    assert_eq!(s.extra.get(5), "Harbor");
    assert_eq!(
        out.stacks[&LevelKey::new(cat('A'), 1)][0],
        id(1),
        "top of the stack"
    );
    assert!(
        !out.library.contains_key(&id(2)),
        "no category C in the target"
    );
    assert_eq!(out.library[&id(3)].category, cat('B'), "ID taken: skipped");
    assert!(
        report.iter().any(|l| l.contains("no category C")),
        "{report:?}"
    );
    assert!(out.verify().is_empty(), "{:?}", out.verify());
    // Overwrite and next number.
    let (cs, _) = copy_songs(&src, &dst, &[id(3)], None, Conflict::Overwrite, today());
    let mut over = dst.clone();
    over.apply(&cs);
    assert_eq!(over.library[&id(3)].category, cat('A'));
    assert!(over.verify().is_empty(), "{:?}", over.verify());
    let (cs, _) = copy_songs(&src, &dst, &[id(3)], None, Conflict::NextNumber, today());
    let mut next = dst.clone();
    next.apply(&cs);
    assert_eq!(next.library[&id(10)].title, "T3");
    assert_eq!(next.library[&id(3)].category, cat('B'));
    // Into one category and level.
    let (cs, _) = copy_songs(
        &src,
        &dst,
        &[id(2)],
        Some(LevelKey::new(cat('B'), 2)),
        Conflict::Skip,
        today(),
    );
    let mut into = dst.clone();
    into.apply(&cs);
    assert_eq!(into.library[&id(2)].key(), LevelKey::new(cat('B'), 2));
}

#[test]
fn copying_clocks() {
    let mut src = station(&['A', 'C'], &[]);
    src.breaknotes.insert(
        4,
        Breaknote {
            id: 4,
            text: "Spots".into(),
            runtime: Runtime(120),
            stopset: true,
        },
    );
    let a = ClockPos::Music {
        cat: cat('A'),
        level: Some(1),
    };
    let c = ClockPos::Music {
        cat: cat('C'),
        level: Some(1),
    };
    let good = ClockCode::parse("AA").unwrap();
    let bad = ClockCode::parse("CC").unwrap();
    src.clocks.insert(
        good,
        Clock::new(good, "Good", vec![a, ClockPos::Breaknote(4)]),
    );
    src.clocks.insert(bad, Clock::new(bad, "Bad", vec![c]));
    let dst = station(&['A'], &[]);
    let (cs, report) = copy_clocks(&src, &dst, &[good, bad], false);
    let mut out = dst.clone();
    out.apply(&cs);
    assert!(out.clocks.contains_key(&good) && !out.clocks.contains_key(&bad));
    assert_eq!(out.breaknotes[&4].text, "Spots");
    assert!(
        report.iter().any(|l| l.contains("no category C")),
        "{report:?}"
    );
}

fn hour(st: &mut StationState, at: DateHour, songs: &[Option<u32>]) {
    let mut gh = GeneratedHour::plain(ClockCode::parse("AA").unwrap(), &[]);
    for s in songs {
        gh.entries.push(Entry {
            pos: ClockPos::Music {
                cat: cat('A'),
                level: Some(1),
            },
            rules: PosRules::default(),
            song: s.map(|n| (id(n), Placed::Automatic)),
            dropped: None,
        });
    }
    st.log.insert(at, gh);
}

#[test]
fn simulcast_and_repeat() {
    let mut src = station(&['A'], &[(1, 'A'), (2, 'A'), (3, 'A')]);
    let mut dst = station(&['A'], &[(1, 'A'), (3, 'A')]);
    let nine = DateHour::new(today(), 9);
    let ten = DateHour::new(today(), 10);
    hour(&mut src, nine, &[Some(1), Some(2), Some(3)]);
    hour(&mut src, ten, &[Some(1)]);
    hour(&mut dst, nine, &[None, None, None]);
    hour(&mut dst, ten, &[None]);
    let mut grid = [[false; 24]; 7];
    grid[today().weekday().index()][9] = true;
    let c = HourCopy {
        periods: simulcast_periods(today(), today(), &grid),
        events: false,
        update: true,
        exclude: Default::default(),
    };
    let (cs, unmatched) = copy_hours(&src, &dst, &c);
    let mut out = dst.clone();
    out.apply(&cs);
    let songs: Vec<Option<SongId>> = out.log[&nine]
        .entries
        .iter()
        .map(|e| e.song.map(|s| s.0))
        .collect();
    assert_eq!(songs, vec![Some(id(1)), Some(id(3)), None]);
    assert_eq!(unmatched, vec![id(2)]);
    assert!(
        out.log[&ten].entries[0].song.is_none(),
        "10:00 is not in the grid"
    );
    assert!(out.verify().is_empty(), "{:?}", out.verify());
    // Repeat across: 9–10 to 21.
    let c = HourCopy {
        periods: vec![RepeatPeriod {
            from: nine,
            to: ten,
            target: DateHour::new(today(), 21),
        }],
        ..Default::default()
    };
    hour(&mut dst, DateHour::new(today(), 21), &[None, None]);
    hour(&mut dst, DateHour::new(today(), 22), &[None]);
    let (cs, _) = copy_hours(&src, &dst, &c);
    let mut out = dst.clone();
    out.apply(&cs);
    assert_eq!(
        out.log[&DateHour::new(today(), 21)].entries[0]
            .song
            .map(|s| s.0),
        Some(id(1))
    );
    assert_eq!(
        out.log[&DateHour::new(today(), 22)].entries[0]
            .song
            .map(|s| s.0),
        Some(id(1))
    );
}

/// The Copy into column: each song may take another ID, category, level or packet.
#[test]
fn copying_songs_into_other_ids_and_levels() {
    let src = station(&['A'], &[(1, 'A'), (2, 'A')]);
    let dst = station(&['A', 'C'], &[]);
    let rows = vec![
        (
            id(1),
            Some(CopyInto {
                id: id(501),
                cat: cat('C'),
                level: 2,
                packet: None,
            }),
        ),
        (id(2), None),
    ];
    let (cs, report) = copy_songs_into(&src, &dst, &rows, Conflict::Skip, today());
    let mut after = dst.clone();
    after.apply(&cs);
    let s = &after.library[&id(501)];
    assert_eq!((s.category, s.level, s.title.as_str()), (cat('C'), 2, "T1"));
    assert!(!after.library.contains_key(&id(1)), "{report:?}");
    assert_eq!(after.library[&id(2)].category, cat('A'));
    assert_eq!(after.stacks[&LevelKey::new(cat('C'), 2)], vec![id(501)]);
}
