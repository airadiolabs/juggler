//! Milestone 3a exit, scripted: one person adds rotating, always and anniversary notes to songs
//! and artists, puts notes on a log format, files three days of logs and sees the rotation and a
//! kill, and changes twenty songs in the mass changer, using the keyboard alone.

use std::collections::BTreeSet;

use juggler_core::{Date, SongId, StationState};
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 5).unwrap() // a Monday
}

fn csv(dir: &std::path::Path) -> std::path::PathBuf {
    let mut s = String::from("id,title,artist1,category,level,runtime\n");
    for n in 1..=30 {
        s.push_str(&format!("{n},Hot {n},Artist {n},H,1,3:{:02}\n", 10 + n));
    }
    for n in 101..=140 {
        s.push_str(&format!("{n},Gold {n},Gold Artist {n},G,1,3:30\n"));
    }
    let p = dir.join("songs.csv");
    std::fs::write(&p, s).unwrap();
    p
}

/// A new note in the notes window: text, then Tab to a field and a value for each pair.
fn new_note(h: &mut Harness, text: &str, fields: &[(usize, &str)]) {
    h.key("Insert");
    assert!(h.app.top_title().starts_with("New note"), "{}", h.text());
    h.typed(text);
    let mut at = 0;
    for (field, value) in fields {
        while at < *field {
            h.key("Tab");
            at += 1;
        }
        if value.starts_with(' ') {
            for _ in 0..value.len() {
                h.key("Space");
            }
        } else {
            h.typed(value);
        }
    }
    h.key("F2");
}

