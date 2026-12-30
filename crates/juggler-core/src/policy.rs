//! Categories, levels, search depth and the nine policies (SPEC sections 5 and 14).

use std::collections::BTreeMap;

use crate::ids::{CatCode, LevelKey};
use crate::rules::{PriorityList, RuleSettings};
use crate::time::{DateHour, Weekday};

/// Policies are numbered 1 to this.
pub const POLICIES: u8 = 9;
/// Longest policy name, in characters.
pub const POLICY_NAME_MAX: usize = 20;
/// Levels per category.
pub const LEVELS: u8 = 3;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Category {
    pub code: CatCode,
    pub name: String,
    pub display_order: u16,
    /// Pass order 1–99; None means the category is never scheduled.
    pub pass: Option<u8>,
}

/// How many songs from the top of a stack the scheduler may consider.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Depth {
    Count(u16),
    /// 1–100 percent of the level's song count.
    Percent(u8),
}

impl Depth {
    /// Resolve against a level's song count. A percentage rounds to the nearest whole song,
    /// half up, and is at least one song (Q-05): 25% of 45 is 11, 20% of 20 is 4.
    pub fn songs(self, level_size: usize) -> usize {
        match self {
            Depth::Count(n) => n as usize,
            Depth::Percent(p) => ((level_size * p as usize * 2 + 100) / 200).max(1),
        }
    }

    pub fn parse(s: &str) -> Result<Option<Depth>, String> {
        let s = s.trim();
        if s.is_empty() {
            return Ok(None);
        }
        if let Some(p) = s.strip_suffix('%') {
            let p: u8 = p
                .trim()
                .parse()
                .map_err(|_| format!("depth `{s}` is not a percentage"))?;
            if p > 100 {
                return Err(format!("depth `{s}` is over 100%"));
            }
            return Ok((p > 0).then_some(Depth::Percent(p)));
        }
        let n: u16 = s
            .parse()
            .map_err(|_| format!("depth `{s}` is not a number or percentage"))?;
        Ok((n > 0).then_some(Depth::Count(n)))
    }
}

impl std::fmt::Display for Depth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Depth::Count(n) => write!(f, "{n}"),
            Depth::Percent(p) => write!(f, "{p}%"),
        }
    }
}

/// How a category's levels share its blank-level clock positions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PropKind {
    /// Each level's number is its share of the positions.
    Percent,
    /// Each level's number is how often its songs should turn over, relative to the others.
    Turnover,
}

/// Level proportions for one category; 0 is blank.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Proportion {
    pub kind: PropKind,
    pub levels: [u8; LEVELS as usize],
}

impl Proportion {
    /// Each level's share of the positions, as integers. `items` is each level's effective song
    /// count (songs, less packeted songs, plus packets); `open` says whether the level can be
    /// scheduled at all (it has songs and a search depth). With nothing usable, all zero.
    pub fn shares(prop: Option<&Proportion>, items: [usize; 3], open: [bool; 3]) -> [u64; 3] {
        // No proportions: 100% level 1 (Q-06).
        let p = prop.copied().unwrap_or(Proportion {
            kind: PropKind::Percent,
            levels: [100, 0, 0],
        });
        let mut out = [0u64; 3];
        for i in 0..3 {
            if !open[i] {
                continue;
            }
            out[i] = match p.kind {
                PropKind::Percent => p.levels[i] as u64,
                PropKind::Turnover => p.levels[i] as u64 * items[i] as u64,
            };
        }
        out
    }

    /// Q-56 default: the level whose share most exceeds its count among the earlier blank-level
    /// positions; the lower level on a tie. `counts` are placed songs per level among the
    /// latest positions, `positions` how many positions those were.
    pub fn pick(shares: [u64; 3], counts: [u32; 3], positions: u32) -> Option<u8> {
        let total: u64 = shares.iter().sum();
        if total == 0 {
            return None;
        }
        let mut best: Option<(i128, u8)> = None;
        for i in 0..3 {
            if shares[i] == 0 {
                continue;
            }
            let score =
                shares[i] as i128 * (positions as i128 + 1) - counts[i] as i128 * total as i128;
            if best.is_none_or(|(b, _)| score > b) {
                best = Some((score, i as u8 + 1));
            }
        }
        best.map(|(_, l)| l)
    }
}

/// What happens to songs the window skips for Daypart Restriction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Dayparted {
    #[default]
    StayAtTop,
    GoToBottom,
    RandomBack,
}

