use std::collections::BTreeMap;

use super::context::{Dir, Neighbour};
use super::{
    Cx, EnergySettings, Rule, RuleRef, SoundSettings, Spacing, Tempo as TempoCode, Verdict,
};
use crate::library::{Chord, Song};

// ------------------------------------------------------------------ energy

/// The candidate with up to two songs either side: up to three overlapping triples. Every
/// triple's total must be within the limits, no run may exceed its maximum, and each step must
/// be within the step limits. Empty positions in the window are looked ahead: the
/// candidate passes only if some energies for them make everything valid. A candidate
/// without an energy code skips the rule; Q-28 default: an uncoded neighbour ends the window on
/// its side.
pub struct Energy;

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
enum E {
    Known(u8),
    Open,
}

pub fn energy_window_ok(s: &EnergySettings, w: &[u8]) -> bool {
    for t in w.windows(3) {
        let total: u8 = t.iter().sum();
        if total < s.total_min || total > s.total_max {
            return false;
        }
    }
    for p in w.windows(2) {
        let (a, b) = (p[0], p[1]);
        if b > a && b - a > s.step_up {
            return false;
        }
        if a > b && a - b > s.step_down {
            return false;
        }
    }
    let mut i = 0;
    while i < w.len() {
        let v = w[i];
        let mut j = i;
        while j < w.len() && w[j] == v {
            j += 1;
        }
        if let Some(max) = s.max_in_row[(v - 1) as usize]
            && (j - i) as u8 > max
        {
            return false;
        }
        i = j;
    }
    true
}

/// Does some filling of the open positions make the window valid? The window is at most five
/// long: two either side of the candidate.
fn energy_solvable(s: &EnergySettings, w: &[E]) -> bool {
    let mut open = [0usize; 5];
    let mut n_open = 0;
    let mut vals = [1u8; 5];
    for (i, e) in w.iter().enumerate() {
        match e {
            E::Known(v) => vals[i] = *v,
            E::Open => {
                open[n_open] = i;
                n_open += 1;
            }
        }
    }
    let combos = 5usize.pow(n_open as u32);
    for mut c in 0..combos {
        for &i in &open[..n_open] {
            vals[i] = (c % 5) as u8 + 1;
            c /= 5;
        }
        if energy_window_ok(s, &vals[..w.len()]) {
            return true;
        }
    }
    false
}

/// One side of the energy window, nearest first, into `out`. `code` reads the song's value:
/// energy, or mood.
fn energy_side(cx: &Cx, dir: Dir, across: bool, code: fn(&Song) -> Option<u8>, out: &mut Vec<E>) {
    for n in cx.neighbours(dir, 2, across).iter() {
        match n {
            Neighbour::Song(s, _) => match code(s) {
                Some(v) => out.push(E::Known(v)),
                None => break,
            },
            Neighbour::Empty(_) => out.push(E::Open),
        }
    }
}

fn flow_test(
    cx: &Cx,
    settings: Option<EnergySettings>,
    song: &Song,
    code: fn(&Song) -> Option<u8>,
    across: bool,
) -> Verdict {
    let Some(s) = settings else {
        return Verdict::Skip;
    };
    let Some(v) = code(song) else {
        return Verdict::Skip;
    };
    let mut w: Vec<E> = Vec::with_capacity(5);
    energy_side(cx, Dir::Back, across, code, &mut w);
    w.reverse();
    w.push(E::Known(v));
    energy_side(cx, Dir::Forward, across, code, &mut w);
    if energy_solvable(&s, &w) {
        Verdict::Pass
    } else {
        Verdict::Fail
    }
}

impl Rule for Energy {
    fn test(&self, cx: &Cx, r: RuleRef, song: &Song) -> Verdict {
        flow_test(
            cx,
            cx.rules().energy[r.slot()],
            song,
            |s| s.energy,
            cx.across().energy,
        )
    }
}

/// Mood works exactly as Energy, on the mood code.
pub struct Mood;

impl Rule for Mood {
    fn test(&self, cx: &Cx, r: RuleRef, song: &Song) -> Verdict {
        flow_test(
            cx,
            cx.rules().mood[r.slot()],
            song,
            |s| s.mood,
            cx.across().mood,
        )
    }
}

// ------------------------------------------------------------------ tempo

pub fn tempo_code(s: &Song) -> Option<TempoCode> {
    let t = s.tempo.as_deref()?.as_bytes();
    (t.len() == 2).then(|| [t[0].to_ascii_uppercase(), t[1].to_ascii_uppercase()])
}

/// The transition from the previous song, or to the next, is forbidden. An empty or
/// uncoded neighbour is not tested.
pub struct Tempo;

