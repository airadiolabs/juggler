//! Milestone 2e fixtures (SPEC section 18): log rows, log formats, automation file names and
//! as-run reconciliation.

use juggler_core::asrun::{self, Play, SongRef};
use juggler_core::clock::{Breaknote, ClockPos, PosRules};
use juggler_core::library::Song;
use juggler_core::log::{Entry, GeneratedHour, Placed};
use juggler_core::logformat::{
    self, BreakItem, LogFormat, LogFormats, Placement, Punct, SongItem, Which,
};
use juggler_core::logrows;
use juggler_core::policy::Category;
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

/// Category A; songs 1–9 of 3:00 (song n has address `AUTO-n`); breaknote #1 a 2:00 stopset.
fn station() -> StationState {
    let mut st = StationState::default();
    st.info.call_letters = "WSPL-FM".into();
    st.policy.categories.insert(
        cat('A'),
        Category {
            code: cat('A'),
            name: "A".into(),
            display_order: 0,
            pass: Some(1),
        },
    );
    for n in 1..=9 {
        let mut s = Song::new(
            id(n),
            &format!("Title {n}"),
            &format!("Artist {n}"),
            cat('A'),
            1,
            Runtime(180),
        );
        s.address = Some(format!("AUTO-{n}"));
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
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
    st
}

fn music() -> ClockPos {
    ClockPos::Music {
        cat: cat('A'),
        level: Some(1),
    }
}

/// An hour of `songs` (0 = empty) with breaknote #1 after the second position.
fn hour(st: &mut StationState, h: u8, songs: &[u32]) {
    let mut gh = GeneratedHour::plain(ClockCode::parse("AA").unwrap(), &[]);
    for (i, n) in songs.iter().enumerate() {
        gh.entries.push(Entry {
            pos: music(),
            rules: PosRules::default(),
            song: (*n > 0).then(|| (id(*n), Placed::Automatic)),
            dropped: None,
        });
        if i == 1 {
            gh.entries.push(Entry {
                pos: ClockPos::Breaknote(1),
                rules: PosRules::default(),
                song: None,
                dropped: None,
            });
        }
    }
    st.log.insert(DateHour::new(monday(), h), gh);
}

// ---------------------------------------------------------------- log rows

#[test]
fn exact_times_restart_the_clock_and_gap_is_positive_late() {
    let mut st = station();
    hour(&mut st, 9, &[1, 2, 3]);
    // The breaknote should start at 5:00; it airs at 6:00 (two 3:00 songs before it).
    let at = DateHour::new(monday(), 9);
    st.log.get_mut(&at).unwrap().entries[2].rules.exact = Some(300);
    let rows = logrows::day(&st, monday());
    assert_eq!(rows.len(), 4);
    let b = &rows[2];
    assert_eq!((b.air, b.exact_air), (360, 300));
    assert_eq!(b.gap, Some(60));
    assert_eq!(b.air_sweep, Some(360));
    // The song after it follows the exact time.
    assert_eq!((rows[3].air, rows[3].exact_air), (480, 420));
    assert_eq!(rows[3].music, Some(3));
    // Without an exact time the gap measures against the end of the hour: 8:00 is early.
    st.log.get_mut(&at).unwrap().entries[2].rules.exact = None;
    let rows = logrows::day(&st, monday());
    assert_eq!(rows[2].gap, Some(480 - 3600));
}

// ---------------------------------------------------------------- log formats

fn simple_format() -> LogFormat {
    LogFormat {
        song: vec![
            Placement {
                item: SongItem::AirMinSec,
                line: 1,
                col: 1,
                len: 5,
            },
            Placement {
                item: SongItem::Id,
                line: 1,
                col: 7,
                len: 4,
            },
            Placement {
                item: SongItem::Title,
                line: 1,
                col: 12,
                len: 8,
            },
            Placement {
                item: SongItem::Runtime,
                line: 1,
                col: 21,
                len: 5,
            },
            Placement {
                item: SongItem::Artist2,
                line: 2,
                col: 12,
                len: 10,
            },
        ],
        song_punct: vec![Punct {
            ch: '|',
            line: 1,
            col: 6,
            count: 1,
        }],
        brk: vec![
            Placement {
                item: BreakItem::Text,
                line: 1,
                col: 3,
                len: 10,
            },
            Placement {
                item: BreakItem::Gap,
                line: 1,
                col: 14,
                len: 6,
            },
        ],
        brk_punct: vec![Punct {
            ch: '*',
            line: 1,
            col: 1,
            count: 1,
        }],
        header: [
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            "@KKKKKKK @H@A @WWWWWWWWW @M-@D-@YYYY".into(),
            "@O".into(),
        ],
        footer: "Total @IIII music @UUUU".into(),
        unscheduled: true,
        ..LogFormat::blank("Test")
    }
}

#[test]
fn a_format_draws_items_punctuation_header_and_footer() {
    let mut st = station();
    hour(&mut st, 9, &[1, 0, 3]);
    st.library.get_mut(&id(3)).unwrap().artist2 = Some("Guest".into());
    let mut formats = LogFormats::default();
    formats.sets[1] = simple_format();
    let range = analysis::Range::days(monday(), monday());
    let text = logformat::render(&st, &formats, &range, Which::Format(1), true);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines,
        vec![
            "WSPL-FM   9AM Monday     10-05-2026",
            "AA",
            "00:00|1    Title 1   3:00",
            "* Unscheduled Song * (Category A, Level 1)",
            "* Spots      -52:00",
            "08:00|3    Title 3   3:00",
            "           Guest",
            "Total 11:00 music  6:00",
        ]
    );
}

