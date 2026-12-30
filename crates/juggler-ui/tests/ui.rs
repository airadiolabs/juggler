use juggler_core::{Change, Date, StationInfo, StationState};
use juggler_ui::app::legend;
use juggler_ui::keymap::{SECTIONS, Section, spec};
use juggler_ui::testing::{Harness, Lcg, key};
use juggler_ui::{Effect, Event, Grid, GridBackend, KeyInput, Keymap, MemBackend};

fn today() -> Date {
    Date::from_ymd(2026, 10, 5).unwrap()
}

fn h() -> Harness {
    Harness::new(StationState::default(), today())
}

/// Keys a user could plausibly type, weighted toward navigation: menus, forms, lists, grids.
const STREAM_KEYS: &[&str] = &[
    "1",
    "2",
    "3",
    "4",
    "5",
    "6",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F8",
    "F10",
    "L",
    "M",
    "C",
    "S",
    "U",
    "I",
    "E",
    "A",
    "R",
    "Up",
    "Down",
    "Left",
    "Right",
    "Enter",
    "Home",
    "End",
    "Tab",
    "Shift-Tab",
    "Backspace",
    "Delete",
    "Insert",
    "Ctrl-U",
    "Esc",
    "a",
    "W",
    "z",
    "7",
    " ",
    "Ctrl-M",
    "Ctrl-J",
    "Ctrl-S",
    "PgDn",
    "PgUp",
    "Alt-M",
    "K",
    "N",
    "?",
    "J",
    "O",
];

fn stream(seed: u64, n: usize) -> Vec<KeyInput> {
    let mut r = Lcg(seed);
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let k = STREAM_KEYS[r.below(STREAM_KEYS.len())];
        // Esc on the main menu quits, which would freeze the rest of the stream; keep it rare.
        if k == "Esc" && r.below(3) != 0 {
            continue;
        }
        out.push(key(k));
    }
    out
}

#[test]
fn type_ahead_replay_1000_keys() {
    for seed in [1, 2, 3, 42, 99] {
        let ks = stream(seed, 1000);
        // Full speed: every key handled, one frame at the end.
        let mut fast = h();
        for k in &ks {
            fast.app.handle(Event::Key(*k), &mut fast.effects);
            fast.pump_jobs();
        }
        let mut fast_be = MemBackend::default();
        fast_be.present(&fast.screen(100, 30));

        // One key per frame.
        let mut slow = h();
        let mut slow_be = MemBackend::default();
        let mut g = Grid::new(100, 30);
        for k in &ks {
            slow.app.handle(Event::Key(*k), &mut slow.effects);
            slow.pump_jobs();
            slow.app.render(&mut g);
            slow_be.present(&g);
        }
        assert_eq!(
            fast.app.snapshot(),
            slow.app.snapshot(),
            "seed {seed}: state differs"
        );
        assert_eq!(
            fast_be.front(),
            slow_be.front(),
            "seed {seed}: screen differs"
        );
        assert_eq!(fast.effects, slow.effects, "seed {seed}: effects differ");
    }
}

#[test]
fn type_ahead_keys_belong_to_the_screen_they_open() {
    // "6", "1" typed before anything is drawn: Utilities opens, then Station parameters.
    let mut h = h();
    h.keys(&["5", "1", "Ctrl-U"]);
    h.typed("KXYZ");
    h.keys(&["Tab", "Ctrl-U"]);
    h.typed("Rock");
    h.key("F2");
    assert_eq!(
        h.st().info,
        StationInfo {
            call_letters: "KXYZ".into(),
            slogan: "Rock".into()
        }
    );
}

#[test]
fn main_menu_choices_four_ways() {
    for ks in [
        &["4"][..],
        &["F4"],
        &["s"],
        &["S"],
        &["Down", "Down", "Down", "Enter"],
        &["End", "Up", "Up", "Up", "Up", "Up", "Enter"],
    ] {
        let mut h = h();
        h.keys(ks);
        assert_eq!(h.app.top_title(), "Schedulers", "{ks:?}");
        h.key("Esc");
        assert_eq!(h.app.top_title(), "Main menu", "{ks:?}: Esc returns");
    }
}

#[test]
fn esc_on_main_menu_quits_and_nothing_after_counts() {
    let mut h = h();
    h.keys(&["Esc", "6"]);
    assert_eq!(h.effects, vec![Effect::Quit]);
    assert!(h.app.quitting());
}

