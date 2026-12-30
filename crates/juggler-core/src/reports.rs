//! Text reports for the printed analyses (SPEC section 17). Each returns
//! lines for the report screen, which also files them as text.

use std::collections::{BTreeMap, BTreeSet};

use crate::analysis::{
    self, PlayRow, Range, Stat, TimedPlay, by_frequency, dhm, rot_string, sep_text,
};
use crate::browse::tempo_index;
use crate::ids::{CatCode, LevelKey, SongId};
use crate::library::Song;
use crate::station::StationState;
use crate::time::{Date, DateHour, Runtime};

fn cut(s: &str, w: usize) -> String {
    let t: String = s.chars().take(w).collect();
    format!("{t:<w$}")
}

fn header(st: &StationState, title: &str, range: Option<&Range>) -> Vec<String> {
    let mut v = vec![format!("{}  {title}", st.info.call_letters)];
    if let Some(r) = range {
        v.push(format!("From {}", r.text()));
    }
    v.push(String::new());
    v
}

fn clpack(s: &Song) -> String {
    format!(
        "{}{}{:>5}",
        s.category.as_char(),
        s.level,
        s.packet
            .map(|p| p.to_string())
            .unwrap_or_else(|| "0".into())
    )
}

fn grid_name(st: &StationState, s: &Song) -> String {
    s.daypart_grid
        .and_then(|g| st.daypart_grids.get(&g))
        .map(|g| g.name.clone())
        .unwrap_or_default()
}

/// A browse list as filed with F9.
pub fn browse_list(st: &StationState, name: &str, songs: &[SongId]) -> Vec<String> {
    let mut v = header(st, name, None);
    v.push(format!(
        "{:<8}|C|L|Pack|{:<22}|{:<30}|Dayparting",
        "ID", "Title", "Artist"
    ));
    for id in songs {
        match st.library.get(id) {
            Some(s) => v.push(format!(
                "{:<8}|{}|{}|{:>4}|{}|{}|{}",
                id.as_str(),
                s.category.as_char(),
                s.level,
                s.packet
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "0".into()),
                cut(&s.title, 22),
                cut(&s.artist1, 30),
                grid_name(st, s)
            )),
            None => v.push(format!("{:<8}|This song has been deleted", id.as_str())),
        }
    }
    v
}

/// Most frequently played, as printed.
pub fn most_played(
    st: &StationState,
    rows: &[analysis::Ranked],
    rank: analysis::Rank,
    range: &Range,
    top: Option<usize>,
) -> Vec<String> {
    let mut v = header(st, "Most frequently played", Some(range));
    let n = top.unwrap_or(rows.len()).min(rows.len());
    if rank == analysis::Rank::Ids {
        v.push(format!(
            "Rank Plays {:<8} CLPack  {:<20} Artist",
            "ID", "Title"
        ));
        for (i, r) in rows.iter().take(n).enumerate() {
            let s = r.id.and_then(|i| st.library.get(&i));
            v.push(format!(
                "{:>4} {:>5} {:<8} {:<7} {} {}",
                i + 1,
                r.plays,
                r.name,
                s.map(clpack).unwrap_or_default(),
                cut(s.map(|s| s.title.as_str()).unwrap_or(""), 20),
                s.map(|s| s.artist1.as_str()).unwrap_or("")
            ));
        }
    } else {
        v.push(format!("Rank Plays {:<40} Songs", "Name"));
        for (i, r) in rows.iter().take(n).enumerate() {
            v.push(format!(
                "{:>4} {:>5} {} {:>5}",
                i + 1,
                r.plays,
                cut(&r.name, 40),
                r.songs
            ));
        }
    }
    v
}

