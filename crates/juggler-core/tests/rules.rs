//! Rule fixtures (SPEC section 11), through the real rule implementations and timeline.

use std::collections::BTreeMap;

use juggler_core::clock::{Breaknote, ClockPos};
use juggler_core::daypart::DaypartGrid;
use juggler_core::engine::test_song;
use juggler_core::library::Song;
use juggler_core::log::{Entry, GeneratedHour, Placed};
use juggler_core::policy::Category;
use juggler_core::rules::context::Timeline;
use juggler_core::rules::*;
use juggler_core::*;

fn cat(c: char) -> CatCode {
    CatCode::new(c).unwrap()
}
fn id(n: u32) -> SongId {
    SongId::new(&n.to_string()).unwrap()
}
fn d(offset: i32) -> Date {
    Date::from_ymd(2026, 10, 6).unwrap().add_days(offset)
}
const fn hm(h: u32, m: u32) -> u32 {
    h * 3600 + m * 60
}

/// A station plus a log built position by position at exact air times.
struct Scene {
    st: StationState,
    /// Per hour: (start in seconds from the top of the hour, category, song)
    plan: BTreeMap<DateHour, Vec<(u32, CatCode, Option<SongId>)>>,
}

impl Scene {
    fn new() -> Scene {
        let mut st = StationState::default();
        for c in ['C', 'R', 'G'] {
            st.policy.categories.insert(
                cat(c),
                Category {
                    code: cat(c),
                    name: c.into(),
                    display_order: 0,
                    pass: Some(1),
                },
            );
        }
        Scene {
            st,
            plan: BTreeMap::new(),
        }
    }

    fn song(&mut self, n: u32, c: char, f: impl FnOnce(&mut Song)) -> SongId {
        let mut s = Song::new(
            id(n),
            &format!("Title {n}"),
            &format!("Artist {n}"),
            cat(c),
            1,
            Runtime(180),
        );
        f(&mut s);
        self.st.stacks.entry(s.key()).or_default().push(s.id);
        self.st.library.insert(s.id, s);
        id(n)
    }

    /// Put `song` on air at `date` `secs` past midnight.
    fn play(&mut self, date: Date, secs: u32, song: SongId) {
        let c = self.st.library[&song].category;
        self.add(date, secs, c, Some(song));
    }

    fn add(&mut self, date: Date, secs: u32, c: CatCode, song: Option<SongId>) {
        let at = DateHour::new(date, (secs / 3600) as u8);
        self.plan
            .entry(at)
            .or_default()
            .push((secs % 3600, c, song));
    }

    /// Build the log: each item is preceded by a filler breaknote that brings the running
    /// time to its start, so air times come out exactly as planned.
    fn build(&mut self) {
        let mut next_note = self.st.breaknotes.keys().max().map(|n| n + 1).unwrap_or(1);
        for (at, items) in std::mem::take(&mut self.plan) {
            let mut items = items;
            items.sort_by_key(|i| i.0);
            let mut t = 0;
            let mut entries = Vec::new();
            for (start, c, song) in items {
                assert!(start >= t, "{at}: items overlap");
                if start > t {
                    let n = next_note;
                    next_note += 1;
                    self.st.breaknotes.insert(
                        n,
                        Breaknote {
                            id: n,
                            text: "filler".into(),
                            runtime: Runtime(start - t),
                            stopset: false,
                        },
                    );
                    entries.push(Entry {
                        rules: Default::default(),
                        pos: ClockPos::Breaknote(n),
                        song: None,
                        dropped: None,
                    });
                }
                entries.push(Entry {
                    rules: Default::default(),
                    pos: ClockPos::Music {
                        cat: c,
                        level: Some(1),
                    },
                    song: song.map(|s| (s, Placed::Automatic)),
                    dropped: None,
                });
                t = start + song.map(|s| self.st.library[&s].runtime.0).unwrap_or(180);
            }
            self.st.log.insert(
                at,
                GeneratedHour {
                    artists: Vec::new(),
                    policy: None,
                    clock: ClockCode::parse("XX").unwrap(),
                    entries,
                },
            );
        }
    }

    /// Does `song` fail `rule` if placed at `date` `secs`? (The rule is the only list entry.)
    fn fails(&self, rule: RuleRef, date: Date, secs: u32, song: SongId) -> bool {
        let list = PriorityList {
            unbreakable: vec![],
            breakable: vec![rule],
        };
        !self.failures(list, date, secs, song).is_empty()
    }

