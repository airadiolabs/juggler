//! Station-local civil time (SPEC section 3, time model). No time zones, no DST, no clock:
//! "today" is always passed in.

use std::fmt;

/// A calendar date, stored as days since 1970-01-01.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Date(pub i32);

/// Monday = 0 … Sunday = 6. Weeks run Monday to Sunday; grids are 7 × 24.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum Weekday {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

impl Weekday {
    pub const ALL: [Weekday; 7] = [
        Weekday::Mon,
        Weekday::Tue,
        Weekday::Wed,
        Weekday::Thu,
        Weekday::Fri,
        Weekday::Sat,
        Weekday::Sun,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(i: usize) -> Weekday {
        Weekday::ALL[i % 7]
    }

    pub fn short(self) -> &'static str {
        ["mon", "tue", "wed", "thu", "fri", "sat", "sun"][self as usize]
    }

    /// The short name as a screen shows it: "Wed".
    pub fn label(self) -> &'static str {
        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][self as usize]
    }

    pub fn parse(s: &str) -> Option<Weekday> {
        let l = s.to_ascii_lowercase();
        Weekday::ALL
            .iter()
            .copied()
            .find(|d| l.starts_with(d.short()))
    }
}

impl Date {
    /// From a proleptic Gregorian year, month (1–12) and day (1–31). None if invalid.
    pub fn from_ymd(y: i32, m: u32, d: u32) -> Option<Date> {
        if !(1..=12).contains(&m) || d == 0 || d > days_in_month(y, m) {
            return None;
        }
        // Howard Hinnant's days_from_civil.
        let y = if m <= 2 { y - 1 } else { y };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let mp = (m + 9) % 12;
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe as u32 * 365 + yoe as u32 / 4 - yoe as u32 / 100 + doy;
        Some(Date(era * 146_097 + doe as i32 - 719_468))
    }

    pub fn ymd(self) -> (i32, u32, u32) {
        let z = self.0 + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = (z - era * 146_097) as u32;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe as i32 + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        (if m <= 2 { y + 1 } else { y }, m, d)
    }

    pub fn weekday(self) -> Weekday {
        // 1970-01-01 was a Thursday.
        Weekday::from_index((self.0 + 3).rem_euclid(7) as usize)
    }

    pub fn add_days(self, n: i32) -> Date {
        Date(self.0 + n)
    }

    /// Parse `YYYY-MM-DD`.
    pub fn parse(s: &str) -> Option<Date> {
        let mut it = s.trim().split('-');
        let y = it.next()?.parse().ok()?;
        let m = it.next()?.parse().ok()?;
        let d = it.next()?.parse().ok()?;
        if it.next().is_some() {
            return None;
        }
        Date::from_ymd(y, m, d)
    }
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        _ => 28,
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (y, m, d) = self.ymd();
        write!(f, "{y:04}-{m:02}-{d:02}")
    }
}

/// One clock hour of one date.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct DateHour {
    pub date: Date,
    pub hour: u8,
}

impl DateHour {
    pub fn new(date: Date, hour: u8) -> DateHour {
        debug_assert!(hour < 24);
        DateHour { date, hour }
    }

    pub fn next(self) -> DateHour {
        if self.hour == 23 {
            DateHour::new(self.date.add_days(1), 0)
        } else {
            DateHour::new(self.date, self.hour + 1)
        }
    }

    /// Hours from `self` to `other`, inclusive of both; 0 if `other` is earlier.
    pub fn hours_through(self, other: DateHour) -> u32 {
        let a = self.date.0 as i64 * 24 + self.hour as i64;
        let b = other.date.0 as i64 * 24 + other.hour as i64;
        if b < a { 0 } else { (b - a + 1) as u32 }
    }

    /// Parse `YYYY-MM-DD` (hour 0) or `YYYY-MM-DD:HH`.
    pub fn parse(s: &str, default_hour: u8) -> Option<DateHour> {
        match s.split_once(':') {
            Some((d, h)) => {
                let h: u8 = h.parse().ok()?;
                let date = Date::parse(d)?;
                (h < 24).then(|| DateHour::new(date, h))
            }
            None => Some(DateHour::new(Date::parse(s)?, default_hour)),
        }
    }
}

impl fmt::Display for DateHour {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{:02}", self.date, self.hour)
    }
}

/// A length of time in whole seconds (runtimes, separations).
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct Runtime(pub u32);

impl Runtime {
    /// Parse `m:ss` or `mm:ss` (or a bare number of seconds).
    pub fn parse(s: &str) -> Option<Runtime> {
        let s = s.trim();
        match s.split_once(':') {
            Some((m, sec)) => {
                let m: u32 = m.parse().ok()?;
                let sec: u32 = sec.parse().ok()?;
                (sec < 60 && sec.to_string().len() <= 2).then_some(Runtime(m * 60 + sec))
            }
            None => s.parse().ok().map(Runtime),
        }
    }
}

impl fmt::Display for Runtime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{:02}", self.0 / 60, self.0 % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates_round_trip() {
        for (y, m, d) in [
            (1970, 1, 1),
            (2000, 2, 29),
            (2026, 10, 8),
            (1999, 12, 31),
            (2100, 3, 1),
        ] {
            let date = Date::from_ymd(y, m, d).unwrap();
            assert_eq!(date.ymd(), (y, m, d));
            assert_eq!(Date::parse(&date.to_string()), Some(date));
        }
        assert_eq!(Date::from_ymd(1970, 1, 1), Some(Date(0)));
        assert!(Date::from_ymd(2026, 2, 29).is_none());
    }

    #[test]
    fn weekdays() {
        assert_eq!(Date::from_ymd(2026, 10, 8).unwrap().weekday(), Weekday::Thu);
        assert_eq!(Date::from_ymd(2026, 10, 4).unwrap().weekday(), Weekday::Sun);
        assert_eq!(Date(-1).weekday(), Weekday::Wed);
    }

    #[test]
    fn runtimes() {
        assert_eq!(Runtime::parse("3:30"), Some(Runtime(210)));
        assert_eq!(Runtime::parse("12:05").unwrap().to_string(), "12:05");
        assert!(Runtime::parse("3:75").is_none());
    }
}
