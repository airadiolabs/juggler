//! Song themes and the special scheduling settings (SPEC section 20,
//! 303–305).

use std::collections::BTreeMap;

use crate::change::{Change, ChangeSet};
use crate::ids::{CatCode, LevelKey};
use crate::station::StationState;

pub const THEMES_MAX: u16 = 999;
pub const PER_SONG: usize = 32;
pub const ROLLING_MAX: usize = 18;
pub const NAME_MAX: usize = 30;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Theme {
    pub id: u16,
    pub name: String,
}

/// The lowest free theme number.
pub fn next_id(st: &StationState) -> Option<u16> {
    (1..=THEMES_MAX).find(|n| !st.themes.contains_key(n))
}

/// Delete a theme: off every song first.
pub fn delete(st: &StationState, id: u16) -> ChangeSet {
    let mut cs = ChangeSet::default();
    for s in st.library.values() {
        if s.themes.contains(&id) {
            let mut s2 = s.clone();
            s2.themes.retain(|t| *t != id);
            cs.push(Change::PutSong(Box::new(s2)));
        }
    }
    cs.push(Change::DeleteTheme(id));
    cs
}

/// Which special scheduler a setting is for.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Scheduler {
    Theme,
    Twofer,
    Timing,
}

impl Scheduler {
    pub const ALL: [Scheduler; 3] = [Scheduler::Theme, Scheduler::Twofer, Scheduler::Timing];
    pub fn parse(s: &str) -> Option<Scheduler> {
        Scheduler::ALL.into_iter().find(|x| x.code() == s)
    }
    pub fn code(self) -> &'static str {
        match self {
            Scheduler::Theme => "theme",
            Scheduler::Twofer => "twofer",
            Scheduler::Timing => "timing",
        }
    }
    /// The station setting holding its pass number.
    pub fn pass_key(self) -> &'static str {
        match self {
            Scheduler::Theme => "pass_theme",
            Scheduler::Twofer => "pass_twofer",
            Scheduler::Timing => "pass_timing",
        }
    }
}

/// One special scheduler's settings in one policy.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SpecialSet {
    /// Group 1–9 per category/level; missing is N.
    pub groups: BTreeMap<LevelKey, u8>,
    /// The category whose priority list it uses; None: an empty list (Q-101).
    pub list_from: Option<CatCode>,
    /// The category whose rule settings it uses; None: each song's own (`*`).
    pub rules_from: Option<CatCode>,
}

impl SpecialSet {
    /// `list=X`, `rules=*`, `groups=H1:1,H2:2`.
    pub fn encode(&self) -> String {
        let groups: Vec<String> = self
            .groups
            .iter()
            .map(|(k, g)| format!("{k}:{g}"))
            .collect();
        format!(
            "list={}\nrules={}\ngroups={}\n",
            self.list_from.map(|c| c.to_string()).unwrap_or_default(),
            self.rules_from
                .map(|c| c.to_string())
                .unwrap_or_else(|| "*".into()),
            groups.join(",")
        )
    }

    pub fn parse(s: &str) -> Result<SpecialSet, String> {
        let mut out = SpecialSet::default();
        for line in s.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k {
                "list" if !v.is_empty() => out.list_from = Some(CatCode::parse(v)?),
                "rules" if v != "*" && !v.is_empty() => out.rules_from = Some(CatCode::parse(v)?),
                "groups" => {
                    for g in v.split(',').filter(|g| !g.is_empty()) {
                        let (key, n) = g.split_once(':').ok_or(format!("bad group `{g}`"))?;
                        let mut c = key.chars();
                        let cat = CatCode::new(c.next().ok_or("empty group")?)?;
                        let level: u8 =
                            c.as_str().parse().map_err(|_| format!("bad group `{g}`"))?;
                        let n: u8 = n.parse().map_err(|_| format!("bad group `{g}`"))?;
                        if (1..=9).contains(&n) {
                            out.groups.insert(LevelKey::new(cat, level), n);
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(out)
    }
}

/// The theme, twofer and timing settings of one policy.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Special {
    pub theme: SpecialSet,
    pub twofer: SpecialSet,
    pub timing: SpecialSet,
}

impl Special {
    pub fn get(&self, s: Scheduler) -> &SpecialSet {
        match s {
            Scheduler::Theme => &self.theme,
            Scheduler::Twofer => &self.twofer,
            Scheduler::Timing => &self.timing,
        }
    }
    pub fn get_mut(&mut self, s: Scheduler) -> &mut SpecialSet {
        match s {
            Scheduler::Theme => &mut self.theme,
            Scheduler::Twofer => &mut self.twofer,
            Scheduler::Timing => &mut self.timing,
        }
    }
}

/// The rolling themes list (a station setting, `7,7,9`).
pub fn rolling(st: &StationState) -> Vec<u16> {
    st.settings
        .get("rolling_themes")
        .map(|v| v.split(',').filter_map(|t| t.trim().parse().ok()).collect())
        .unwrap_or_default()
}

/// A special scheduler's pass number, if it has one.
pub fn pass(st: &StationState, s: Scheduler) -> Option<u8> {
    st.settings
        .get(s.pass_key())
        .and_then(|v| v.parse::<u8>().ok())
        .filter(|n| (1..=99).contains(n))
}