/// Rotation history, with or without hour rotation.
pub fn rotation_history(
    st: &StationState,
    cat: Option<CatCode>,
    hours: bool,
    range: &Range,
) -> Vec<String> {
    let title = match cat {
        Some(c) => format!("Category {c} rotation history"),
        None => "All categories rotation history".to_string(),
    };
    let mut v = header(st, &title, Some(range));
    v.push(format!(
        "{:<8}{:<21}{:<8}Trgt %Bk {:<18} D Rot    DP1 DP2 DP3 DP4 DP5 DP6 DP7 DP8 DP9 Total",
        "ID", "Title", "CLPack", "Daypart"
    ));
    if hours {
        v.push(format!(
            "{:<29}{}",
            "",
            (1..=9).map(|i| format!("H Rot {i}  ")).collect::<String>()
        ));
    }
    for r in analysis::rotation_history(st, cat, range) {
        let Some(s) = st.library.get(&r.id) else {
            continue;
        };
        let target = if s.packet.is_some() && s.packet_target > 1 {
            s.packet_target.to_string()
        } else {
            String::new()
        };
        let back = if s.percent_back < 100 {
            s.percent_back.to_string()
        } else {
            String::new()
        };
        v.push(format!(
            "{:<8}{} {:<8}{:>4} {:>3} {} {} {} {:>5}",
            r.id.as_str(),
            cut(&s.title, 20),
            clpack(s),
            target,
            back,
            cut(&grid_name(st, s), 18),
            rot_string(&r.dayparts),
            r.per_daypart
                .iter()
                .map(|n| format!("{n:>3}"))
                .collect::<Vec<_>>()
                .join(" "),
            r.total
        ));
        if hours {
            v.push(format!(
                "{:<29}{}",
                "",
                r.hours
                    .iter()
                    .map(|h| format!("{:<9}", rot_string(h)))
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
        }
    }
    v
}

/// A play's time, `9:12A`; past 59:59 into its hour, `9:59A>`.
pub fn play_time(p: &TimedPlay, with_date: bool) -> String {
    let (m, over) = if p.offset >= 3600 {
        (59, true)
    } else {
        (p.offset / 60, false)
    };
    let h12 = match p.at.hour % 12 {
        0 => 12,
        h => h,
    };
    let ampm = match p.at.hour {
        0 => 'M',
        12 => 'N',
        h if h < 12 => 'A',
        _ => 'P',
    };
    let mut s = format!("{h12}:{m:02}{ampm}");
    if with_date {
        s = format!("{} {s}", p.at.date);
    }
    if over {
        s.push('>');
    }
    s
}

fn play_lines(row: &PlayRow, with_date: bool, marks: Option<(usize, usize)>) -> Vec<String> {
    let cells: Vec<String> = row
        .plays
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let star = marks.is_some_and(|(a, b)| i == a || i == b);
            format!("{}{}", play_time(p, with_date), if star { "*" } else { "" })
        })
        .collect();
    let per = if with_date { 3 } else { 5 };
    cells
        .chunks(per)
        .map(|c| {
            c.iter()
                .map(|x| format!("{x:<if_w$}", if_w = if with_date { 18 } else { 8 }))
                .collect::<String>()
        })
        .collect()
}

/// Which artist/title analyses to print.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ArtistTitle {
    pub title_alpha: bool,
    pub title_freq: bool,
    pub artist_alpha: bool,
    pub artist_freq: bool,
    pub titles_by_artist: bool,
    pub separate_days: bool,
}

