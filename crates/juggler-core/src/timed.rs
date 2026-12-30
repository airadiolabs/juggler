//! Timing an hour: the plan both the timing scheduler and runtime testing work from (SPEC
//! section 21).

use crate::clock::Status;
use crate::log::Entry;
use crate::rules::Slot;
use crate::rules::context::{Timeline, hour_start};
use crate::station::StationState;

/// Where an hour stands against its next target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Plan {
    /// Seconds from the top of the hour: the next exact time after the position, or the end.
    pub target: i64,
    /// When the target would start with the left-empty positions taking no time.
    pub projected: i64,
    /// Positions left empty from this one up to the target, this one included.
    pub k: usize,
}

impl Plan {
    pub fn open(&self) -> i64 {
        self.target - self.projected
    }
}

/// An empty position the passes may still fill (not Add or Unscheduled).
pub fn fillable(e: &Entry) -> bool {
    e.song.is_none() && !matches!(e.rules.status, Status::Add(_) | Status::Unscheduled)
}

/// The plan at `slot`. `left` picks the empty positions left out of the projection: every one
/// before the target is left out, and those from `slot` on are counted in `k`. The position
/// itself is always left out: whatever is there is what is being decided.
pub fn plan(st: &StationState, tl: &Timeline, slot: Slot, left: impl Fn(&Entry) -> bool) -> Plan {
    let (at, i) = (slot.0, slot.1 as usize);
    let Some(h) = tl.log.get(&at) else {
        return Plan {
            target: 0,
            projected: 0,
            k: 0,
        };
    };
    let base = hour_start(at);
    let n = h.entries.len();
    let (end, target) = h
        .entries
        .iter()
        .enumerate()
        .skip(i + 1)
        .find_map(|(j, e)| e.rules.exact.map(|t| (j, t as i64)))
        .unwrap_or((n, crate::dst::hour_length(st, at)));
    let mut projected = match (end < n, n) {
        (true, _) => tl.time((at, end as u8)).0 - base,
        (false, 0) => 0,
        (false, _) => tl.time((at, n as u8 - 1)).1 - base,
    };
    let mut k = 0;
    for (j, e) in h.entries[..end].iter().enumerate() {
        if j == i || (fillable(e) && left(e)) {
            let (s, t) = tl.time((at, j as u8));
            projected -= t - s;
            if j >= i {
                k += 1;
            }
        }
    }
    Plan {
        target,
        projected,
        k,
    }
}

fn ceil_div(a: i64, b: i64) -> i64 {
    -(-a).div_euclid(b)
}

/// The runtimes that time the hour with one to `k` songs: for j songs, each within
/// (open − under) ÷ j to (open + over) ÷ j, whole seconds inward.
pub fn acceptable(open: i64, k: usize, under: i64, over: i64) -> Vec<(i64, i64)> {
    (1..=k as i64)
        .map(|j| {
            (
                ceil_div(open - under, j).max(1),
                (open + over).div_euclid(j),
            )
        })
        .filter(|(lo, hi)| lo <= hi)
        .collect()
}

/// Is `r` among the [`acceptable`] runtimes?
pub fn fits(open: i64, k: usize, under: i64, over: i64, r: i64) -> bool {
    acceptable(open, k, under, over)
        .iter()
        .any(|(lo, hi)| (*lo..=*hi).contains(&r))
}

/// How far from the average the songs still to come may be expected to fall (Q-107).
const SPREAD_PERCENT: i64 = 10;

/// Runtime testing (Q-107): a song passes if it times the hour, or if what it leaves
/// could be filled by 1 to k − 1 songs each within 10% of `avg`, the window's average runtime.
pub fn runtime_ok(open: i64, k: usize, r: i64, under: i64, over: i64, avg: i64) -> bool {
    if open - under <= r && r <= open + over {
        return true;
    }
    if k < 2 {
        return false;
    }
    let left = open - r;
    let lo = ceil_div(avg * (100 - SPREAD_PERCENT), 100);
    let hi = (avg * (100 + SPREAD_PERCENT)).div_euclid(100);
    (1..k as i64).any(|m| {
        let a = ceil_div(left - under, m);
        let b = (left + over).div_euclid(m);
        a <= b && a <= hi && b >= lo
    })
}

/// Seconds under and over scheduled.
pub fn tolerance(st: &StationState) -> (i64, i64) {
    let num = |s| {
        crate::report::get_setting(st, s)
            .parse::<i64>()
            .unwrap_or(30)
            .max(0)
    };
    (
        num(crate::report::setting::SECONDS_UNDER),
        num(crate::report::setting::SECONDS_OVER),
    )
}
