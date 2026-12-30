//! Milestone 3a fixtures (SPEC section 19): notes on the log, killing, and the mass changer.

use juggler_core::analysis::Range;
use juggler_core::browse::{self, Item, Request};
use juggler_core::changer::{self, Op};
use juggler_core::clock::{ClockPos, PosRules};
use juggler_core::library::Song;
use juggler_core::log::{Entry, GeneratedHour, Placed};
use juggler_core::logformat::{LogFormat, LogFormats, Placement, SongItem, Which};
use juggler_core::notes::{self, Note, Status};
use juggler_core::policy::Category;
use juggler_core::*;

fn cat(c: char) -> CatCode {
    CatCode::new(c).unwrap()
}

fn id(n: u32) -> SongId {
    SongId::new(&n.to_string()).unwrap()
}

fn day(n: i32) -> Date {
    Date::from_ymd(2026, 10, 5).unwrap().add_days(n)
}

fn note(n: u32, text: &str, status: Status) -> Note {
    Note {
        id: n,
        text: text.into(),
        status,
        ..Note::default()
    }
}

/// Song 1 (by "Band", with "Guest" as artist 2) at 9 AM on each of three days.
fn station() -> StationState {
    let mut st = StationState::default();
    st.policy.categories.insert(
        cat('A'),
        Category {
            code: cat('A'),
            name: "A".into(),
            display_order: 0,
            pass: Some(1),
        },
    );
    for n in 1..=3 {
        let mut s = Song::new(
            id(n),
            &format!("Title {n}"),
            "Band",
            cat('A'),
            1,
            Runtime(180),
        );
        if n == 1 {
            s.artist2 = Some("Guest".into());
        }
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    }
    for d in 0..3 {
        let mut h = GeneratedHour::plain(ClockCode::parse("AA").unwrap(), &[]);
        h.entries.push(Entry {
            pos: ClockPos::Music {
                cat: cat('A'),
                level: Some(1),
            },
            rules: PosRules::default(),
            song: Some((id(1), Placed::Automatic)),
            dropped: None,
        });
        st.log.insert(DateHour::new(day(d), 9), h);
        let mut h10 = st.log[&DateHour::new(day(d), 9)].clone();
        h10.entries[0].song = Some((id(2), Placed::Automatic));
        st.log.insert(DateHour::new(day(d), 10), h10);
    }
    st
}

/// A format of the title and the notes under it.
fn formats(artist_notes: u8) -> LogFormats {
    let mut f = LogFormats::default();
    f.sets[1] = LogFormat {
        song: vec![
            Placement {
                item: SongItem::Title,
                line: 1,
                col: 1,
                len: 10,
            },
            Placement {
                item: SongItem::Notes,
                line: 2,
                col: 3,
                len: 40,
            },
        ],
        artist_notes,
        anniv_before: 3,
        anniv_after: 2,
        ..LogFormat::blank("Notes")
    };
    f
}

fn print(st: &mut StationState, d: i32, f: &LogFormats) -> String {
    let (text, cs) = notes::print_log(st, f, &Range::days(day(d), day(d)), Which::Format(1));
    st.apply(&cs);
    text
}

#[test]
fn rotating_notes_take_turns_and_always_notes_always_print() {
    let mut st = station();
    for n in [
        note(1, "R one", Status::Rotate),
        note(2, "R two", Status::Rotate),
        note(3, "Always", Status::Always),
    ] {
        st.notes.insert(n.id, n);
    }
    st.library.get_mut(&id(1)).unwrap().notes = vec![1, 2, 3];
    let f = formats(0);
    let lines = |t: &str| t.lines().map(str::to_string).collect::<Vec<_>>();
    assert_eq!(
        lines(&print(&mut st, 0, &f))[..3],
        ["Title 1", "  R one", "  Always"]
    );
    assert!(lines(&print(&mut st, 1, &f)).contains(&"  R two".to_string()));
    assert!(lines(&print(&mut st, 2, &f)).contains(&"  R one".to_string()));
    assert_eq!(st.notes[&1].last_printed, Some(DateHour::new(day(2), 9)));
}

#[test]
fn kill_counts_and_kill_dates() {
    let mut st = station();
    let mut counted = note(1, "Twice", Status::Always);
    counted.kill_count = Some(2);
    let mut dated = note(2, "Until ten", Status::Always);
    dated.kill = Some(DateHour::new(day(1), 10));
    st.notes.insert(1, counted);
    st.notes.insert(2, dated);
    st.library.get_mut(&id(1)).unwrap().notes = vec![1];
    st.library.get_mut(&id(2)).unwrap().notes = vec![2];
    st.artist_notes.insert("Guest".into(), vec![2]);
    let f = formats(2);
    let t0 = print(&mut st, 0, &f);
    assert!(t0.contains("Twice") && t0.contains("Until ten"));
    assert_eq!(st.notes[&1].kill_count, Some(1));
    let t1 = print(&mut st, 1, &f);
    // Day 1: printed at 9 AM (through artist 2), killed before 10 AM.
    assert_eq!(t1.matches("Until ten").count(), 1, "{t1}");
    assert!(t1.contains("Twice"));
    assert!(!st.notes.contains_key(&1), "the count ran out");
    assert!(!st.notes.contains_key(&2), "killed by date");
    assert!(st.library.values().all(|s| s.notes.is_empty()));
    assert!(st.artist_notes.values().all(|v| v.is_empty()));
    assert!(!print(&mut st, 2, &f).contains("Until"));
}