#[test]
fn empty_lines_are_left_out_and_long_hours_page() {
    let mut st = station();
    hour(&mut st, 9, &[1, 2, 3, 4, 5, 6]);
    let mut f = simple_format();
    f.unscheduled = false;
    f.page_lines = 20;
    f.after_header = 1;
    let mut formats = LogFormats::default();
    formats.sets[1] = f;
    let range = analysis::Range::days(monday(), monday());
    let text = logformat::render(&st, &formats, &range, Which::Format(1), true);
    // 2 header + 1 blank + 7 items + 1 footer = 11 lines on a 20-line page: no artist-2 lines.
    assert_eq!(text.matches('\u{c}').count(), 1);
    assert!(!text.contains("Guest"));
    let mut f = formats.sets[1].clone();
    f.page_lines = 8; // room for 4 body lines a page
    formats.sets[1] = f;
    let text = logformat::render(&st, &formats, &range, Which::Format(1), true);
    assert_eq!(text.matches('\u{c}').count(), 2);
    assert_eq!(text.matches("WSPL-FM").count(), 2);
    // Without paging (an automation file): one header, no form feeds.
    let text = logformat::render(&st, &formats, &range, Which::Format(1), false);
    assert_eq!(text.matches('\u{c}').count(), 0);
    assert_eq!(text.matches("WSPL-FM").count(), 1);
}

#[test]
fn the_grid_picks_formats_and_blank_hours_print_nothing() {
    let mut st = station();
    hour(&mut st, 9, &[1, 2]);
    hour(&mut st, 10, &[3, 4]);
    let mut formats = LogFormats::default();
    formats.sets[1] = simple_format();
    let mut two = simple_format();
    two.header[6] = "FORMAT TWO".into();
    formats.sets[2] = two;
    formats.grid = [[1; 24]; 7];
    formats.grid[0][10] = 2;
    formats.grid[0][9] = 0;
    let range = analysis::Range::days(monday(), monday());
    let text = logformat::render(&st, &formats, &range, Which::Grid, true);
    assert!(!text.contains("Title 1"));
    assert!(text.contains("FORMAT TWO") && text.contains("Title 3"));
}

#[test]
fn shipped_formats_render_and_round_trip_as_text() {
    let mut st = station();
    hour(&mut st, 9, &[1, 2, 3]);
    let formats = LogFormats::default();
    let range = analysis::Range::days(monday(), monday());
    for which in [
        Which::Worksheet,
        Which::Format(1),
        Which::Format(2),
        Which::Format(3),
    ] {
        let text = logformat::render(&st, &formats, &range, which, true);
        if which == Which::Format(3) {
            assert!(!text.contains("Title 1"), "format 3 ships blank");
        } else {
            assert!(text.contains("Title 1"), "{which:?}:\n{text}");
        }
    }
    for f in formats.sets.iter().chain([&simple_format()]) {
        assert_eq!(LogFormat::parse(&f.encode()).unwrap(), *f);
    }
}

#[test]
fn automation_file_names() {
    let st = station();
    let d = monday();
    assert_eq!(logformat::file_name(&st, "@Y@M@D.MUS", d), "261005.MUS");
    assert_eq!(
        logformat::file_name(&st, "@YYYY-@M-@D.txt", d),
        "2026-10-05.txt"
    );
    assert_eq!(
        logformat::file_name(&st, "@KKKKKKK@WW.LOG", d),
        "WSPL-FM_MON.LOG"
    );
    assert_eq!(
        logformat::file_name(&st, "logs/@WWWWWWWW", d),
        "logs/MONDAY"
    );
    assert_eq!(logformat::file_name(&st, "a@Zb", d), "a@Zb");
}