#[test]
fn notes_on_the_log_and_the_mass_changer_by_keyboard_alone() {
    let dir = std::env::temp_dir().join(format!("juggler-workflow-m3a-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = csv(&dir);
    let mut h = Harness::new(StationState::default(), today());
    h.render_each = Some((80, 25));

    // Setup and a scheduled week, as in the earlier exits.
    h.keys(&["2", "1"]);
    h.categories(&[("H", "Hot", "1", "5"), ("G", "Gold", "2", "25%")]);
    h.keys(&["Esc", "Esc", "5", "2", "1", "Down"]);
    h.typed(file.to_str().unwrap());
    h.key("F2");
    h.keys(&["Esc", "Esc", "Esc", "3", "1", "Insert"]);
    h.typed("AA");
    h.keys(&["Enter", "Enter"]);
    h.typed("Clock");
    h.key("Enter");
    for pos in ["H1", "G1", "H1", "G1"] {
        h.keys(&["End", "Insert", "Enter", "Ctrl-U"]);
        h.typed(pos);
        h.key("Enter");
    }
    h.keys(&["F2", "Esc", "3"]);
    h.typed(&"AA".repeat(24));
    for _ in 0..6 {
        h.keys(&["Down", "F8"]);
    }
    h.keys(&["F2", "Esc", "4", "1", "F10"]);
    assert!(h.text().contains("Done:"), "{}", h.text());
    h.keys(&["Esc", "Esc"]);
    let dates: Vec<Date> = h
        .st()
        .log
        .keys()
        .map(|a| a.date)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    // Song 1: two rotating notes, an always note and one that prints twice.
    h.keys(&["1", "2"]);
    h.typed("1");
    h.key("F2");
    assert!(h.app.top_title().starts_with("Song card"), "{}", h.text());
    h.key("F3");
    new_note(&mut h, "Rotate one", &[]);
    new_note(&mut h, "Rotate two", &[]);
    new_note(&mut h, "Always here", &[(6, "a")]);
    new_note(&mut h, "Twice only", &[(4, "2"), (6, "a")]);
    assert_eq!(h.st().library[&SongId::new("1").unwrap()].notes.len(), 4);
    // Artist 1's birthday, the day after the first scheduled date.
    h.keys(&["Esc", "F4"]);
    assert!(h.app.top_title() == "Notes", "{}", h.text());
    let birthday = dates[0].add_days(1);
    let (_, m, d) = birthday.ymd();
    new_note(
        &mut h,
        "Birthday",
        &[(5, &format!("1970-{m:02}-{d:02}")), (6, "  ")],
    );
    assert_eq!(h.st().artist_notes["Artist 1"].len(), 1);
    h.keys(&["Esc", "Esc", "Esc", "Esc"]);

    // Format 1: notes on line 3; artist 1's notes; anniversaries 3 days before, 2 after.
    h.keys(&["7", "F4", "Enter", "Enter"]);
    assert_eq!(h.app.top_title(), "Song design, format 1");
    // Down to the notes item, wherever it stands in the list.
    let notes = juggler_core::logformat::SongItem::ALL
        .iter()
        .position(|i| *i == juggler_core::logformat::SongItem::Notes)
        .unwrap();
    h.key("Ctrl-Home");
    for _ in 0..notes {
        h.key("Down");
    }
    h.keys(&["Shift-Tab", "Shift-Tab"]);
    h.typed("3");
    h.key("Tab");
    h.typed("5");
    h.key("Tab");
    h.typed("50");
    h.key("F2");
    // Saved, back on format 1's parts: its parameters are the fourth.
    h.keys(&["Down", "Down", "Down", "Enter"]);
    assert_eq!(h.app.top_title(), "Log parameters");
    for _ in 0..7 {
        h.key("Tab");
    }
    h.key("Space"); // artist notes: artist 1
    h.keys(&["Tab", "Ctrl-U"]);
    h.typed("3");
    h.keys(&["Tab", "Ctrl-U"]);
    h.typed("2");
    h.key("F2");
    h.keys(&["Esc", "Esc"]);
    assert_eq!(h.app.top_title(), "Print the log");

    // File three days of logs in format 1, one after the other.
    let mut texts = Vec::new();
    for (i, d) in dates.iter().take(3).enumerate() {
        h.keys(&["Home", "Ctrl-U"]);
        h.typed(&d.to_string());
        h.keys(&["Tab", "Tab", "Ctrl-U"]);
        h.typed(&d.to_string());
        h.keys(&["Tab", "Tab", "Tab"]);
        h.typed("1");
        h.key("F9");
        let path = dir.join(format!("log{i}.txt"));
        h.key("Ctrl-U");
        h.typed(path.to_str().unwrap());
        h.key("Enter");
        texts.push(std::fs::read_to_string(&path).unwrap());
    }
    let all = texts.concat();
    // Song 1 plays several times a day; its rotating notes take turns.
    let ones = all.matches("Rotate one").count();
    let twos = all.matches("Rotate two").count();
    assert!(
        ones > 0 && twos > 0 && ones.abs_diff(twos) <= 1,
        "{ones} {twos}"
    );
    assert_eq!(all.matches("Always here").count(), ones + twos);
    // The counted note printed twice and is gone from the station.
    assert_eq!(all.matches("Twice only").count(), 2);
    let st = h.st().clone();
    assert!(!st.notes.values().any(|n| n.text == "Twice only"));
    assert_eq!(st.library[&SongId::new("1").unwrap()].notes.len(), 3);
    // The birthday prints with the date and years on the days around it.
    assert!(
        texts[0].contains(&format!("Birthday {m}/{d}/70 (56)")),
        "{}",
        texts[0]
    );
    h.key("Esc");

    // The mass changer: every Hot song, mood 4 on the first twenty.
    h.keys(&["1", "3"]);
    assert_eq!(h.app.top_title(), "Mass changer");
    h.key("F6");
    h.typed("H");
    h.key("Enter");
    assert!(h.text().contains("30 songs"), "{}", h.text());
    h.key("Ctrl-Home");
    for _ in 0..20 {
        for _ in 0..6 {
            h.key("Tab"); // to the mood column
        }
        h.typed("4");
        h.key("Enter");
    }
    h.key("F2");
    let st = h.st().clone();
    let moods = st
        .library
        .values()
        .filter(|s| s.category.as_char() == 'H' && s.mood == Some(4))
        .count();
    assert_eq!(moods, 20);
    h.key("Esc");
    let _ = std::fs::remove_dir_all(&dir);
}
