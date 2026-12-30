//! Whatever the engine and importers change in memory, the store writes identically: a station
//! reloaded from disk equals the in-memory state it came from.

use juggler_core::engine::{Range, RunOptions, Which, schedule, unschedule};
use juggler_core::station::RunRecord;
use juggler_core::*;
use juggler_store::{ChangeSink, import};

const SETUP: &str = r##"
[station]
call_letters = "WSPL"
slogan = "Round trip"

[[category]]
code = "A"
name = "Power"
pass = 1
depth = { 1 = 2, 2 = "50%" }
kick = { tue = "3@6", sat = "1@0" }
shuffle = { weekly = "mon@5", once = 3 }

[[category]]
code = "G"
name = "Gold"
pass = 2
depth = { 1 = "25%" }
dayparted = "bottom"

[[category]]
code = "X"
name = "Hold"

[[breaknote]]
id = 1
text = "Stopset"
runtime = "2:30"
stopset = true

[[clock]]
code = "AA"
name = "Main"
positions = ["A1{op=O}", "G1{mo=3+;fb=A1}", "#1{at=20:00}", "A2{st=drop1}", "G*", "A1{ar=0;sc=!A}"]
artists = ["Artist 1"]
policy = 1

[[clock]]
code = "Nt"
name = "Night"
positions = ["G1", "A1"]

[dayparts]
all = "111111222233333344445555"
sun = "11111111222222333333...."
regions = { all = "AAAAAAAAAAAAAAAAAAAAAAAA", sat = "BBBBBBBBBBBBBBBBBBBBBBBB", sun = "BBBBBBBB....BBBBBBBB****" }
region_across = { separation = true }

[[daypart_grid]]
id = 1
name = "No overnight"
restrict = "0-5"
sun = "0-7"

[rules]
segue_across_stopsets = { energy = true, tempo = false, sound = false }
min_separation = { A = "0:02:00", G1 = "0:08:00" }
yesterday = { G = "1:15" }
artist = { A = "0:45", G = "2:00" }
artist_preferred = { A = "1:30" }
title = { G = "6:00" }
artist_group = { x = "1:00" }
energy = { max_in_row = [1, 1, 2, 2, 1], total = "7-13", step_up = 3, step_down = 2 }
tempo = { forbidden = ["SF>SS", "FF>SS"] }
sound = { A = { max_per_hour = 3, same = "in a row 1", protect = { b = "2 positions" } } }
max_separation = { G1 = "2:00:00" }
play_window = { G = "2:15/2:15" }
history_cutoff = { G = 45 }
yesterday_artist = { G = "1:05" }
prior_day_song = { A = "0:45" }
prior_days = { mon = "fri" }
am_pm = { yesterday = "17:A", today = "8:A 17:D" }
special_artist = { "Artist 1" = "0:02:00" }
album = { G = "5:10" }
mood = { max_in_row = [1, 1, 2, 2, 1], total = "6-13", step_up = 3, step_down = 3 }
texture = { forbidden = ["5>1"] }
bpm = { ranges = [[1, 10], [120, 20]] }
role = { F = { same = "in a row 1" } }
type = { forbidden = ["3>1"], max_in_row = { "2" = 2 } }
era_preferred = { max_in_row = { "1" = 3 } }
content_quota = { min = 10, max = 90, frame = "day" }
media = { length = 3, same = "back to back", exceptions = { J = "2:20" } }

[[priority]]
category = "A"
unbreakable = ["daypart_restriction", "min_separation"]
breakable = ["artist", "energy", "artist*", "tempo", "sound_code", "daypart_rotation:2"]

[[priority]]
category = "G"
unbreakable = ["min_separation"]
breakable = ["daypart_restriction", "fallback_point", "clock_mood", "clock_opener", "max_separation_override", "yesterday", "artist", "title", "hour_rotation:1", "artist_group", "play_window:2", "album", "special_artist", "mood", "texture", "bpm", "type", "era*", "content_quota", "media", "am_pm_drive", "prior_day", "yesterday_artist"]

[[policy]]
number = 1
name = "Days"

[[policy]]
number = 2
name = "Nights"
copy = 1

[[policy.category]]
code = "A"
depth = { 1 = 3, 2 = 1 }
proportion = { kind = "#", levels = [2, 1] }
dayparted = "random"

[policy.rules]
min_separation = { A = "0:04:00" }

[[policy.priority]]
category = "G"
unbreakable = []
breakable = ["artist", "title"]

[policy_grid]
all = "222222111111111111111222"

[[grid]]
number = 2
name = "Weekend"
all = "Nt"

[grids]
rotation = [1, 1, 1, 1, 1, 2, 2]
anchor = "2026-10-05"
dates = { "2026-10-08" = 2 }