// ---------------------------------------------------------------- as-run

fn play(h: u8, m: u8, n: u32) -> Play {
    Play {
        date: monday(),
        secs: h as u32 * 3600 + m as u32 * 60,
        song: SongRef::Id(n.to_string()),
    }
}

fn songs_at(st: &StationState, h: u8) -> Vec<Option<(u32, Placed)>> {
    st.log[&DateHour::new(monday(), h)]
        .entries
        .iter()
        .filter(|e| matches!(e.pos, ClockPos::Music { .. }))
        .map(|e| e.song.map(|(i, p)| (i.as_str().parse().unwrap(), p)))
        .collect()
}

#[test]
fn as_run_equal_to_the_log_changes_nothing() {
    let mut st = station();
    hour(&mut st, 9, &[1, 2, 3]);
    let (cs, sum) = asrun::reconcile(&st, &[play(9, 0, 1), play(9, 3, 2), play(9, 8, 3)]).unwrap();
    assert!(cs.is_empty(), "{cs:?}");
    assert_eq!((sum.hours, sum.unchanged, sum.placed), (1, 3, 0));
}

#[test]
fn missing_extra_and_swapped_songs() {
    let mut st = station();
    hour(&mut st, 9, &[1, 2, 3]);
    hour(&mut st, 10, &[4, 5]);
    let stack_before = st.stacks[&LevelKey::new(cat('A'), 1)].clone();
    // Hour 9: song 2 did not air. Hour 10: 5 and 4 swapped, then 7 was added.
    let plays = [
        play(9, 0, 1),
        play(9, 6, 3),
        play(10, 0, 5),
        play(10, 3, 4),
        play(10, 7, 7),
    ];
    let (cs, sum) = asrun::reconcile(&st, &plays).unwrap();
    st.apply(&cs);
    assert_eq!(
        songs_at(&st, 9),
        vec![Some((1, Placed::Automatic)), Some((3, Placed::Reconciled))]
    );
    // The breaknote is untouched.
    assert!(
        st.log[&DateHour::new(monday(), 9)]
            .entries
            .iter()
            .any(|e| e.pos == ClockPos::Breaknote(1))
    );
    assert_eq!(
        songs_at(&st, 10),
        vec![
            Some((5, Placed::Reconciled)),
            Some((4, Placed::Reconciled)),
            Some((7, Placed::Reconciled))
        ]
    );
    assert_eq!((sum.hours, sum.added, sum.removed), (2, 1, 1));
    // Song 2 stays in its stack where it was; 7 moved down as played.
    let stack = &st.stacks[&LevelKey::new(cat('A'), 1)];
    let pos = |s: &[SongId], n| s.iter().position(|x| *x == id(n)).unwrap();
    assert_eq!(pos(stack, 2), pos(&stack_before, 2));
    assert_eq!(stack.last(), Some(&id(7)));
    assert!(st.verify().is_empty(), "{:?}", st.verify());
}

#[test]
fn addresses_find_songs_and_problems_refuse_the_batch() {
    let mut st = station();
    hour(&mut st, 9, &[1, 2]);
    let by_address = Play {
        song: SongRef::Address("AUTO-6".into()),
        ..play(9, 3, 0)
    };
    let (cs, _) = asrun::reconcile(&st, &[play(9, 0, 1), by_address.clone()]).unwrap();
    let mut after = st.clone();
    after.apply(&cs);
    assert_eq!(songs_at(&after, 9)[1], Some((6, Placed::Reconciled)));
    let errs = asrun::reconcile(&st, &[play(9, 0, 1), play(9, 3, 99), play(11, 0, 1)]).unwrap_err();
    assert_eq!(errs.len(), 2, "{errs:?}");
    assert!(errs[0].contains("99"), "{errs:?}");
    assert!(errs[1].contains("11"), "{errs:?}");
}

#[test]
fn as_run_csv() {
    let text = "date,time,id,address\n2026-10-05,09:00,1,\n2026-10-05,09:03:30,,AUTO-2\n";
    let plays = asrun::parse_csv(text).unwrap();
    assert_eq!(plays.len(), 2);
    assert_eq!(plays[1].secs, 9 * 3600 + 3 * 60 + 30);
    assert_eq!(plays[1].song, SongRef::Address("AUTO-2".into()));
    assert!(asrun::parse_csv("date,time,id\n2026-13-05,09:00,1\n").is_err());
}
