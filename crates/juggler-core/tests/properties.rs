//! Engine properties 2, 3 and 5 (SPEC section 11), checked on generated stations.

use juggler_core::clock::{Clock, ClockPos, PosRules};
use juggler_core::engine::{Range, RunOptions, Which, schedule, unschedule};
use juggler_core::library::Song;
use juggler_core::policy::{Category, Depth};
use juggler_core::rotation::{Kick, ShuffleSetting};
use juggler_core::*;

struct Gen(SeededRng);

impl Gen {
    fn n(&mut self, below: u64) -> u64 {
        self.0.below(below)
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.n(100) < pct
    }
}

fn station(seed: u64) -> (StationState, Range) {
    station_with(seed, false)
}

/// A generated station. `uniform` gives every song the same runtime, so filling a position
/// never moves later air times; property 1 re-tests placed songs in the final log and needs
/// that.
fn station_with(seed: u64, uniform: bool) -> (StationState, Range) {
    let mut g = Gen(SeededRng::new(seed));
    let mut st = StationState::default();
    let ncat = 1 + g.n(4) as usize;
    let cats: Vec<CatCode> = "ABCDEFGH"
        .chars()
        .take(ncat)
        .map(|c| CatCode::new(c).unwrap())
        .collect();
    let mut next_id = 1;
    for (i, &cat) in cats.iter().enumerate() {
        let pass = if g.chance(10) {
            None
        } else {
            Some(1 + g.n(3) as u8)
        };
        st.policy.categories.insert(
            cat,
            Category {
                code: cat,
                name: format!("Cat {cat}"),
                display_order: i as u16,
                pass,
            },
        );
        let levels = 1 + g.n(3) as u8;
        for level in 1..=levels {
            let key = LevelKey::new(cat, level);
            let songs = g.n(30) as usize;
            let mut stack = Vec::new();
            for _ in 0..songs {
                let id = SongId::new(&next_id.to_string()).unwrap();
                next_id += 1;
                let runtime = if uniform { 200 } else { 150 + g.n(150) as u32 };
                let mut song = Song::new(
                    id,
                    &format!("T{}", g.n(40)),
                    &format!("A{}", g.n(15)),
                    cat,
                    level,
                    Runtime(runtime),
                );
                if g.chance(30) {
                    song.artist2 = Some(format!("A{}", g.n(15)));
                }
                if g.chance(80) {
                    song.energy = Some(1 + g.n(5) as u8);
                }
                if g.chance(70) {
                    let t = |g: &mut Gen| b"SMF"[g.n(3) as usize] as char;
                    song.tempo = Some(format!("{}{}", t(&mut g), t(&mut g)));
                }
                if g.chance(50) {
                    song.sound_codes = ["A", "B", "AB", "C"][g.n(4) as usize].into();
                }
                // Key/chords for Harmony (SPEC section 25).
                if g.chance(60) {
                    let mut c = || juggler_core::library::Chord {
                        root: g.n(12) as u8,
                        minor: g.chance(40),
                    };
                    song.key_chord = Some(juggler_core::library::KeyChord {
                        open: c(),
                        close: c(),
                    });
                }
                if g.chance(30) {
                    song.artist_groups = ["x", "y"][g.n(2) as usize].into();
                }
                if g.chance(25) {
                    song.daypart_grid = Some(1 + g.n(2) as u8);
                }
                // Milestone 2b codes.
                if g.chance(40) {
                    song.album = Some(format!("Al{}", g.n(8)));
                }
                if g.chance(70) {
                    song.mood = Some(1 + g.n(5) as u8);
                }
                if g.chance(60) {
                    song.texture = Some(format!("{}{}", 1 + g.n(5), 1 + g.n(5)));
                }
                if g.chance(60) {
                    song.bpm = Some(60 + g.n(120) as u8);
                }
                if g.chance(50) {
                    song.roles = ["M", "F", "D", "MF"][g.n(4) as usize].into();
                }
                if g.chance(60) {
                    song.kind = Some((1 + g.n(4)).to_string());
                }
                if g.chance(60) {
                    song.era = Some((1 + g.n(5)).to_string());
                }
                if g.chance(40) {
                    song.media = Some(["CD1", "CD2", "J17", "J20", "D3"][g.n(5) as usize].into());
                }
                song.content = g.chance(40);
                if g.chance(40) {
                    song.opener = Some("O".into());
                }
                if g.chance(60) {
                    song.pattern = Some((1 + g.n(4)).to_string());
                }
                st.library.insert(id, song);
                stack.push(id);
            }
            st.stacks.insert(key, stack);
            match g.n(4) {
                0 => {}
                1 => {
                    st.policy
                        .set_mut(1)
                        .depth
                        .insert(key, Depth::Percent(1 + g.n(100) as u8));
                }
                _ => {
                    st.policy
                        .set_mut(1)
                        .depth
                        .insert(key, Depth::Count(1 + g.n(8) as u16));
                }
            }
        }
        for day in Weekday::ALL {
            if g.chance(30) {
                st.kicks.insert(
                    (cat, day),
                    Kick {
                        count: 1 + g.n(9) as u8,
                        hour: g.n(24) as u8,
                    },
                );
            }
        }
        if g.chance(50) {
            let weekly = g
                .chance(70)
                .then(|| (Weekday::from_index(g.n(7) as usize), g.n(24) as u8));
            let once = g.chance(50).then(|| g.n(24) as u8);
            // Q-18: a shuffle belongs to one level of the category.
            st.shuffles.insert(
                LevelKey::new(cat, 1 + g.n(levels as u64) as u8),
                ShuffleSetting {
                    weekly,
                    once,
                    once_fired: None,
                },
            );
        }
    }
    st.breaknotes.insert(
        1,
        juggler_core::clock::Breaknote {
            id: 1,
            text: "Stopset".into(),
            runtime: Runtime(120),
            stopset: true,
        },
    );
    rules_for(&mut g, &mut st, &cats);
    regions_for(&mut g, &mut st);
    policies_for(&mut g, &mut st, &cats);
    // After packets are given out: a packeted song takes no alternate (Q-125).
    alternates_for(&mut g, &mut st);
    let specials = specials_for(&mut g, &mut st, &cats);
    let nclocks = 1 + g.n(3) as usize;
    let mut codes = Vec::new();
    for c in 0..nclocks {
        let code = ClockCode::parse(&format!("C{c}")).unwrap();
        let mut positions = Vec::new();
        let mut rules = Vec::new();
        let floats = g.chance(35);
        for _ in 0..1 + g.n(14) {
            if specials && g.chance(12) {
                // Theme, rolling theme, twofer and timing positions (SPEC sections 20, 21).
                let pos = match g.n(5) {
                    0 => ClockPos::Theme(Some(1 + g.n(4) as u16)),
                    1 => ClockPos::Theme(None),
                    2 => ClockPos::Twofer,
                    3 => ClockPos::Artist,
                    _ => ClockPos::Timing,
                };
                positions.push(pos);
                // A category artist position names one of the clock's artists (Q-121).
                rules.push(PosRules {
                    artist: (pos == ClockPos::Artist).then(|| g.n(2) as u16),
                    ..PosRules::default()
                });
            } else if floats && g.chance(30) {
                // Floating positions (SPEC section 21), some with a pattern.
                positions.push(ClockPos::Float);
                let mut r = PosRules::default();
                if g.chance(20) {
                    r.pattern = Some((1 + g.n(3) as u8, g.chance(50).then(|| 1 + g.n(3) as u8)));
                }
                rules.push(r);
            } else if g.chance(15) {
                positions.push(ClockPos::Breaknote(1));
                let mut r = PosRules::default();
                if g.chance(30) {
                    r.exact = Some(60 * g.n(60) as u16);
                }
                rules.push(r);
            } else {
                let cat = cats[g.n(cats.len() as u64) as usize];
                let level = if g.chance(20) {
                    None
                } else {
                    Some(1 + g.n(3) as u8)
                };
                positions.push(ClockPos::Music { cat, level });
                rules.push(position_rules(&mut g, &cats));
            }
        }
        let floating = floating_for(&mut g, &cats, &positions);
        st.clocks.insert(
            code,
            Clock {
                rules,
                artists: vec!["A1".into(), "A4".into()],
                policy: g.chance(15).then(|| 1 + g.n(3) as u8),
                code,
                name: "gen".into(),
                positions,
                floating,
                edited: None,
            },
        );
        codes.push(code);
    }
    for day in Weekday::ALL {
        for hour in 0..24 {
            if !g.chance(15) {
                st.assignment
                    .cells
                    .insert((day, hour), codes[g.n(codes.len() as u64) as usize]);
            }
        }
    }
    // A second grid in a rotation, and a dated override (Q-83).
    if g.chance(40) {
        let mut g2 = juggler_core::clock::Assignment::default();
        for day in Weekday::ALL {
            for hour in 0..24 {
                if !g.chance(15) {
                    g2.cells
                        .insert((day, hour), codes[g.n(codes.len() as u64) as usize]);
                }
            }
        }
        st.grids.more.insert(2, g2);
        st.grids.rotation = vec![1, 2, 2];
        if g.chance(50) {
            st.grids.dates.insert(
                Date::from_ymd(2026, 1, 1)
                    .unwrap()
                    .add_days(g.n(300) as i32),
                2,
            );
        }
    }
    // No-repeat (Q-84) and recycle (Q-85).
    if g.chance(30) {
        st.no_repeat.on = true;
        st.no_repeat.week_start = Weekday::from_index(g.n(7) as usize);
        for day in 0..7 {
            for hour in 0..24 {
                if g.chance(30) {
                    st.no_repeat.cells[day][hour] = 1 << g.n(3);
                }
            }
        }
    }
    if g.chance(30) {
        st.recycle = juggler_core::rotation::Recycle {
            on: true,
            cats: cats.iter().copied().filter(|_| g.chance(50)).collect(),
            from: (9, 9 + g.n(6) as u8),
            into: (g.n(3) as u8, 3 + g.n(3) as u8),
            dig_past: g.chance(70),
            restore: g.chance(60),
            protect_outside: g.chance(50),
            respect_during: g.chance(50),
        };
    }
    let start = Date::from_ymd(2026, 1, 1)
        .unwrap()
        .add_days(g.n(300) as i32);
    // Daylight saving on a Sunday in the run (Q-108).
    if g.chance(25) {
        let sunday = (0..7)
            .map(|d| start.add_days(d))
            .find(|d| d.weekday() == Weekday::Sun)
            .unwrap();
        let key = if g.chance(50) {
            juggler_core::dst::SPRING
        } else {
            juggler_core::dst::FALL
        };
        st.settings.insert(key.into(), sunday.to_string());
    }
    let from = DateHour::new(start, g.n(24) as u8);
    let hours = 1 + g.n(7 * 24) as i64;
    let mut to = from;
    for _ in 1..hours {
        to = to.next();
    }
    (st, Range::new(from, to).unwrap())
}