    /// Every rule `song` fails at `date` `secs` under `list`.
    fn failures(
        &self,
        list: PriorityList,
        date: Date,
        secs: u32,
        song: SongId,
    ) -> Vec<(RuleRef, bool)> {
        let mut sc = Scene {
            st: self.st.clone(),
            plan: BTreeMap::new(),
        };
        let c = sc.st.library[&song].category;
        // Rebuild the target hour with an empty position at the requested time.
        let at = DateHour::new(date, (secs / 3600) as u8);
        let mut items: Vec<(u32, CatCode, Option<SongId>)> = Vec::new();
        if let Some(h) = self.st.log.get(&at) {
            let tl = Timeline::new(&self.st);
            for (i, e) in h.entries.iter().enumerate() {
                if let (ClockPos::Music { cat, .. }, Some((s, _))) = (e.pos, e.song) {
                    let start = (tl.time((at, i as u8)).0
                        - juggler_core::rules::context::hour_start(at))
                        as u32;
                    items.push((start, cat, Some(s)));
                }
            }
        }
        items.push((secs % 3600, c, None));
        sc.st.log.remove(&at);
        sc.plan.insert(at, items);
        sc.build();
        sc.st.policy.set_mut(1).priorities.insert(c, list);
        let tl = Timeline::new(&sc.st);
        let h = &sc.st.log[&at];
        let slot_i = h
            .entries
            .iter()
            .position(|e| matches!(e.pos, ClockPos::Music { .. }) && e.song.is_none())
            .unwrap();
        test_song(&sc.st, &tl, (at, slot_i as u8), c, &sc.st.library[&song])
    }
}

#[test]
fn yesterday_song_window() {
    // Setting 1:15, played yesterday 15:00: fails today 13:45–16:15.
    let mut s = Scene::new();
    let song = s.song(1, 'G', |_| {});
    s.st.policy
        .set_mut(1)
        .rules
        .yesterday
        .insert(cat('G'), hm(1, 15));
    s.play(d(-1), hm(15, 0), song);
    s.build();
    let r = RuleRef::new(RuleId::YesterdaySong);
    assert!(!s.fails(r, d(0), hm(13, 44), song));
    assert!(s.fails(r, d(0), hm(13, 45), song));
    assert!(s.fails(r, d(0), hm(15, 0), song));
    assert!(s.fails(r, d(0), hm(16, 15), song));
    assert!(!s.fails(r, d(0), hm(16, 16), song));
}

fn dayparts(s: &mut Scene, parts: &[(u8, u8, u8)]) {
    for day in 0..7 {
        for &(dp, a, b) in parts {
            for h in a..=b {
                s.st.dayparts.cells[day][h as usize] = dp;
            }
        }
    }
}

#[test]
fn daypart_rotation_one_other() {
    // Daypart 2 is hours 6–9, daypart 3 is hours 10–15; played yesterday 09:55; candidate
    // today 10:05: passes.
    let mut s = Scene::new();
    dayparts(&mut s, &[(1, 0, 5), (2, 6, 9), (3, 10, 15), (4, 16, 23)]);
    let song = s.song(1, 'G', |_| {});
    s.play(d(-1), hm(9, 55), song);
    s.build();
    let r = RuleRef::other(RuleId::DaypartRotation, 1);
    assert!(!s.fails(r, d(0), hm(10, 5), song));

    // A play yesterday in daypart 3 with nothing between fails; a daypart 2 play between passes.
    let mut s2 = Scene::new();
    dayparts(&mut s2, &[(1, 0, 5), (2, 6, 9), (3, 10, 15), (4, 16, 23)]);
    let song = s2.song(1, 'G', |_| {});
    s2.play(d(-1), hm(10, 30), song);
    s2.build();
    assert!(s2.fails(r, d(0), hm(10, 5), song));
    s2.play(d(0), hm(9, 0), song);
    s2.st.log.clear();
    s2.play(d(-1), hm(10, 30), song);
    s2.build();
    assert!(!s2.fails(r, d(0), hm(10, 5), song));
    // Plays already scheduled after the position count: a later daypart 3 play with nothing
    // between fails the candidate too.
    let mut s3 = Scene::new();
    dayparts(&mut s3, &[(1, 0, 5), (2, 6, 9), (3, 10, 15), (4, 16, 23)]);
    let song = s3.song(1, 'G', |_| {});
    s3.play(d(1), hm(11, 0), song);
    s3.build();
    assert!(s3.fails(r, d(0), hm(10, 5), song));
}

