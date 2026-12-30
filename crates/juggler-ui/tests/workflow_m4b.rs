//! Milestone 4b exit, scripted: one person codes key/chords and puts Perfect Harmony on a list,
//! sets a future move, builds an artist tribute clock and schedules a week, using the keyboard
//! alone.

use juggler_core::clock::ClockPos;
use juggler_core::{CatCode, ClockCode, Date, SongId, StationState};
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 5).unwrap() // a Monday
}

fn csv(dir: &std::path::Path) -> std::path::PathBuf {
    let keys = ["CM CM", "Am Am", "FM FM", "Dm Dm"];
    let mut s = String::from("id,title,artist1,category,level,runtime,key_chord\n");
    for n in 1..=30 {
        let artist = if (21..=26).contains(&n) {
            "Beatles".to_string()
        } else {
            format!("Artist {n}")
        };
        s.push_str(&format!(
            "{n},Hit {n},{artist},H,1,3:30,{}\n",
            keys[n as usize % keys.len()]
        ));
    }
    let p = dir.join("songs.csv");
    std::fs::write(&p, s).unwrap();
    p
}

/// Back to the main menu, however deep.
fn home(h: &mut Harness) {
    while h.app.top_title() != "Main menu" {
        h.key("Esc");
    }
}

#[test]
fn harmony_moves_and_an_artist_tribute_by_keyboard_alone() {
    let dir = std::env::temp_dir().join(format!("juggler-workflow-m4b-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = csv(&dir);
    let mut h = Harness::new(StationState::default(), today());
    h.render_each = Some((80, 25));
    let cat = |c| CatCode::new(c).unwrap();

    // Categories H (pass 1) and N (never scheduled), then the songs with their key/chords.
    h.keys(&["2", "1"]);
    h.categories(&[("H", "Hits", "1", "100%"), ("N", "No play", "", "100%")]);
    h.keys(&["Esc", "Esc", "5", "2", "1", "Down"]);
    h.typed(file.to_str().unwrap());
    h.key("F2");
    assert_eq!(h.st().library.len(), 30, "{}", h.text());
    assert_eq!(
        h.st().library[&SongId::new("2").unwrap()]
            .key_chord
            .unwrap()
            .to_string(),
        "FM FM"
    );
    h.keys(&["Esc", "Esc", "Esc"]);

    // A song of our own on the card, key/chord typed in its last field.
    h.keys(&["1", "1"]);
    h.typed("99");
    h.key("Tab");
    h.typed("Own Song");
    h.key("Tab");
    h.typed("Own Artist");
    for _ in 0..3 {
        h.key("Tab");
    }
    h.typed("H");
    for _ in 0..3 {
        h.key("Tab");
    }
    h.typed("3:30");
    h.key("End");
    h.typed("FM FM");
    h.key("F2");
    let own = SongId::new("99").unwrap();
    assert_eq!(
        h.st().library[&own]
            .key_chord
            .map(|k| k.to_string())
            .as_deref(),
        Some("FM FM"),
        "{}",
        h.text()
    );
    home(&mut h);

    // Its future move: to N1 on Wednesday (song card Alt-F).
    h.keys(&["1", "2"]);
    h.typed("99");
    h.keys(&["F2", "Enter", "Alt-F"]);
    assert!(
        h.app.top_title().starts_with("Future moves"),
        "{}",
        h.text()
    );
    h.typed("2026-10-07"); // a full cell moves on to Plays
    h.key("Right");
    h.typed("N");
    h.key("Right");
    h.typed("1");
    h.key("F2");
    let m = &h.st().library[&own].future_moves;
    assert_eq!(m.len(), 1, "{}", h.text());
    assert_eq!((m[0].cat, m[0].level), (cat('N'), 1));
    home(&mut h);

    // Perfect Harmony on H's list, from the Rules window.
    h.keys(&["2", "2"]);
    insert_rule(
        &mut h,
        &[],
        juggler_core::rules::RuleRef::new(juggler_core::rules::RuleId::PerfectHarmony),
    );
    h.key("F2");
    let list = &h.st().policy.set(1).priorities[&cat('H')];
    assert!(
        list.all()
            .any(|(r, _)| r.rule == juggler_core::rules::RuleId::PerfectHarmony),
        "{list:?}"
    );
    home(&mut h);

    // Twofers (and so category artists) draw from H1: Tw1 is the fourth column.
    h.keys(&["2", "7", "Right", "Right", "Right"]);
    h.typed("1");
    h.key("F2");
    home(&mut h);

    // Clock TR: a Beatles tribute sweep, then four H positions.
    h.keys(&["3", "1", "Insert"]);
    h.typed("TR");
    h.keys(&["Enter", "Enter"]);
    h.typed("Tribute");
    h.key("Enter");
    // Each End-Insert lands above the last row, so the last row is typed first.
    for pos in ["H1", "&", "!", "!", "!", "H1", "H1", "H1"] {
        h.keys(&["End", "Insert", "Enter", "Ctrl-U"]);
        h.typed(pos);
        h.key("Enter");
    }
    // Without its artist the clock is not saved.
    h.key("F2");
    assert!(h.text().contains("needs an artist"), "{}", h.text());
    // The & position: F8, the clock artist is the last field.
    h.keys(&["F8", "End"]);
    h.typed("Beatles");
    h.keys(&["F2", "F2"]);
    let tr = ClockCode::parse("TR").unwrap();
    let clock = h.st().clocks[&tr].clone();
    assert_eq!(
        clock.positions[0],
        ClockPos::Artist,
        "{:?}",
        clock.positions
    );
    assert_eq!(clock.artists, vec!["Beatles".to_string()]);
    h.keys(&["Esc", "3"]);
    h.typed(&"TR".repeat(24));
    for _ in 0..6 {
        h.keys(&["Down", "F8"]);
    }
    h.keys(&["F2", "Esc"]);

    // Pass order: the twofer scheduler on pass 2 (rows H, N, themes, twofers, timing).
    h.keys(&["4", "1", "F3", "Down", "Down", "Down"]);
    h.typed("2");
    h.key("F2");
    h.key("F10");
    assert!(h.text().contains("Done:"), "{}", h.text());

    let st = h.st().clone();
    let (mut tributes, mut pairs) = (0, 0);
    for hour in st.log.values() {
        let songs: Vec<Option<&juggler_core::library::Song>> = hour
            .entries
            .iter()
            .map(|e| e.song.map(|(id, _)| &st.library[&id]))
            .collect();
        // The tribute: the & position and the twofers after it are all Beatles.
        for s in songs[..4].iter().flatten() {
            assert!(s.has_artist("Beatles"), "{}", s.artist1);
            tributes += 1;
        }
        // Adjacent H positions that are both filled harmonise perfectly.
        for w in 4..hour.entries.len() - 1 {
            if let (Some(a), Some(b)) = (songs[w], songs[w + 1])
                && let (Some(ka), Some(kb)) = (a.key_chord, b.key_chord)
            {
                assert!(ka.close.perfect(kb.open), "{} into {}", a.id, b.id);
                pairs += 1;
            }
        }
    }
    assert!(
        tributes > 300 && pairs > 200,
        "{tributes} tribute songs, {pairs} pairs"
    );

    // The next day's first open makes the move due on Wednesday (the first unscheduled date is
    // past the scheduled week).
    h.app.env_mut().today = Date::from_ymd(2026, 10, 6).unwrap();
    h.app.startup();
    assert_eq!(h.st().library[&own].category, cat('N'), "{}", h.text());
    assert!(h.text().contains("1 songs moved"), "{}", h.text());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Priorities → Insert: pick `r` from the Rules window, which lists the rules not on the list
/// yet (`have`), markers first, then by name.
fn insert_rule(
    h: &mut Harness,
    have: &[juggler_core::rules::RuleRef],
    r: juggler_core::rules::RuleRef,
) {
    let list = juggler_core::rules::PriorityList {
        unbreakable: have.to_vec(),
        breakable: Vec::new(),
    };
    let at = juggler_ui::screens::policy::rules_window(&list)
        .iter()
        .position(|x| *x == r)
        .expect("in the Rules window");
    h.key("Insert");
    for _ in 0..at {
        h.key("Down");
    }
    h.key("Enter");
}