/// Floating rules for a clock's floating positions: quotas covering them, and every rule and
/// priority in play.
fn floating_for(
    g: &mut Gen,
    cats: &[CatCode],
    positions: &[ClockPos],
) -> juggler_core::floating::FloatRules {
    use juggler_core::floating::{FloatCat, FloatDrop, FloatRules};
    let mut f = FloatRules::default();
    let n = positions.iter().filter(|p| **p == ClockPos::Float).count() as u32;
    if n == 0 {
        return f;
    }
    for &c in cats {
        if g.chance(70) {
            f.cats.insert(
                c,
                FloatCat {
                    quota: g.n(4) as u8,
                    max_sweep: g.chance(40).then(|| 1 + g.n(3) as u8),
                    min_apart: g.chance(40).then(|| g.n(3) as u8),
                    not_next: cats
                        .iter()
                        .copied()
                        .filter(|_| g.chance(25))
                        .take(4)
                        .collect(),
                    random: g.chance(50),
                },
            );
        }
    }
    // The total quota covers the floating positions.
    let short = n.saturating_sub(f.total_quota());
    f.cats.entry(cats[0]).or_default().quota += short as u8;
    let d = |g: &mut Gen| FloatDrop::ALL[g.n(4) as usize];
    f.sweep = d(g);
    f.apart = d(g);
    f.next = d(g);
    f.apart_across = g.chance(60);
    f.next_across = g.chance(60);
    f
}