#[test]
fn daypart_rotation_cap() {
    // List holds up to "4 other"; the song can play in 3 dayparts: "4 other" and "3 other" are
    // ignored for it, "2 other" still applies.
    let mut s = Scene::new();
    dayparts(
        &mut s,
        &[(1, 0, 5), (2, 6, 9), (3, 10, 15), (4, 16, 19), (5, 20, 23)],
    );
    let mut restricted = [[false; 24]; 7];
    for day in restricted.iter_mut() {
        day[16..24].iter_mut().for_each(|c| *c = true); // dayparts 4 and 5 out
    }
    s.st.daypart_grids.insert(
        1,
        DaypartGrid {
            id: 1,
            name: "day only".into(),
            restricted,
        },
    );
    let song = s.song(1, 'G', |x| x.daypart_grid = Some(1));
    s.play(d(-1), hm(10, 30), song); // daypart 3
    s.play(d(-1), hm(12, 0), song); // daypart 3 again, so nothing between counts
    s.build();
    for n in [4, 3] {
        assert!(
            !s.fails(
                RuleRef::other(RuleId::DaypartRotation, n),
                d(0),
                hm(11, 0),
                song
            ),
            "{n} other is ignored"
        );
    }
    assert!(s.fails(
        RuleRef::other(RuleId::DaypartRotation, 2),
        d(0),
        hm(11, 0),
        song
    ));
}

#[test]
fn hour_rotation_within_a_daypart() {
    let mut s = Scene::new();
    dayparts(&mut s, &[(3, 10, 15)]);
    let song = s.song(1, 'G', |_| {});
    s.play(d(-1), hm(11, 10), song); // hour 2 of daypart 3
    s.build();
    let r = RuleRef::other(RuleId::HourRotation, 1);
    assert!(
        s.fails(r, d(0), hm(11, 40), song),
        "hour 2 again with no other hour between"
    );
    assert!(
        !s.fails(r, d(0), hm(12, 40), song),
        "hour 3 is another hour"
    );
    s.st.log.clear();
    s.play(d(-1), hm(11, 10), song);
    s.play(d(0), hm(10, 20), song); // hour 1 between
    s.build();
    assert!(!s.fails(r, d(0), hm(11, 40), song));
}

#[test]
fn artist_separation_lower_of_two_categories() {
    // Current 0:45, Recurrent 2:00, Gold 4:00. Songs run 3:00; the gap is end to start.
    let mut s = Scene::new();
    for (c, v) in [('C', hm(0, 45)), ('R', hm(2, 0)), ('G', hm(4, 0))] {
        s.st.policy.set_mut(1).rules.artist[0].insert(cat(c), v);
    }
    let gold = s.song(1, 'G', |x| x.artist1 = "Same".into());
    let gold2 = s.song(2, 'G', |x| x.artist1 = "Same".into());
    let rec = s.song(3, 'R', |x| x.artist1 = "Same".into());
    let cur = s.song(4, 'C', |x| x.artist1 = "Same".into());
    s.play(d(0), hm(9, 57), gold); // ends 10:00
    s.build();
    let r = RuleRef::new(RuleId::ArtistSeparation);
    assert!(s.fails(r, d(0), hm(13, 59), gold2), "Gold–Gold 4:00");
    assert!(!s.fails(r, d(0), hm(14, 0), gold2));
    assert!(s.fails(r, d(0), hm(11, 59), rec), "Gold–Recurrent 2:00");
    assert!(!s.fails(r, d(0), hm(12, 0), rec));
    assert!(
        s.fails(r, d(0), hm(10, 44), cur),
        "anything with Current 0:45"
    );
    assert!(!s.fails(r, d(0), hm(10, 45), cur));
    // Looking forward: a later Gold play limits an earlier candidate too.
    assert!(
        s.fails(r, d(0), hm(6, 0), gold2),
        "candidate ends 6:03, next starts 9:57"
    );
    assert!(
        !s.fails(r, d(0), hm(5, 54), gold2),
        "ends 5:57, exactly 4:00 before"
    );
}