/// The artist/title analyses, for each day or the whole range.
pub fn artist_title(st: &StationState, opts: ArtistTitle, range: &Range) -> Vec<String> {
    let ranges: Vec<Range> = if opts.separate_days && range.from.date != range.to.date {
        let mut v = Vec::new();
        let mut d = range.from.date;
        while d <= range.to.date {
            let from = if d == range.from.date {
                range.from.hour
            } else {
                0
            };
            let to = if d == range.to.date {
                range.to.hour
            } else {
                23
            };
            let r = match range.span {
                analysis::Span::Wrap => Range {
                    from: DateHour::new(d, from),
                    to: DateHour::new(d, to),
                    span: analysis::Span::Wrap,
                },
                analysis::Span::Block => Range {
                    from: DateHour::new(d, range.from.hour),
                    to: DateHour::new(d, range.to.hour),
                    span: analysis::Span::Block,
                },
            };
            v.push(r);
            d = d.add_days(1);
        }
        v
    } else {
        vec![*range]
    };
    let mut out = Vec::new();
    for r in &ranges {
        let with_date = r.from.date != r.to.date;
        let rows_block = |title: &str, rows: &[PlayRow], ids: bool, out: &mut Vec<String>| {
            out.extend(header(st, title, Some(r)));
            out.push(format!(
                "{}{:<22} Freq DY:HR:MN Play history",
                if ids {
                    format!("{:<9}", "ID")
                } else {
                    String::new()
                },
                if ids { "Title" } else { "Artist" }
            ));
            for row in rows {
                let lines = play_lines(row, with_date, row.marks);
                let lead = format!(
                    "{}{} {:>4} {:>8} ",
                    if ids {
                        format!("{:<9}", row.id.map(|i| i.to_string()).unwrap_or_default())
                    } else {
                        String::new()
                    },
                    cut(&row.name, 22),
                    row.plays.len(),
                    row.min_sep.map(sep_text).unwrap_or_default()
                );
                let pad = " ".repeat(lead.chars().count());
                for (i, l) in lines.iter().enumerate() {
                    out.push(format!("{}{l}", if i == 0 { &lead } else { &pad }));
                }
            }
            out.push(String::new());
        };
        let titles = analysis::title_analysis(st, r);
        let artists = analysis::artist_analysis(st, r);
        if opts.title_alpha {
            rows_block("Titles scheduled", &titles, true, &mut out);
        }
        if opts.title_freq {
            let mut t = titles.clone();
            by_frequency(&mut t);
            rows_block("Titles by frequency", &t, true, &mut out);
        }
        if opts.artist_alpha {
            rows_block("Artists scheduled", &artists, false, &mut out);
        }
        if opts.artist_freq {
            let mut a = artists.clone();
            by_frequency(&mut a);
            rows_block("Artists by frequency", &a, false, &mut out);
        }
        if opts.titles_by_artist {
            out.extend(header(st, "Titles by artist", Some(r)));
            out.push(format!(
                "{:<24} Freq DY:HR:MN Play history  (* closest plays of the artist)",
                "Artist / title"
            ));
            for (a, ts) in analysis::titles_by_artist(st, r) {
                out.push(format!(
                    "{} {:>4} {:>8}",
                    cut(&a.name, 24),
                    "",
                    a.min_sep.map(sep_text).unwrap_or_default()
                ));
                let marked: BTreeSet<(DateHour, u32)> = a
                    .marks
                    .map(|(x, y)| {
                        [a.plays[x], a.plays[y]]
                            .iter()
                            .map(|p| (p.at, p.offset))
                            .collect()
                    })
                    .unwrap_or_default();
                for t in ts {
                    let cells: Vec<String> = t
                        .plays
                        .iter()
                        .map(|p| {
                            format!(
                                "{}{}",
                                play_time(p, with_date),
                                if marked.contains(&(p.at, p.offset)) {
                                    "*"
                                } else {
                                    ""
                                }
                            )
                        })
                        .collect();
                    out.push(format!(
                        "  {} {:>4} {:>8} {}",
                        cut(&t.name, 22),
                        t.plays.len(),
                        t.min_sep.map(sep_text).unwrap_or_default(),
                        cells.join("  ")
                    ));
                }
            }
            out.push(String::new());
        }
    }
    out
}

/// Which schedule composition reports to print.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Composition {
    pub combined: bool,
    pub per_code: Vec<CompItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CompItem {
    Mood,
    Energy,
    Type,
    Era,
    Pattern,
    Bpm,
    Content,
    Tempo,
    SoundCodes,
    ArtistGroups,
    Opener,
    Roles,
    Texture,
}