/// Themes on songs, theme and twofer settings, passes and rolling themes; true if they run.
fn specials_for(g: &mut Gen, st: &mut StationState, cats: &[CatCode]) -> bool {
    if !g.chance(40) {
        return false;
    }
    for t in 1..=4u16 {
        st.themes.insert(
            t,
            juggler_core::themes::Theme {
                id: t,
                name: format!("Theme {t}"),
            },
        );
    }
    let ids: Vec<SongId> = st.library.keys().copied().collect();
    for id in ids {
        let s = st.library.get_mut(&id).unwrap();
        for t in 1..=4u16 {
            if g.chance(25) {
                s.themes.push(t);
            }
        }
    }
    for set in &mut st.policy.sets {
        for sp in [
            &mut set.special.theme,
            &mut set.special.twofer,
            &mut set.special.timing,
        ] {
            for &c in cats {
                for l in 1..=3 {
                    if g.chance(70) {
                        sp.groups.insert(LevelKey::new(c, l), 1 + g.n(3) as u8);
                    }
                }
            }
            sp.list_from = g.chance(70).then(|| cats[g.n(cats.len() as u64) as usize]);
            sp.rules_from = g.chance(40).then(|| cats[g.n(cats.len() as u64) as usize]);
        }
    }
    st.settings
        .insert("pass_theme".into(), (1 + g.n(3)).to_string());
    if g.chance(80) {
        st.settings
            .insert("pass_twofer".into(), (1 + g.n(4)).to_string());
    }
    if g.chance(70) {
        st.settings
            .insert("pass_timing".into(), (1 + g.n(4)).to_string());
    }
    if g.chance(60) {
        let list: Vec<String> = (0..1 + g.n(4)).map(|_| (1 + g.n(4)).to_string()).collect();
        st.settings.insert("rolling_themes".into(), list.join(","));
    }
    true
}

/// Alternate categories (SPEC section 26): some unpacketed songs take another populated level
/// in the hours a daypart grid leaves blank, and stand in its stack too.
fn alternates_for(g: &mut Gen, st: &mut StationState) {
    let grids: Vec<u8> = st.daypart_grids.keys().copied().collect();
    let keys: Vec<LevelKey> = st.stacks.keys().copied().collect();
    if grids.is_empty() || keys.len() < 2 || !g.chance(50) {
        return;
    }
    let ids: Vec<SongId> = st.library.keys().copied().collect();
    for id in ids {
        if !g.chance(10) || st.library[&id].packet.is_some() {
            continue;
        }
        let own = st.library[&id].key();
        let k = keys[g.n(keys.len() as u64) as usize];
        if k == own {
            continue;
        }
        let grid = grids[g.n(grids.len() as u64) as usize];
        st.library.get_mut(&id).unwrap().alternate = Some(juggler_core::library::Alternate {
            cat: k.cat,
            level: k.level,
            grid,
        });
        st.stacks.get_mut(&k).unwrap().push(id);
    }
}