#[test]
fn two_artist_song_is_protected_against_either_artist() {
    let mut s = Scene::new();
    s.st.policy.set_mut(1).rules.artist[0].insert(cat('G'), hm(1, 0));
    let duet = s.song(1, 'G', |x| {
        x.artist1 = "A".into();
        x.artist2 = Some("B".into());
    });
    let b = s.song(2, 'G', |x| x.artist1 = "B".into());
    let c = s.song(3, 'G', |x| x.artist1 = "C".into());
    s.play(d(0), hm(10, 0), duet);
    s.build();
    let r = RuleRef::new(RuleId::ArtistSeparation);
    assert!(s.fails(r, d(0), hm(10, 30), b));
    assert!(!s.fails(r, d(0), hm(10, 30), c));
}

#[test]
fn title_separation() {
    // Setting 6:00; one version at 10:00. The spec's fixture says another version fails before
    // 16:00; Q-22 measures from the end of the earlier song, so with a 3:00 runtime the limit
    // is 16:03.
    let mut s = Scene::new();
    s.st.policy.set_mut(1).rules.title[0].insert(cat('G'), hm(6, 0));
    let v1 = s.song(1, 'G', |x| x.title = "Rain".into());
    let v2 = s.song(2, 'G', |x| x.title = "Rain".into());
    s.play(d(0), hm(10, 0), v1);
    s.build();
    let r = RuleRef::new(RuleId::TitleSeparation);
    assert!(s.fails(r, d(0), hm(15, 59), v2));
    assert!(s.fails(r, d(0), hm(16, 2), v2));
    assert!(!s.fails(r, d(0), hm(16, 3), v2));
}

#[test]
fn minimum_separation_both_ways() {
    let mut s = Scene::new();
    s.st.policy
        .set_mut(1)
        .rules
        .min_separation
        .insert(LevelKey::new(cat('G'), 1), hm(2, 0));
    let song = s.song(1, 'G', |_| {});
    s.play(d(0), hm(10, 0), song);
    s.play(d(0), hm(16, 0), song);
    s.build();
    let r = RuleRef::new(RuleId::MinSeparation);
    assert!(s.fails(r, d(0), hm(11, 59), song));
    assert!(!s.fails(r, d(0), hm(12, 0), song), "exactly equal passes");
    assert!(
        s.fails(r, d(0), hm(14, 1), song),
        "too close to the later play"
    );
    assert!(!s.fails(r, d(0), hm(14, 0), song));
}

#[test]
fn energy_through_the_log() {
    // Neighbours 2, 1, ?, 4, 5: only energy 4 passes.
    let mut s = Scene::new();
    s.st.policy.set_mut(1).rules.energy[0] = Some(EnergySettings {
        max_in_row: [Some(1), Some(1), Some(2), Some(2), Some(1)],
        total_min: 7,
        total_max: 13,
        step_up: 3,
        step_down: 2,
    });
    let e = |s: &mut Scene, n: u32, v: u8| s.song(n, 'G', |x| x.energy = Some(v));
    let (a, b, c, dd) = (
        e(&mut s, 1, 2),
        e(&mut s, 2, 1),
        e(&mut s, 3, 4),
        e(&mut s, 4, 5),
    );
    let cands: Vec<SongId> = (1..=5).map(|v| e(&mut s, 10 + v as u32, v)).collect();
    s.play(d(0), hm(10, 0), a);
    s.play(d(0), hm(10, 3), b);
    s.play(d(0), hm(10, 9), c);
    s.play(d(0), hm(10, 12), dd);
    s.build();
    let r = RuleRef::new(RuleId::Energy);
    let passing: Vec<u8> = (1..=5u8)
        .filter(|v| !s.fails(r, d(0), hm(10, 6), cands[*v as usize - 1]))
        .collect();
    assert_eq!(passing, vec![4]);
}

#[test]
fn sound_code_seven_positions() {
    // "7 positions" on a code: at least 7 other songs between two with that code.
    let mut s = Scene::new();
    s.st.policy.set_mut(1).rules.sound[0].insert(
        'A',
        SoundSettings {
            max_per_hour: None,
            same: Some(Spacing::Positions(7)),
            protect: vec![],
        },
    );
    let coded = s.song(1, 'G', |x| x.sound_codes = "A".into());
    let cand = s.song(2, 'G', |x| x.sound_codes = "A".into());
    s.play(d(0), hm(10, 0), coded);
    for k in 0..7 {
        let plain = s.song(10 + k, 'G', |_| {});
        s.play(d(0), hm(10, 3 + 3 * k), plain);
    }
    s.build();
    let r = RuleRef::new(RuleId::SoundCode);
    assert!(!s.fails(r, d(0), hm(10, 24), cand), "7 songs between");
    // With one plain song fewer, the candidate would sit 6 songs after: build that scene.
    let mut s2 = Scene::new();
    s2.st.policy.set_mut(1).rules = s.st.policy.set_mut(1).rules.clone();
    let coded = s2.song(1, 'G', |x| x.sound_codes = "A".into());
    let cand = s2.song(2, 'G', |x| x.sound_codes = "A".into());
    s2.play(d(0), hm(10, 0), coded);
    for k in 0..6 {
        let plain = s2.song(10 + k, 'G', |_| {});
        s2.play(d(0), hm(10, 3 + 3 * k), plain);
    }
    s2.build();
    assert!(s2.fails(r, d(0), hm(10, 21), cand), "only 6 songs between");
}

