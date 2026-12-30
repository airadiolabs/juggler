//! The rule tables typed in place,
//! reached through its rule menus.

use juggler_core::policy::Category;
use juggler_core::*;
use juggler_ui::testing::Harness;

fn cat(c: char) -> CatCode {
    CatCode::new(c).unwrap()
}

fn station() -> StationState {
    let mut st = StationState::default();
    for (i, (c, name)) in [('A', "Power"), ('B', "Current")].into_iter().enumerate() {
        st.policy.categories.insert(
            cat(c),
            Category {
                code: cat(c),
                name: name.into(),
                display_order: i as u16,
                pass: Some(1),
            },
        );
    }
    st
}

fn harness() -> Harness {
    Harness::new(station(), Date::from_ymd(2026, 10, 12).unwrap())
}

#[test]
fn minimum_and_maximum_separation_are_days_hours_and_minutes_per_level() {
    let mut h = harness();
    // Music policy → Rotation rules → Minimum-maximum separation, by letter.
    h.keys(&["M", "R", "M"]);
    assert_eq!(h.app.top_title(), "Minimum-maximum separation");
    // A's level 2 minimum: 1 day 2 hours 30 minutes; B's level 1 maximum: 3 days.
    for _ in 0..3 {
        h.key("Right");
    }
    h.typed("1");
    h.key("Right");
    h.typed("2");
    h.key("Right");
    h.typed("30");
    // A full cell moves on by itself; from the start of B's row, its level 1 maximum days
    // are the tenth cell.
    h.keys(&["Down", "Home"]);
    for _ in 0..9 {
        h.key("Right");
    }
    h.typed("3");
    h.key("F2");
    assert_eq!(h.app.top_title(), "Rotation rules");
    let r = &h.st().policy.set(1).rules;
    assert_eq!(
        r.min_separation.get(&LevelKey::new(cat('A'), 2)),
        Some(&(86_400 + 2 * 3600 + 30 * 60))
    );
    assert_eq!(
        r.max_separation.get(&LevelKey::new(cat('B'), 1)),
        Some(&(3 * 86_400))
    );
}

#[test]
fn a_time_out_of_range_is_refused_with_the_cursor_on_it() {
    let mut h = harness();
    // Yesterday rules go up to 7:59.
    h.keys(&["2", "3", "3"]);
    assert_eq!(h.app.top_title(), "Yesterday rules");
    h.typed("8");
    h.key("F2");
    assert_eq!(h.app.top_title(), "Yesterday rules");
    assert!(h.text().contains("At most 7:59"), "{}", h.text());
    // Minutes over 59 are refused in the minutes cell.
    h.keys(&["Ctrl-U"]);
    h.typed("1");
    h.key("Right");
    h.typed("75");
    h.key("F2");
    assert!(h.text().contains("Minutes are 0–59"), "{}", h.text());
    h.keys(&["Ctrl-U"]);
    h.typed("30");
    h.key("F2");
    assert_eq!(h.app.top_title(), "Rotation rules");
    assert_eq!(
        h.st().policy.set(1).rules.yesterday.get(&cat('A')),
        Some(&5400)
    );
}

#[test]
fn another_policy_waits_for_the_changes_to_be_saved() {
    let mut h = harness();
    h.keys(&["2", "3", "4"]);
    assert_eq!(h.app.top_title(), "Prior day rules");
    h.typed("2");
    h.key("F4");
    assert!(
        h.text().contains("F2 saves the changes first"),
        "{}",
        h.text()
    );
    assert!(h.text().contains("Policy 1"), "{}", h.text());
    // Unchanged, F4 goes to policy 2.
    h.key("Ctrl-U");
    h.key("F4");
    assert!(h.text().contains("Policy 2"), "{}", h.text());
}

#[test]
fn a_change_is_offered_to_policies_that_were_set_the_same() {
    let mut st = station();
    // Policy 2 runs the nights, and has the same separation as policy 1.
    for d in 0..7 {
        for hr in 0..6 {
            st.policy.grid.cells[d][hr] = 2;
        }
    }
    let mut h = Harness::new(st, Date::from_ymd(2026, 10, 12).unwrap());
    h.keys(&["2", "5", "1"]);
    assert_eq!(h.app.top_title(), "Artist/title/album separation");
    h.typed("1");
    h.key("F2");
    assert!(
        h.text().contains("Copy the change there too?"),
        "{}",
        h.text()
    );
    h.key("F2");
    for n in [1, 2] {
        assert_eq!(
            h.st().policy.set(n).rules.artist[0].get(&cat('A')),
            Some(&3600),
            "policy {n}"
        );
    }
}