fn rules_for(g: &mut Gen, st: &mut StationState, cats: &[CatCode]) {
    use juggler_core::daypart::DaypartGrid;
    use juggler_core::rules::*;
    for day in 0..7 {
        for h in 0..24 {
            st.dayparts.cells[day][h] = 1 + (h / 5) as u8;
        }
    }
    for id in 1..=2u8 {
        let mut restricted = [[false; 24]; 7];
        for row in restricted.iter_mut() {
            for c in row.iter_mut() {
                *c = g.chance(20);
            }
        }
        st.daypart_grids.insert(
            id,
            DaypartGrid {
                id,
                name: format!("grid {id}"),
                restricted,
            },
        );
    }
    let r = &mut st.policy.set_mut(1).rules;
    for &c in cats {
        for l in 1..=3 {
            if g.chance(60) {
                r.min_separation
                    .insert(LevelKey::new(c, l), 600 * g.n(36) as u32);
            }
        }
        if g.chance(50) {
            r.yesterday.insert(c, 300 * g.n(24) as u32);
        }
        for slot in 0..2 {
            if g.chance(60) {
                r.artist[slot].insert(c, 300 * g.n(24) as u32);
            }
            if g.chance(40) {
                r.title[slot].insert(c, 600 * g.n(24) as u32);
            }
        }
    }
    for slot in 0..2 {
        for code in ['x', 'y'] {
            if g.chance(50) {
                r.artist_group[slot].insert(code, 300 * g.n(24) as u32);
            }
        }
        if g.chance(60) {
            let row = |g: &mut Gen| {
                if g.chance(30) {
                    None
                } else {
                    Some(1 + g.n(2) as u8)
                }
            };
            let lo = 3 + g.n(5) as u8;
            r.energy[slot] = Some(EnergySettings {
                max_in_row: [row(g), row(g), row(g), row(g), row(g)],
                total_min: lo,
                total_max: lo + 3 + g.n(6) as u8,
                step_up: 1 + g.n(4) as u8,
                step_down: 1 + g.n(4) as u8,
            });
        }
        if g.chance(60) {
            let codes: Vec<[u8; 2]> = ["SS", "SM", "SF", "MS", "MM", "MF", "FS", "FM", "FF"]
                .iter()
                .map(|s| [s.as_bytes()[0], s.as_bytes()[1]])
                .collect();
            let mut t = TempoTable::default();
            for _ in 0..g.n(12) {
                t.forbidden
                    .insert((codes[g.n(9) as usize], codes[g.n(9) as usize]));
            }
            r.tempo[slot] = Some(t);
        }
        for code in ['A', 'B', 'C'] {
            if g.chance(50) {
                let sp = |g: &mut Gen| match g.n(3) {
                    0 => Spacing::InARow(1 + g.n(2) as u8),
                    1 => Spacing::Minutes(5 + 5 * g.n(6) as u16),
                    _ => Spacing::Positions(1 + g.n(4) as u8),
                };
                let protect = if g.chance(40) {
                    vec![(['A', 'B', 'C'][g.n(3) as usize], sp(g))]
                } else {
                    vec![]
                };
                let max_per_hour = g.chance(40).then(|| 1 + g.n(4) as u8);
                let same = g.chance(70).then(|| sp(g));
                r.sound[slot].insert(
                    code,
                    SoundSettings {
                        max_per_hour,
                        same,
                        protect,
                    },
                );
            }
        }
    }
    r.segue_across_stopsets = SegueAcross {
        energy: g.chance(50),
        tempo: g.chance(50),
        sound: g.chance(50),
        mood: g.chance(50),
        texture: g.chance(50),
        bpm: g.chance(50),
        role: g.chance(50),
        kind: g.chance(50),
        era: g.chance(50),
        media: g.chance(50),
        harmony: g.chance(50),
    };
    rules_2b(g, r, cats);
    let mut all = vec![
        RuleRef::new(RuleId::DaypartRestriction),
        RuleRef::new(RuleId::MinSeparation),
        RuleRef::new(RuleId::YesterdaySong),
        RuleRef::other(RuleId::DaypartRotation, 1),
        RuleRef::other(RuleId::DaypartRotation, 3),
        RuleRef::other(RuleId::HourRotation, 2),
        RuleRef::new(RuleId::ArtistSeparation),
        RuleRef::preferred(RuleId::ArtistSeparation),
        RuleRef::new(RuleId::TitleSeparation),
        RuleRef::new(RuleId::ArtistGroupSeparation),
        RuleRef::new(RuleId::Energy),
        RuleRef::preferred(RuleId::Energy),
        RuleRef::new(RuleId::Tempo),
        RuleRef::new(RuleId::SoundCode),
        RuleRef::other(RuleId::PlayWindow, 1),
        RuleRef::other(RuleId::PlayWindow, 3),
        RuleRef::new(RuleId::YesterdayTitle),
        RuleRef::new(RuleId::YesterdayArtist),
        RuleRef::new(RuleId::PriorDaySong),
        RuleRef::new(RuleId::PriorDayTitle),
        RuleRef::new(RuleId::PriorDayArtist),
        RuleRef::new(RuleId::AmPmDrive),
        RuleRef::new(RuleId::AlbumSeparation),
        RuleRef::preferred(RuleId::AlbumSeparation),
        RuleRef::new(RuleId::SpecialArtist),
        RuleRef::new(RuleId::Mood),
        RuleRef::preferred(RuleId::Mood),
        RuleRef::new(RuleId::Texture),
        RuleRef::new(RuleId::Bpm),
        RuleRef::new(RuleId::Role),
        RuleRef::new(RuleId::Type),
        RuleRef::new(RuleId::Era),
        RuleRef::new(RuleId::ContentQuota),
        RuleRef::new(RuleId::Media),
        RuleRef::new(RuleId::ClockOpener),
        RuleRef::new(RuleId::ClockSoundCodes),
        RuleRef::new(RuleId::ClockMood),
        RuleRef::new(RuleId::ClockPattern),
        RuleRef::new(RuleId::ClockArtist),
        RuleRef::new(RuleId::RuntimeTesting),
        RuleRef::new(RuleId::PerfectHarmony),
        RuleRef::new(RuleId::ReasonableHarmony),
    ];
    for &c in cats {
        let mut list = PriorityList::default();
        // A deterministic shuffle of the registry entries, then a random split.
        for i in (1..all.len()).rev() {
            all.swap(i, g.n(i as u64 + 1) as usize);
        }
        for r in &all {
            match g.n(4) {
                0 => list.unbreakable.push(*r),
                1 | 2 => list.breakable.push(*r),
                _ => {}
            }
        }
        // Markers go among the breakable rules.
        if g.chance(50) {
            let at = g.n(list.breakable.len() as u64 + 1) as usize;
            list.breakable
                .insert(at, RuleRef::new(RuleId::FallbackPoint));
        }
        if g.chance(60) {
            let at = g.n(list.breakable.len() as u64 + 1) as usize;
            list.breakable
                .insert(at, RuleRef::new(RuleId::MaxSeparationOverride));
        }
        st.policy.set_mut(1).priorities.insert(c, list);
    }
}

