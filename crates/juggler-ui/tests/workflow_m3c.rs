//! Milestone 3c exit, scripted: one person builds a floating clock with its floating rules, adds
//! timing positions and the timing scheduler, sets daylight saving dates and schedules a week,
//! using the keyboard alone.

use juggler_core::clock::ClockPos;
use juggler_core::{CatCode, ClockCode, Date, DateHour, LevelKey, StationState};
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 5).unwrap() // a Monday
}

fn csv(dir: &std::path::Path) -> std::path::PathBuf {
    let mut s = String::from("id,title,artist1,category,level,runtime\n");
    for n in 1..=30 {
        s.push_str(&format!("{n},Hot {n},Hot Artist {n},H,1,3:00\n"));
    }
    // Recurrents of every length from 2:30 to 9:00, ten seconds apart.
    for n in 0..40u32 {
        let secs = 150 + 10 * n;
        s.push_str(&format!(
            "{},Recurrent {n},Recurrent Artist {n},R,1,{}:{:02}\n",
            101 + n,
            secs / 60,
            secs % 60
        ));
    }
    let p = dir.join("songs.csv");
    std::fs::write(&p, s).unwrap();
    p
}

fn cat(c: char) -> CatCode {
    CatCode::new(c).unwrap()
}

#[test]
fn a_floating_timed_week_by_keyboard_alone() {
    let dir = std::env::temp_dir().join(format!("juggler-workflow-m3c-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = csv(&dir);
    let mut h = Harness::new(StationState::default(), today());
    h.render_each = Some((80, 25));

    // Categories and songs.
    h.keys(&["2", "1"]);
    h.categories(&[("H", "Hot", "1", "5"), ("R", "Recurrent", "2", "100%")]);
    h.keys(&["Esc", "Esc", "5", "2", "1", "Down"]);
    h.typed(file.to_str().unwrap());
    h.key("F2");
    assert_eq!(h.st().library.len(), 70, "{}", h.text());
    h.keys(&["Esc", "Esc", "Esc"]);

    // Timing: every R level-1 song is in timing group 1 (columns Th1–3, Tw1–3, Ti1–3).
    h.keys(&["2", "7"]);
    assert!(
        h.app.top_title().starts_with("Twofer/theme/timing"),
        "{}",
        h.text()
    );
    h.keys(&["Down", "End", "Left", "Left"]);
    h.typed("1");
    h.key("F2");
    let timing = &h.st().policy.set(1).special.timing;
    assert_eq!(timing.groups.get(&LevelKey::new(cat('R'), 1)), Some(&1));
    h.keys(&["Esc", "Esc"]);

    // Clock FL: ten floating positions, then two timing positions.
    h.keys(&["3", "1", "Insert"]);
    h.typed("FL");
    h.keys(&["Enter", "Enter"]);
    h.typed("Floating");
    h.key("Enter");
    // Each End-Insert lands above the last row, so the last row is typed first.
    let mut order = vec!["#"];
    order.extend(["*"; 10]);
    order.push("#");
    for pos in order {
        h.keys(&["End", "Insert", "Enter", "Ctrl-U"]);
        h.typed(pos);
        h.key("Enter");
    }
    // Without floating rules the clock cannot be saved.
    h.key("F2");
    assert!(h.text().contains("F3 floating rules"), "{}", h.text());
    // H: quota 5, one song apart, random order; R: quota 5.
    h.key("F3");
    assert!(
        h.app.top_title().starts_with("Floating rules"),
        "{}",
        h.text()
    );
    h.typed("5");
    h.keys(&["Right", "Right"]);
    h.typed("1");
    h.keys(&["Right", "Right", "Ctrl-U"]);
    h.typed("Y");
    h.keys(&["Down", "Home"]);
    h.typed("5");
    assert!(
        h.text().contains("10 clock requests   10 total quota"),
        "{}",
        h.text()
    );
    // Priorities: sweep and apart stay breakable; not next to unbreakable.
    h.key("F5");
    h.keys(&["Down", "Down"]);
    h.typed("U");
    h.keys(&["F2", "F2"]);
    h.key("F2");
    let code = ClockCode::parse("FL").unwrap();
    let clock = h.st().clocks[&code].clone();
    assert_eq!(clock.positions.len(), 12, "{}", h.text());
    assert_eq!(clock.positions[0], ClockPos::Float);
    assert_eq!(clock.positions[11], ClockPos::Timing);
    let f = &clock.floating;
    assert_eq!(f.total_quota(), 10);
    assert_eq!(f.cats[&cat('H')].min_apart, Some(1));
    assert!(f.cats[&cat('H')].random);
    assert_eq!(f.next, juggler_core::floating::FloatDrop::Unbreakable);
    // Assigned everywhere.
    h.keys(&["Esc", "3"]);
    h.typed(&"FL".repeat(24));
    for _ in 0..6 {
        h.keys(&["Down", "F8"]);
    }
    h.keys(&["F2", "Esc"]);

    // Day scheduler: fall back on Sunday the 11th at 1, the timing scheduler on pass 3.
    h.keys(&["4", "1", "F5", "Tab", "Tab"]);
    h.typed("2026-10-12");
    h.key("F2");
    assert!(h.text().contains("not a Sunday"), "{}", h.text());
    h.key("Ctrl-U");
    h.typed("2026-10-11");
    h.key("F2");
    assert_eq!(
        h.st().settings.get("dst_fall").map(String::as_str),
        Some("2026-10-11")
    );
    h.keys(&["F3", "Down", "Down", "Down", "Down"]);
    h.typed("3");
    h.key("F2");
    assert_eq!(
        h.st().settings.get("pass_timing").map(String::as_str),
        Some("3")
    );
    h.key("F10");
    assert!(h.text().contains("Done:"), "{}", h.text());

    let st = h.st().clone();
    let (under, over) = (30, 30);
    let mut timed = 0;
    for (at, hour) in &st.log {
        let doubled = *at == DateHour::new(Date::from_ymd(2026, 10, 11).unwrap(), 1);
        assert_eq!(hour.entries.len(), if doubled { 24 } else { 12 }, "{at}");
        // Every floating position holds a song: five H and five R per clock run.
        let floats: Vec<char> = hour
            .entries
            .iter()
            .filter(|e| e.pos == ClockPos::Float)
            .map(|e| st.library[&e.song.expect("filled").0].category.as_char())
            .collect();
        let copies = if doubled { 2 } else { 1 };
        assert_eq!(
            floats.iter().filter(|c| **c == 'H').count(),
            5 * copies,
            "{at}"
        );
        assert_eq!(
            floats.iter().filter(|c| **c == 'R').count(),
            5 * copies,
            "{at}"
        );
        if doubled {
            continue;
        }
        // An hour that got a timing song is timed to the hour; one that got none had a gap no
        // one or two songs from 2:30 to 9:00 could fill.
        let length = |range: std::ops::Range<usize>| -> i64 {
            hour.entries[range]
                .iter()
                .filter_map(|e| e.song)
                .map(|(id, _)| st.library[&id].runtime.0 as i64)
                .sum()
        };
        let (floating, total) = (length(0..10), length(0..12));
        if hour.entries[10..].iter().any(|e| e.song.is_some()) {
            assert!(
                (3600 - under..=3600 + over).contains(&total),
                "{at}: {total}"
            );
            timed += 1;
        } else {
            let open = 3600 - floating;
            assert!(
                !juggler_core::timed::acceptable(open, 2, under, over)
                    .iter()
                    .any(|(lo, hi)| *hi >= 150 && *lo <= 540),
                "{at}: {open} open and nothing placed"
            );
        }
    }
    assert!(timed > 60, "{timed} hours timed");
    h.keys(&["Esc", "Esc"]);
    let _ = std::fs::remove_dir_all(&dir);
}
