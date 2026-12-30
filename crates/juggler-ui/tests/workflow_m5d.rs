//! Milestone 5d exit, scripted: one person views the energy triplets and optimum, opens the clock
//! analysis, sets the day scheduler to file the schedule summary and title analysis, runs it and
//! finds both files, and views a special artist's play history, using the keyboard alone.

use juggler_core::clock::{Clock, ClockPos};
use juggler_core::library::Song;
use juggler_core::policy::{Category, Depth};
use juggler_core::rules::{EnergySettings, RuleId};
use juggler_core::*;
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 12).unwrap()
}

/// Category A, twelve songs; energy rule and a special artist in policy 1; clock AA (three A1)
/// in every hour.
fn station() -> StationState {
    let mut st = StationState::default();
    let a = CatCode::new('A').unwrap();
    st.policy.categories.insert(
        a,
        Category {
            code: a,
            name: "Power".into(),
            display_order: 0,
            pass: Some(1),
        },
    );
    let p = st.policy.set_mut(1);
    p.depth.insert(LevelKey::new(a, 1), Depth::Count(12));
    p.rules.energy[0] = Some(EnergySettings {
        max_in_row: [Some(1), Some(1), Some(2), Some(2), Some(1)],
        total_min: 7,
        total_max: 13,
        step_up: 3,
        step_down: 2,
    });
    p.rules.special_artist.insert("Artist 1".into(), 3600);
    for n in 1..=12u32 {
        let s = Song::new(
            SongId::new(&n.to_string()).unwrap(),
            &format!("Song {n}"),
            &format!("Artist {n}"),
            a,
            1,
            Runtime(200),
        );
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    }
    let aa = ClockCode::parse("AA").unwrap();
    let m = ClockPos::Music {
        cat: a,
        level: Some(1),
    };
    st.clocks.insert(aa, Clock::new(aa, "Three", vec![m, m, m]));
    for day in Weekday::ALL {
        for hour in 0..24 {
            st.assignment.cells.insert((day, hour), aa);
        }
    }
    st
}

fn home(h: &mut Harness) {
    while h.app.top_title() != "Main menu" {
        h.key("Esc");
    }
}

/// Music policy → a rule's menu → the rule.
fn rule(h: &mut Harness, id: RuleId) {
    let path: &[&str] = match id {
        RuleId::Energy => &["2", "4", "1"],
        RuleId::SpecialArtist => &["2", "5", "2"],
        _ => unreachable!("no menu path for {id:?}"),
    };
    h.keys(path);
}

#[test]
fn analyses_by_keyboard_alone() {
    let dir = std::env::temp_dir().join(format!("juggler-workflow-m5d-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = Harness::new(station(), today());
    h.render_each = Some((120, 40));
    h.app.env_mut().dir = dir.clone();

    // Energy: F9 shows the triplet sequences and the optimum, as.
    rule(&mut h, RuleId::Energy);
    h.key("F9");
    let shown = h.text();
    assert!(shown.contains("Sequences of 3 tunes by Energy"), "{shown}");
    h.key("Ctrl-End");
    let shown = h.text();
    assert!(
        shown.contains("Optimal percentage  9% 16% 29% 28% 15%"),
        "{shown}"
    );
    home(&mut h);

    // The clock analysis: F4 in the clock editor.
    h.keys(&["3", "1", "Enter", "F4"]);
    let shown = h.text();
    assert!(shown.contains("Clock analysis AA"), "{shown}");
    assert!(shown.contains("Music        3"), "{shown}");
    home(&mut h);

    // Day scheduler: F9 report options, schedule summary and title analysis; then a run.
    h.keys(&[
        "4", "1", "F9", "Tab", "Space", "Tab", "Tab", "Tab", "Space", "F2",
    ]);
    assert_eq!(
        h.st().settings.get("run_summary").map(String::as_str),
        Some("file")
    );
    assert_eq!(
        h.st().settings.get("run_titles").map(String::as_str),
        Some("alphabetical")
    );
    h.key("F10");
    assert!(h.text().contains("Filed 2 reports"), "{}", h.text());
    let files: Vec<String> = std::fs::read_dir(dir.join("reports"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    let summary = files
        .iter()
        .find(|f| f.starts_with("schedule-summary-"))
        .expect("the schedule summary");
    assert!(
        files.iter().any(|f| f.starts_with("title-analysis-")),
        "{files:?}"
    );
    let text = std::fs::read_to_string(dir.join("reports").join(summary)).unwrap();
    assert!(text.contains("Summary for scheduling pass 1"), "{text}");
    assert!(text.contains("Songs Scheduled"), "{text}");
    home(&mut h);

    // Special artist: Ctrl-Y (Alt-F7) shows the last plays of Artist 1.
    rule(&mut h, RuleId::SpecialArtist);
    assert_eq!(
        h.app.top_title(),
        "Special artist separation",
        "{}",
        h.text()
    );
    h.key("Ctrl-Y");
    let shown = h.text();
    assert!(shown.contains("Play history: Artist 1"), "{shown}");
    assert!(shown.contains("Average turnover"), "{shown}");
    home(&mut h);
    let _ = std::fs::remove_dir_all(&dir);
}