/// Milestone 2a: packets, percentage back, level proportions, dayparted song handling, and
/// policies 2 and 3 varied from policy 1 and assigned to some hours.
fn policies_for(g: &mut Gen, st: &mut StationState, cats: &[CatCode]) {
    use juggler_core::policy::{Dayparted, PropKind, Proportion};
    let mut packet = 1u16;
    let keys: Vec<LevelKey> = st.stacks.keys().copied().collect();
    for key in keys {
        let stack = st.stacks[&key].clone();
        let mut i = 0;
        while i + 1 < stack.len() {
            if g.chance(15) {
                let n = 2 + g.n(3) as usize;
                // Some packets non-diggable (numbered from 2000).
                let number = if g.chance(40) { 2000 + packet } else { packet };
                packet += 1;
                for id in stack.iter().skip(i).take(n) {
                    let s = st.library.get_mut(id).unwrap();
                    s.packet = Some(number);
                    s.packet_target = if g.chance(30) { 1 + g.n(3) as u8 } else { 1 };
                }
                i += n;
            } else {
                i += 1;
            }
        }
    }
    for s in st.library.values_mut() {
        if g.chance(10) {
            s.percent_back = 10 + g.n(91) as u8;
        }
    }
    let base = st.policy.set(1).clone();
    for n in 1..=3u8 {
        let mut p = base.clone();
        p.name = format!("P{n}");
        for &c in cats {
            if n > 1 {
                for d in p.depth.values_mut() {
                    if g.chance(30) {
                        *d = Depth::Count(1 + g.n(10) as u16);
                    }
                }
                if let Some(list) = p.priorities.get_mut(&c)
                    && g.chance(50)
                {
                    list.breakable.reverse();
                }
            }
            if g.chance(50) {
                let kind = if g.chance(50) {
                    PropKind::Percent
                } else {
                    PropKind::Turnover
                };
                let levels = [g.n(100) as u8, g.n(60) as u8, g.n(30) as u8];
                p.proportions.insert(c, Proportion { kind, levels });
            }
            p.dayparted.insert(c, Dayparted::ALL[g.n(3) as usize]);
        }
        *st.policy.set_mut(n) = p;
    }
    for day in 0..7 {
        for hour in 0..24 {
            if g.chance(25) {
                st.policy.grid.cells[day][hour] = 1 + g.n(3) as u8;
            }
        }
    }
}

/// Random clock position rules (SPEC section 16).
fn position_rules(g: &mut Gen, cats: &[CatCode]) -> PosRules {
    use juggler_core::clock::Status;
    let mut r = PosRules::default();
    if g.chance(15) {
        r.opener = Some((g.chance(30), b"O*"[g.n(2) as usize]));
    }
    if g.chance(10) {
        r.sound = Some((g.chance(50), *b"AB"));
    }
    if g.chance(10) {
        let lo = 1 + g.n(5) as u8;
        r.mood = Some((lo, lo + g.n((6 - lo) as u64) as u8));
    }
    if g.chance(15) {
        r.pattern = Some((1 + g.n(7) as u8, g.chance(50).then(|| 1 + g.n(4) as u8)));
    }
    match g.n(10) {
        0 => r.search_levels = true,
        1 => {
            let c = cats[g.n(cats.len() as u64) as usize];
            r.fallback = Some((c, g.chance(70).then(|| 1 + g.n(3) as u8), g.chance(20)));
        }
        _ => {}
    }
    r.status = match g.n(12) {
        0 => Status::Drop(1 + g.n(3) as u8),
        1 => Status::Add(1 + g.n(3) as u8),
        2 => Status::Unscheduled,
        3 => Status::Fixed,
        _ => Status::Normal,
    };
    if g.chance(5) {
        r.artist = Some(g.n(2) as u16);
    }
    r
}

/// Settings for every milestone 2b rule, and daypart regions.
fn rules_2b(g: &mut Gen, r: &mut juggler_core::rules::RuleSettings, cats: &[CatCode]) {
    use juggler_core::rules::*;
    for &c in cats {
        for l in 1..=3 {
            if g.chance(40) {
                r.max_separation
                    .insert(LevelKey::new(c, l), 3600 * (2 + g.n(30) as u32));
            }
        }
        if g.chance(50) {
            r.play_window
                .insert(c, (600 * g.n(30) as u32, 600 * g.n(30) as u32));
        }
        if g.chance(30) {
            r.history_cutoff.insert(c, 1 + g.n(5) as u16);
        }
        for m in [&mut r.yesterday_title, &mut r.yesterday_artist] {
            if g.chance(40) {
                m.insert(c, 300 * g.n(24) as u32);
            }
        }
        for m in r.prior_day.iter_mut() {
            if g.chance(40) {
                m.insert(c, 300 * g.n(24) as u32);
            }
        }
        for slot in 0..2 {
            if g.chance(40) {
                r.album[slot].insert(c, 600 * g.n(24) as u32);
            }
        }
    }
    for d in r.prior_days.iter_mut() {
        if g.chance(50) {
            *d = Some(Weekday::from_index(g.n(7) as usize));
        }
    }
    if g.chance(50) {
        for _ in 0..4 {
            let bit = 1u8 << g.n(8);
            r.am_pm.today[g.n(24) as usize] |= bit;
            r.am_pm.today[g.n(24) as usize] |= bit;
            r.am_pm.yesterday[g.n(24) as usize] |= bit;
        }
    }
    for a in 0..15 {
        if g.chance(15) {
            r.special_artist
                .insert(format!("A{a}"), 600 * (1 + g.n(36) as u32));
        }
    }
    let row = |g: &mut Gen| {
        if g.chance(30) {
            None
        } else {
            Some(1 + g.n(2) as u8)
        }
    };
    for slot in 0..2 {
        if g.chance(50) {
            let lo = 3 + g.n(5) as u8;
            r.mood[slot] = Some(EnergySettings {
                max_in_row: [row(g), row(g), row(g), row(g), row(g)],
                total_min: lo,
                total_max: lo + 3 + g.n(6) as u8,
                step_up: 1 + g.n(4) as u8,
                step_down: 1 + g.n(4) as u8,
            });
        }
        for _ in 0..g.n(6) {
            r.texture[slot].insert((1 + g.n(5) as u8, 1 + g.n(5) as u8));
        }
        if g.chance(50) {
            r.bpm[slot] = vec![(1, 5 + g.n(20) as u8), (100, 5 + g.n(30) as u8)];
        }
        for code in ['M', 'F', 'D'] {
            if g.chance(40) {
                r.role[slot].insert(
                    code,
                    SoundSettings {
                        max_per_hour: g.chance(40).then(|| 1 + g.n(4) as u8),
                        same: g.chance(70).then(|| Spacing::InARow(1 + g.n(3) as u8)),
                        protect: vec![],
                    },
                );
            }
        }
        for t in [&mut r.kind[slot], &mut r.era[slot]] {
            for _ in 0..g.n(5) {
                t.forbidden.insert((1 + g.n(5) as u8, 1 + g.n(5) as u8));
            }
            for m in t.max_in_row.iter_mut() {
                if g.chance(20) {
                    *m = Some(1 + g.n(3) as u8);
                }
            }
        }
    }
    if g.chance(40) {
        let min = g.n(40) as u8;
        r.content = Some(ContentQuota {
            min,
            max: min + 20 + g.n(60) as u8,
            frame: [
                QuotaFrame::Hour,
                QuotaFrame::Policy,
                QuotaFrame::Day,
                QuotaFrame::Hours(6, 18),
            ][g.n(4) as usize],
        });
    }
    if g.chance(50) {
        let p = |g: &mut Gen| {
            if g.chance(50) {
                MediaProtect::BackToBack
            } else {
                MediaProtect::Seconds(30 + 30 * g.n(10) as u32)
            }
        };
        r.media = Some(MediaSettings {
            length: 1 + g.n(4) as u8,
            same: p(g),
            exceptions: if g.chance(50) {
                vec![('J', p(g))]
            } else {
                vec![]
            },
        });
    }
}

