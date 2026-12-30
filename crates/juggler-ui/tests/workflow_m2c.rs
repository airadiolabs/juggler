//! Milestone 2c exit, scripted: one person sets a position rule and a fallback on a clock,
//! assigns a second grid to a date, and schedules a week with no-repeat on, using the keyboard
//! alone. Every key goes through the real keymap and screens, drawn at 80 × 25.

use std::collections::BTreeSet;

use juggler_core::clock::ClockPos;
use juggler_core::rules::RuleId;
use juggler_core::{CatCode, ClockCode, Date, DateHour, StationState};
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 5).unwrap() // a Monday
}

fn csv(dir: &std::path::Path) -> std::path::PathBuf {
    let mut s = String::from("id,title,artist1,category,level,runtime,opener\n");
    for n in 1..=30 {
        s.push_str(&format!(
            "{n},Hot {n},Artist {n},H,1,3:{:02},\n",
            10 + n % 40
        ));
    }
    for n in 101..=140 {
        // Only every fifth Gold song is an opener.
        let opener = if n % 5 == 0 { "O" } else { "" };
        s.push_str(&format!(
            "{n},Gold {n},Gold Artist {},G,1,3:30,{opener}\n",
            n % 20
        ));
    }
    let p = dir.join("songs.csv");
    std::fs::write(&p, s).unwrap();
    p
}

/// Make a clock from the clocks list: code, name, then positions typed into the editor.
fn make_clock(h: &mut Harness, code: &str, positions: &[&str]) {
    h.key("Insert");
    h.typed(code);
    h.keys(&["Enter", "Enter"]);
    h.typed("Clock");
    h.key("Enter");
    for pos in positions {
        h.keys(&["End", "Insert", "Enter", "Ctrl-U"]);
        h.typed(pos);
        h.key("Enter");
    }
}

