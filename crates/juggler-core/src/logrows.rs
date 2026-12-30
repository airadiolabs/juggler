//! One row per log position with its times (SPEC section 18): what every log output draws on.

use crate::clock::ClockPos;
use crate::log::Entry;
use crate::rules::context::{Timeline, hour_start};
use crate::station::StationState;
use crate::time::{Date, DateHour};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Row {
    pub at: DateHour,
    pub index: u8,
    pub entry: Entry,
    /// The music position number, for music positions.
    pub music: Option<u16>,
    /// Seconds from the top of the hour: runtimes added up.
    pub air: u32,
    /// The same, restarted at each position's exact time (Q-93).
    pub exact_air: u32,
    pub runtime: u32,
    /// Breaknotes: air time less exact time, or end less 60:00; positive is late.
    pub gap: Option<i64>,
    /// Breaknotes: song runtime since the previous stopset or the top of the hour.
    pub air_sweep: Option<u32>,
    /// Breaknotes: exact start less the previous stopset's exact end.
    pub exact_sweep: Option<u32>,
}

/// The rows of one day.
pub fn day(st: &StationState, date: Date) -> Vec<Row> {
    let tl = Timeline::around(st, date, date);
    (0..24)
        .flat_map(|h| hour(st, &tl, DateHour::new(date, h)))
        .collect()
}

/// The rows of one generated hour; none if it was never generated.
pub fn hour(st: &StationState, tl: &Timeline, at: DateHour) -> Vec<Row> {
    let Some(h) = tl.log.get(&at) else {
        return Vec::new();
    };
    let top = hour_start(at);
    let mut out = Vec::with_capacity(h.entries.len());
    let (mut music, mut exact, mut sweep, mut stop_end) = (0u16, 0u32, 0u32, 0u32);
    for (i, e) in h.entries.iter().enumerate() {
        let (start, end) = tl.time((at, i as u8));
        let air = (start - top).max(0) as u32;
        let runtime = (end - start).max(0) as u32;
        if let Some(x) = e.rules.exact {
            exact = x as u32;
        }
        let exact_air = exact;
        exact += runtime;
        let mut row = Row {
            at,
            index: i as u8,
            entry: *e,
            music: None,
            air,
            exact_air,
            runtime,
            gap: None,
            air_sweep: None,
            exact_sweep: None,
        };
        match e.pos {
            ClockPos::Music { .. }
            | ClockPos::Theme(_)
            | ClockPos::Twofer
            | ClockPos::Float
            | ClockPos::Timing
            | ClockPos::Artist => {
                music += 1;
                row.music = Some(music);
                if e.song.is_some() {
                    sweep += runtime;
                }
            }
            ClockPos::Breaknote(n) => {
                row.gap = Some(match e.rules.exact {
                    Some(x) => air as i64 - x as i64,
                    None => (air + runtime) as i64 - crate::dst::hour_length(st, at),
                });
                row.air_sweep = Some(sweep);
                row.exact_sweep = Some(exact_air.saturating_sub(stop_end));
                if st.breaknotes.get(&n).is_some_and(|b| b.stopset) {
                    sweep = 0;
                    stop_end = exact_air + runtime;
                }
            }
        }
        out.push(row);
    }
    out
}