impl Rule for Tempo {
    fn test(&self, cx: &Cx, r: RuleRef, song: &Song) -> Verdict {
        let Some(table) = &cx.rules().tempo[r.slot()] else {
            return Verdict::Skip;
        };
        let Some(t) = tempo_code(song) else {
            return Verdict::Skip;
        };
        let across = cx.across().tempo;
        if let Some(Neighbour::Song(p, _)) = cx.neighbours(Dir::Back, 1, across).first()
            && tempo_code(p).is_some_and(|pt| table.forbidden.contains(&(pt, t)))
        {
            return Verdict::Fail;
        }
        if let Some(Neighbour::Song(n, _)) = cx.neighbours(Dir::Forward, 1, across).first()
            && tempo_code(n).is_some_and(|nt| table.forbidden.contains(&(t, nt)))
        {
            return Verdict::Fail;
        }
        Verdict::Pass
    }
}

// ------------------------------------------------------------------ harmony

/// Perfect and Reasonable Harmony (Q-119): the previous song's closing key/chord
/// into the candidate's opening one, and the candidate's closing into the next song's opening.
fn harmony(cx: &Cx, song: &Song, ok: fn(Chord, Chord) -> bool) -> Verdict {
    let Some(k) = song.key_chord else {
        return Verdict::Skip;
    };
    let across = cx.across().harmony;
    if let Some(Neighbour::Song(p, _)) = cx.neighbours(Dir::Back, 1, across).first()
        && p.key_chord.is_some_and(|pk| !ok(pk.close, k.open))
    {
        return Verdict::Fail;
    }
    if let Some(Neighbour::Song(n, _)) = cx.neighbours(Dir::Forward, 1, across).first()
        && n.key_chord.is_some_and(|nk| !ok(k.close, nk.open))
    {
        return Verdict::Fail;
    }
    Verdict::Pass
}

pub struct PerfectHarmony;
pub struct ReasonableHarmony;

impl Rule for PerfectHarmony {
    fn test(&self, cx: &Cx, _: RuleRef, song: &Song) -> Verdict {
        harmony(cx, song, Chord::perfect)
    }
}

impl Rule for ReasonableHarmony {
    fn test(&self, cx: &Cx, _: RuleRef, song: &Song) -> Verdict {
        harmony(cx, song, Chord::reasonable)
    }
}

// ------------------------------------------------------------------ sound code and role

/// Per code: a maximum per clock hour, a same-code spacing, and protection from up to four
/// other codes. Each of a song's codes counts toward its own limits. A row on
/// H listing R protects H from R; Q-29 default: on both sides in time. Role works the same on
/// the role codes.
pub struct SoundCode;
pub struct Role;

/// Which codes a code rule reads.
struct CodeField {
    /// Index for the per-hour cache in the context.
    index: usize,
    codes: fn(&Song) -> &str,
    settings: fn(&super::RuleSettings) -> &[BTreeMap<char, SoundSettings>; 2],
    across: fn(super::SegueAcross) -> bool,
}

const SOUND: CodeField = CodeField {
    index: 0,
    codes: |s| s.sound_codes.as_str(),
    settings: |r| &r.sound,
    across: |a| a.sound,
};

const ROLE: CodeField = CodeField {
    index: 1,
    codes: |s| s.roles.as_str(),
    settings: |r| &r.role,
    across: |a| a.role,
};

/// Is a song matching `pred` too close under `spacing`? `in_a_row_across` is the
/// segue-across-stopsets setting, which applies only to the in-a-row part.
fn too_close(
    cx: &Cx,
    song: &Song,
    spacing: Spacing,
    in_a_row_across: bool,
    pred: &dyn Fn(&Song) -> bool,
) -> bool {
    match spacing {
        Spacing::InARow(max) => {
            let run = |dir| {
                cx.neighbours(dir, max as usize + 1, in_a_row_across)
                    .iter()
                    .take_while(|n| matches!(n, Neighbour::Song(s, _) if pred(s)))
                    .count()
            };
            run(Dir::Back) + 1 + run(Dir::Forward) > max as usize
        }
        Spacing::Positions(p) => [Dir::Back, Dir::Forward]
            .into_iter()
            .any(|d| cx.songs(d, p as usize, true).iter().any(|(s, _)| pred(s))),
        Spacing::Minutes(m) => {
            let limit = m as i64 * 60;
            let (start, end) = (cx.start(), cx.end_with(song));
            let gap = |dir: Dir, slot| {
                if dir == Dir::Back {
                    start - cx.tl.time(slot).1
                } else {
                    cx.tl.time(slot).0 - end
                }
            };
            for dir in [Dir::Back, Dir::Forward] {
                // The cached neighbours usually reach past the limit; walk further only if not.
                let near = cx.songs(dir, 16, true);
                let far = near.last().is_some_and(|(_, slot)| gap(dir, *slot) < limit)
                    && near.len() == 16;
                let songs = if far { cx.songs(dir, 99, true) } else { near };
                for &(s, slot) in songs.iter() {
                    if gap(dir, slot) >= limit {
                        break;
                    }
                    if pred(s) {
                        return true;
                    }
                }
            }
            false
        }
    }
}

