//! Key-to-repaint benchmark (SPEC section 2): every screen, a 2,000-song library with four weeks
//! scheduled, a synthetic key stream. For each key: handle it, draw the whole screen, present the
//! changed cells. Fails if any screen's p99 exceeds the 16 ms frame budget.

use std::time::Instant;

use juggler_core::clock::{Breaknote, Clock, ClockPos};
use juggler_core::engine::{Range, RunOptions, schedule};
use juggler_core::library::Song;
use juggler_core::policy::{Category, Depth};
use juggler_core::rules::{PriorityList, RuleId, RuleRef};
use juggler_core::*;
use juggler_ui::testing::{Harness, Lcg, key};
use juggler_ui::{Event, Grid, GridBackend, MemBackend};

const BUDGET_MS: f64 = 16.0;

fn station(today: Date) -> StationState {
    let mut st = StationState::default();
    let mut r = SeededRng::new(7);
    let mut next = 1;
    for (i, &(c, n)) in [('A', 300), ('B', 400), ('C', 600), ('G', 700)]
        .iter()
        .enumerate()
    {
        let code = CatCode::new(c).unwrap();
        st.policy.categories.insert(
            code,
            Category {
                code,
                name: format!("Cat {c}"),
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
            s.tempo = Some(["SS", "SM", "MF", "FF"][r.below(4) as usize].into());
            st.library.insert(id, s);
            stack.push(id);
        }
        st.stacks.insert(key, stack);
        st.policy
            .set_mut(1)
            .rules
            .min_separation
            .insert(key, 3 * 3600);
        st.policy.set_mut(1).rules.artist[0].insert(code, 90 * 60);
        st.policy.set_mut(1).priorities.insert(
            code,
            PriorityList {
                unbreakable: vec![RuleRef::new(RuleId::MinSeparation)],
                breakable: vec![
                    RuleRef::new(RuleId::ArtistSeparation),
                    RuleRef::new(RuleId::Energy),
                    RuleRef::other(RuleId::DaypartRotation, 2),
                ],
            },
        );
    }
    st.policy.set_mut(1).rules.energy[0] = Some(juggler_core::rules::EnergySettings {
        max_in_row: [Some(1), Some(2), Some(2), Some(2), Some(1)],
        total_min: 5,
        total_max: 13,
        step_up: 3,
        step_down: 3,
    });
    for d in 0..7 {
        for h in 0..24 {
            st.dayparts.cells[d][h] = 1 + (h / 4) as u8;
        }
    }
    st.breaknotes.insert(
        1,
        Breaknote {
            id: 1,
            text: "Stopset".into(),
            runtime: Runtime(150),
            stopset: true,
        },
    );
    let codes: Vec<CatCode> = st.policy.categories.keys().copied().collect();
    let mut positions = Vec::new();
    for i in 0..14 {
        if i == 7 {
            positions.push(ClockPos::Breaknote(1));
        }
        positions.push(ClockPos::Music {
            cat: codes[i % 4],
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
    for w in 0..4 {
        let from = today.add_days(-21 + w * 7);
        let range =
            Range::new(DateHour::new(from, 0), DateHour::new(from.add_days(6), 23)).unwrap();
        let r = schedule(
            &st,
            range,
            &RunOptions::default(),
            &mut SeededRng::new(w as u64),
        );
        st.apply(&r.changes);
    }
    // The standard report formats, as a new station file has them.
    for (i, f) in juggler_core::directory::standard().into_iter().enumerate() {
        st.report_formats.insert(i as u8 + 1, f);
    }
    st
}

struct Case {
    name: &'static str,
    open: &'static [&'static str],
    stream: &'static [&'static str],
}

const CASES: &[Case] = &[
    Case {
        name: "main menu",
        open: &[],
        stream: &["Down", "Up", "Home", "End"],
    },
    Case {
        name: "song list (category G)",
        open: &["1", "2", "Tab", "Tab", "Tab", "G", "F2"],
        stream: &[
            "Down",
            "PgDn",
            "PgUp",
            "Up",
            "Ctrl-End",
            "Ctrl-Home",
            "Home",
            "End",
        ],
    },
    Case {
        name: "song card",
        open: &["1", "2", "Tab", "Tab", "Tab", "G", "F2", "Enter"],
        stream: &["Tab", "Shift-Tab", "PgDn", "PgUp", "Down", "Up"],
    },
    Case {
        name: "reorder (700 songs)",
        open: &["1", "3", "G", "F2"],
        stream: &[
            "Down", "PgDn", "F3", "Up", "Alt-M", "Down", "Down", "Enter", "PgUp",
        ],
    },
    Case {
        name: "categories",
        open: &["2", "1"],
        stream: &["Down", "Up"],
    },
    Case {
        name: "priorities",
        open: &["2", "2"],
        stream: &[
            "Down", "Up", "Tab", "Down", "Alt-M", "Down", "Alt-M", "Up", "Tab",
        ],
    },
    Case {
        name: "categories, policy switching",
        open: &["2", "1"],
        stream: &["F4", "Down", "F3", "Up"],
    },
    Case {
        name: "policy assignments",
        open: &["2", "5"],
        stream: &["Right", "Down", "2", "Left", "Up", "F8"],
    },
    Case {
        name: "packets",
        open: &["1", "6"],
        stream: &["Down", "Up", "PgDn", "PgUp"],
    },
    Case {
        name: "station dayparts",
        open: &["2", "4"],
        stream: &["Right", "Down", "3", "Left", "Up", "F8"],
    },
    Case {
        name: "clock editor",
        open: &["3", "1", "Enter"],
        stream: &["Down", "Up", "F6", "Down", "F6", "F6"],
    },
    Case {
        name: "clock assignments",
        open: &["3", "3"],
        stream: &["Right", "Down", "Left", "Up", "F8"],
    },
    Case {
        name: "position rules",
        open: &["3", "1", "Enter", "Down", "F8"],
        stream: &["Tab", "Shift-Tab", "Tab", "Tab"],
    },
    Case {
        name: "clock assignments, second grid",
        open: &["3", "3", "PgDn"],
        stream: &["Right", "Down", "PgUp", "PgDn", "Left", "Up"],
    },
    Case {
        name: "grid rotation and dates",
        open: &["3", "4"],
        stream: &["Down", "Up", "Tab", "Shift-Tab"],
    },
    Case {
        name: "no-repeat grid",
        open: &[
            "4", "1", "Tab", "Tab", "Tab", "Tab", "Tab", "Tab", "Tab", "Enter",
        ],
        stream: &["Right", "Down", "Left", "Up", "F5"],
    },
    Case {
        name: "repeat hours",
        open: &["6", "4"],
        stream: &["Tab", "Shift-Tab", "Down", "Up"],
    },
    Case {
        name: "browse request",
        open: &["1", "7"],
        stream: &["Down", "Tab", "Up", "Shift-Tab", "PgDn", "PgUp"],
    },
    Case {
        name: "browse list (runtime > 3:00)",
        open: &[
            "1", "7", "Down", "Down", "Down", "Down", "Down", "Down", "Down", "Down", "Down",
            "Down", ">", "3", ":", "0", "0", "F2",
        ],
        stream: &["Down", "PgDn", "Up", "PgUp", "Alt-M", "Down", "Alt-M"],
    },
    Case {
        name: "changer form",
        open: &[
            "1", "7", "Down", "Down", "Down", "Down", "Down", "Down", "Down", "Down", "Down",
            "Down", ">", "3", ":", "0", "0", "F2", "F10", "1",
        ],
        stream: &["Tab", "Shift-Tab", "Down", "Up"],
    },
    Case {
        name: "manual: four-hour mode",
        open: &["4", "2", "4"],
        stream: &["Down", "Right", "Up", "Left", "F8", "Down"],
    },
    Case {
        name: "manual: split screen",
        open: &["4", "2", "X", "Enter"],
        stream: &["Down", "PgDn", "Up", "Right", "Left", "F4"],
    },
    Case {
        name: "manual: reconciliation",
        open: &["4", "2", "R"],
        stream: &["Down", "1", "Backspace", "Up", "F4", "F3"],
    },
    Case {
        name: "projected turnovers",
        open: &["5", "2"],
        stream: &["Down", "Up", "PgDn", "PgUp"],
    },
    Case {
        name: "library statistics",
        open: &["5", "3"],
        stream: &["Down", "F4", "Up", "F3", "PgDn"],
    },
    Case {
        name: "most frequently played (all)",
        open: &["5", "1", "4", "F2"],
        stream: &["Down", "PgDn", "Up", "PgUp"],
    },
    Case {
        name: "print the log",
        open: &["7"],
        stream: &["Tab", "Shift-Tab", "Down", "Up"],
    },
    Case {
        name: "log format assignment",
        open: &["7", "F3"],
        stream: &["Right", "Down", "2", "Left", "Up", "F8"],
    },
    Case {
        name: "song design (work sheet)",
        open: &["7", "F4", "Up", "Enter", "Enter"],
        stream: &["Down", "Tab", "Up", "Shift-Tab", "PgDn", "Right", "Left"],
    },
    Case {
        name: "song punctuation (work sheet)",
        open: &["7", "F4", "Up", "Enter", "Enter", "F7"],
        stream: &["Down", "Tab", "Up", "Shift-Tab"],
    },
    Case {
        name: "notes list",
        open: &["1", "8", "1"],
        stream: &["Down", "Up", "PgDn", "PgUp"],
    },
    Case {
        name: "song notes window",
        open: &["1", "2", "Tab", "Tab", "Tab", "G", "F2", "Enter", "F3"],
        stream: &["Down", "Up", "Down"],
    },
    Case {
        name: "mass changer (category G)",
        open: &["1", "9", "F6", "G", "Enter"],
        stream: &["Down", "Tab", "Tab", "Up", "Shift-Tab", "PgDn", "PgUp"],
    },
    Case {
        name: "themes",
        open: &["1", "8", "2"],
        stream: &["Down", "Up", "PgDn", "PgUp"],
    },
    Case {
        name: "twofer/theme/timing settings",
        open: &["2", "7"],
        stream: &["Right", "Down", "Left", "Up", "End", "Home", "F4", "F3"],
    },
    Case {
        name: "floating rules",
        open: &["3", "1", "Enter", "F3"],
        stream: &["Right", "Down", "3", "Left", "Up", "Backspace"],
    },
    Case {
        name: "floating priorities",
        open: &["3", "1", "Enter", "F3", "F5"],
        stream: &["Down", "Space", "Up", "Space"],
    },
    Case {
        name: "daylight saving",
        open: &["4", "1", "F5"],
        stream: &["Tab", "Shift-Tab", "Down", "Up"],
    },
    Case {
        name: "pass order with special schedulers",
        open: &["4", "1", "F3"],
        stream: &["Down", "Up", "Down"],
    },
    Case {
        name: "day scheduler form",
        open: &["4", "1"],
        stream: &["Tab", "Shift-Tab", "Down", "Up"],
    },
    Case {
        name: "manual scheduler: era graph, criteria",
        open: &["4", "2", "G", "Alt-5", "C", "Tab", "G", "Enter"],
        stream: &["Down", "PgDn", "Up", "PgUp"],
    },
    Case {
        name: "manual scheduler: Q filter on mood",
        open: &["4", "2", "Down", "Q", "Enter", "Enter"],
        stream: &["Down", "PgDn", "Up", "PgUp"],
    },
    Case {
        name: "manual scheduler",
        open: &["4", "2"],
        stream: &[
            "Down",
            "PgDn",
            "F4",
            "F3",
            "Down",
            "?",
            "Down",
            "Up",
            "?",
            "F8",
            "V",
            "Ctrl-End",
            "Ctrl-Home",
        ],
    },
    Case {
        name: "manual: candidates (most rested)",
        open: &["4", "2", "Down", "K"],
        stream: &["Down", "Down", "PgDn", "Up", "Delete", "Down"],
    },
    Case {
        name: "not scheduled",
        open: &["4", "3"],
        stream: &["Down", "Up", "PgUp", "PgDn"],
    },
    Case {
        name: "audit trail",
        open: &["4", "5"],
        stream: &["Down", "PgDn", "Up", "F4", "F3"],
    },
    Case {
        name: "report: artists, all songs",
        open: &["8", "Down", "Down", "Down", "*", "F9", "Enter"],
        stream: &["Down", "PgDn", "Up", "PgUp"],
    },
    Case {
        name: "report: total plays, all songs",
        open: &[
            "8", "Down", "Down", "Down", "Down", "Down", "Down", "Down", "Down", "Down", "Down",
            "Down", "Down", "Down", "*", "F9", "Enter",
        ],
        stream: &["Down", "PgDn", "Up", "PgUp"],
    },
    Case {
        name: "history map (category G)",
        open: &["5", "1", "1", "Tab", "G", "F2"],
        stream: &["Down", "PgDn", "Up", "PgUp"],
    },
];

fn main() {
    let today = Date::from_ymd(2026, 10, 5).unwrap();
    let base = station(today);
    let (cols, rows) = (192, 51);
    let mut worst = 0.0f64;
    let mut failed = false;
    for case in CASES {
        let mut h = Harness::new(base.clone(), today);
        h.app.resize(cols, rows);
        let mut grid = Grid::new(cols, rows);
        let mut be = MemBackend::default();
        let mut ms = Vec::new();
        let mut timed = |h: &mut Harness, k: &str, ms: &mut Vec<f64>| {
            let t = Instant::now();
            h.app.handle(Event::Key(key(k)), &mut h.effects);
            h.pump_jobs();
            h.app.render(&mut grid);
            be.present(&grid);
            ms.push(t.elapsed().as_secs_f64() * 1e3);
        };
        // Opening the screen counts: a key that opens a screen must also fit in a frame.
        for k in case.open {
            timed(&mut h, k, &mut ms);
        }
        let mut r = Lcg(11);
        for _ in 0..400 {
            let k = case.stream[r.below(case.stream.len())];
            timed(&mut h, k, &mut ms);
        }
        ms.sort_by(f64::total_cmp);
        let p = |q: f64| ms[((ms.len() as f64 * q) as usize).min(ms.len() - 1)];
        let (p50, p99, max) = (p(0.5), p(0.99), *ms.last().unwrap());
        println!(
            "{:<34} n={} p50={p50:.3}ms p99={p99:.3}ms max={max:.3}ms",
            case.name,
            ms.len()
        );
        worst = worst.max(p99);
        if p99 > BUDGET_MS {
            eprintln!("FAIL: {} p99 {p99:.2} ms exceeds {BUDGET_MS} ms", case.name);
            failed = true;
        }
        if max > BUDGET_MS {
            eprintln!("note: {} worst single key {max:.2} ms", case.name);
        }
    }
    if failed {
        std::process::exit(1);
    }
    println!(
        "ok: worst p99 {worst:.3} ms within {BUDGET_MS} ms ({cols}x{rows} grid, 2,000 songs, 4 weeks scheduled)"
    );
}