#[test]
fn saving_then_saved_while_keys_keep_flowing() {
    let mut h = h();
    h.keys(&["5", "1", "Ctrl-U"]);
    h.typed("WSPL");
    h.key("F2");
    // The save state sits at the right of the hint line, the top row.
    let status = |h: &Harness| h.screen(80, 25).row_text(0);
    assert!(status(&h).trim_end().ends_with("saving"), "{}", status(&h));
    // Keys keep working before the store answers.
    h.keys(&["Esc", "1"]);
    assert_eq!(h.app.top_title(), "Library");
    assert!(status(&h).trim_end().ends_with("saving"));
    h.saved();
    assert!(status(&h).trim_end().ends_with("saved"), "{}", status(&h));
    let sets = h.sink.sets.lock().unwrap();
    assert_eq!(sets.len(), 1);
    assert!(matches!(&sets[0].changes[0], Change::SetStationInfo(i) if i.call_letters == "WSPL"));
}

#[test]
fn form_edits_cross_fields_and_respect_limits() {
    let mut h = h();
    h.keys(&["5", "1"]);
    h.typed("ABCDEFGHIJK"); // 8 max
    h.key("Right"); // at end: crosses to slogan
    h.typed("Hi");
    h.keys(&["Left", "Left", "Left"]); // back across into call letters
    h.keys(&["Backspace", "F2"]);
    assert_eq!(h.st().info.call_letters, "ABCDEFG");
    assert_eq!(h.st().info.slogan, "Hi");
}

#[test]
fn every_legend_lists_exactly_the_bound_actions() {
    let km = Keymap::classic();
    for s in SECTIONS
        .iter()
        .map(|s| s.section)
        .filter(|s| !matches!(s, Section::Global | Section::App))
    {
        let mut shown: Vec<_> = legend(&km, s).into_iter().flat_map(|(_, _, a)| a).collect();
        let mut bound: Vec<_> = km.effective(s).into_iter().map(|(a, _)| a).collect();
        shown.sort();
        bound.sort();
        assert_eq!(shown, bound, "{}", spec(s).name);
    }
}

#[test]
fn menu_and_form_legends_fit_80_columns() {
    let mut h = h();
    for ks in [&[][..], &["5"], &["5", "1"], &["1"], &["Esc", "Esc", "4"]] {
        h.keys(ks);
        // The legend is set into the bottom of the frame and never covers its corners.
        let legend = h.screen(80, 25).row_text(24);
        assert!(
            legend.starts_with("╚═") && legend.trim_end().ends_with("═╝"),
            "{ks:?}: legend overflows: {legend}"
        );
        assert!(legend.contains("Esc-Back"), "{legend}");
    }
}

#[test]
fn every_screen_has_help() {
    let mut h = h();
    h.keys(&["1", "2", "F1"]);
    assert!(
        h.app.top_title().starts_with("Help"),
        "{}",
        h.app.top_title()
    );
    assert!(h.text().contains("commit"), "{}", h.text());
    h.key("Esc");
    assert_eq!(h.app.top_title(), "Show/change");
}

#[test]
fn doctor_records_keys_and_finishes_on_three_escapes() {
    let mut h = Harness::with_mode(StationState::default(), today(), juggler_ui::Mode::Doctor);
    for k in ["Alt-F4", "Ctrl-M", "F10", "Esc", "z", "Esc", "Esc"] {
        h.key(k);
    }
    assert!(h.effects.is_empty(), "Esc, z breaks the run");
    h.app.handle(Event::CloseRequested, &mut h.effects);
    h.key("Esc");
    assert_eq!(h.effects, vec![Effect::Quit]);
    let r = h.app.doctor_report().unwrap();
    assert!(r.contains("Close requests from the desktop: 1"), "{r}");
    let arrived = r.split("Arrived:").nth(1).unwrap();
    for k in ["Alt-F4", "Ctrl-M", "Esc", "F10"] {
        assert!(arrived.contains(k), "{k} should be listed as arrived:\n{r}");
    }
    assert!(r.contains("Other keys pressed: Z"), "{r}");
}

#[test]
fn font_keys_are_window_effects() {
    let mut h = h();
    h.keys(&["Ctrl-=", "Ctrl-Minus", "Alt-Enter"]);
    assert_eq!(
        h.effects,
        vec![
            Effect::FontBigger,
            Effect::FontSmaller,
            Effect::ToggleWindow
        ]
    );
}