#[test]
fn sound_code_protection_and_hourly_maximum() {
    let mut s = Scene::new();
    // Q-29 default: protecting M from U keeps U away on both sides.
    s.st.policy.set_mut(1).rules.sound[0].insert(
        'M',
        SoundSettings {
            max_per_hour: Some(1),
            same: None,
            protect: vec![('U', Spacing::Positions(1))],
        },
    );
    let m = s.song(1, 'G', |x| x.sound_codes = "M".into());
    let u = s.song(2, 'G', |x| x.sound_codes = "U".into());
    let m2 = s.song(3, 'G', |x| x.sound_codes = "M".into());
    s.play(d(0), hm(10, 0), m);
    s.build();
    let r = RuleRef::new(RuleId::SoundCode);
    assert!(s.fails(r, d(0), hm(10, 3), u), "U right after M");
    assert!(s.fails(r, d(0), hm(9, 57), u), "U right before M");
    assert!(
        s.fails(r, d(0), hm(10, 30), m2),
        "second M in the clock hour"
    );
    assert!(!s.fails(r, d(0), hm(11, 30), m2));
}

#[test]
fn tempo_transitions() {
    let mut s = Scene::new();
    s.st.policy.set_mut(1).rules.tempo[0] = Some(TempoTable {
        forbidden: [(*b"SF", *b"SS")].into(),
    });
    let prev = s.song(1, 'G', |x| x.tempo = Some("SF".into()));
    let slow = s.song(2, 'G', |x| x.tempo = Some("SS".into()));
    let fast = s.song(3, 'G', |x| x.tempo = Some("FS".into()));
    let none = s.song(4, 'G', |_| {});
    s.play(d(0), hm(10, 0), prev);
    s.build();
    let r = RuleRef::new(RuleId::Tempo);
    assert!(s.fails(r, d(0), hm(10, 3), slow));
    assert!(!s.fails(r, d(0), hm(10, 3), fast));
    assert!(
        !s.fails(r, d(0), hm(10, 3), none),
        "an uncoded candidate skips the rule"
    );
}

#[test]
fn history_map_shades_restricted_hours_for_one_song() {
    use juggler_core::histmap::{Display, Selection, history_map};
    let mut s = Scene::new();
    let mut restricted = [[false; 24]; 7];
    restricted[d(0).weekday().index()][2] = true;
    s.st.daypart_grids.insert(
        3,
        DaypartGrid {
            id: 3,
            name: "no 2am".into(),
            restricted,
        },
    );
    let song = s.song(1, 'G', |x| x.daypart_grid = Some(3));
    s.play(d(0), hm(10, 0), song);
    s.build();
    let one = history_map(
        &s.st,
        &Selection::Song(song),
        d(0),
        d(0),
        Display::Individual,
    )
    .to_json();
    assert!(
        one.contains("\"restricted\":\"  #                     \""),
        "{one}"
    );
    assert!(
        one.contains("\"cells\":\"          *             \""),
        "{one}"
    );
}

#[test]
fn daypart_restriction() {
    let mut s = Scene::new();
    let mut restricted = [[false; 24]; 7];
    restricted[d(0).weekday().index()][14] = true;
    s.st.daypart_grids.insert(
        7,
        DaypartGrid {
            id: 7,
            name: "not 2pm".into(),
            restricted,
        },
    );
    let song = s.song(1, 'G', |x| x.daypart_grid = Some(7));
    s.build();
    let r = RuleRef::new(RuleId::DaypartRestriction);
    assert!(s.fails(r, d(0), hm(14, 30), song));
    assert!(!s.fails(r, d(0), hm(15, 30), song));
}

