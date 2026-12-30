//! The only place the program reads the wall clock: the CLI, never the engine.

use juggler_core::Date;

fn local() -> (libc::tm, u64) {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let t = since.as_secs() as libc::time_t;
    // SAFETY: plain libc calls writing into values we own; an all-zero tm is valid.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        #[cfg(unix)]
        libc::localtime_r(&t, &mut tm);
        #[cfg(windows)]
        libc::localtime_s(&mut tm, &t);
        tm
    };
    (tm, since.as_nanos() as u64)
}

/// Today's station-local date.
pub fn today() -> Date {
    let (tm, _) = local();
    Date::from_ymd(tm.tm_year + 1900, tm.tm_mon as u32 + 1, tm.tm_mday as u32).unwrap_or(Date(0))
}

/// Local time as `YYYY-MM-DDTHH:MM:SS`, for run records.
pub fn now() -> String {
    let (tm, _) = local();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

/// A seed for a run that was not given one. It is printed and stored with the run.
pub fn fresh_seed() -> u64 {
    let (_, ns) = local();
    ns ^ (std::process::id() as u64).rotate_left(32)
}
