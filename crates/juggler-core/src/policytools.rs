//! Analyses for the policy and the schedule (SPEC section 31): energy and mood triplets, the
//! schedule summary, the clock analysis and a special artist's play history.

use std::collections::BTreeMap;

use crate::clock::{Clock, ClockPos};
use crate::engine::Outcome;
use crate::rules::context::Timeline;
use crate::rules::{EnergySettings, RuleRef, info};
use crate::station::StationState;
use crate::time::{Date, DateHour};

/// Every run of three values 1–5 the settings allow (Q-144): the sum within the
/// minimum and maximum, each step within the limits, no value more times in a row than its limit.
pub fn triplets(e: &EnergySettings) -> Vec<[u8; 3]> {
    let step_ok = |a: u8, b: u8| {
        if b > a {
            b - a <= e.step_up
        } else {
            a - b <= e.step_down
        }
    };
    let run_ok = |t: [u8; 3]| {
        // The longest run of each value must not pass its limit.
        let mut i = 0;
        while i < 3 {
            let mut j = i;
            while j + 1 < 3 && t[j + 1] == t[i] {
                j += 1;
            }
            if let Some(max) = e.max_in_row[(t[i] - 1) as usize]
                && (j - i + 1) as u8 > max
            {
                return false;
            }
            i = j + 1;
        }
        true
    };
    let mut out = Vec::new();
    for a in 1..=5u8 {
        for b in 1..=5u8 {
            for c in 1..=5u8 {
                let sum = a + b + c;
                if sum >= e.total_min
                    && sum <= e.total_max
                    && step_ok(a, b)
                    && step_ok(b, c)
                    && run_ok([a, b, c])
                {
                    out.push([a, b, c]);
                }
            }
        }
    }
    out
}

/// How often each value 1–5 appears in the triplets, and its share of all values in whole
/// percent, rounded down (Q-144).
pub fn optimum(t: &[[u8; 3]]) -> ([u32; 5], [u32; 5]) {
    let mut counts = [0u32; 5];
    for v in t.iter().flatten() {
        counts[(*v - 1) as usize] += 1;
    }
    let total: u32 = counts.iter().sum();
    let pct = counts.map(|c| (c * 100).checked_div(total).unwrap_or(0));
    (counts, pct)
}

/// The triplet sequences and optimum analyses as text, for policy `policy`.
pub fn triplet_report(policy: u8, what: &str, e: &EnergySettings) -> Vec<String> {
    let t = triplets(e);
    let mut out = vec![
        format!("For Policy {policy}     Sequences of 3 tunes by {what}"),
        format!(
            "Max = {:>2}    Min = {:>2}   Max Step Down = {}       Max Step Up = {}",
            e.total_max, e.total_min, e.step_down, e.step_up
        ),
        "Number    Triplets    Sum".to_string(),
    ];
    for (i, x) in t.iter().enumerate() {
        out.push(format!(
            "{:>6}    {:>2}   {:>2}   {:>2}   {:>3}",
            i + 1,
            x[0],
            x[1],
            x[2],
            x[0] as u32 + x[1] as u32 + x[2] as u32
        ));
    }
    let (counts, pct) = optimum(&t);
    out.push(String::new());
    out.push(format!("Policy {policy}: optimum {}", what.to_lowercase()));
    out.push("Percentages for library".into());
    for level in [30u32, 20, 10] {
        let bars: String = pct
            .iter()
            .map(|p| if *p >= level { "   |" } else { "    " })
            .collect();
        out.push(format!("{level:>3}+    {bars}"));
    }
    out.push("          1   2   3   4   5".into());
    out.push(format!(
        "Total {:<10}{}",
        what.to_lowercase(),
        counts.iter().map(|c| format!("{c:>4}")).collect::<String>()
    ));
    out.push(format!(
        "Optimal percentage{}",
        pct.iter()
            .map(|p| format!("{:>4}", format!("{p}%")))
            .collect::<String>()
    ));
    out
}

/// A rule as the summary names it: `Pref. Daypart Rot. (2 other)`.
pub fn rule_name(r: RuleRef) -> String {
    let mut s = String::new();
    if r.preferred {
        s.push_str("Pref. ");
    }
    s.push_str(info(r.rule).name);
    if r.n > 0 {
        s.push_str(&format!(" ({} other)", r.n));
    }
    s
}