[no_repeat]
on = false
week_start = "mon"
all = "A A A A A A A A A A A A A A A A A A A A A A A A"

[recycle]
categories = "G"
from = "9-16"
into = "0-5"
restore = false

[assignment]
all = "AA"
sun = "Nt Nt Nt Nt Nt Nt AA AA AA AA AA AA AA AA AA AA AA AA . . . Nt Nt Nt"
"##;

fn csv() -> String {
    let mut s = String::from(
        "id,title,artist1,artist2,category,level,runtime,energy,tempo,sound_codes,packet,packet_target,percent_back,album,mood,texture,bpm,type,era,media,content\n",
    );
    let mut id = 1;
    for (cat, level, n) in [("A", 1, 12), ("A", 2, 7), ("G", 1, 40), ("X", 1, 3)] {
        for i in 0..n {
            // Some packets in G1, one diggable and one not, and a few songs part way back.
            let packet = match (cat, i) {
                ("G", 3..=5) => "10",
                ("G", 20..=22) => "2001",
                _ => "",
            };
            let target = if (cat, i) == ("G", 4) { "3" } else { "" };
            let back = if i == 7 { "60" } else { "" };
            s.push_str(&format!(
                "{id},Song {id},Artist {},,{cat},{level},{}:{:02},{},SF,Ab,{packet},{target},{back},Album {},{},{}{},{},{},{},{},{}\n",
                i % 5,
                3 + i % 2,
                i * 7 % 60,
                1 + i % 5,
                i % 6,
                1 + i % 5,
                1 + i % 5,
                1 + (i + 2) % 5,
                90 + i * 3,
                1 + i % 4,
                1 + i % 3,
                ["CD1", "CD2", "J17"][(i % 3) as usize],
                if i % 3 == 0 { "yes" } else { "" }
            ));
            id += 1;
        }
    }
    s
}