#[test]
fn anniversaries_start_dates_and_holds() {
    let mut st = station();
    let mut anniv = note(1, "Charted", Status::Anniversary);
    anniv.anniversary = Some(Date::from_ymd(1968, 10, 8).unwrap());
    let mut later = note(2, "Weekend", Status::Always);
    later.start = Some(day(2));
    st.notes.insert(1, anniv);
    st.notes.insert(2, later);
    st.notes.insert(3, note(3, "Held", Status::Hold));
    st.library.get_mut(&id(1)).unwrap().notes = vec![1, 2, 3];
    let f = formats(0);
    // October 8 less 3 days is October 5: day 0 prints it.
    let t = print(&mut st, 0, &f);
    assert!(t.contains("Charted 10/8/68 (58)"), "{t}");
    assert!(!t.contains("Weekend") && !t.contains("Held"));
    assert!(print(&mut st, 2, &f).contains("Weekend"));
    // The work sheet, automation files and the API draw notes but change nothing.
    let before = st.clone();
    let text = logformat_render(&st, &f);
    assert!(text.contains("Charted"));
    assert_eq!(st, before);
}

fn logformat_render(st: &StationState, f: &LogFormats) -> String {
    juggler_core::logformat::render(st, f, &Range::days(day(0), day(0)), Which::Format(1), true)
}

#[test]
fn the_notes_audit() {
    let mut st = station();
    let mut old = note(1, "Old", Status::Always);
    old.kill = Some(DateHour::new(day(0), 0));
    let mut spent = note(2, "Spent", Status::Always);
    spent.kill_count = Some(0);
    st.notes.insert(1, old);
    st.notes.insert(2, spent);
    st.notes.insert(3, note(3, "Fine", Status::Always));
    st.library.get_mut(&id(1)).unwrap().notes = vec![1, 2, 3];
    let cs = notes::audit(&st, day(1));
    st.apply(&cs);
    assert_eq!(st.notes.keys().copied().collect::<Vec<_>>(), vec![3]);
    assert_eq!(st.library[&id(1)].notes, vec![3]);
}

#[test]
fn browse_and_changer_know_song_notes() {
    let mut st = station();
    st.notes.insert(1, note(1, "One", Status::Always));
    st.notes.insert(2, note(2, "Two", Status::Always));
    st.library.get_mut(&id(1)).unwrap().notes = vec![1];
    let run = |st: &StationState, m: &str| {
        browse::run(
            st,
            &Request {
                rows: vec![(Item::SongNotes, m.into(), None)],
                descending: false,
            },
            None,
        )
        .unwrap()
    };
    assert_eq!(run(&st, "1"), vec![id(1)]);
    assert_eq!(run(&st, "\\*"), vec![id(2), id(3)]);
    let all = [id(1), id(2), id(3)];
    let (cs, n) = changer::change(
        &st,
        &all,
        &Op::Add(vec![(Item::SongNotes, "2".into())]),
        day(0),
    )
    .unwrap();
    assert_eq!(n, 3);
    st.apply(&cs);
    assert_eq!(st.library[&id(1)].notes, vec![1, 2]);
    assert!(
        changer::change(
            &st,
            &all,
            &Op::Add(vec![(Item::SongNotes, "9".into())]),
            day(0)
        )
        .is_err()
    );
    let (cs, _) = changer::change(
        &st,
        &all,
        &Op::Replace(vec![(Item::SongNotes, "*".into(), "1".into())]),
        day(0),
    )
    .unwrap();
    st.apply(&cs);
    assert!(st.library.values().all(|s| s.notes == vec![1]));
    let (cs, _) = changer::change(
        &st,
        &all,
        &Op::Delete {
            fields: vec![(Item::SongNotes, "*".into())],
            history: false,
        },
        day(0),
    )
    .unwrap();
    st.apply(&cs);
    assert!(st.library.values().all(|s| s.notes.is_empty()));
}

#[test]
fn the_mass_changer_saves_all_or_nothing() {
    let mut st = station();
    st.policy.categories.insert(
        cat('B'),
        Category {
            code: cat('B'),
            name: "B".into(),
            display_order: 1,
            pass: Some(1),
        },
    );
    let edits = vec![
        (
            id(1),
            vec![(Item::Mood, "3".into()), (Item::Category, "B".into())],
        ),
        (
            id(2),
            vec![(Item::SoundCodes, "AB".into()), (Item::Mood, "".into())],
        ),
    ];
    let (cs, n) = changer::edit(&st, &edits, day(0)).unwrap();
    assert_eq!(n, 2);
    st.apply(&cs);
    assert_eq!(st.library[&id(1)].mood, Some(3));
    assert_eq!(st.library[&id(1)].category, cat('B'));
    assert_eq!(st.stacks[&LevelKey::new(cat('B'), 1)], vec![id(1)]);
    assert_eq!(st.library[&id(2)].sound_codes, "AB");
    let bad = vec![
        (id(1), vec![(Item::Mood, "4".into())]),
        (id(3), vec![(Item::Mood, "9".into())]),
    ];
    let e = changer::edit(&st, &bad, day(0)).unwrap_err();
    assert_eq!(e.0, 1, "the row with the problem");
    assert!(e.1.contains("Mood"), "{e:?}");
}