/// The schedule summary for the dates (Q-146): per date, pass and category, the songs
/// each rule rejected, the unscheduled positions, those placed without dropping a rule, and the
/// songs placed by level.
pub fn schedule_summary(st: &StationState, from: Date, to: Date) -> Vec<String> {
    #[derive(Default)]
    struct Tally {
        rejected: BTreeMap<String, u32>,
        unscheduled: u32,
        clean: u32,
        levels: [u32; 3],
    }
    let mut groups: BTreeMap<(Date, u8, char), Tally> = BTreeMap::new();
    let range = (DateHour::new(from, 0), 0)..=(DateHour::new(to, 23), u8::MAX);
    for (slot, a) in st.audits.range(range) {
        let cat = a.key.map(|k| k.cat.as_char()).unwrap_or('?');
        let t = groups.entry((slot.0.date, a.pass, cat)).or_default();
        for tested in a.earlier.iter().chain(&a.tested) {
            if let Some((r, _)) = tested.failures.first() {
                *t.rejected.entry(rule_name(*r)).or_default() += 1;
            }
        }
        match a.outcome {
            Outcome::Placed(_) => {
                if a.dropped.is_none() {
                    t.clean += 1;
                }
                if let Some(k) = a.key {
                    t.levels[(k.level.clamp(1, 3) - 1) as usize] += 1;
                }
            }
            Outcome::Unscheduled(_) => t.unscheduled += 1,
        }
    }
    let mut out = vec![format!(
        "Schedule Summary for {} {}",
        st.info.call_letters, st.info.slogan
    )];
    if groups.is_empty() {
        out.push("No automatic scheduling recorded for these dates.".into());
    }
    for ((date, pass, cat), t) in groups {
        let name = crate::ids::CatCode::new(cat)
            .ok()
            .and_then(|c| st.policy.categories.get(&c))
            .map(|c| c.name.clone())
            .unwrap_or_default();
        out.push(String::new());
        out.push(format!("Summary for scheduling pass {pass}"));
        out.push(format!("        {cat} {name}"));
        out.push(format!("Schedule for {date}"));
        out.push("                          # Songs".into());
        out.push("Rule                      Rejected".into());
        out.push("==================================".into());
        let total: u32 = t.rejected.values().sum();
        for (rule, n) in &t.rejected {
            out.push(format!("{:<28}{n:>6}", fit(rule, 27)));
        }
        out.push(format!("Total Rejections            {total:>9}"));
        out.push(format!("Unscheduled Positions       {:>9}", t.unscheduled));
        out.push(format!("Scheduled Not Dropping Rules{:>9}", t.clean));
        out.push(format!(
            "Songs Scheduled      Level 1 {:>4}   Level 2 {:>4}   Level 3 {:>4}   Total {:>5}",
            t.levels[0],
            t.levels[1],
            t.levels[2],
            t.levels.iter().sum::<u32>()
        ));
    }
    out
}

fn fit(s: &str, w: usize) -> String {
    s.chars().take(w).collect()
}

/// The clock analysis: counts of each kind of position, and each category's positions
/// by level.
pub struct ClockCounts {
    pub music: u32,
    pub events: u32,
    pub stopsets: u32,
    pub artist: u32,
    pub floating: u32,
    pub theme: u32,
    pub timing: u32,
    pub twofer: u32,
    /// Category → positions at levels 1–3, and with no level.
    pub cats: BTreeMap<char, [u32; 4]>,
}

impl ClockCounts {
    pub fn total(&self) -> u32 {
        self.music + self.events
    }
}

pub fn clock_counts(st: &StationState, c: &Clock) -> ClockCounts {
    let mut k = ClockCounts {
        music: 0,
        events: 0,
        stopsets: 0,
        artist: 0,
        floating: 0,
        theme: 0,
        timing: 0,
        twofer: 0,
        cats: BTreeMap::new(),
    };
    for p in &c.positions {
        match p {
            ClockPos::Breaknote(n) => {
                k.events += 1;
                if st.breaknotes.get(n).is_some_and(|b| b.stopset) {
                    k.stopsets += 1;
                }
            }
            p => {
                k.music += 1;
                match p {
                    ClockPos::Music { cat, level } => {
                        let row = k.cats.entry(cat.as_char()).or_default();
                        row[level.map(|l| (l.clamp(1, 3) - 1) as usize).unwrap_or(3)] += 1;
                    }
                    ClockPos::Artist => k.artist += 1,
                    ClockPos::Float => k.floating += 1,
                    ClockPos::Theme(_) => k.theme += 1,
                    ClockPos::Timing => k.timing += 1,
                    ClockPos::Twofer => k.twofer += 1,
                    _ => {}
                }
            }
        }
    }
    k
}

