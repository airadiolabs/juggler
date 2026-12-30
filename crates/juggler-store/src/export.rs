//! Log export, one file per day (SPEC section 10). A fixed layout until the milestone 2 log
//! format designer replaces it. Pure: returns the file text; the caller writes it.

use std::fmt::Write as _;

use juggler_core::clock::ClockPos;
use juggler_core::rules::context::hour_start;
use juggler_core::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Csv,
    Json,
}

pub const FIELDS: &[&str] = &[
    "date",
    "hour",
    "clock",
    "position",
    "music_position",
    "air_time",
    "exact_air_time",
    "kind",
    "song_id",
    "address",
    "requested",
    "placed",
    "title",
    "artists",
    "runtime",
    "intros",
    "ending",
    "note",
    "text",
    "stopset",
    "exact_time",
    "gap",
    "sweep",
];

fn hms(secs: i64) -> String {
    let s = secs.rem_euclid(86_400);
    format!("{:02}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
}

fn signed(secs: i64) -> String {
    let sign = if secs < 0 { "-" } else { "+" };
    let a = secs.abs();
    format!("{sign}{}:{:02}", a / 60, a % 60)
}

/// The rows of one day, each a value per [`FIELDS`] entry.
pub fn rows(st: &StationState, date: Date) -> Vec<Vec<String>> {
    let day_top = hour_start(DateHour::new(date, 0));
    juggler_core::logrows::day(st, date)
        .into_iter()
        .map(|r| {
            let h = &st.log[&r.at];
            let top = hour_start(r.at) - day_top;
            let mut row: Vec<String> = vec![String::new(); FIELDS.len()];
            row[0] = date.to_string();
            row[1] = r.at.hour.to_string();
            row[2] = h.clock.to_string();
            row[3] = (r.index + 1).to_string();
            row[5] = hms(top + r.air as i64);
            row[6] = hms(top + r.exact_air as i64);
            row[14] = Runtime(r.runtime).to_string();
            match r.entry.pos {
                ClockPos::Breaknote(n) => {
                    let b = st.breaknotes.get(&n);
                    row[7] = "breaknote".into();
                    row[18] = b.map(|b| b.text.clone()).unwrap_or_default();
                    row[19] = if b.is_some_and(|b| b.stopset) {
                        "yes".into()
                    } else {
                        "no".into()
                    };
                    row[20] = r
                        .entry
                        .rules
                        .exact
                        .map(|x| format!("{}:{:02}", x / 60, x % 60))
                        .unwrap_or_default();
                    row[21] = r.gap.map(signed).unwrap_or_default();
                    row[22] = Runtime(r.air_sweep.unwrap_or(0)).to_string();
                }
                pos => {
                    row[4] = r.music.map(|m| m.to_string()).unwrap_or_default();
                    row[10] = match pos {
                        ClockPos::Music {
                            cat,
                            level: Some(l),
                        } => format!("{cat}{l}"),
                        ClockPos::Music { cat, level: None } => cat.to_string(),
                        other => other.to_string(),
                    };
                    match r
                        .entry
                        .song
                        .and_then(|(id, p)| st.library.get(&id).map(|s| (s, p)))
                    {
                        Some((s, placed)) => {
                            row[7] = "song".into();
                            row[8] = s.id.to_string();
                            row[9] = s.address.clone().unwrap_or_else(|| s.id.to_string());
                            row[11] = s.key().to_string();
                            row[12] = s.title.clone();
                            row[13] = match &s.artist2 {
                                Some(a2) => format!("{} / {a2}", s.artist1),
                                None => s.artist1.clone(),
                            };
                            row[15] = s
                                .intros
                                .iter()
                                .map(|i| i.map(|n| n.to_string()).unwrap_or_default())
                                .collect::<Vec<_>>()
                                .join("/");
                            row[16] = s.ending.clone().unwrap_or_default();
                            row[17] = match (placed, r.entry.dropped) {
                                (juggler_core::log::Placed::Automatic, Some(d)) => {
                                    format!("dropped {d}")
                                }
                                (juggler_core::log::Placed::Automatic, None) => String::new(),
                                (p, _) => p.code().to_string(),
                            };
                        }
                        None => row[7] = "empty".into(),
                    }
                }
            }
            row
        })
        .collect()
}

pub fn day(st: &StationState, date: Date, format: Format) -> String {
    let rows = rows(st, date);
    match format {
        Format::Csv => {
            let mut w = csv::Writer::from_writer(Vec::new());
            let _ = w.write_record(FIELDS);
            for r in &rows {
                let _ = w.write_record(r);
            }
            String::from_utf8(w.into_inner().unwrap_or_default()).unwrap_or_default()
        }
        Format::Json => {
            let esc = |s: &str| {
                let mut o = String::new();
                for c in s.chars() {
                    match c {
                        '"' => o.push_str("\\\""),
                        '\\' => o.push_str("\\\\"),
                        c if (c as u32) < 0x20 => {
                            let _ = write!(o, "\\u{:04x}", c as u32);
                        }
                        c => o.push(c),
                    }
                }
                o
            };
            let mut s = format!("{{\"date\":\"{date}\",\"positions\":[");
            for (i, r) in rows.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                s.push('{');
                for (j, (k, v)) in FIELDS.iter().zip(r).enumerate() {
                    let _ = write!(s, "{}\"{k}\":\"{}\"", if j > 0 { "," } else { "" }, esc(v));
                }
                s.push('}');
            }
            s.push_str("]}\n");
            s
        }
    }
}

