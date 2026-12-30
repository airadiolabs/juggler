//! Milestone 2b exit, scripted: one person sets up the play window and a special artist and
//! schedules a week using the keyboard alone. Every key goes through the real keymap and
//! screens, and every screen is drawn at 80 × 25 after every key.

use juggler_core::clock::ClockPos;
use juggler_core::engine::test_song;
use juggler_core::rules::context::Timeline;
use juggler_core::rules::{RuleId, RuleRef};
use juggler_core::{CatCode, Date, StationState};
use juggler_ui::testing::Harness;

fn today() -> Date {
    Date::from_ymd(2026, 10, 5).unwrap() // a Monday
}

fn csv_m2b(dir: &std::path::Path) -> std::path::PathBuf {
    let mut s = String::from("id,title,artist1,category,level,runtime,packet\n");
    for n in 1..=12 {
        s.push_str(&format!("{n},Hot {n},Artist {n},H,1,3:{:02},\n", 10 + n));
    }
    for n in 101..=140 {
        // Packet 5 (diggable) holds three songs, packet 2005 (not diggable) two.
        let packet = match n {
            101..=103 => "5",
            110..=111 => "2005",
            _ => "",
        };
        s.push_str(&format!(
            "{n},Gold {n},Gold Artist {},G,1,3:30,{packet}\n",
            n % 20
        ));
    }
    let p = dir.join("songs.csv");
    std::fs::write(&p, s).unwrap();
    p
}

#[test]
fn set_up_play_window_and_special_artist_and_schedule_a_week_by_keyboard_alone() {
    let dir = std::env::temp_dir().join(format!("juggler-workflow-m2b-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = csv_m2b(&dir);
    let mut h = Harness::new(StationState::default(), today());
    h.render_each = Some((80, 25));
    let gold = CatCode::new('G').unwrap();

    // Categories H (pass 1, depth 3) and G (pass 2, depth 25%).
    h.keys(&["2", "1"]);
    h.categories(&[("H", "Hot", "1", "3"), ("G", "Gold", "2", "25%")]);
    h.keys(&["Esc", "Esc"]);

    // Import the songs.
    h.keys(&["5", "2", "1", "Down"]);
    h.typed(file.to_str().unwrap());
    h.key("F2");
    assert_eq!(h.st().library.len(), 52, "{}", h.text());
    h.keys(&["Esc", "Esc", "Esc"]);

    // Clocks: AA = H1 G1 H1 G1 in every hour.
    h.keys(&["3", "1", "Insert"]);
    h.typed("AA");
    h.keys(&["Enter", "Enter"]);
    h.typed("Main");
    h.key("Enter");
    for pos in ["H1", "G1", "H1", "G1"] {
        h.keys(&["Home", "Insert", "Enter", "Ctrl-U"]);
        h.typed(pos);
        h.key("Enter");
    }
    h.keys(&["F2", "Esc", "3"]);
    h.typed(&"AA".repeat(24));
    for _ in 0..6 {
        h.keys(&["Down", "F8"]);
    }
    h.keys(&["F2", "Esc"]);

    // Music policy → Rotation rules → Rotation/play window: G ± 2:15.
    h.keys(&["2", "3", "2"]);
    assert_eq!(h.app.top_title(), "Rotation/play window");
    // Row G (categories sort G, H): before 2 h 15 min, after 2 h 15 min.
    for (i, v) in ["2", "15", "2", "15"].into_iter().enumerate() {
        if i > 0 {
            h.key("Right");
        }
        h.typed(v);
    }
    h.key("F2"); // back to the Rotation rules menu
    assert_eq!(
        h.st().policy.set(1).rules.play_window.get(&gold),
        Some(&(8100, 8100))
    );
    h.key("Esc");

    // Artist rules → Special artist separation: Gold Artist 3, two hours.
    h.keys(&["5", "2"]);
    assert_eq!(h.app.top_title(), "Special artist separation");
    h.key("Insert");
    h.typed("gold artist 3"); // letter case follows the songs
    h.key("Enter");
    // The new artist starts at a minute (0 0 1); make it 2 hours.
    h.keys(&["Right", "Ctrl-U"]);
    h.typed("2");
    h.keys(&["Right", "Ctrl-U", "F2"]);
    assert_eq!(
        h.st()
            .policy
            .set(1)
            .rules
            .special_artist
            .get("Gold Artist 3"),
        Some(&7200)
    );
    h.key("Esc"); // F2 returned to the Artist rules menu

    // Priorities: G gets Play Window (1 back) and Special Artist, both unbreakable.
    h.keys(&["2", "Tab"]);
    let pw = RuleRef::other(RuleId::PlayWindow, 1);
    insert_rule(&mut h, &[], pw);
    insert_rule(&mut h, &[pw], RuleRef::new(RuleId::SpecialArtist));
    h.key("F2");
    let list = &h.st().policy.set(1).priorities[&gold];
    let pw = RuleRef::other(RuleId::PlayWindow, 1);
    let special = RuleRef::new(RuleId::SpecialArtist);
    assert!(list.unbreakable.contains(&pw), "{list:?}");
    assert!(list.unbreakable.contains(&special), "{list:?}");
    h.key("Esc");

    // Schedule the week.
    h.keys(&["4", "1"]);
    h.key("F10");
    assert!(h.text().contains("Done:"), "{}", h.text());
    let st = h.st().clone();
    assert_eq!(st.log.len(), 7 * 24);
    assert!(st.verify().is_empty(), "{:?}", st.verify());

    // No placed Gold song breaks either rule in the final log.
    let mut checked = 0;
    for (at, hour) in &st.log {
        for (i, e) in hour.entries.iter().enumerate() {
            let (ClockPos::Music { cat, .. }, Some((id, _))) = (e.pos, e.song) else {
                continue;
            };
            if cat != gold {
                continue;
            }
            let mut st2 = st.clone();
            st2.log.get_mut(at).unwrap().entries[i].song = None;
            let tl = Timeline::new(&st2);
            let fails = test_song(&st2, &tl, (*at, i as u8), cat, &st.library[&id]);
            assert!(
                fails.iter().all(|(r, _)| *r != pw && *r != special),
                "{id} at {at}: {fails:?}"
            );
            checked += 1;
        }
    }
    assert!(checked > 200, "{checked}");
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
