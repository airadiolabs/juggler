//! Milestone 6a exit, scripted: with two stations on the list, one person copies a category's
//! songs to the other, copies a clock, and simulcasts a morning into it; opening the other
//! station shows the songs, the clock and the schedule, using the keyboard alone.

use juggler_core::clock::{Breaknote, Clock, ClockPos};
use juggler_core::library::Song;
use juggler_core::policy::{Category, Depth};
use juggler_core::*;
use juggler_store::ChangeSink;
use juggler_store::stations::{Registry, registry_path};
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 12).unwrap()
}

/// This station: Gold (G), six songs, clock AA (three G1 and breaknote 1) in every hour.
fn here() -> StationState {
    let mut st = StationState::default();
    st.info.call_letters = "WFM".into();
    let g = CatCode::new('G').unwrap();
    st.policy.categories.insert(
        g,
        Category {
            code: g,
            name: "Gold".into(),
            display_order: 0,
            pass: Some(1),
        },
    );
    st.policy
        .set_mut(1)
        .depth
        .insert(LevelKey::new(g, 1), Depth::Count(6));
    for n in 1..=6u32 {
        let s = Song::new(
            SongId::new(&n.to_string()).unwrap(),
            &format!("Gold {n}"),
            &format!("Artist {n}"),
            g,
            1,
            Runtime(200),
        );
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
    let aa = ClockCode::parse("AA").unwrap();
    let m = ClockPos::Music {
        cat: g,
        level: Some(1),
    };
    st.clocks.insert(
        aa,
        Clock::new(aa, "Gold hour", vec![m, m, m, ClockPos::Breaknote(1)]),
    );
    for day in Weekday::ALL {
        for hour in 0..24 {
            st.assignment.cells.insert((day, hour), aa);
        }
    }
    st
}

/// The other station: category G and its own clock BB (three G1) in every hour, no songs.
const OTHER: &str = r#"
[station]
call_letters = "WAM"
slogan = "Sister"

[[category]]
code = "G"
name = "Gold"
pass = 1

[[clock]]
code = "BB"
name = "AM hour"
positions = ["G1", "G1", "G1"]

[assignment]
all = "BB"
"#;

#[test]
fn copying_to_another_station_by_keyboard_alone() {
    let data = std::env::temp_dir().join(format!("juggler-workflow-m6a-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let other = data.join("WAM.juggler");
    {
        let (st, mut w) = juggler_store::open(&other, |_| {}).unwrap();
        w.submit(juggler_store::import::setup_toml(&st, OTHER).unwrap());
        w.close().unwrap();
    }
    let mut reg = Registry::default();
    reg.entry(&other).calls = "WAM".into();
    reg.save(&registry_path(&data)).unwrap();

    let mut h = Harness::new(here(), today());
    h.render_each = Some((100, 30));
    h.app.env_mut().data = data.clone();
    h.keys(&["4", "1", "F10"]);
    assert!(h.text().contains("Done:"), "{}", h.text());
    h.keys(&["Esc", "Esc"]);

    // Utilities → Other stations → Copy songs: WAM, to it, all of G.
    h.keys(&["5", "5", "1"]);
    assert!(h.text().contains("WAM"), "{}", h.text());
    h.keys(&["Enter", "Enter"]);
    assert!(
        h.app.top_title().starts_with("Copy songs to WAM"),
        "{}",
        h.text()
    );
    h.key("F6");
    h.typed("G");
    h.key("Enter");
    assert!(h.text().contains("Gold 6"), "{}", h.text());
    // The Copy into column: the first song goes in at level 2.
    assert!(h.text().contains("Copy into:"), "{}", h.text());
    h.keys(&["Home", "Tab", "Tab", "Tab"]);
    h.typed("2");
    h.key("Enter");
    h.keys(&["F2", "F2"]);
    assert!(h.text().contains("Song copied"), "{}", h.text());
    assert!(h.text().contains("G2 Gold"), "{}", h.text());
    h.keys(&["Esc", "Esc"]);

    // Copy clocks: tag AA, copy; its breaknote goes with it.
    h.keys(&["2", "Enter", "Enter", "Enter", "F2", "F2"]);
    assert!(h.text().contains("Clock copied AA"), "{}", h.text());
    h.keys(&["Esc", "Esc"]);

    // Simulcast 6–9 this morning.
    h.keys(&["3", "Enter", "Enter"]);
    assert_eq!(h.app.top_title(), "Copy options", "{}", h.text());
    h.key("Tab");
    h.typed(&today().to_string());
    h.key("Tab");
    h.typed(&today().to_string());
    h.keys(&["Tab", "Ctrl-U"]);
    h.typed("6-9");
    h.key("F2");
    assert!(h.text().contains("hours changed in WAM"), "{}", h.text());
    assert!(h.text().contains("All IDs found"), "{}", h.text());
    h.keys(&["Esc", "Esc"]);

    // And the other way: copy WAM's clock BB from it.
    assert_eq!(h.app.top_title(), "Other stations", "{}", h.text());
    h.keys(&["2", "Enter", "Down", "Enter"]);
    assert!(
        h.app.top_title().starts_with("Copy clocks from WAM"),
        "{}",
        h.text()
    );
    assert!(h.text().contains("BB"), "{}", h.text());
    h.keys(&["Down", "Enter", "F2", "F2"]);
    assert!(h.text().contains("Clock copied BB"), "{}", h.text());
    assert!(h.st().clocks.contains_key(&ClockCode::parse("BB").unwrap()));
    while h.app.top_title() != "Main menu" {
        h.key("Esc");
    }

    // The other station, opened afresh.
    let (st, w) = juggler_store::open(&other, |_| {}).unwrap();
    w.close().unwrap();
    assert_eq!(st.library.len(), 6);
    assert!(st.clocks.contains_key(&ClockCode::parse("AA").unwrap()));
    assert_eq!(st.breaknotes[&1].text, "Spots");
    for hour in 6..=9 {
        let hr = &st.log[&DateHour::new(today(), hour)];
        assert_eq!(
            hr.entries.iter().filter(|e| e.song.is_some()).count(),
            3,
            "hour {hour}"
        );
    }
    assert!(!st.log.contains_key(&DateHour::new(today(), 10)));
    assert!(st.verify().is_empty(), "{:?}", st.verify());
    let _ = std::fs::remove_dir_all(&data);
}