#[test]
fn energy_levels_have_names_and_each_value_its_own_place() {
    let mut h = harness();
    // Music policy → Segue rules → Energy: level 1 "Dead", at most 1 in a row; totals 13 and 7,
    // steps down 2 and up 3.
    h.keys(&["2", "4", "1"]);
    assert_eq!(h.app.top_title(), "Energy");
    h.typed("Dead");
    h.key("Tab");
    h.typed("1");
    for _ in 0..9 {
        h.key("Tab");
    }
    for v in ["13", "7", "2", "3"] {
        h.typed(v);
        h.key("Tab");
    }
    h.key("F2");
    assert_eq!(h.app.top_title(), "Segue rules");
    let e = h.st().policy.set(1).rules.energy[0].unwrap();
    assert_eq!(e.max_in_row[0], Some(1));
    assert_eq!((e.total_max, e.total_min), (13, 7));
    assert_eq!((e.step_down, e.step_up), (2, 3));
    assert_eq!(
        h.st().settings.get("energy_name_1").map(String::as_str),
        Some("Dead")
    );
}

#[test]
fn a_sound_code_row_holds_its_name_separation_and_protection() {
    use juggler_core::rules::{SoundSettings, Spacing};
    let mut st = station();
    // E is protected from F by 5 minutes and from G by 2 positions: two spacings, which the
    // screen's one protection column cannot show.
    st.policy.set_mut(1).rules.sound[0].insert(
        'E',
        SoundSettings {
            max_per_hour: None,
            same: None,
            protect: vec![('F', Spacing::Minutes(5)), ('G', Spacing::Positions(2))],
        },
    );
    let mut h = Harness::new(st, Date::from_ymd(2026, 10, 12).unwrap());
    // Music policy → Characteristic rules → Sound code; row D: "Dance", 30 minutes apart,
    // protected from R by 10 positions.
    h.keys(&["2", "6", "1", "Down", "Down", "Down"]);
    assert_eq!(h.app.top_title(), "Sound code");
    h.typed("Dance");
    for k in [
        "Right", "Right", "3", "0", "Right", "M", "Right", "R", "Right", "1", "0", "Right", "P",
    ] {
        h.key(k);
    }
    h.key("F2");
    assert_eq!(h.app.top_title(), "Characteristic rules");
    let sound = &h.st().policy.set(1).rules.sound[0];
    let d = &sound[&'D'];
    assert_eq!(d.same, Some(Spacing::Minutes(30)));
    assert_eq!(d.protect, vec![('R', Spacing::Positions(10))]);
    // E's protection was not touched, so both its spacings stay.
    assert_eq!(
        sound[&'E'].protect,
        vec![('F', Spacing::Minutes(5)), ('G', Spacing::Positions(2))]
    );
    assert_eq!(
        h.st().settings.get("sound_name_D").map(String::as_str),
        Some("Dance")
    );
}

#[test]
fn a_media_exception_is_a_character_a_protection_and_a_time() {
    use juggler_core::rules::MediaProtect;
    let mut h = harness();
    // Music policy → Characteristic rules → Media protection: length 4, the same
    // media not back to back; songs whose media starts with J kept 2:20 apart.
    h.keys(&["2", "6", "6"]);
    assert_eq!(h.app.top_title(), "Media protection");
    h.typed("4");
    h.keys(&["Tab", "Tab", "Tab"]);
    h.typed("J");
    h.keys(&["Tab", " ", "Tab"]);
    h.typed("2:20");
    h.key("F2");
    let m = h.st().policy.set(1).rules.media.clone().unwrap();
    assert_eq!(m.length, 4);
    assert_eq!(m.same, MediaProtect::BackToBack);
    assert_eq!(m.exceptions, vec![('J', MediaProtect::Seconds(140))]);
}

#[test]
fn the_rules_window_lists_unused_rules_and_f5_opens_a_rules_screen() {
    use juggler_core::rules::{PriorityList, RuleId, RuleRef};
    use juggler_ui::screens::policy::{rule_label, rules_window};
    // The markers first, then every rule by name.
    let all = rules_window(&PriorityList::default());
    assert_eq!(all[0].rule, RuleId::FallbackPoint);
    assert_eq!(all[1].rule, RuleId::MaxSeparationOverride);
    let names: Vec<String> = all[2..]
        .iter()
        .map(|r| rule_label(*r).to_lowercase())
        .collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted);

    // Priorities: Tab to A's list, Ins, take Energy; F5 on it opens the Energy screen.
    let mut h = harness();
    h.keys(&["2", "2", "Tab", "Insert"]);
    let at = all
        .iter()
        .position(|r| *r == RuleRef::new(RuleId::Energy))
        .unwrap();
    for _ in 0..at {
        h.key("Down");
    }
    h.key("Enter");
    h.key("F5");
    assert_eq!(h.app.top_title(), "Energy");
}