/// File name for one day's export: call letters and date.
pub fn file_name(st: &StationState, date: Date, format: Format) -> String {
    let call: String = st
        .info
        .call_letters
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let call = if call.is_empty() {
        "station".to_string()
    } else {
        call
    };
    format!(
        "{call}-{date}.{}",
        if format == Format::Csv { "csv" } else { "json" }
    )
}

/// The play export's columns (SPEC section 32): one row per song played, for performing-rights
/// returns and other spreadsheets.
pub const PLAY_FIELDS: &[&str] = &[
    "date",
    "air_time",
    "song_id",
    "title",
    "artist1",
    "artist2",
    "additional_artists",
    "composers",
    "publishers",
    "arrangers",
    "licence",
    "label",
    "record",
    "country",
    "runtime",
    "category",
    "level",
];

/// Every song played from `from` to `to`, in air order, as CSV (Q-147).
pub fn plays(st: &StationState, from: Date, to: Date) -> String {
    let mut w = csv::Writer::from_writer(Vec::new());
    let _ = w.write_record(PLAY_FIELDS);
    let mut d = from;
    while d <= to {
        let day_top = hour_start(DateHour::new(d, 0));
        for r in juggler_core::logrows::day(st, d) {
            let Some((id, _)) = r.entry.song else {
                continue;
            };
            let Some(s) = st.library.get(&id) else {
                continue;
            };
            let top = hour_start(r.at) - day_top;
            let x = |i: usize| s.extra.get(i).to_string();
            let _ = w.write_record([
                d.to_string(),
                hms(top + r.air as i64),
                s.id.to_string(),
                s.title.clone(),
                s.artist1.clone(),
                s.artist2.clone().unwrap_or_default(),
                x(0),
                x(1),
                x(2),
                x(3),
                x(4),
                x(5),
                x(6),
                x(8),
                s.runtime.to_string(),
                s.category.to_string(),
                s.level.to_string(),
            ]);
        }
        d = d.add_days(1);
    }
    String::from_utf8(w.into_inner().unwrap_or_default()).unwrap_or_default()
}

/// `plays-WCALL-2026-10-01-2026-10-07.csv`.
pub fn plays_file_name(st: &StationState, from: Date, to: Date) -> String {
    let calls: String = st
        .info
        .call_letters
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    format!("plays-{calls}-{from}-{to}.csv")
}
