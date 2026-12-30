//! Engine benchmarks against the targets in SPEC section 2. Fails if a target is missed.
//!
//! - Schedule one day: 24 hours × 14 songs, 2,000 songs, 11 rules, after four weeks of history.
//!   Target ≤ 100 ms.
//! - Candidate list for a position: every song of a 2,000-song category tested against every
//!   rule. Target ≤ 5 ms.

use std::time::Instant;

use juggler_core::clock::{Breaknote, Clock, ClockPos};
use juggler_core::engine::{Range, RunOptions, schedule, test_songs};
use juggler_core::library::Song;
use juggler_core::policy::{Category, Depth};
use juggler_core::rules::context::Timeline;
use juggler_core::rules::*;
use juggler_core::*;

fn station(cats: &[(char, usize)]) -> StationState {
    let mut st = StationState::default();
    let mut r = SeededRng::new(2026);
    let mut next = 1;
    for (i, &(c, n)) in cats.iter().enumerate() {
        let code = CatCode::new(c).unwrap();
        st.policy.categories.insert(
            code,
            Category {
                code,
                name: c.into(),
                display_order: i as u16,
                pass: Some(i as u8 + 1),
            },
        );
        let key = LevelKey::new(code, 1);
        st.policy.set_mut(1).depth.insert(key, Depth::Percent(30));
        let mut stack = Vec::new();
        for _ in 0..n {
            let id = SongId::new(&next.to_string()).unwrap();
            next += 1;
            let mut s = Song::new(
                id,
                &format!("Title {}", r.below(1500)),
                &format!("Artist {}", r.below(600)),
                code,
                1,
                Runtime(170 + r.below(90) as u32),
            );
            s.energy = Some(1 + r.below(5) as u8);
            s.tempo = Some(["SS", "SM", "MF", "FF", "MM", "FS"][r.below(6) as usize].into());
            s.sound_codes = ["", "A", "B", "AB"][r.below(4) as usize].into();
            s.artist_groups = ["", "", "x", "y"][r.below(4) as usize].into();
            if r.below(10) == 0 {
                s.daypart_grid = Some(1);
            }
            st.library.insert(id, s);
            stack.push(id);
        }
        st.stacks.insert(key, stack);
        st.policy
            .set_mut(1)
            .rules
            .min_separation
            .insert(key, 3 * 3600);
        st.policy.set_mut(1).rules.yesterday.insert(code, 3600);
        st.policy.set_mut(1).rules.artist[0].insert(code, 90 * 60);
        st.policy.set_mut(1).rules.title[0].insert(code, 4 * 3600);
        st.policy.set_mut(1).priorities.insert(
            code,
            PriorityList {
                unbreakable: vec![
                    RuleRef::new(RuleId::DaypartRestriction),
                    RuleRef::new(RuleId::MinSeparation),
                ],
                breakable: vec![
                    RuleRef::new(RuleId::YesterdaySong),
                    RuleRef::other(RuleId::DaypartRotation, 2),
                    RuleRef::other(RuleId::HourRotation, 1),
                    RuleRef::new(RuleId::ArtistSeparation),
                    RuleRef::new(RuleId::TitleSeparation),
                    RuleRef::new(RuleId::ArtistGroupSeparation),
                    RuleRef::new(RuleId::Energy),
                    RuleRef::new(RuleId::Tempo),
                    RuleRef::new(RuleId::SoundCode),
                ],
            },
        );
    }
    st.policy.set_mut(1).rules.artist_group[0].insert('x', 3600);
    st.policy.set_mut(1).rules.energy[0] = Some(EnergySettings {
        max_in_row: [Some(1), Some(2), Some(2), Some(2), Some(1)],
        total_min: 5,
        total_max: 13,
        step_up: 3,
        step_down: 3,
    });
    st.policy.set_mut(1).rules.tempo[0] = Some(TempoTable {
        forbidden: [(*b"FF", *b"SS"), (*b"SS", *b"FF")].into(),
    });
    st.policy.set_mut(1).rules.sound[0].insert(
        'A',
        SoundSettings {
            max_per_hour: Some(4),
            same: Some(Spacing::InARow(1)),
            protect: vec![],
        },
    );
    st.policy.set_mut(1).rules.sound[0].insert(
        'B',
        SoundSettings {
            max_per_hour: None,
            same: Some(Spacing::Positions(2)),
            protect: vec![('A', Spacing::Minutes(5))],
        },
    );
    for day in 0..7 {
        for h in 0..24 {
            st.dayparts.cells[day][h] = 1 + (h / 4) as u8;
        }
    }
    let mut restricted = [[false; 24]; 7];
    for row in restricted.iter_mut() {
        row[..6].iter_mut().for_each(|c| *c = true);
    }
    st.daypart_grids.insert(
        1,
        juggler_core::daypart::DaypartGrid {
            id: 1,
            name: "days".into(),
            restricted,
        },
    );
    st.breaknotes.insert(
        1,
        Breaknote {
            id: 1,
            text: "Stopset".into(),
            runtime: Runtime(150),
            stopset: true,
        },
    );
    let codes: Vec<CatCode> = cats.iter().map(|c| CatCode::new(c.0).unwrap()).collect();
    let mut positions = Vec::new();
    for i in 0..14 {
        if i == 5 || i == 10 {
            positions.push(ClockPos::Breaknote(1));
        }
        positions.push(ClockPos::Music {
            cat: codes[i % codes.len()],
            level: Some(1),
        });
    }
    let code = ClockCode::parse("AA").unwrap();
    st.clocks.insert(
        code,
        Clock {
            rules: Vec::new(),
            artists: Vec::new(),
            policy: None,
            code,
            name: "main".into(),
            positions,
            floating: Default::default(),
            edited: None,
        },
    );
    for day in Weekday::ALL {
        for h in 0..24 {
            st.assignment.cells.insert((day, h), code);
        }
    }
    st
}