impl CompItem {
    pub const ALL: [CompItem; 13] = [
        CompItem::Mood,
        CompItem::Energy,
        CompItem::Type,
        CompItem::Era,
        CompItem::Pattern,
        CompItem::Bpm,
        CompItem::Content,
        CompItem::Tempo,
        CompItem::SoundCodes,
        CompItem::ArtistGroups,
        CompItem::Opener,
        CompItem::Roles,
        CompItem::Texture,
    ];
    pub fn label(self) -> &'static str {
        match self {
            CompItem::Mood => "Mood",
            CompItem::Energy => "Energy",
            CompItem::Type => "Type",
            CompItem::Era => "Era",
            CompItem::Pattern => "Pattern",
            CompItem::Bpm => "BPM",
            CompItem::Content => "Content",
            CompItem::Tempo => "Tempo",
            CompItem::SoundCodes => "Sound code",
            CompItem::ArtistGroups => "Artist group",
            CompItem::Opener => "Opener",
            CompItem::Roles => "Role",
            CompItem::Texture => "Texture",
        }
    }

    /// The song's codes for this item (several for code sets).
    fn codes(self, st: &StationState, s: &Song) -> Vec<String> {
        let one = |v: &Option<String>| v.clone().into_iter().collect::<Vec<_>>();
        match self {
            CompItem::Mood => s.mood.map(|n| n.to_string()).into_iter().collect(),
            CompItem::Energy => s.energy.map(|n| n.to_string()).into_iter().collect(),
            CompItem::Type => one(&s.kind),
            CompItem::Era => one(&s.era),
            CompItem::Pattern => one(&s.pattern),
            CompItem::Bpm => s
                .bpm
                .and_then(|b| {
                    analysis::bpm_ranges(st)
                        .into_iter()
                        .find(|(lo, hi)| b >= *lo && b <= *hi)
                        .map(|(lo, hi)| format!("{lo}-{hi}"))
                })
                .into_iter()
                .collect(),
            CompItem::Content => vec![if s.content { "Y" } else { "N" }.into()],
            CompItem::Tempo => one(&s.tempo),
            CompItem::SoundCodes => s.sound_codes.chars().map(String::from).collect(),
            CompItem::ArtistGroups => s.artist_groups.chars().map(String::from).collect(),
            CompItem::Opener => one(&s.opener),
            CompItem::Roles => s.roles.chars().map(String::from).collect(),
            CompItem::Texture => one(&s.texture),
        }
    }

    /// The number averaged for this item, if any.
    fn number(self, s: &Song) -> Option<f64> {
        let digit = |v: &Option<String>| v.as_deref().and_then(|t| t.parse::<f64>().ok());
        match self {
            CompItem::Mood => s.mood.map(f64::from),
            CompItem::Energy => s.energy.map(f64::from),
            CompItem::Type => digit(&s.kind),
            CompItem::Era => digit(&s.era),
            CompItem::Pattern => digit(&s.pattern),
            CompItem::Bpm => s.bpm.map(f64::from),
            CompItem::Content => Some(if s.content { 100.0 } else { 0.0 }),
            CompItem::Tempo => s.tempo.as_deref().and_then(tempo_index).map(|n| n as f64),
            _ => None,
        }
    }

    /// Codes down and hours across (code sets), or hours down (single codes).
    fn matrix(self) -> bool {
        matches!(
            self,
            CompItem::SoundCodes
                | CompItem::ArtistGroups
                | CompItem::Opener
                | CompItem::Roles
                | CompItem::Texture
        )
    }
}

