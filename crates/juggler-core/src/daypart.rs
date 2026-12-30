//! Daypart restriction grids and station dayparts (SPEC section 5).

use crate::time::Weekday;

pub const DAYPARTS_MAX: u8 = 9;

/// A shared 7 × 24 grid of restricted hours. Editing it changes every song that uses it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DaypartGrid {
    pub id: u8,
    pub name: String,
    /// `restricted[weekday][hour]`
    pub restricted: [[bool; 24]; 7],
}

impl DaypartGrid {
    pub fn restricts(&self, day: Weekday, hour: u8) -> bool {
        self.restricted[day.index()][hour as usize]
    }
}

/// A daypart region cell: blank, A–D, or every region (`*`).
pub const REGION_BLANK: u8 = 0;
pub const REGION_ALL: u8 = 9;

/// The rotation rules that may look across daypart regions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RegionRule {
    DaypartRotation,
    HourRotation,
    PlayWindow,
    Separation,
}

/// Whether each rotation rule looks across regions; default no.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RegionAcross {
    pub daypart_rotation: bool,
    pub hour_rotation: bool,
    pub play_window: bool,
    pub separation: bool,
}

impl RegionAcross {
    pub fn get(&self, r: RegionRule) -> bool {
        match r {
            RegionRule::DaypartRotation => self.daypart_rotation,
            RegionRule::HourRotation => self.hour_rotation,
            RegionRule::PlayWindow => self.play_window,
            RegionRule::Separation => self.separation,
        }
    }
}

/// The station's 7 × 24 grid of daypart numbers 1–9 (0 blank), and its daypart regions.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StationDayparts {
    pub cells: [[u8; 24]; 7],
    /// Regions 1–4 (A–D), [`REGION_ALL`] or [`REGION_BLANK`]. Every cell `*` until set, which
    /// is the same as having no regions.
    pub regions: [[u8; 24]; 7],
    pub across: RegionAcross,
}

impl Default for StationDayparts {
    fn default() -> Self {
        StationDayparts {
            cells: [[0; 24]; 7],
            regions: [[REGION_ALL; 24]; 7],
            across: RegionAcross::default(),
        }
    }
}

/// Do two region cells share a region? Blank shares nothing; `*` shares everything.
pub fn shares_region(a: u8, b: u8) -> bool {
    a != REGION_BLANK && b != REGION_BLANK && (a == REGION_ALL || b == REGION_ALL || a == b)
}

impl StationDayparts {
    pub fn region(&self, day: Weekday, hour: u8) -> u8 {
        self.regions[day.index()][hour as usize]
    }

    pub fn get(&self, day: Weekday, hour: u8) -> u8 {
        self.cells[day.index()][hour as usize]
    }

    /// An hour's number within that day's daypart: the daypart's first hour that day is 1
    /// (Q-25). None for a blank cell.
    pub fn ordinal(&self, day: Weekday, hour: u8) -> Option<u8> {
        let d = self.get(day, hour);
        if d == 0 {
            return None;
        }
        Some(
            self.cells[day.index()][..=hour as usize]
                .iter()
                .filter(|&&x| x == d)
                .count() as u8,
        )
    }

    /// Dayparts in which a song with `grid` can play at all.
    pub fn playable(&self, grid: Option<&DaypartGrid>) -> std::collections::BTreeSet<u8> {
        let mut out = std::collections::BTreeSet::new();
        for day in Weekday::ALL {
            for hour in 0..24u8 {
                let d = self.get(day, hour);
                if d != 0 && !grid.is_some_and(|g| g.restricts(day, hour)) {
                    out.insert(d);
                }
            }
        }
        out
    }
}