#[test]
fn search_depth_two_earliest_repeat_is_seven_hours() {
    // Depth 2, 9 songs, one request an hour: the spec says the earliest possible repeat is 7
    // hours. With the stack discipline of SPEC section 6 (take from the first two,
    // return to the bottom) a song placed in hour h is back in the window in hour h + 8: seven
    // hours lie between the two plays. Q-50 records the reading. Exhaustive over 2^16 pick
    // sequences.
    let mut min_gap = usize::MAX;
    for picks in 0u32..(1 << 16) {
        let mut stack: Vec<u8> = (1..=9).collect();
        let mut last: [Option<usize>; 10] = [None; 10];
        for h in 0..16usize {
            let k = ((picks >> h) & 1) as usize;
            let song = stack.remove(k);
            stack.push(song);
            if let Some(prev) = last[song as usize] {
                min_gap = min_gap.min(h - prev);
            }
            last[song as usize] = Some(h);
        }
    }
    assert_eq!(min_gap, 8, "7 hours between, 8 apart");
}

// ------------------------------------------------------------------ milestone 2b (section 15)

#[test]
fn play_window_fixture() {
    // 1 back, ± 2:15, last play 15:15: fails 13:00–17:30.
    let mut s = Scene::new();
    let song = s.song(1, 'G', |_| {});
    s.st.policy
        .set_mut(1)
        .rules
        .play_window
        .insert(cat('G'), (hm(2, 15), hm(2, 15)));
    s.play(d(0), hm(15, 15), song);
    s.build();
    let r = RuleRef::other(RuleId::PlayWindow, 1);
    assert!(!s.fails(r, d(1), hm(12, 59), song));
    assert!(s.fails(r, d(1), hm(13, 0), song));
    assert!(s.fails(r, d(1), hm(17, 30), song));
    assert!(!s.fails(r, d(1), hm(17, 31), song));
}

#[test]
fn play_window_two_back_and_cut_off() {
    let mut s = Scene::new();
    let song = s.song(1, 'G', |_| {});
    let r = &mut s.st.policy.set_mut(1).rules;
    r.play_window.insert(cat('G'), (hm(2, 0), hm(2, 0)));
    s.play(d(-3), hm(8, 45), song);
    s.play(d(-1), hm(15, 15), song);
    s.build();
    let two = RuleRef::other(RuleId::PlayWindow, 2);
    let one = RuleRef::other(RuleId::PlayWindow, 1);
    assert!(s.fails(two, d(0), hm(10, 0), song), "2 back protects 8:45");
    assert!(!s.fails(one, d(0), hm(10, 0), song));
    // A two-day cut-off forgets the play three days back.
    s.st.policy
        .set_mut(1)
        .rules
        .history_cutoff
        .insert(cat('G'), 2);
    assert!(!s.fails(two, d(0), hm(10, 0), song));
}

#[test]
fn yesterday_title_and_artist_across_categories() {
    let mut s = Scene::new();
    let a = s.song(1, 'G', |x| x.title = "Grapevine".into());
    let b = s.song(2, 'R', |x| x.title = "Grapevine".into());
    let r = &mut s.st.policy.set_mut(1).rules;
    r.yesterday_title.insert(cat('G'), hm(3, 30));
    r.yesterday_title.insert(cat('R'), hm(1, 0));
    s.play(d(-1), hm(10, 0), b);
    s.build();
    let rule = RuleRef::new(RuleId::YesterdayTitle);
    // The lower of the two categories' settings applies: 1:00.
    assert!(s.fails(rule, d(0), hm(10, 59), a));
    assert!(!s.fails(rule, d(0), hm(11, 1), a));
}

#[test]
fn prior_day_song() {
    // d(0) is a Tuesday; its prior day is the Friday before.
    let mut s = Scene::new();
    let song = s.song(1, 'G', |_| {});
    assert_eq!(d(0).weekday(), Weekday::Tue);
    let r = &mut s.st.policy.set_mut(1).rules;
    r.prior_day[0].insert(cat('G'), hm(1, 15));
    r.prior_days[Weekday::Tue.index()] = Some(Weekday::Fri);
    s.play(d(-4), hm(15, 0), song);
    s.build();
    let rule = RuleRef::new(RuleId::PriorDaySong);
    assert!(s.fails(rule, d(0), hm(14, 0), song));
    assert!(!s.fails(rule, d(0), hm(13, 40), song));
    // Monday has no prior day.
    assert!(!s.fails(rule, d(-1), hm(15, 0), song));
}