/// A protection spacing given as "in a row" means only back to back.
fn protect_spacing(s: Spacing) -> Spacing {
    match s {
        Spacing::InARow(_) => Spacing::Positions(0),
        other => other,
    }
}

fn code_test(cx: &Cx, r: RuleRef, song: &Song, f: &CodeField) -> Verdict {
    let map = &(f.settings)(cx.rules())[r.slot()];
    let mine = (f.codes)(song);
    if map.is_empty() || mine.is_empty() {
        return Verdict::Skip;
    }
    let across = (f.across)(cx.across());
    let mut tested = false;
    for c in mine.chars() {
        if let Some(set) = map.get(&c) {
            tested = true;
            if fails_own(cx, song, c, set, across, f) {
                return Verdict::Fail;
            }
        }
        // Codes protected from this one.
        for (h, set) in map {
            for &(from, sp) in &set.protect {
                if from == c {
                    tested = true;
                    let h = *h;
                    let codes = f.codes;
                    if too_close(cx, song, protect_spacing(sp), true, &|s: &Song| {
                        codes(s).contains(h)
                    }) {
                        return Verdict::Fail;
                    }
                }
            }
        }
    }
    if tested { Verdict::Pass } else { Verdict::Skip }
}

impl Rule for SoundCode {
    fn test(&self, cx: &Cx, r: RuleRef, song: &Song) -> Verdict {
        code_test(cx, r, song, &SOUND)
    }
}

impl Rule for Role {
    fn test(&self, cx: &Cx, r: RuleRef, song: &Song) -> Verdict {
        code_test(cx, r, song, &ROLE)
    }
}

fn fails_own(
    cx: &Cx,
    song: &Song,
    c: char,
    set: &SoundSettings,
    across: bool,
    f: &CodeField,
) -> bool {
    if let Some(max) = set.max_per_hour
        && cx.hour_songs_with(f.index, f.codes, c) + 1 > max as usize
    {
        return true;
    }
    let codes = f.codes;
    if let Some(sp) = set.same
        && too_close(cx, song, sp, across, &|s: &Song| codes(s).contains(c))
    {
        return true;
    }
    // This code protected from others.
    for &(from, sp) in &set.protect {
        if too_close(cx, song, protect_spacing(sp), true, &|s: &Song| {
            codes(s).contains(from)
        }) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> EnergySettings {
        // Max in a row 1,1,2,2,1; total 7–13; step down 2; step up 3 (SPEC 11).
        EnergySettings {
            max_in_row: [Some(1), Some(1), Some(2), Some(2), Some(1)],
            total_min: 7,
            total_max: 13,
            step_up: 3,
            step_down: 2,
        }
    }

    fn passing(w: [Option<u8>; 5]) -> Vec<u8> {
        (1..=5)
            .filter(|&x| {
                let window: Vec<E> = w
                    .iter()
                    .map(|v| match v {
                        Some(n) => E::Known(*n),
                        None => E::Known(x),
                    })
                    .collect();
                energy_solvable(&fixture(), &window)
            })
            .collect()
    }

    #[test]
    fn energy_fixture_only_4_passes() {
        assert_eq!(passing([Some(2), Some(1), None, Some(4), Some(5)]), vec![4]);
    }

    #[test]
    fn energy_fixture_nothing_passes() {
        assert_eq!(
            passing([Some(1), Some(2), None, Some(1), Some(4)]),
            Vec::<u8>::new()
        );
    }

    #[test]
    fn energy_fixture_legal_triples() {
        let s = fixture();
        let mut legal = 0;
        let mut counts = [0; 5];
        for a in 1..=5u8 {
            for b in 1..=5u8 {
                for c in 1..=5u8 {
                    if energy_window_ok(&s, &[a, b, c]) {
                        legal += 1;
                        for v in [a, b, c] {
                            counts[(v - 1) as usize] += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(legal, 57);
        assert_eq!(counts, [16, 29, 51, 49, 26]);
    }

    #[test]
    fn look_ahead_rejects_a_value_that_strands_a_later_position() {
        // 1 ? X: with X = 1 the open position needs ≥ 5 for the total but may step up only 3,
        // so no later fill can work; a test of filled triples alone would let it through.
        let s = fixture();
        let w = |x| vec![E::Known(1), E::Open, E::Known(x)];
        assert!(!energy_solvable(&s, &w(1)));
        assert!(energy_solvable(&s, &w(3)));
    }
}