/// Daypart regions: weekdays A, weekends B, some `*` and some blank hours.
fn regions_for(g: &mut Gen, st: &mut StationState) {
    use juggler_core::daypart::{REGION_ALL, REGION_BLANK};
    if !g.chance(50) {
        return;
    }
    let d = &mut st.dayparts;
    for day in 0..7 {
        for h in 0..24 {
            d.regions[day][h] = if day >= 5 { 2 } else { 1 };
        }
    }
    for _ in 0..g.n(10) {
        d.regions[g.n(7) as usize][g.n(24) as usize] = REGION_ALL;
    }
    for _ in 0..g.n(4) {
        d.regions[g.n(7) as usize][g.n(24) as usize] = REGION_BLANK;
    }
    d.across.daypart_rotation = g.chance(30);
    d.across.hour_rotation = g.chance(30);
    d.across.play_window = g.chance(30);
    d.across.separation = g.chance(30);
}

fn options(seed: u64) -> RunOptions {
    RunOptions {
        kick: !seed.is_multiple_of(3),
        shuffle: !seed.is_multiple_of(5),
    }
}

#[test]
fn property_2_same_state_options_seed_same_log() {
    let mut total = juggler_core::engine::Counters::default();
    for seed in 0..200 {
        let (st, range) = station(seed);
        let a = schedule(
            &st,
            range,
            &options(seed),
            &mut SeededRng::new(seed * 31 + 7),
        );
        let b = schedule(
            &st,
            range,
            &options(seed),
            &mut SeededRng::new(seed * 31 + 7),
        );
        assert_eq!(a, b, "seed {seed}");
        total.scheduled += a.counters.scheduled;
        total.unscheduled += a.counters.unscheduled;
        total.kicks += a.counters.kicks;
        total.shuffles += a.counters.shuffles;
    }
    // The generator must exercise every path, or the properties prove little.
    assert!(total.scheduled > 5_000, "{total:?}");
    assert!(total.unscheduled > 1_000, "{total:?}");
    assert!(total.kicks > 50 && total.shuffles > 50, "{total:?}");
    eprintln!("generated stations exercised: {total:?}");
}

#[test]
fn property_3_stacks_stay_permutations() {
    // The generated stations exercise floating, timing and runtime testing.
    let (mut floated, mut timed, mut left_timed, mut timing_seen) = (0, 0, 0, 0);
    for seed in 0..200 {
        let (mut st, range) = station(seed);
        assert!(st.verify().is_empty());
        let r = schedule(&st, range, &options(seed), &mut SeededRng::new(seed));
        st.apply(&r.changes);
        assert!(st.verify().is_empty(), "seed {seed}: {:?}", st.verify());
        for e in st.log.values().flat_map(|h| &h.entries) {
            match (e.pos, e.song) {
                (ClockPos::Float, Some(_)) => floated += 1,
                (ClockPos::Timing, Some(_)) => timed += 1,
                _ => {}
            }
        }
        timing_seen += r
            .audit
            .iter()
            .filter(|(slot, _)| st.log[&slot.0].entries[slot.1 as usize].pos == ClockPos::Timing)
            .count();
        left_timed += r
            .audit
            .iter()
            .filter(|(_, a)| {
                a.outcome
                    == juggler_core::engine::Outcome::Unscheduled(
                        juggler_core::engine::Unscheduled::Timed,
                    )
            })
            .count();
        // A second run over the same range never changes a song that is already placed;
        // it may fill positions the first run left empty.
        let before = st.clone();
        let r2 = schedule(&st, range, &options(seed), &mut SeededRng::new(seed + 1));
        st.apply(&r2.changes);
        for (at, h) in &before.log {
            for (i, e) in h.entries.iter().enumerate() {
                if e.song.is_some() {
                    assert_eq!(
                        st.log[at].entries[i].song, e.song,
                        "seed {seed}: {at}/{i} was touched"
                    );
                }
            }
        }
        assert!(st.verify().is_empty(), "seed {seed}: {:?}", st.verify());
    }
    assert!(
        floated > 500 && timing_seen > 100 && left_timed > 50,
        "{floated} floating, {timed} timing songs at {timing_seen} positions, {left_timed} timed"
    );
}

#[test]
fn property_5_schedule_unschedule_schedule_is_identical() {
    for seed in 0..200 {
        let (st, range) = station(seed);
        let rng_seed = seed ^ 0x5eed;
        let mut once = st.clone();
        once.apply(&schedule(&st, range, &options(seed), &mut SeededRng::new(rng_seed)).changes);

        let mut again = once.clone();
        let undo = unschedule(&again, range.from.date, range.to.date, Which::FromPass(1)).unwrap();
        again.apply(&undo);
        assert!(again.verify().is_empty(), "seed {seed}");
        assert!(
            again.log.is_empty(),
            "seed {seed}: unscheduling everything leaves no generated hours"
        );
        assert_eq!(again.stacks, st.stacks, "seed {seed}: stacks restored");
        again
            .apply(&schedule(&again, range, &options(seed), &mut SeededRng::new(rng_seed)).changes);

        assert_eq!(again.log, once.log, "seed {seed}: log");
        assert_eq!(again.stacks, once.stacks, "seed {seed}: stacks");
        assert_eq!(
            again.shuffles, once.shuffles,
            "seed {seed}: shuffle settings"
        );
    }
}

