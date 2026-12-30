//! Daylight saving (SPEC section 21): the spring hour is generated empty, the fall hour
//! twice.

use crate::station::StationState;
use crate::time::{Date, DateHour, Weekday};

pub const SPRING: &str = "dst_spring";
pub const SPRING_HOUR: &str = "dst_spring_hour";
pub const FALL: &str = "dst_fall";
pub const FALL_HOUR: &str = "dst_fall_hour";

/// Hours written US style (Q-108).
pub const SPRING_DEFAULT: u8 = 2;
pub const FALL_DEFAULT: u8 = 1;

/// Changes happen on Sundays.
pub fn check_sunday(d: Date) -> Result<(), String> {
    if d.weekday() == Weekday::Sun {
        Ok(())
    } else {
        Err("This is not a Sunday, make sure you've entered the correct date".into())
    }
}

/// What daylight saving does to an hour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Shift {
    None,
    /// Spring forward: the hour does not happen.
    Empty,
    /// Fall back: the hour happens twice.
    Double,
}

fn setting(st: &StationState, date: &str, hour: &str, default: u8) -> Option<DateHour> {
    let d = Date::parse(st.settings.get(date)?)?;
    let h = st
        .settings
        .get(hour)
        .and_then(|h| h.parse::<u8>().ok())
        .filter(|h| *h < 24)
        .unwrap_or(default);
    Some(DateHour::new(d, h))
}

/// The spring and fall hours, if set.
pub fn hours(st: &StationState) -> (Option<DateHour>, Option<DateHour>) {
    (
        setting(st, SPRING, SPRING_HOUR, SPRING_DEFAULT),
        setting(st, FALL, FALL_HOUR, FALL_DEFAULT),
    )
}

pub fn shift(st: &StationState, at: DateHour) -> Shift {
    let (spring, fall) = hours(st);
    if spring == Some(at) {
        Shift::Empty
    } else if fall == Some(at) {
        Shift::Double
    } else {
        Shift::None
    }
}

/// Seconds in an hour on the time model.
pub fn hour_length(st: &StationState, at: DateHour) -> i64 {
    match shift(st, at) {
        Shift::None => 3600,
        Shift::Empty => 0,
        Shift::Double => 7200,
    }
}