#[test]
fn am_pm_drive_protection() {
    let mut s = Scene::new();
    let song = s.song(1, 'G', |_| {});
    let am = &mut s.st.policy.set_mut(1).rules.am_pm;
    am.today[8] = 1 << 3; // D
    am.today[17] = 1 << 3;
    am.yesterday[17] = 1; // A
    am.today[7] = 1;
    s.play(d(0), hm(8, 10), song);
    s.play(d(-1), hm(17, 5), song);
    s.build();
    let rule = RuleRef::new(RuleId::AmPmDrive);
    assert!(
        s.fails(rule, d(0), hm(17, 0), song),
        "8AM today protects 5PM today"
    );
    assert!(!s.fails(rule, d(0), hm(16, 0), song));
    assert!(
        s.fails(rule, d(0), hm(7, 0), song),
        "5PM yesterday protects 7AM today"
    );
}

#[test]
fn content_quota_fixture() {
    // Ten positions an hour, minimum 20%: with eight non-content songs placed, the ninth
    // position accepts only a content song.
    let mut s = Scene::new();
    let mut ids = Vec::new();
    for n in 1..=8 {
        ids.push(s.song(n, 'G', |_| {}));
    }
    let plain = s.song(20, 'G', |_| {});
    let content = s.song(21, 'G', |x| x.content = true);
    s.st.policy.set_mut(1).rules.content = Some(ContentQuota {
        min: 20,
        max: 100,
        frame: QuotaFrame::Hour,
    });
    for (i, id) in ids.iter().enumerate() {
        s.play(d(0), hm(10, 0) + i as u32 * 300, *id);
    }
    s.add(d(0), hm(10, 50), cat('G'), None);
    s.build();
    let rule = RuleRef::new(RuleId::ContentQuota);
    assert!(s.fails(rule, d(0), hm(10, 45), plain));
    assert!(!s.fails(rule, d(0), hm(10, 45), content));
}

#[test]
fn media_back_to_back_and_exceptions() {
    let mut s = Scene::new();
    let cd1 = s.song(1, 'G', |x| x.media = Some("CD1".into()));
    let cd1b = s.song(2, 'G', |x| x.media = Some("CD1".into()));
    let cd2 = s.song(3, 'G', |x| x.media = Some("CD2".into()));
    let j1 = s.song(4, 'G', |x| x.media = Some("J17".into()));
    let j2 = s.song(5, 'G', |x| x.media = Some("J20".into()));
    s.st.policy.set_mut(1).rules.media = Some(MediaSettings {
        length: 3,
        same: MediaProtect::BackToBack,
        exceptions: vec![('J', MediaProtect::Seconds(140))],
    });
    s.play(d(0), hm(10, 0), cd1);
    s.play(d(0), hm(11, 0), j1);
    s.build();
    let rule = RuleRef::new(RuleId::Media);
    assert!(s.fails(rule, d(0), hm(10, 3), cd1b), "same CD back to back");
    assert!(!s.fails(rule, d(0), hm(10, 3), cd2));
    // J17 ends 11:03; J20 needs 2:20 after that.
    assert!(s.fails(rule, d(0), hm(11, 5), j2));
    assert!(!s.fails(rule, d(0), hm(11, 6), j2));
    // Comparing two characters, CD1 and CD2 are the same media.
    s.st.policy.set_mut(1).rules.media.as_mut().unwrap().length = 2;
    assert!(s.fails(rule, d(0), hm(10, 3), cd2));
}

#[test]
fn type_table() {
    let mut s = Scene::new();
    let modern = s.song(1, 'G', |x| x.kind = Some("3".into()));
    let trad = s.song(2, 'G', |x| x.kind = Some("1".into()));
    let cross_a = s.song(3, 'G', |x| x.kind = Some("2".into()));
    let cross_b = s.song(4, 'G', |x| x.kind = Some("2".into()));
    let cross_c = s.song(5, 'G', |x| x.kind = Some("2".into()));
    let t = &mut s.st.policy.set_mut(1).rules.kind[0];
    t.forbidden.insert((3, 1)); // Traditional may not follow Modern
    t.max_in_row[1] = Some(2); // two Crossover in a row
    s.play(d(0), hm(10, 0), modern);
    s.play(d(0), hm(11, 0), cross_a);
    s.play(d(0), hm(11, 3), cross_b);
    s.build();
    let rule = RuleRef::new(RuleId::Type);
    assert!(s.fails(rule, d(0), hm(10, 3), trad));
    assert!(
        s.fails(rule, d(0), hm(11, 6), cross_c),
        "a third Crossover in a row"
    );
    assert!(!s.fails(rule, d(0), hm(11, 6), trad));
}