#[test]
fn reload_equals_memory_after_import_schedule_unschedule() {
    let path =
        std::env::temp_dir().join(format!("juggler-roundtrip-{}.juggler", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let (mut mem, mut w) = juggler_store::open(&path, |e| {
        assert!(
            matches!(e, juggler_store::StoreEvent::Committed(_)),
            "{e:?}"
        )
    })
    .unwrap();
    let mut commit = |mem: &mut StationState, cs: ChangeSet| {
        mem.apply(&cs);
        w.submit(cs);
    };
    let setup = import::setup_toml(&mem, SETUP).unwrap();
    commit(&mut mem, setup);
    let songs = import::songs_csv(&mem, &csv(), Date::from_ymd(2026, 10, 1).unwrap()).unwrap();
    assert!(songs.rejects.is_empty(), "{:?}", songs.rejects);
    commit(&mut mem, songs.changes);

    let from = DateHour::new(Date::from_ymd(2026, 10, 4).unwrap(), 0);
    let to = DateHour::new(Date::from_ymd(2026, 10, 10).unwrap(), 23);
    let r = schedule(
        &mem,
        Range::new(from, to).unwrap(),
        &RunOptions::default(),
        &mut SeededRng::new(9),
    );
    assert!(
        r.counters.scheduled > 500 && r.counters.kicks == 2 && r.counters.shuffles == 2,
        "{:?}",
        r.counters
    );
    let mut cs = r.changes;
    cs.push(Change::PutRun(RunRecord {
        from,
        to,
        kick: true,
        shuffle: true,
        seed: u64::MAX - 1,
        scheduled: r.counters.scheduled,
        unscheduled: r.counters.unscheduled,
        started: "2026-10-08T10:00:00".into(),
        ended: "2026-10-08T10:00:01".into(),
    }));
    commit(&mut mem, cs);
    let undo = unschedule(
        &mem,
        Date::from_ymd(2026, 10, 9).unwrap(),
        to.date,
        Which::Category(CatCode::new('G').unwrap()),
    )
    .unwrap();
    commit(&mut mem, undo);
    // Saved browse lists and requests (schema 8); one saved then deleted.
    let ids: Vec<_> = mem.library.keys().take(5).copied().collect();
    let mut cs = ChangeSet::default();
    // Additional information (schema 16).
    let mut extra = mem.library.values().next().unwrap().clone();
    extra.extra.set(1, "A. Writer; B. Writer").unwrap();
    extra.extra.set(5, "Harbor").unwrap();
    // Chart, research and category history (schema 17).
    extra.chart.set(0, "3").unwrap();
    extra.chart.set(10, "2026-09-01").unwrap();
    extra.research.rows[1].scores[0] = juggler_core::library::parse_score("71.5");
    extra.research.test_again = Date::from_ymd(2026, 12, 1);
    extra.research.note = "Hook at 0:45".into();
    extra.history = vec![juggler_core::library::Assignment {
        cat: extra.category,
        level: 2,
        packet: None,
        entered: Date::from_ymd(2026, 1, 2),
        plays: 17,
    }];
    cs.push(Change::PutSong(Box::new(extra)));
    // A copied report format and a deleted one (SPEC section 27).
    let mut copy = mem.report_formats[&9].clone();
    copy.name = "My copy".into();
    cs.push(Change::PutReportFormat {
        n: 20,
        format: Some(Box::new(copy)),
    });
    cs.push(Change::PutReportFormat { n: 2, format: None });
    for (name, keep) in [("Long intros", true), ("Gone", false)] {
        cs.push(Change::PutBrowseList {
            name: name.into(),
            list: Some(juggler_core::browse::List {
                songs: ids.clone(),
                bookmark: 3,
            }),
        });
        cs.push(Change::PutBrowseRequest {
            name: name.into(),
            request: Some(
                juggler_core::browse::Request::parse("order=desc\nmood=1|2~4\nruntime=2|<3:30\n")
                    .unwrap(),
            ),
        });
        if !keep {
            cs.push(Change::PutBrowseList {
                name: name.into(),
                list: None,
            });
            cs.push(Change::PutBrowseRequest {
                name: name.into(),
                request: None,
            });
        }
    }
    // Log formats and the grid (schema 9).
    let mut f = juggler_core::logformat::LogFormats::default().sets[2].clone();
    f.name = "Countdown".into();
    f.crlf = true;
    cs.push(Change::SetLogFormat {
        n: 3,
        format: Box::new(f),
    });
    let mut grid = [[1u8; 24]; 7];
    grid[6][8] = 3;
    grid[6][0] = 0;
    cs.push(Change::SetLogGrid(grid));
    // Notes (schema 10).
    let first = *mem.library.keys().next().unwrap();
    let mut n = juggler_core::notes::Note {
        id: 7,
        text: "In concert Friday".into(),
        start: Some(Date::from_ymd(2026, 10, 2).unwrap()),
        kill: Some(DateHour::new(Date::from_ymd(2026, 10, 9).unwrap(), 17)),
        kill_count: Some(25),
        anniversary: Some(Date::from_ymd(1968, 9, 14).unwrap()),
        status: juggler_core::notes::Status::Anniversary,
        last_printed: Some(DateHour::new(Date::from_ymd(2026, 10, 3).unwrap(), 9)),
    };
    cs.push(Change::PutNote(Box::new(n.clone())));
    n.id = 8;
    n.status = juggler_core::notes::Status::Rotate;
    cs.push(Change::PutNote(Box::new(n)));
    let mut song = mem.library[&first].clone();
    song.notes = vec![8, 7];
    cs.push(Change::PutSong(Box::new(song)));
    cs.push(Change::SetArtistNotes {
        artist: "Artist 1".into(),
        notes: vec![7],
    });
    // Themes and special scheduling (schema 11).
    cs.push(Change::PutTheme(juggler_core::themes::Theme {
        id: 5,
        name: "Motown".into(),
    }));
    let mut themed = mem.library[&first].clone();
    themed.notes = vec![8, 7];
    themed.themes = vec![5];
    // Key/chord and future moves (schema 13).
    themed.key_chord = juggler_core::library::KeyChord::parse("FM C#m").unwrap();
    themed.alternate = juggler_core::library::Alternate::parse("G1/3").unwrap();
    themed.future_moves = juggler_core::library::FutureMove::parse_all(
        "2026-12-20//2026-10-11/H1/;/25/2026-10-11/H1/3",
    )
    .unwrap();
    // An alternate stands in its alternate's stack too (schema 14).
    let g1 = juggler_core::LevelKey::new(juggler_core::CatCode::new('G').unwrap(), 1);
    let mut g1_stack = mem.stacks.get(&g1).cloned().unwrap_or_default();
    g1_stack.retain(|x| *x != themed.id);
    g1_stack.push(themed.id);
    cs.push(Change::PutSong(Box::new(themed)));
    cs.push(Change::SetStack {
        key: g1,
        songs: g1_stack,
    });
    cs.push(Change::SetSpecial {
        policy: 2,
        which: juggler_core::themes::Scheduler::Twofer,
        set: Box::new(
            juggler_core::themes::SpecialSet::parse("list=H\nrules=*\ngroups=H1:1,G1:2\n").unwrap(),
        ),
    });
    // Floating rules on a clock and timing settings (schema 12).
    let mut clock = mem.clocks.values().next().unwrap().clone();
    clock.positions.push(juggler_core::clock::ClockPos::Float);
    clock.positions.push(juggler_core::clock::ClockPos::Timing);
    clock
        .rules
        .resize(clock.positions.len(), Default::default());
    clock.floating =
        juggler_core::floating::FloatRules::parse("H=2,1,1,G,y\npri=u,3,1,n,y\n").unwrap();
    cs.push(Change::PutClock(clock));
    cs.push(Change::SetSpecial {
        policy: 1,
        which: juggler_core::themes::Scheduler::Timing,
        set: Box::new(
            juggler_core::themes::SpecialSet::parse("list=\nrules=*\ngroups=G1:1\n").unwrap(),
        ),
    });
    commit(&mut mem, cs);
    assert_eq!(mem.browse_lists.len(), 1);
    assert_eq!(mem.policy.set(1).special.timing.groups.len(), 1);
    assert!(mem.clocks.values().any(|c| c.floating.total_quota() == 2));
    w.close().unwrap();

    let (disk, w) = juggler_store::open(&path, |_| {}).unwrap();
    w.close().unwrap();
    assert!(disk.verify().is_empty(), "{:?}", disk.verify());
    assert_eq!(disk.info, mem.info);
    assert_eq!(disk.library, mem.library);
    assert_eq!(disk.policy, mem.policy);
    assert_eq!(disk.clocks, mem.clocks);
    assert_eq!(disk.breaknotes, mem.breaknotes);
    assert_eq!(disk.assignment, mem.assignment);
    assert_eq!(disk.kicks, mem.kicks);
    assert_eq!(disk.shuffles, mem.shuffles);
    assert_eq!(disk.log, mem.log);
    assert_eq!(disk.stacks, mem.stacks);
    assert_eq!(disk.snapshots, mem.snapshots);
    assert_eq!(disk.kick_records, mem.kick_records);
    assert_eq!(disk.shuffle_records, mem.shuffle_records);
    assert_eq!(disk.runs, mem.runs);
    assert_eq!(disk.dayparts, mem.dayparts);
    assert_eq!(disk.daypart_grids, mem.daypart_grids);
    assert_eq!(disk.packet_plays, mem.packet_plays);
    assert_eq!(disk.grids, mem.grids);
    assert_eq!(disk.no_repeat, mem.no_repeat);
    assert_eq!(disk.recycle, mem.recycle);
    assert_eq!(disk.snapshot_plays, mem.snapshot_plays);
    assert_eq!(mem.policy.set(2).name, "Nights");
    assert_eq!(mem.policy.number_at(DateHour::new(from.date, 2)), 2);
    assert_eq!(disk.audits, mem.audits);
    assert_eq!(disk.browse_lists, mem.browse_lists);
    assert_eq!(disk.browse_requests, mem.browse_requests);
    assert_eq!(disk.log_formats, mem.log_formats);
    assert_eq!(disk.notes, mem.notes);
    assert_eq!(disk.artist_notes, mem.artist_notes);
    assert_eq!(disk.themes, mem.themes);
    assert_eq!(mem.policy.set(2).special.twofer.groups.len(), 2);
    assert_eq!(mem.notes.len(), 2);
    assert_eq!(disk, mem);
    let _ = std::fs::remove_file(&path);
}

/// Printing setup writes text the setup import reads back unchanged (SPEC section 27, Q-129).
#[test]
fn printed_setup_reads_back() {
    use juggler_store::print;
    let mut st = StationState::default();
    st.apply(&import::setup_toml(&st, SETUP).unwrap());
    let all: Vec<u8> = (1..=9).collect();
    let codes: Vec<_> = st.clocks.keys().copied().collect();
    let text = [
        print::policies(&st, &all),
        print::breaknotes(&st),
        print::clocks(&st, &codes),
        print::grids(&st),
    ]
    .concat();
    let mut back = StationState::default();
    back.policy.categories = st.policy.categories.clone();
    let cs = import::setup_toml(&back, &text).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    back.apply(&cs);
    assert_eq!(back.clocks, st.clocks);
    assert_eq!(back.breaknotes, st.breaknotes);
    assert_eq!(back.assignment, st.assignment);
    assert_eq!(back.grids, st.grids);
    // Rules, priority lists, names and the policy grid print; depth and proportions do not.
    for (a, b) in back.policy.sets.iter().zip(&st.policy.sets) {
        assert_eq!(a.name, b.name);
        assert_eq!(a.rules, b.rules);
        assert_eq!(a.priorities, b.priorities);
    }
    assert_eq!(back.policy.grid, st.policy.grid);
    assert!(!print::assigned_clocks(&st).is_empty());
    assert_eq!(print::assigned_policies(&StationState::default()), vec![1]);
}