#[test]
fn unscheduling_one_category_keeps_the_others() {
    for seed in 0..100 {
        let (mut st, range) = station(seed);
        st.apply(&schedule(&st, range, &options(seed), &mut SeededRng::new(seed)).changes);
        let Some(&cat) = st.policy.categories.keys().next() else {
            continue;
        };
        let before = st.clone();
        st.apply(&unschedule(&st, range.from.date, range.to.date, Which::Category(cat)).unwrap());
        for (at, h) in &before.log {
            for (i, e) in h.entries.iter().enumerate() {
                let kept = st.log.get(at).map(|h| h.entries[i].song);
                // A floating song goes with its category (Q-109).
                let floating_ours = e.pos == ClockPos::Float
                    && e.song
                        .is_some_and(|(id, _)| st.library[&id].key_at(&st, *at).cat == cat);
                match e.pos {
                    _ if floating_ours => assert!(
                        kept.flatten().is_none(),
                        "seed {seed}: {at} still floats {cat}"
                    ),
                    ClockPos::Music { cat: c, .. } if c == cat => {
                        assert!(
                            kept.flatten().is_none(),
                            "seed {seed}: {at} still holds {cat}"
                        )
                    }
                    _ if e.song.is_some() => assert_eq!(
                        kept,
                        Some(e.song),
                        "seed {seed}: {at} lost another category"
                    ),
                    _ => {}
                }
            }
        }
        assert!(st.verify().is_empty());
    }
}

mod rule_properties {
    use super::*;
    use juggler_core::engine::{Outcome, Unscheduled, test_song};
    use juggler_core::rules::choose::Candidate;
    use juggler_core::rules::context::{Dir, Neighbour, Timeline};
    use juggler_core::rules::{RuleId, choose, choose_iterative};

    #[test]
    fn property_1_no_placed_song_fails_an_unbreakable_rule() {
        let mut checked = 0;
        for seed in 0..120 {
            let (mut st, range) = station_with(seed, true);
            // Lists are per category and per policy: a later song from another category, or in
            // an hour under another policy, is not bound by this one's unbreakable rules. One
            // shared list makes the final-log check exact.
            let shared = st
                .policy
                .set(1)
                .priorities
                .values()
                .next()
                .cloned()
                .unwrap_or_default();
            let first = st.policy.categories.keys().next().copied();
            for set in &mut st.policy.sets {
                for l in set.priorities.values_mut() {
                    *l = shared.clone();
                }
                // The special schedulers too: the shared list, each song's own settings.
                for sp in [
                    &mut set.special.theme,
                    &mut set.special.twofer,
                    &mut set.special.timing,
                ] {
                    sp.list_from = first;
                    sp.rules_from = None;
                }
            }
            st.apply(&schedule(&st, range, &options(seed), &mut SeededRng::new(seed)).changes);
            let tl = Timeline::new(&st);
            for (at, h) in &st.log {
                for (i, e) in h.entries.iter().enumerate() {
                    let Some((id, _)) = e.song else {
                        continue;
                    };
                    // A floating song is judged under its own category's list (shared here).
                    let cat = match e.pos {
                        ClockPos::Music { cat, .. } => cat,
                        ClockPos::Float => st.library[&id].key_at(&st, *at).cat,
                        _ => continue,
                    };
                    // Re-test in the final log, with the song taken out of its own position.
                    let mut st2 = st.clone();
                    st2.log.get_mut(at).unwrap().entries[i].song = None;
                    let tl2 = Timeline::new(&st2);
                    let slot = (*at, i as u8);
                    let fails = test_song(&st2, &tl2, slot, cat, &st.library[&id]);
                    // Energy looks ahead at empty neighbours, and each fill only checks the
                    // windows around itself, so a later fill can leave an empty neighbour with no
                    // legal energy. That position then stays unscheduled; every song on air
                    // still passes. Judge Energy only on songs whose window is filled.
                    let cx = juggler_core::rules::Cx::new(&st2, &tl2, slot, cat);
                    let open_near = [Dir::Back, Dir::Forward].into_iter().any(|d| {
                        cx.neighbours(d, 2, true)
                            .iter()
                            .any(|n| matches!(n, Neighbour::Empty(_)))
                    });
                    // A song placed by pattern fallback passes only with the fallback accepted.
                    let by_pattern_fallback = st
                        .audits
                        .get(&slot)
                        .and_then(|a| a.fallback.as_deref())
                        .is_some_and(|f| f.contains("fallback pattern"));
                    // A twofer, and a category artist position, place an artist on purpose,
                    // dropping the artist, sound code and role rules (Q-121); a song
                    // placed before it may now sit next to its artist. Those rules are not judged for a song whose artist a twofer holds.
                    let song = &st.library[&id];
                    let twofer_artist = st.log.values().flat_map(|h| &h.entries).any(|x| {
                        matches!(x.pos, ClockPos::Twofer | ClockPos::Artist)
                            && x.song
                                .and_then(|(t, _)| st.library.get(&t))
                                .is_some_and(|t| {
                                    t.has_artist(&song.artist1)
                                        || song.artist2.as_deref().is_some_and(|a| t.has_artist(a))
                                })
                    });
                    // A category artist position places any song by its artist, dropping the
                    // same rules: a song in its hour or the hours either side may now be within
                    // a sound code or role spacing, or over a per-hour limit (Q-121).
                    let prev = if at.hour == 0 {
                        DateHour::new(at.date.add_days(-1), 23)
                    } else {
                        DateHour::new(at.date, at.hour - 1)
                    };
                    let artist_hour = st.log.range(prev..=at.next()).any(|(_, h)| {
                        h.entries
                            .iter()
                            .any(|x| x.pos == ClockPos::Artist && x.song.is_some())
                    });
                    use juggler_core::rules::RuleId as R;
                    let unbreakable: Vec<_> = fails
                        .iter()
                        .filter(|f| {
                            !((twofer_artist || artist_hour)
                                && matches!(
                                    f.0.rule,
                                    R::ArtistSeparation
                                        | R::ArtistGroupSeparation
                                        | R::SpecialArtist
                                        | R::YesterdayArtist
                                        | R::PriorDayArtist
                                        | R::Role
                                        | R::SoundCode
                                ))
                        })
                        .filter(|f| {
                            !(by_pattern_fallback
                                && f.0.rule == juggler_core::rules::RuleId::ClockPattern)
                        })
                        // Runtime testing judges the hour as it stood when the song was placed;
                        // every later fill changes the time left, so it is judged only there
                        // (property 7 and the fixtures).
                        .filter(|f| f.0.rule != R::RuntimeTesting)
                        // A song's own-history rules belong to the assignment scheduling it: a
                        // play in one category is not held back by the other category's settings
                        // (Q-124).
                        .filter(|f| {
                            !(song.alternate.is_some()
                                && matches!(
                                    f.0.rule,
                                    R::MinSeparation
                                        | R::PlayWindow
                                        | R::YesterdaySong
                                        | R::PriorDaySong
                                ))
                        })
                        // "Ignore recycled music" makes separation one-sided on purpose: a play
                        // outside the recycle hours does not look at a recycled play, which still
                        // looks at it (Q-122).
                        .filter(|f| {
                            !(f.0.rule == R::MinSeparation
                                && st.recycle.on
                                && st.recycle.cats.contains(&song.category)
                                && !st.recycle.protect_outside)
                        })
                        .filter(|f| {
                            f.1 && !(open_near
                                && matches!(
                                    f.0.rule,
                                    juggler_core::rules::RuleId::Energy
                                        | juggler_core::rules::RuleId::Mood
                                ))
                        })
                        .collect();
                    assert!(
                        unbreakable.is_empty(),
                        "seed {seed}: {id} at {at}/{i} fails {unbreakable:?}"
                    );
                    checked += 1;
                    if checked % 50 != 0 {
                        break; // re-testing every song is slow; sample one per hour, all hours
                    }
                }
            }
            drop(tl);
        }
        assert!(checked > 2_000, "{checked}");
    }

