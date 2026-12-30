//! Kick and shuffle settings (SPEC section 6).

use crate::time::{Date, Weekday};

/// Per category, per weekday: move `count` songs from the top of the stack to the bottom at
/// `hour`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Kick {
    pub count: u8,
    pub hour: u8,
}

/// Per category: a weekly shuffle and a once-only shuffle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ShuffleSetting {
    pub weekly: Option<(Weekday, u8)>,
    /// Q-45 default: a once-only shuffle holds an hour of the day, no date and no weekday. It
    /// fires the first time a run reaches that hour (Q-19: it waits until then).
    pub once: Option<u8>,
    /// The date the once-only shuffle fired. Firing clears it in effect; unscheduling that
    /// date re-arms it, so schedule → unschedule → schedule repeats it exactly.
    pub once_fired: Option<Date>,
}

impl ShuffleSetting {
    pub fn once_pending(&self) -> Option<u8> {
        if self.once_fired.is_none() {
            self.once
        } else {
            None
        }
    }
}

/// Share of the stack a scheduled shuffle reorders.
pub const SHUFFLE_PERCENT: usize = 75;

/// How many songs from the top a shuffle of `percent` reorders. Q-18 default: rounded down,
/// so the protected bottom is never smaller than the remainder.
pub fn shuffle_count(len: usize, percent: usize) -> usize {
    len * percent / 100
}

/// No-repeat: up to two letters A–H per hour, as bits, and the weekday a week
/// starts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NoRepeat {
    pub on: bool,
    pub cells: [[u8; 24]; 7],
    pub week_start: crate::time::Weekday,
}

impl Default for NoRepeat {
    fn default() -> Self {
        NoRepeat {
            on: false,
            cells: [[0; 24]; 7],
            week_start: crate::time::Weekday::Mon,
        }
    }
}

impl NoRepeat {
    /// Which week (by its first date) a date falls in.
    pub fn week_of(&self, date: crate::time::Date) -> i64 {
        let back = (date.weekday().index() as i64 - self.week_start.index() as i64).rem_euclid(7);
        date.0 as i64 - back
    }

    pub fn letters(&self, at: crate::time::DateHour) -> u8 {
        self.cells[at.date.weekday().index()][at.hour as usize]
    }
}

/// Recycle.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Recycle {
    pub on: bool,
    pub cats: std::collections::BTreeSet<crate::ids::CatCode>,
    /// First and last hour of the from range.
    pub from: (u8, u8),
    /// First and last hour of the into range.
    pub into: (u8, u8),
    /// Dig past recycled songs (else use only them).
    pub dig_past: bool,
    /// Restore the stack afterwards (else keep it most-rested).
    pub restore: bool,
    /// Outside recycled hours, protect against recycled plays for min/max separation.
    pub protect_outside: bool,
    /// During recycling, respect min/max separation.
    pub respect_during: bool,
}

impl Default for Recycle {
    fn default() -> Self {
        Recycle {
            on: false,
            cats: Default::default(),
            from: (9, 16),
            into: (0, 5),
            dig_past: true,
            restore: true,
            protect_outside: false,
            respect_during: false,
        }
    }
}

impl Recycle {
    /// Is this hour in the into range for a recycled category?
    pub fn into_hour(&self, cat: crate::ids::CatCode, hour: u8) -> bool {
        self.on && self.cats.contains(&cat) && (self.into.0..=self.into.1).contains(&hour)
    }

    /// The date whose from range feeds `date`'s into range (Q-85).
    pub fn from_date(&self, date: crate::time::Date) -> crate::time::Date {
        if self.from.0 > self.into.0 {
            date.add_days(-1)
        } else {
            date
        }
    }
}