impl Dayparted {
    pub const ALL: [Dayparted; 3] = [
        Dayparted::StayAtTop,
        Dayparted::GoToBottom,
        Dayparted::RandomBack,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Dayparted::StayAtTop => "Stay at the top",
            Dayparted::GoToBottom => "Go to the bottom",
            Dayparted::RandomBack => "Random back",
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Dayparted::StayAtTop => "top",
            Dayparted::GoToBottom => "bottom",
            Dayparted::RandomBack => "random",
        }
    }
    pub fn parse(s: &str) -> Option<Dayparted> {
        Dayparted::ALL.into_iter().find(|d| d.code() == s.trim())
    }
}

/// One policy: everything that may differ by time of week (Q-62).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PolicySet {
    pub name: String,
    /// Search depth per level. Missing means blank: the level sees no songs.
    pub depth: BTreeMap<LevelKey, Depth>,
    pub proportions: BTreeMap<CatCode, Proportion>,
    pub dayparted: BTreeMap<CatCode, Dayparted>,
    pub rules: RuleSettings,
    pub priorities: BTreeMap<CatCode, PriorityList>,
    /// Theme and twofer scheduling settings (SPEC section 20).
    pub special: crate::themes::Special,
}

/// Which policy each weekday and hour uses; every cell 1 until changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PolicyGrid {
    pub cells: [[u8; 24]; 7],
}

impl Default for PolicyGrid {
    fn default() -> Self {
        PolicyGrid {
            cells: [[1; 24]; 7],
        }
    }
}

impl PolicyGrid {
    pub fn get(&self, day: Weekday, hour: u8) -> u8 {
        self.cells[day as usize][hour as usize].clamp(1, POLICIES)
    }
    pub fn assigned(&self, n: u8) -> bool {
        self.cells.iter().flatten().any(|&c| c == n)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Policy {
    pub categories: BTreeMap<CatCode, Category>,
    /// Policies 1–9, index 0 is policy 1.
    pub sets: Vec<PolicySet>,
    pub grid: PolicyGrid,
}

impl Default for Policy {
    fn default() -> Self {
        Policy {
            categories: BTreeMap::new(),
            sets: vec![PolicySet::default(); POLICIES as usize],
            grid: PolicyGrid::default(),
        }
    }
}

impl Policy {
    /// Policy `n`, 1–9; out-of-range numbers clamp.
    pub fn set(&self, n: u8) -> &PolicySet {
        &self.sets[(n.clamp(1, POLICIES) - 1) as usize]
    }
    pub fn set_mut(&mut self, n: u8) -> &mut PolicySet {
        &mut self.sets[(n.clamp(1, POLICIES) - 1) as usize]
    }
    /// The policy number in force at an hour.
    pub fn number_at(&self, at: DateHour) -> u8 {
        self.grid.get(at.date.weekday(), at.hour)
    }
    pub fn at(&self, at: DateHour) -> &PolicySet {
        self.set(self.number_at(at))
    }
    /// The policies whose part picked by `f` equals policy `n`'s, `n` included.
    pub fn identical<T: PartialEq>(&self, n: u8, f: impl Fn(&PolicySet) -> T) -> Vec<u8> {
        let mine = f(self.set(n));
        (1..=POLICIES).filter(|&m| f(self.set(m)) == mine).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proportion_fixture_60_30_10() {
        let shares = [60, 30, 10];
        let mut counts = [0u32; 3];
        let mut got = Vec::new();
        for n in 0..10 {
            let l = Proportion::pick(shares, counts, n).unwrap();
            counts[(l - 1) as usize] += 1;
            got.push(l);
        }
        assert_eq!(got, [1, 2, 1, 1, 2, 1, 3, 1, 2, 1]);
    }

    #[test]
    fn turnover_shares_follow_song_counts() {
        let p = Proportion {
            kind: PropKind::Turnover,
            levels: [2, 1, 1],
        };
        assert_eq!(
            Proportion::shares(Some(&p), [35, 24, 72], [true, true, true]),
            [70, 24, 72]
        );
        assert_eq!(
            Proportion::shares(None, [35, 24, 72], [true, true, true]),
            [100, 0, 0]
        );
        assert_eq!(Proportion::pick([0, 0, 0], [0; 3], 0), None);
    }

    #[test]
    fn depth_rounds_half_up() {
        assert_eq!(Depth::Percent(25).songs(45), 11);
        assert_eq!(Depth::Percent(20).songs(20), 4);
        assert_eq!(Depth::Percent(50).songs(9), 5); // 4.5 rounds up
        assert_eq!(Depth::Percent(1).songs(10), 1);
        assert_eq!(Depth::Count(30).songs(10), 30);
        assert_eq!(Depth::parse("0").unwrap(), None);
        assert_eq!(Depth::parse("25%").unwrap(), Some(Depth::Percent(25)));
    }
}