    #[test]
    fn properties_4_6_7_from_the_audit_trail() {
        let (mut iterative_checked, mut unscheduled_rules) = (0, 0);
        for seed in 0..200 {
            let (st, range) = station(seed);
            let r = schedule(&st, range, &options(seed), &mut SeededRng::new(seed));
            let mut st2 = st.clone();
            st2.apply(&r.changes);
            for (slot, a) in &r.audit {
                let cat = a.key.map(|k| k.cat);
                // Property 6: the placed song was inside the window it was chosen from.
                if let Outcome::Placed(id) = a.outcome {
                    assert!(
                        a.tested.iter().any(|t| t.song == id),
                        "seed {seed} {slot:?}: {id} not tested"
                    );
                    // A packet is one stack position however many of its songs were tested.
                    let items: std::collections::BTreeSet<_> = a
                        .tested
                        .iter()
                        .map(|t| st.library[&t.song].packet.ok_or(t.song))
                        .collect();
                    assert!(items.len() <= a.depth, "seed {seed}: window wider than D");
                    // The level the song is assigned to in that hour (SPEC section 26).
                    assert_eq!(
                        st.library[&id].key_at(&st, slot.0),
                        a.key.unwrap(),
                        "seed {seed}: placed from another level"
                    );
                }
                // Property 7: unscheduled only if every window song failed an unbreakable rule,
                // or the level has no depth.
                match a.outcome {
                    Outcome::Unscheduled(Unscheduled::Rules) => {
                        unscheduled_rules += 1;
                        assert!(
                            a.tested.iter().all(|t| t.failures.iter().any(|f| f.1)),
                            "seed {seed} {slot:?}"
                        );
                    }
                    Outcome::Unscheduled(Unscheduled::NoDepth) => assert_eq!(a.depth, 0),
                    _ => {}
                }
                // Property 4: the closed form equals the literal iterative procedure. The list
                // is the position's category's, under the policy in force there (a clock's
                // use-policy included).
                let Some(_) = cat else { continue };
                let entry = st2.log[&slot.0].entries[slot.1 as usize];
                let ClockPos::Music { cat: pos_cat, .. } = entry.pos else {
                    continue;
                };
                let list =
                    &juggler_core::rules::policy_at(&st2, &st2.log, slot.0).priorities[&pos_cat];
                let cands: Vec<Candidate> = a
                    .tested
                    .iter()
                    .map(|t| Candidate {
                        overdue_below: if t.overdue {
                            list.max_sep_marker()
                        } else {
                            None
                        },
                        unbreakable: t.failures.iter().any(|f| f.1),
                        failed: t
                            .failures
                            .iter()
                            .filter(|f| !f.1)
                            .map(|f| list.breakable.iter().position(|b| *b == f.0).unwrap())
                            .collect(),
                    })
                    .collect();
                let c = choose(&cands);
                assert_eq!(
                    c,
                    choose_iterative(&cands, list.breakable.len()),
                    "seed {seed} {slot:?}"
                );
                assert_eq!(
                    c.dropped.map(|i| list.breakable[i]),
                    a.dropped,
                    "seed {seed} {slot:?}"
                );
                iterative_checked += 1;
            }
            let _ = RuleId::DaypartRestriction;
        }
        assert!(
            iterative_checked > 10_000 && unscheduled_rules > 100,
            "{iterative_checked} {unscheduled_rules}"
        );
    }
}