fn avg(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

fn hour_label(h: u8) -> String {
    match h {
        0 => "12 M".into(),
        12 => "12 N".into(),
        h if h < 12 => format!("{h:>2} A"),
        h => format!("{:>2} P", h - 12),
    }
}

fn hour_total(st: &StationState, tl: &crate::rules::context::Timeline, at: DateHour) -> u32 {
    st.log
        .get(&at)
        .map(|h| {
            h.entries
                .iter()
                .map(|e| tl.entry_runtime(st, e.pos, e.song.map(|s| s.0)))
                .sum()
        })
        .unwrap_or(0)
}

/// Schedule composition reports for each date of the range.
pub fn composition(st: &StationState, opts: &Composition, range: &Range) -> Vec<String> {
    let tl = crate::rules::context::Timeline::new(st);
    let mut out = Vec::new();
    let mut d = range.from.date;
    while d <= range.to.date {
        let hours: Vec<DateHour> = (0..24)
            .map(|h| DateHour::new(d, h))
            .filter(|at| range.contains(*at) && st.log.contains_key(at))
            .collect();
        d = d.add_days(1);
        if hours.is_empty() {
            continue;
        }
        let date = hours[0].date;
        let songs: Vec<(DateHour, Vec<&Song>)> = hours
            .iter()
            .map(|at| (*at, analysis::hour_songs(st, *at)))
            .collect();
        if opts.combined {
            out.push(format!(
                "Hourly composition, combined, on {date}   {}",
                st.info.call_letters
            ));
            out.push(
                "        MOOD ENERGY TYPE  ERA PATTERN   BPM TEMPO CONTENT RUNTIME TOTAL TIME"
                    .into(),
            );
            let mut all: Vec<&Song> = Vec::new();
            let mut total_time = 0u32;
            let row = |label: String, ss: &[&Song], total: u32| -> String {
                let a = |i: CompItem| {
                    avg(&ss.iter().filter_map(|s| i.number(s)).collect::<Vec<_>>())
                        .map(|x| format!("{x:.1}"))
                        .unwrap_or_else(|| "-".into())
                };
                let tempos: Vec<&str> = ss.iter().filter_map(|s| s.tempo.as_deref()).collect();
                let rt = if ss.is_empty() {
                    "-".to_string()
                } else {
                    Runtime(ss.iter().map(|s| s.runtime.0).sum::<u32>() / ss.len() as u32)
                        .to_string()
                };
                format!(
                    "{label:<6} {:>5} {:>6} {:>4} {:>4} {:>7} {:>5} {:>5} {:>6}% {:>7} {:>10}",
                    a(CompItem::Mood),
                    a(CompItem::Energy),
                    a(CompItem::Type),
                    a(CompItem::Era),
                    a(CompItem::Pattern),
                    a(CompItem::Bpm),
                    analysis::tempo_average(&tempos).unwrap_or("-"),
                    a(CompItem::Content),
                    rt,
                    Runtime(total).to_string()
                )
            };
            for (at, ss) in &songs {
                let t = hour_total(st, &tl, *at);
                total_time += t;
                all.extend(ss.iter().copied());
                out.push(row(hour_label(at.hour), ss, t));
            }
            out.push(row(
                "Total".into(),
                &all,
                total_time / songs.len().max(1) as u32,
            ));
            out.push(String::new());
        }
        for item in &opts.per_code {
            out.push(format!(
                "Hourly composition for {} on {date}   {}",
                item.label(),
                st.info.call_letters
            ));
            let mut codes: BTreeSet<String> = BTreeSet::new();
            for (_, ss) in &songs {
                for s in ss {
                    codes.extend(item.codes(st, s));
                }
            }
            let codes: Vec<String> = codes.into_iter().collect();
            let count = |ss: &[&Song], c: &str| {
                ss.iter()
                    .filter(|s| item.codes(st, s).iter().any(|x| x == c))
                    .count()
            };
            let none = |ss: &[&Song]| ss.iter().filter(|s| item.codes(st, s).is_empty()).count();
            if item.matrix() {
                out.push(format!(
                    "{:<12}{} Total",
                    "Code",
                    songs
                        .iter()
                        .map(|(at, _)| format!("{:>4}", hour_label(at.hour).replace(' ', "")))
                        .collect::<String>()
                ));
                for c in codes.iter().map(String::as_str).chain(std::iter::once("")) {
                    let cells: Vec<usize> = songs
                        .iter()
                        .map(|(_, ss)| if c.is_empty() { none(ss) } else { count(ss, c) })
                        .collect();
                    out.push(format!(
                        "{:<12}{} {:>5}",
                        if c.is_empty() { "No code" } else { c },
                        cells.iter().map(|n| format!("{n:>4}")).collect::<String>(),
                        cells.iter().sum::<usize>()
                    ));
                }
                out.push(format!(
                    "{:<12}{}",
                    "Songs",
                    songs
                        .iter()
                        .map(|(_, ss)| format!("{:>4}", ss.len()))
                        .collect::<String>()
                ));
            } else {
                out.push(format!(
                    "Hour  {} None Songs Average",
                    codes.iter().map(|c| format!("{c:>5}")).collect::<String>()
                ));
                let mut all: Vec<&Song> = Vec::new();
                let line = |label: String, ss: &[&Song]| {
                    let average = if *item == CompItem::Tempo {
                        analysis::tempo_average(
                            &ss.iter()
                                .filter_map(|s| s.tempo.as_deref())
                                .collect::<Vec<_>>(),
                        )
                        .unwrap_or("-")
                        .to_string()
                    } else {
                        avg(&ss.iter().filter_map(|s| item.number(s)).collect::<Vec<_>>())
                            .map(|x| format!("{x:.1}"))
                            .unwrap_or_else(|| "-".into())
                    };
                    format!(
                        "{label:<5} {} {:>4} {:>5} {:>7}",
                        codes
                            .iter()
                            .map(|c| format!("{:>5}", count(ss, c)))
                            .collect::<String>(),
                        none(ss),
                        ss.len(),
                        average
                    )
                };
                for (at, ss) in &songs {
                    all.extend(ss.iter().copied());
                    out.push(line(hour_label(at.hour), ss));
                }
                out.push(line("Total".into(), &all));
            }
            out.push(String::new());
        }
    }
    out
}

/// Projected turnovers as text.
pub fn projected(st: &StationState, rows: &[analysis::Turnover], range: &Range) -> Vec<String> {
    let mut v = header(st, "Projected turnovers", Some(range));
    v.push("CT/LV   Songs In pkts Packets %Dayptd Effective Req/hr Req/day  Days Hrs Mins".into());
    for t in rows {
        v.push(turnover_line(t));
    }
    v
}

pub fn turnover_line(t: &analysis::Turnover) -> String {
    let (d, h, m) = t.turnover_minutes().map(dhm).unwrap_or((0, 0, 0));
    format!(
        "{}{}{}  {:>6} {:>8} {:>7} {:>7.1} {:>9.1} {:>6.1} {:>7.1} {:>5} {:>3} {:>4}",
        if t.recycled { 'R' } else { ' ' },
        t.key.cat.as_char(),
        t.key.level,
        t.songs,
        t.in_packets,
        t.packets,
        t.dayparted * 100.0,
        t.effective(),
        t.per_hour(),
        t.per_day(),
        d,
        h,
        m
    )
}

/// Characteristics shown in the category composition analysis.
const COMPOSITION_STATS: [Stat; 11] = [
    Stat::SoundCodes,
    Stat::Roles,
    Stat::Type,
    Stat::Era,
    Stat::Content,
    Stat::Opener,
    Stat::Energy,
    Stat::Mood,
    Stat::Bpm,
    Stat::TextureStart,
    Stat::Tempo,
];

/// Category play analysis: composition and/or supply and request.
pub fn category_play(
    st: &StationState,
    cat: Option<CatCode>,
    composition: bool,
    supply: bool,
    from: Date,
    to: Date,
) -> Vec<String> {
    let cats: Vec<CatCode> = match cat {
        Some(c) => vec![c],
        None => st.policy.categories.keys().copied().collect(),
    };
    let mut out = Vec::new();
    if supply {
        out.extend(header(st, "Category supply/request analysis", None));
        let mut d = from;
        while d <= to {
            for c in &cats {
                out.push(format!("Category {c} {} {d}", d.weekday().short()));
                out.push(format!(
                    "{:<26}{} Total",
                    "",
                    (0..24).map(|h| format!("{h:>4}")).collect::<String>()
                ));
                for l in 1..=crate::ids::LEVELS {
                    let key = LevelKey::new(*c, l);
                    if st.level_songs(key).next().is_none() {
                        continue;
                    }
                    let mut total = 0.0;
                    let mut req = String::new();
                    let mut sup = String::new();
                    for h in 0..24 {
                        let at = DateHour::new(d, h);
                        let recycled = st.recycle.on
                            && st.recycle.cats.contains(c)
                            && h >= st.recycle.into.0
                            && h <= st.recycle.into.1;
                        let n = analysis::hour_requests(st, at)
                            .get(&key)
                            .copied()
                            .unwrap_or(0.0);
                        total += n;
                        if recycled {
                            req.push_str("   R");
                        } else {
                            req.push_str(&format!("{:>4}", n.round() as u32));
                        }
                        sup.push_str(&format!("{:>4}", analysis::supply(st, key, at)));
                    }
                    out.push(format!(
                        "{:<26}{req} {:>5}",
                        format!("Clock requests level {l}"),
                        total.round() as u32
                    ));
                    out.push(format!("{:<26}{sup}", format!("Category supply level {l}")));
                }
            }
            d = d.add_days(1);
        }
        let range = Range::days(from, to);
        for t in analysis::projected(st, &range)
            .iter()
            .filter(|t| cats.contains(&t.key.cat) && t.requests > 0.0)
        {
            let (dd, hh, mm) = t.turnover_minutes().map(dhm).unwrap_or((0, 0, 0));
            out.push(String::new());
            out.push(format!(
                "Supply/request summary from {from} to {to} category {} level {}",
                t.key.cat, t.key.level
            ));
            out.push(format!("Number of songs ............ {:>8}", t.songs));
            out.push(format!("Songs in packets ........... {:>8}", t.in_packets));
            out.push(format!("Packets .................... {:>8}", t.packets));
            out.push(format!(
                "Percentage dayparted ....... {:>8.1}",
                t.dayparted * 100.0
            ));
            out.push(format!(
                "Effective songs ............ {:>8.1}",
                t.effective()
            ));
            out.push(format!(
                "Average requests per hour .. {:>8.1}",
                t.per_hour()
            ));
            out.push(format!("Average requests per day ... {:>8.1}", t.per_day()));
            out.push(format!(
                "Average turnover ........... {dd} days {hh} hours {mm} minutes"
            ));
        }
        out.push(String::new());
    }
    if composition {
        out.extend(header(st, "Category composition analysis", None));
        for c in &cats {
            let songs: Vec<&Song> = st.library.values().filter(|s| s.category == *c).collect();
            let per_level: [Vec<&Song>; 3] =
                [1, 2, 3].map(|l| songs.iter().copied().filter(|s| s.level == l).collect());
            for stat in COMPOSITION_STATS {
                out.push(format!("Category {c}: {}", stat.label()));
                out.push(format!(
                    "{:<20}{:>10}{:>10}{:>10}{:>12}",
                    "Code", "Level 1", "Level 2", "Level 3", "Category"
                ));
                let rows = analysis::library_stats(st, stat, &BTreeMap::new());
                for r in rows {
                    let pred = |s: &Song| {
                        if r.code.is_empty() {
                            !stat.coded(s)
                        } else {
                            stat.has(s, &r.code)
                        }
                    };
                    let cell = |v: &[&Song]| {
                        let n = v.iter().filter(|s| pred(s)).count();
                        let pct = if v.is_empty() { 0 } else { n * 100 / v.len() };
                        format!("{n:>5} {pct:>3}%")
                    };
                    let n_all = songs.iter().filter(|s| pred(s)).count();
                    if n_all == 0 {
                        continue;
                    }
                    out.push(format!(
                        "{:<20}{:>10}{:>10}{:>10}{:>12}",
                        if r.code.is_empty() {
                            "None"
                        } else {
                            r.code.as_str()
                        },
                        cell(&per_level[0]),
                        cell(&per_level[1]),
                        cell(&per_level[2]),
                        cell(&songs)
                    ));
                }
                out.push(String::new());
            }
            let avg_rt = |v: &[&Song]| {
                if v.is_empty() {
                    "-".to_string()
                } else {
                    Runtime(v.iter().map(|s| s.runtime.0).sum::<u32>() / v.len() as u32).to_string()
                }
            };
            out.push(format!("Category {c}: average runtime"));
            out.push(format!(
                "{:<20}{:>10}{:>10}{:>10}{:>12}",
                "",
                avg_rt(&per_level[0]),
                avg_rt(&per_level[1]),
                avg_rt(&per_level[2]),
                avg_rt(&songs)
            ));
            out.push(String::new());
        }
    }
    out
}

/// Note reports: 0 alphabetical, 1 by number, 2 songs for each note, 3 artists for
/// each note; `full` adds the dates, kill count and print status.
pub fn note_reports(st: &StationState, kinds: &[usize], full: bool) -> Vec<String> {
    use crate::notes::Note;
    let mut alpha: Vec<&Note> = st.notes.values().collect();
    alpha.sort_by(|a, b| {
        a.text
            .to_lowercase()
            .cmp(&b.text.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    let note_line = |n: &Note| {
        let mut l = format!("{:>5}  {}", n.id, n.text);
        if full {
            let d = |x: Option<Date>| x.map(|d| d.to_string()).unwrap_or_else(|| "-".into());
            l.push_str(&format!(
                "   start {}  kill {}  count {}  anniversary {}  {}",
                d(n.start),
                n.kill.map(|k| k.to_string()).unwrap_or_else(|| "-".into()),
                n.kill_count
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "-".into()),
                d(n.anniversary),
                n.status.code()
            ));
        }
        l
    };
    let mut out = Vec::new();
    for k in kinds {
        match k {
            0 | 1 => {
                out.extend(header(
                    st,
                    if *k == 0 {
                        "Notes sorted alphabetically"
                    } else {
                        "Notes sorted by number"
                    },
                    None,
                ));
                let list: Vec<&Note> = if *k == 0 {
                    alpha.clone()
                } else {
                    st.notes.values().collect()
                };
                out.extend(list.into_iter().map(note_line));
            }
            2 => {
                out.extend(header(st, "Songs for each note", None));
                out.push(format!(
                    "{:<8} {:<6} {:<30} {:<22} {:<3} {}",
                    "ID", "CLP", "Artist", "Title", "AG", "SC"
                ));
                for n in &alpha {
                    let songs: Vec<&Song> = st
                        .library
                        .values()
                        .filter(|s| s.notes.contains(&n.id))
                        .collect();
                    if songs.is_empty() {
                        continue;
                    }
                    out.push(note_line(n));
                    for s in songs {
                        out.push(format!(
                            "  {:<8} {:<6} {} {} {:<3} {}",
                            s.id.as_str(),
                            clpack(s),
                            cut(&s.artist1, 30),
                            cut(&s.title, 22),
                            s.artist_groups,
                            s.sound_codes
                        ));
                    }
                }
            }
            _ => {
                out.extend(header(st, "Artists for each note", None));
                for n in &alpha {
                    let artists: Vec<&String> = st
                        .artist_notes
                        .iter()
                        .filter(|(_, v)| v.contains(&n.id))
                        .map(|(a, _)| a)
                        .collect();
                    if artists.is_empty() {
                        continue;
                    }
                    out.push(note_line(n));
                    out.extend(artists.into_iter().map(|a| format!("        {a}")));
                }
            }
        }
        out.push(String::new());
    }
    out
}

/// Theme reports: 0 songs for each theme, 1 themes for each song, 2 the directory.
pub fn theme_reports(st: &StationState, kind: usize) -> Vec<String> {
    let mut themes: Vec<&crate::themes::Theme> = st.themes.values().collect();
    themes.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    let song_line = |s: &Song| {
        format!(
            "  {:<8} {:<6} {} {} {:<3} {}",
            s.id.as_str(),
            clpack(s),
            cut(&s.artist1, 30),
            cut(&s.title, 22),
            s.artist_groups,
            s.sound_codes
        )
    };
    let mut out = Vec::new();
    match kind {
        0 => {
            out.extend(header(st, "Songs for each theme", None));
            for t in themes {
                out.push(format!("{:>5} {}", t.id, t.name));
                for s in st.library.values().filter(|s| s.themes.contains(&t.id)) {
                    out.push(song_line(s));
                }
            }
        }
        1 => {
            out.extend(header(st, "Themes for each song", None));
            let mut songs: Vec<&Song> = st
                .library
                .values()
                .filter(|s| !s.themes.is_empty())
                .collect();
            songs.sort_by(|a, b| {
                a.title
                    .to_lowercase()
                    .cmp(&b.title.to_lowercase())
                    .then(a.id.cmp(&b.id))
            });
            for s in songs {
                out.push(song_line(s));
                let names: Vec<String> = s
                    .themes
                    .iter()
                    .map(|t| {
                        format!(
                            "{:>4} {}",
                            t,
                            st.themes.get(t).map(|x| x.name.as_str()).unwrap_or("?")
                        )
                    })
                    .collect();
                for chunk in names.chunks(3) {
                    out.push(format!(
                        "      {}",
                        chunk.iter().map(|n| format!("{n:<26}")).collect::<String>()
                    ));
                }
            }
        }
        _ => {
            out.extend(header(st, "Directory of themes", None));
            for t in themes {
                let n = st
                    .library
                    .values()
                    .filter(|s| s.themes.contains(&t.id))
                    .count();
                out.push(format!("{:>5}   {} {:>6}", t.id, cut(&t.name, 30), n));
            }
        }
    }
    out
}