#[test]
fn position_rule_fallback_second_grid_and_no_repeat_by_keyboard_alone() {
    let dir = std::env::temp_dir().join(format!("juggler-workflow-m2c-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = csv(&dir);
    let mut h = Harness::new(StationState::default(), today());
    h.render_each = Some((80, 25));
    let gold = CatCode::new('G').unwrap();

    // Categories H (pass 1, depth 5) and G (pass 2, depth 25%).
    h.keys(&["2", "1"]);
    h.categories(&[("H", "Hot", "1", "5"), ("G", "Gold", "2", "25%")]);
    h.keys(&["Esc", "Esc"]);
    h.keys(&["5", "2", "1", "Down"]);
    h.typed(file.to_str().unwrap());
    h.key("F2");
    assert_eq!(h.st().library.len(), 70, "{}", h.text());
    h.keys(&["Esc", "Esc", "Esc"]);

    // Clocks: AA holds G1 H1 G1 H1 (each End-Insert lands above the last row); on the
    // first G1, F8 sets opener O and fallback H1.
    h.keys(&["3", "1"]);
    make_clock(&mut h, "AA", &["H1", "G1", "H1", "G1"]);
    h.keys(&["Home", "Down"]); // the name row, then the first G1
    h.key("F8");
    assert_eq!(h.app.top_title(), "Position rules");
    h.key("Tab"); // exact time → opener
    h.typed("O");
    for _ in 0..6 {
        h.key("Tab"); // → fallback
    }
    h.typed("H1");
    h.key("F2");
    h.key("F2"); // save the clock
    let aa = ClockCode::parse("AA").unwrap();
    let r = h.st().clocks[&aa].rules[0];
    assert_eq!(r.opener, Some((false, b'O')), "{r:?}");
    assert_eq!(
        r.fallback,
        Some((CatCode::new('H').unwrap(), Some(1), false))
    );
    // BB = H1 H1, for the second grid.
    make_clock(&mut h, "BB", &["H1", "H1"]);
    h.key("F2");
    h.key("Esc");

    // Grid 1: AA everywhere. Grid 2 (PgDn): BB everywhere.
    h.key("3");
    h.typed(&"AA".repeat(24));
    for _ in 0..6 {
        h.keys(&["Down", "F8"]);
    }
    h.key("F2");
    h.key("3");
    h.key("PgDn");
    assert!(h.text().contains("grid 2"), "{}", h.text());
    h.keys(&["Home"]);
    h.typed(&"BB".repeat(24));
    for _ in 0..6 {
        h.keys(&["Down", "F8"]);
    }
    h.key("F2");
    assert_eq!(h.st().grids.more[&2].cells.len(), 168);
    // Clock parameters (grid rotation and dates): Wednesday the 7th uses grid 2.
    h.keys(&["6", "Insert"]);
    h.typed("2026-10-07 2");
    h.key("Enter");
    assert_eq!(
        h.st()
            .grids
            .dates
            .get(&Date::from_ymd(2026, 10, 7).unwrap()),
        Some(&2)
    );
    h.keys(&["Esc", "Esc"]);

    // Priorities for G: Clock Opener unbreakable, the fallback point breakable.
    h.keys(&["2", "2", "Tab"]);
    let opener = juggler_core::rules::RuleRef::new(RuleId::ClockOpener);
    insert_rule(&mut h, &[], opener);
    // Insert the fallback point, then carry it below the line.
    insert_rule(
        &mut h,
        &[opener],
        juggler_core::rules::RuleRef::new(RuleId::FallbackPoint),
    );
    // It lands above Clock Opener; carry it down past it and across the line.
    h.keys(&["Alt-M", "Down", "Down", "Alt-M"]);
    h.key("F2");
    let list = &h.st().policy.set(1).priorities[&gold];
    assert!(
        list.unbreakable
            .iter()
            .any(|r| r.rule == RuleId::ClockOpener),
        "{list:?}"
    );
    assert_eq!(list.fallback_marker(), Some(0), "{list:?}");
    h.key("Esc");

    // Day scheduler: No-repeat on; its grid makes each day a period (Monday A … Sunday G).
    h.keys(&["4", "1"]);
    for _ in 0..7 {
        h.key("Tab");
    }
    h.key(" "); // No-repeat: no → yes
    h.key("Enter");
    assert_eq!(h.app.top_title(), "No-repeat");
    for day in ["A", "B", "C", "D", "E", "F", "G"] {
        h.key("Home");
        h.typed(&day.repeat(48)); // two letters per hour cell
        h.key("Down");
    }
    h.key("F2");
    h.key("F10");
    assert!(h.text().contains("Done:"), "{}", h.text());
    let st = h.st().clone();
    assert!(st.no_repeat.on);
    assert!(st.verify().is_empty(), "{:?}", st.verify());

    // Wednesday uses grid 2's clock.
    let wed = Date::from_ymd(2026, 10, 7).unwrap();
    assert_eq!(st.log[&DateHour::new(wed, 10)].clock.as_str(), "BB");
    // No song plays twice in a day.
    for d in 0..7 {
        let date = today().add_days(d);
        let mut seen = BTreeSet::new();
        for hr in 0..24 {
            for e in &st.log[&DateHour::new(date, hr)].entries {
                if let Some((id, _)) = e.song {
                    assert!(
                        seen.insert(id),
                        "{id} twice on {date} hour {hr}: {:?}\n{:?}",
                        st.no_repeat,
                        st.audits
                            .iter()
                            .filter(|((a, _), _)| *a == DateHour::new(date, hr))
                            .collect::<Vec<_>>()
                    );
                }
            }
        }
    }
    // The opener position falls back to H when no Gold opener passes.
    let fell_back = st
        .audits
        .values()
        .filter(|a| a.fallback.as_deref() == Some("fallback H1"))
        .count();
    assert!(
        fell_back > 0,
        "the fallback was used: {:?}",
        st.audits
            .values()
            .filter_map(|a| a.fallback.clone())
            .collect::<BTreeSet<_>>()
    );
    for ((at, i), a) in &st.audits {
        let e = st.log[at].entries[*i as usize];
        if let (ClockPos::Music { cat, .. }, Some((id, _))) = (e.pos, e.song)
            && cat == gold
            && e.rules.opener.is_some()
            && st.library[&id].category == gold
        {
            assert_eq!(st.library[&id].opener.as_deref(), Some("O"), "{a:?}");
        }
    }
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