#[test]
fn texture_table() {
    let mut s = Scene::new();
    let thick_end = s.song(1, 'G', |x| x.texture = Some("35".into()));
    let thin_start = s.song(2, 'G', |x| x.texture = Some("13".into()));
    let medium = s.song(3, 'G', |x| x.texture = Some("33".into()));
    s.st.policy.set_mut(1).rules.texture[0].insert((5, 1));
    s.play(d(0), hm(10, 0), thick_end);
    s.build();
    let rule = RuleRef::new(RuleId::Texture);
    assert!(s.fails(rule, d(0), hm(10, 3), thin_start));
    assert!(!s.fails(rule, d(0), hm(10, 3), medium));
}

#[test]
fn album_separation() {
    let mut s = Scene::new();
    let a = s.song(1, 'G', |x| x.album = Some("Who's Next".into()));
    let b = s.song(2, 'G', |x| x.album = Some("Who's Next".into()));
    s.st.policy.set_mut(1).rules.album[0].insert(cat('G'), hm(5, 10));
    s.play(d(0), hm(10, 20), a);
    s.build();
    let rule = RuleRef::new(RuleId::AlbumSeparation);
    // Ends 10:23; 5:10 later is 15:33 (end to start).
    assert!(s.fails(rule, d(0), hm(15, 32), b));
    assert!(!s.fails(rule, d(0), hm(15, 33), b));
}

#[test]
fn special_artist_overrides_artist_separation() {
    let mut s = Scene::new();
    let a = s.song(1, 'G', |x| x.artist1 = "MADONNA".into());
    let b = s.song(2, 'G', |x| x.artist1 = "MADONNA".into());
    let r = &mut s.st.policy.set_mut(1).rules;
    r.artist[0].insert(cat('G'), hm(1, 0));
    r.special_artist.insert("MADONNA".into(), hm(0, 45));
    s.play(d(0), hm(10, 0), a);
    s.build();
    let artist = RuleRef::new(RuleId::ArtistSeparation);
    let special = RuleRef::new(RuleId::SpecialArtist);
    let both = PriorityList {
        unbreakable: vec![],
        breakable: vec![artist, special],
    };
    // 50 minutes after the end: too close for Artist (1:00), fine for Special (0:45).
    assert!(s.fails(artist, d(0), hm(10, 53), b));
    assert!(s.failures(both.clone(), d(0), hm(10, 53), b).is_empty());
    assert_eq!(
        s.failures(both, d(0), hm(10, 40), b),
        vec![(special, false)]
    );
}

#[test]
fn daypart_regions() {
    use juggler_core::daypart::REGION_BLANK;
    let mut s = Scene::new();
    let song = s.song(1, 'G', |_| {});
    dayparts(&mut s, &[(1, 0, 11), (2, 12, 23)]);
    // Weekdays region A, weekend B.
    for day in 0..7 {
        for h in 0..24 {
            s.st.dayparts.regions[day][h] = if day >= 5 { 2 } else { 1 };
        }
    }
    s.st.policy
        .set_mut(1)
        .rules
        .min_separation
        .insert(LevelKey::new(cat('G'), 1), hm(30, 0));
    // d(-3) is Saturday: a weekend play does not count for a weekday position.
    assert_eq!(d(-3).weekday(), Weekday::Sat);
    s.play(d(-3), hm(20, 0), song);
    s.build();
    let min = RuleRef::new(RuleId::MinSeparation);
    // Monday 01:00 is 29 hours after Saturday 20:00.
    assert!(!s.fails(min, d(-1), hm(1, 0), song));
    s.st.dayparts.across.separation = true;
    assert!(s.fails(min, d(-1), hm(1, 0), song));
    // Sunday is in the same region as Saturday; a blank hour switches the rule off.
    s.st.dayparts.across.separation = false;
    assert!(s.fails(min, d(-2), hm(10, 0), song));
    s.st.dayparts.regions[Weekday::Sun.index()][10] = REGION_BLANK;
    assert!(!s.fails(min, d(-2), hm(10, 0), song));
}