fn day(d: Date) -> Range {
    Range::new(DateHour::new(d, 0), DateHour::new(d, 23)).unwrap()
}

fn main() {
    let mut failed = false;
    let start = Date::from_ymd(2026, 9, 1).unwrap();

    // ---- one day
    let mut st = station(&[('A', 300), ('B', 400), ('C', 600), ('G', 700)]);
    for i in 0..28 {
        let r = schedule(
            &st,
            day(start.add_days(i)),
            &RunOptions::default(),
            &mut SeededRng::new(i as u64),
        );
        st.apply(&r.changes);
    }
    let t = Instant::now();
    let tl = Timeline::new(&st);
    println!(
        "  timeline over {} generated hours: {:.1} ms",
        tl.log.len(),
        t.elapsed().as_secs_f64() * 1e3
    );
    drop(tl);
    let mut ms = Vec::new();
    let mut placed = 0;
    for i in 28..35 {
        let t = Instant::now();
        let r = schedule(
            &st,
            day(start.add_days(i)),
            &RunOptions::default(),
            &mut SeededRng::new(i as u64),
        );
        ms.push(t.elapsed().as_secs_f64() * 1e3);
        placed += r.counters.scheduled;
        if i == 28 {
            let tested: usize = r.audit.iter().map(|(_, a)| a.tested.len()).sum();
            let depth: usize = r.audit.iter().map(|(_, a)| a.depth).sum();
            println!(
                "  day 1: {} positions, {tested} songs tested, windows total {depth}",
                r.audit.len()
            );
        }
        st.apply(&r.changes);
    }
    {
        // Diagnostic: the same day with every priority list emptied.
        let mut bare = st.clone();
        for l in bare.policy.set_mut(1).priorities.values_mut() {
            *l = PriorityList::default();
        }
        let t = Instant::now();
        let _ = schedule(
            &bare,
            day(start.add_days(35)),
            &RunOptions::default(),
            &mut SeededRng::new(1),
        );
        println!(
            "  same day with no rules: {:.1} ms",
            t.elapsed().as_secs_f64() * 1e3
        );
    }
    ms.sort_by(f64::total_cmp);
    let worst = *ms.last().unwrap();
    println!(
        "schedule one day (24 h x 14 songs, 2,000 songs, 11 rules, 4 weeks of history): median {:.1} ms, worst {:.1} ms, {} songs placed in 7 runs",
        ms[ms.len() / 2],
        worst,
        placed
    );
    if worst > 100.0 {
        eprintln!("FAIL: one-day schedule {worst:.1} ms exceeds 100 ms");
        failed = true;
    }

    // ---- candidate list
    let mut st = station(&[('G', 2000)]);
    for i in 0..14 {
        let r = schedule(
            &st,
            day(start.add_days(i)),
            &RunOptions::default(),
            &mut SeededRng::new(i as u64),
        );
        st.apply(&r.changes);
    }
    // Free one position in the middle of the last day to test against.
    let at = DateHour::new(start.add_days(13), 12);
    let pos = st.log[&at]
        .entries
        .iter()
        .position(|e| e.song.is_some())
        .unwrap();
    st.log.get_mut(&at).unwrap().entries[pos].song = None;
    let tl = Timeline::new(&st);
    let g = CatCode::new('G').unwrap();
    let songs: Vec<&Song> = st.stacks[&LevelKey::new(g, 1)]
        .iter()
        .map(|id| &st.library[id])
        .collect();
    let mut us = Vec::new();
    let mut failing = 0;
    for _ in 0..30 {
        let t = Instant::now();
        failing = test_songs(&st, &tl, (at, pos as u8), g, songs.iter().copied())
            .iter()
            .filter(|f| !f.is_empty())
            .count();
        us.push(t.elapsed().as_secs_f64() * 1e3);
    }
    us.sort_by(f64::total_cmp);
    let worst = *us.last().unwrap();
    println!(
        "candidate list (2,000-song category, 11 rules): median {:.2} ms, worst {:.2} ms; {failing} of 2000 fail something",
        us[us.len() / 2],
        worst
    );
    // Per-rule cost over the same 2,000 songs, to see where time goes.
    let list = st.policy.set_mut(1).priorities[&g].clone();
    let mut costs = Vec::new();
    for (r, _) in list.all() {
        let cx = juggler_core::rules::Cx::new(&st, &tl, (at, pos as u8), g);
        let rule = juggler_core::rules::info(r.rule).rule;
        let t = Instant::now();
        let mut fails = 0;
        for _ in 0..10 {
            fails = songs
                .iter()
                .filter(|s| rule.test(&cx, r, s) == Verdict::Fail)
                .count();
        }
        costs.push((
            t.elapsed().as_secs_f64() * 1e8 / songs.len() as f64,
            r,
            fails,
        ));
    }
    costs.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (ns, r, fails) in costs {
        println!("  {:<20} {ns:>7.1} ns/song  fails {fails}", r.to_string());
    }
    if worst > 5.0 {
        eprintln!("FAIL: candidate list {worst:.2} ms exceeds 5 ms");
        failed = true;
    }
    if failed {
        std::process::exit(1);
    }
    println!("ok: engine targets met");
}