pub fn clock_report(st: &StationState, c: &Clock) -> Vec<String> {
    let k = clock_counts(st, c);
    let mut out = vec![
        format!("Clock {}: {}", c.code, c.name),
        String::new(),
        format!("Music     {:>4}      Artist    {:>4}", k.music, k.artist),
        format!("Events    {:>4}      Floating  {:>4}", k.events, k.floating),
        format!("Stopsets  {:>4}      Themes    {:>4}", k.stopsets, k.theme),
        format!("Total     {:>4}      Timing    {:>4}", k.total(), k.timing),
        format!("                    Twofers   {:>4}", k.twofer),
        String::new(),
        "Category                  Level 1  2  3  any".into(),
    ];
    for (cat, row) in &st.policy.categories {
        let n = k.cats.get(&cat.as_char()).copied().unwrap_or_default();
        let cell = |x: u32| {
            if x == 0 {
                "  ".to_string()
            } else {
                format!("{x:>2}")
            }
        };
        out.push(format!(
            "{} {:<22}      {} {} {} {}",
            cat,
            fit(&row.name, 22),
            cell(n[0]),
            cell(n[1]),
            cell(n[2]),
            cell(n[3])
        ));
    }
    out
}

/// One play of an artist: when, the turnover to the play before it in minutes, daypart and
/// region.
pub struct ArtistPlay {
    pub at: DateHour,
    /// Seconds into the day.
    pub secs: i64,
    pub turnover: Option<i64>,
    pub daypart: u8,
    pub region: u8,
}

/// The artist's latest five plays, newest first, from the log the station keeps.
pub fn artist_plays(st: &StationState, artist: &str) -> Vec<ArtistPlay> {
    let tl = Timeline::new(st);
    let mut plays: Vec<(i64, DateHour)> = Vec::new();
    for (at, h) in &st.log {
        for (i, e) in h.entries.iter().enumerate() {
            if let Some((id, _)) = e.song
                && st.library.get(&id).is_some_and(|s| s.has_artist(artist))
            {
                plays.push((tl.time((*at, i as u8)).0, *at));
            }
        }
    }
    plays.sort();
    let mut out: Vec<ArtistPlay> = Vec::new();
    let n = plays.len();
    for k in (n.saturating_sub(6)..n).rev() {
        let (t, at) = plays[k];
        let turnover = k.checked_sub(1).map(|j| (t - plays[j].0) / 60);
        out.push(ArtistPlay {
            at,
            secs: t - crate::rules::context::hour_start(DateHour::new(at.date, 0)),
            turnover,
            daypart: st.dayparts.get(at.date.weekday(), at.hour),
            region: st.dayparts.region(at.date.weekday(), at.hour),
        });
    }
    out.truncate(5);
    out
}

/// Minutes as `1Dy 2Hr 3Mn`.
pub fn dhm(m: i64) -> String {
    format!("{}Dy {:>2}Hr {:>2}Mn", m / 1440, m % 1440 / 60, m % 60)
}

pub fn artist_play_report(st: &StationState, artist: &str) -> Vec<String> {
    let plays = artist_plays(st, artist);
    let mut out = vec![
        format!("Play history: {artist}"),
        String::new(),
        "Plays ago  Date        Time   Turnover            Dpt  Reg".into(),
    ];
    for (i, p) in plays.iter().enumerate() {
        out.push(format!(
            "{:>9}  {}  {:02}:{:02}  {:<18}  {:>3}  {:>3}",
            i + 1,
            p.at.date,
            p.secs / 3600,
            p.secs % 3600 / 60,
            p.turnover.map(dhm).unwrap_or_default(),
            p.daypart,
            if p.region == crate::daypart::REGION_ALL {
                "*".to_string()
            } else {
                p.region.to_string()
            }
        ));
    }
    let turns: Vec<i64> = plays.iter().filter_map(|p| p.turnover).collect();
    if !turns.is_empty() {
        out.push(String::new());
        out.push(format!(
            "Average turnover: {}",
            dhm(turns.iter().sum::<i64>() / turns.len() as i64)
        ));
    }
    if plays.is_empty() {
        out.push("No plays in the log the station keeps.".into());
    }
    out
}
