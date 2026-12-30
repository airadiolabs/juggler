//! Milestone 5c exit, scripted: one person schedules a position with the criteria command,
//! another with a Q filter, swaps a breaknote, switches to the mood graph, saves parameters that
//! start the scheduler in the graph, and files the emergency log, using the keyboard alone.

use juggler_core::clock::{Breaknote, Clock, ClockPos};
use juggler_core::library::Song;
use juggler_core::log::Placed;
use juggler_core::policy::{Category, Depth};
use juggler_core::*;
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 12).unwrap()
}

/// Category A: twelve songs, two with RAIN in the title, moods 1–5 in turn. Clock AA: three A1
/// positions and breaknote 1, every hour. Breaknotes 1 "Spots long" and 2 "Ad short".
fn station() -> StationState {
    let mut st = StationState::default();
    st.info.call_letters = "WMAN".into();
    st.info.slogan = "Manual radio".into();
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
    st.policy
        .set_mut(1)
        .depth
        .insert(LevelKey::new(a, 1), Depth::Count(12));
    for n in 1..=12u32 {
        let title = match n {
            11 => "Purple Rain".to_string(),
            12 => "Rain Dance".to_string(),
            _ => format!("Song {n}"),
        };
        let mut s = Song::new(
            SongId::new(&n.to_string()).unwrap(),
            &title,
            &format!("Artist {n}"),
            a,
            1,
            Runtime(200),
        );
        s.mood = Some((n % 5 + 1) as u8);
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    }
    for (id, text, secs) in [(1, "Spots long", 240), (2, "Ad short", 60)] {
        st.breaknotes.insert(
            id,
            Breaknote {
                id,
                text: text.into(),
                runtime: Runtime(secs),
                stopset: true,
            },
        );
    }
    let aa = ClockCode::parse("AA").unwrap();
    let music = ClockPos::Music {
        cat: a,
        level: Some(1),
    };
    st.clocks.insert(
        aa,
        Clock::new(
            aa,
            "Three and a break",
            vec![music, music, music, ClockPos::Breaknote(1)],
        ),
    );
    for day in Weekday::ALL {
        for hour in 0..24 {
            st.assignment.cells.insert((day, hour), aa);
        }
    }
    st
}

#[test]
fn manual_scheduler_tools_by_keyboard_alone() {
    let dir = std::env::temp_dir().join(format!("juggler-workflow-m5c-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = Harness::new(station(), today());
    h.render_each = Some((120, 40));

    h.keys(&["4", "1", "F10"]);
    assert!(h.text().contains("Done:"), "{}", h.text());
    h.keys(&["Esc", "Esc"]);

    // Manual scheduler, today; the first music position.
    h.keys(&["4", "2"]);
    assert!(
        h.app.top_title().starts_with("Manual scheduler"),
        "{}",
        h.text()
    );
    h.keys(&["Ctrl-Home", "Down"]);

    // Criteria: titles with RAIN in them; Enter places the most rested.
    h.key("C");
    assert_eq!(h.app.top_title(), "Criteria", "{}", h.text());
    for _ in 0..4 {
        h.key("Tab");
    }
    h.typed("*RAIN*");
    h.key("Enter");
    assert!(h.text().contains("Criteria, most rested"), "{}", h.text());
    h.key("Enter");

    // The next position: Q, mood, the first mood on offer.
    h.key("Down");
    h.key("Q");
    assert!(h.text().contains("Filter on"), "{}", h.text());
    h.keys(&["Enter", "Enter"]);
    assert!(h.text().contains("Mood: 1, most rested"), "{}", h.text());
    h.key("Enter");

    // Breaknotes on view; on the breaknote, B swaps in "Ad short" (first by text).
    h.keys(&["F6", "Down", "Down", "B"]);
    assert!(h.text().contains("Replace this breaknote"), "{}", h.text());
    h.key("Enter");

    // The mood graph.
    h.key("G");
    assert!(h.text().contains("Mood graph"), "{}", h.text());

    // Parameters: start in the flow graphs; F2 saves.
    h.key("P");
    assert_eq!(
        h.app.top_title(),
        "Manual scheduler parameters",
        "{}",
        h.text()
    );
    h.keys(&["Tab", "Space", "F2"]);
    assert_eq!(
        h.st().settings.get("manual_show").map(String::as_str),
        Some("flow graphs")
    );

    // Save the day, then file the emergency log.
    h.key("F2");
    let first = &h.st().log[&DateHour::new(today(), 0)];
    let song = |i: usize| {
        let (id, placed) = first.entries[i].song.expect("a song");
        assert_eq!(placed, Placed::Manual);
        h.st().library[&id].clone()
    };
    assert!(song(0).title.contains("Rain"), "{}", song(0).title);
    assert_eq!(song(1).mood, Some(1));
    assert_eq!(first.entries[3].pos, ClockPos::Breaknote(2));
    let path = dir.join("emergency.txt");
    h.keys(&["F9", "Down", "Enter", "Ctrl-U"]);
    h.typed(path.to_str().unwrap());
    h.key("Enter");
    let text = std::fs::read_to_string(&path).expect("emergency log filed");
    assert_eq!(
        text.matches("WMAN  Manual radio  Monday 2026-10-12")
            .count(),
        24,
        "{text}"
    );
    assert!(
        text.contains("Ad short") && text.contains("Spots long"),
        "{text}"
    );
    assert!(
        text.contains("-- ") || text.contains("- "),
        "graph bars: {text}"
    );

    // Leaving and coming back: the scheduler starts in the graph.
    h.keys(&["Esc", "Esc"]);
    h.keys(&["4", "2"]);
    assert!(h.text().contains("Mood graph"), "{}", h.text());
    while h.app.top_title() != "Main menu" {
        h.key("Esc");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
