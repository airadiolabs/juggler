//! The analysis screens (SPEC section 17). The numbers come from
//! `juggler_core::analysis`; the printed analyses open in the report screen.

use std::collections::BTreeMap;

use juggler_core::analysis::{self, Range, Rank, Span, Stat, Turnover, dhm};
use juggler_core::histmap::{Display, Selection};
use juggler_core::reports::{self, ArtistTitle, CompItem, Composition};
use juggler_core::search::{artist_matches, glob, title_matches};
use juggler_core::{CatCode, Change, ChangeSet, Date, DateHour, LevelKey, SongId, StationState};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, JobId, JobUpdate, Nav, Rect, Screen};
use crate::screens::report::{FILE_AS, Report, file_job, file_prompt, filed};
use crate::screens::{centered, history};
use crate::widgets::{BODY, CURSOR, Field, Form, HEADER, Kind, ListState, dialog, fit};

// ------------------------------------------------------------------ ranges

/// The last scheduled date, or today.
fn last_scheduled(st: &StationState, today: Date) -> Date {
    st.log
        .iter()
        .rev()
        .find(|(_, h)| h.has_songs())
        .map(|(at, _)| at.date)
        .unwrap_or(today)
}

const TURNOVER_RANGE: &str = "turnover_range";

/// The projected turnovers range, kept as a station setting (default: a week from tomorrow).
pub fn turnover_range(st: &StationState, today: Date) -> Range {
    st.settings
        .get(TURNOVER_RANGE)
        .and_then(|v| parse_range(v))
        .unwrap_or(Range {
            from: DateHour::new(today.add_days(1), 0),
            to: DateHour::new(today.add_days(7), 23),
            span: Span::Wrap,
        })
}

fn parse_range(v: &str) -> Option<Range> {
    let mut p = v.split('|');
    let from = DateHour::parse(p.next()?, 0)?;
    let to = DateHour::parse(p.next()?, 23)?;
    let span = if p.next()? == "block" {
        Span::Block
    } else {
        Span::Wrap
    };
    Some(Range { from, to, span })
}

fn encode_range(r: &Range) -> String {
    format!(
        "{}:{:02}|{}:{:02}|{}",
        r.from.date,
        r.from.hour,
        r.to.date,
        r.to.hour,
        if r.span == Span::Block {
            "block"
        } else {
            "wrap"
        }
    )
}

/// Range fields: from date, from hour, to date, to hour, wrap/block.
fn range_fields(r: &Range) -> Vec<Field> {
    vec![
        Field::new("From date", Kind::Text(10), &r.from.date.to_string()),
        Field::new("From hour", Kind::Digits(2), &r.from.hour.to_string()),
        Field::new("To date", Kind::Text(10), &r.to.date.to_string()),
        Field::new("To hour", Kind::Digits(2), &r.to.hour.to_string()),
        Field::new(
            "Range",
            Kind::Toggle(vec!["wrap", "block"]),
            match r.span {
                Span::Wrap => "wrap",
                Span::Block => "block",
            },
        ),
    ]
}

fn read_range(form: &Form, at: usize) -> Result<Range, String> {
    let date = |i| Date::parse(&form.get(at + i)).ok_or("Dates are YYYY-MM-DD");
    let hour = |i| {
        form.get(at + i)
            .parse::<u8>()
            .ok()
            .filter(|h| *h < 24)
            .ok_or("Hours are 0–23")
    };
    let r = Range {
        from: DateHour::new(date(0)?, hour(1)?),
        to: DateHour::new(date(2)?, hour(3)?),
        span: if form.get(at + 4) == "block" {
            Span::Block
        } else {
            Span::Wrap
        },
    };
    if r.to < r.from {
        return Err("To comes before From".into());
    }
    Ok(r)
}

// ------------------------------------------------------------------ song selection

/// Selection fields: display, ID, artist, title, album, category, level, IDs.
fn selection_fields(display: bool) -> Vec<Field> {
    let mut v = Vec::new();
    if display {
        v.push(Field::new(
            "Display",
            Kind::Toggle(vec!["individual", "combined"]),
            "individual",
        ));
    }
    v.extend([
        Field::new("Song ID (* wildcard)", Kind::Upper(7), ""),
        Field::new("Artist", Kind::Text(40), ""),
        Field::new("Title", Kind::Text(48), ""),
        Field::new("Album", Kind::Text(37), ""),
        Field::new("Category (* all)", Kind::Upper(1), ""),
        Field::new("Level", Kind::Digits(1), ""),
        Field::new("IDs (a list)", Kind::Text(80), ""),
    ]);
    v
}

/// The songs the selection fields name; every filled field must match. Category order is
/// category, level, stack; otherwise ID order.
fn selected(st: &StationState, form: &Form, at: usize) -> Result<Vec<SongId>, String> {
    let f = |i: usize| form.get(at + i).trim().to_string();
    let (id, artist, title, album, cat, level, ids) = (f(0), f(1), f(2), f(3), f(4), f(5), f(6));
    let list: Option<Vec<SongId>> = if ids.is_empty() {
        None
    } else {
        Some(
            ids.split(|c: char| c == ',' || c.is_whitespace())
                .filter(|s| !s.is_empty())
                .map(SongId::new)
                .collect::<Result<_, _>>()?,
        )
    };
    let cat = match cat.as_str() {
        "" | "*" => None,
        c => Some(CatCode::parse(c)?),
    };
    let level: Option<u8> = level.parse().ok();
    if [&id, &artist, &title, &album, &ids]
        .iter()
        .all(|s| s.is_empty())
        && cat.is_none()
        && f(4) != "*"
    {
        return Err("Say which songs: fill a field, * in category for all".into());
    }
    let ok = |s: &juggler_core::library::Song| {
        (id.is_empty() || glob(&id, s.id.as_str()))
            && (artist.is_empty() || s.has_artist_matching(&artist))
            && (title.is_empty() || title_matches(&title, &s.title))
            && (album.is_empty() || s.album.as_deref().is_some_and(|a| title_matches(&album, a)))
            && cat.is_none_or(|c| s.category == c)
            && level.is_none_or(|l| s.level == l)
    };
    if let Some(list) = list {
        return Ok(list
            .into_iter()
            .filter(|i| st.library.get(i).is_some_and(ok))
            .collect());
    }
    let mut out: Vec<SongId> = Vec::new();
    if cat.is_some() || f(4) == "*" {
        for (key, stack) in &st.stacks {
            if cat.is_none_or(|c| key.cat == c) {
                out.extend(stack.iter().filter(|i| st.library.get(i).is_some_and(ok)));
            }
        }
    } else {
        out = st
            .library
            .values()
            .filter(|s| ok(s))
            .map(|s| s.id)
            .collect();
    }
    Ok(out)
}

trait ArtistMatch {
    fn has_artist_matching(&self, q: &str) -> bool;
}

impl ArtistMatch for juggler_core::library::Song {
    fn has_artist_matching(&self, q: &str) -> bool {
        artist_matches(q, &self.artist1)
            || self
                .artist2
                .as_deref()
                .is_some_and(|a| artist_matches(q, a))
    }
}

fn who(st: &StationState, ids: &[SongId]) -> String {
    match ids {
        [one] => st
            .library
            .get(one)
            .map(|s| format!("{} {} {} — {} ", s.id, s.key(), s.title, s.artist1))
            .unwrap_or_default(),
        many => format!("{} songs combined", many.len()),
    }
}

// ------------------------------------------------------------------ the forms

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kindof {
    Frequency,
    Dayparts,
    MostPlayed,
    Rotation,
    ArtistTitle,
    Composition,
    CategoryPlay,
    Freshen,
}

pub fn frequency(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(AnalysisForm::new(cx, Kindof::Frequency)))
}
pub fn dayparts(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(AnalysisForm::new(cx, Kindof::Dayparts)))
}
pub fn most_played(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(AnalysisForm::new(cx, Kindof::MostPlayed)))
}
pub fn rotation(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(AnalysisForm::new(cx, Kindof::Rotation)))
}
pub fn artist_title(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(AnalysisForm::new(cx, Kindof::ArtistTitle)))
}
pub fn composition(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(AnalysisForm::new(cx, Kindof::Composition)))
}
pub fn category_play(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(AnalysisForm::new(cx, Kindof::CategoryPlay)))
}

#[derive(Debug)]
pub struct AnalysisForm {
    kind: Kindof,
    form: Form,
    /// A saved browse list chosen with Alt-G, used instead of the selection fields.
    list: Option<(String, Vec<SongId>)>,
    /// Where the selection fields start, and the range fields.
    sel_at: Option<usize>,
    range_at: Option<usize>,
}

impl AnalysisForm {
    fn new(cx: &mut Ctx, kind: Kindof) -> AnalysisForm {
        let st = cx.st();
        let today = cx.env.today;
        let last = last_scheduled(st, today);
        let day = Range::days(last, last);
        let week = Range::days(last.add_days(-6), last);
        let mut fields = Vec::new();
        let (mut sel_at, mut range_at) = (None, None);
        match kind {
            Kindof::Frequency => {
                // The selection fields come after Display.
                sel_at = Some(1);
                fields.extend(selection_fields(true));
                fields.push(Field::new("From hour", Kind::Digits(2), "0"));
                fields.push(Field::new("To hour", Kind::Digits(2), "23"));
            }
            Kindof::Dayparts => {
                sel_at = Some(1);
                fields.extend(selection_fields(true));
                range_at = Some(fields.len());
                fields.extend(range_fields(&week));
            }
            Kindof::MostPlayed => {
                fields.push(Field::new(
                    "Rank of",
                    Kind::Toggle(vec!["ids", "artist 1", "artists", "albums", "titles"]),
                    "ids",
                ));
                fields.push(Field::new(
                    "Select",
                    Kind::Toggle(vec!["all", "specific"]),
                    "all",
                ));
                sel_at = Some(fields.len());
                fields.extend(selection_fields(false));
                range_at = Some(fields.len());
                fields.extend(range_fields(&week));
            }
            Kindof::Rotation => {
                fields.push(Field::new("Category (* all)", Kind::Upper(1), "*"));
                fields.push(Field::new(
                    "Analysis",
                    Kind::Toggle(vec!["daypart & hour rotation", "daypart rotation"]),
                    "daypart & hour rotation",
                ));
                range_at = Some(fields.len());
                fields.extend(range_fields(&week));
            }
            Kindof::ArtistTitle => {
                let yn = || Kind::Toggle(vec!["yes", "no"]);
                fields.push(Field::new("Title analysis", yn(), "yes"));
                fields.push(Field::new(
                    "  sorted",
                    Kind::Toggle(vec!["alphabetical", "frequency", "both"]),
                    "alphabetical",
                ));
                fields.push(Field::new("Artist analysis", yn(), "yes"));
                fields.push(Field::new(
                    "  sorted",
                    Kind::Toggle(vec!["alphabetical", "frequency", "both"]),
                    "alphabetical",
                ));
                fields.push(Field::new("Titles by artist", yn(), "no"));
                fields.push(Field::new(
                    "Days",
                    Kind::Toggle(vec!["separate", "combined"]),
                    "separate",
                ));
                range_at = Some(fields.len());
                fields.extend(range_fields(&day));
            }
            Kindof::Composition => {
                fields.push(Field::new(
                    "Combined report",
                    Kind::Toggle(vec!["yes", "no"]),
                    "yes",
                ));
                for item in CompItem::ALL {
                    fields.push(Field::new(
                        item.label(),
                        Kind::Toggle(vec!["no", "yes"]),
                        "no",
                    ));
                }
                range_at = Some(fields.len());
                fields.extend(range_fields(&day));
            }
            Kindof::CategoryPlay => {
                fields.push(Field::new("Category (* all)", Kind::Upper(1), "*"));
                fields.push(Field::new(
                    "Analysis",
                    Kind::Toggle(vec![
                        "composition & supply/request",
                        "composition",
                        "supply/request",
                    ]),
                    "composition & supply/request",
                ));
                fields.push(Field::new("From date", Kind::Text(10), &today.to_string()));
                fields.push(Field::new(
                    "To date",
                    Kind::Text(10),
                    &today.add_days(6).to_string(),
                ));
            }
            Kindof::Freshen => {
                range_at = Some(0);
                fields.extend(range_fields(&turnover_range(st, today)));
            }
        }
        // Saved window settings come back.
        let mut f = AnalysisForm {
            kind,
            form: Form::new(fields),
            list: None,
            sel_at,
            range_at,
        };
        if let Some(saved) = st.settings.get(&f.setting_key()) {
            // Range and selection fields are saved blank: they keep their fresh defaults.
            for (i, v) in saved.split('|').enumerate() {
                if i < f.form.fields.len() && !v.is_empty() {
                    f.form.set(i, v);
                }
            }
        }
        f
    }

    fn setting_key(&self) -> String {
        format!("window_{:?}", self.kind).to_lowercase()
    }

    fn run(&mut self, cx: &mut Ctx) -> Result<Nav, String> {
        let st = cx.st();
        let today = cx.env.today;
        let range = self
            .range_at
            .map(|at| read_range(&self.form, at))
            .transpose()?;
        let songs = || -> Result<Vec<SongId>, String> {
            match (&self.list, self.sel_at) {
                (Some((_, l)), _) => Ok(l.clone()),
                (None, Some(at)) => selected(st, &self.form, at),
                (None, None) => Ok(Vec::new()),
            }
        };
        let display_individual = self.form.get(0) == "individual";
        Ok(match self.kind {
            Kindof::Frequency => {
                let songs = songs()?;
                if songs.is_empty() {
                    return Err("No songs match".into());
                }
                let h = |i| {
                    self.form
                        .get(i)
                        .parse::<u8>()
                        .ok()
                        .filter(|h| *h < 24)
                        .ok_or("Hours are 0–23")
                };
                let n = self.form.fields.len();
                let hours = (h(n - 2)?, h(n - 1)?);
                let from = today.add_days(-juggler_core::report::days_setting(
                    st,
                    juggler_core::report::setting::DAYS_BACK,
                ));
                let to = today.add_days(juggler_core::report::days_setting(
                    st,
                    juggler_core::report::setting::DAYS_AHEAD,
                ));
                let groups = if display_individual {
                    songs.iter().map(|s| vec![*s]).collect()
                } else {
                    vec![songs]
                };
                let pages = groups
                    .into_iter()
                    .map(|g| (who(st, &g), analysis::frequency(st, &g, hours, from, to)))
                    .collect();
                Nav::Push(Box::new(Frequency {
                    pages,
                    page: 0,
                    scale: 0,
                    list: ListState::default(),
                    hours,
                    job: None,
                }))
            }
            Kindof::Dayparts => {
                let songs = songs()?;
                if songs.is_empty() {
                    return Err("No songs match".into());
                }
                let r = range.unwrap();
                let groups = if display_individual {
                    songs.iter().map(|s| vec![*s]).collect()
                } else {
                    vec![songs]
                };
                let pages: Vec<(String, Vec<String>)> = groups
                    .into_iter()
                    .map(|g| {
                        let dd = analysis::daypart_distribution(st, &g, &r);
                        (who(st, &g), daypart_lines(&dd, &r))
                    })
                    .collect();
                Nav::Push(Box::new(Paged::new("Daypart distribution", pages)))
            }
            Kindof::MostPlayed => {
                let rank = match self.form.get(0).as_str() {
                    "artist 1" => Rank::Artist1,
                    "artists" => Rank::Artists,
                    "albums" => Rank::Albums,
                    "titles" => Rank::Titles,
                    _ => Rank::Ids,
                };
                let songs = if self.form.get(1) == "all" && self.list.is_none() {
                    st.library.keys().copied().collect()
                } else {
                    songs()?
                };
                let r = range.unwrap();
                let rows = analysis::most_played(st, &songs, rank, &r);
                Nav::Push(Box::new(Ranking {
                    rows,
                    rank,
                    range: r,
                    list: ListState::default(),
                    job: None,
                }))
            }
            Kindof::Rotation => {
                let cat = match self.form.get(0).trim() {
                    "" | "*" => None,
                    c => Some(CatCode::parse(c)?),
                };
                let hours = self.form.get(1).starts_with("daypart &");
                let lines = reports::rotation_history(st, cat, hours, &range.unwrap());
                Nav::Push(Report::boxed("Rotation history", lines))
            }
            Kindof::ArtistTitle => {
                let on = |i| self.form.get(i) == "yes";
                let sort = |i: usize| self.form.get(i);
                let opts = ArtistTitle {
                    title_alpha: on(0) && sort(1) != "frequency",
                    title_freq: on(0) && sort(1) != "alphabetical",
                    artist_alpha: on(2) && sort(3) != "frequency",
                    artist_freq: on(2) && sort(3) != "alphabetical",
                    titles_by_artist: on(4),
                    separate_days: self.form.get(5) == "separate",
                };
                let lines = reports::artist_title(st, opts, &range.unwrap());
                Nav::Push(Report::boxed("Artist/title analyses", lines))
            }
            Kindof::Composition => {
                let opts = Composition {
                    combined: self.form.get(0) == "yes",
                    per_code: CompItem::ALL
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| self.form.get(1 + i) == "yes")
                        .map(|(_, c)| *c)
                        .collect(),
                };
                let lines = reports::composition(st, &opts, &range.unwrap());
                if lines.is_empty() {
                    return Err("Nothing scheduled in that range".into());
                }
                Nav::Push(Report::boxed("Schedule composition", lines))
            }
            Kindof::CategoryPlay => {
                let cat = match self.form.get(0).trim() {
                    "" | "*" => None,
                    c => Some(CatCode::parse(c)?),
                };
                let a = self.form.get(1);
                let (from, to) = (
                    Date::parse(&self.form.get(2)).ok_or("Dates are YYYY-MM-DD")?,
                    Date::parse(&self.form.get(3)).ok_or("Dates are YYYY-MM-DD")?,
                );
                if to < from || to.0 - from.0 > 44 {
                    return Err("To on or after From, at most 45 days".into());
                }
                let lines = reports::category_play(
                    st,
                    cat,
                    a.starts_with("composition"),
                    a.contains("supply"),
                    from,
                    to,
                );
                Nav::Push(Report::boxed("Category play analysis", lines))
            }
            Kindof::Freshen => {
                let r = range.unwrap();
                if r.to.date.0 - r.from.date.0 > 44 {
                    return Err("At most 45 days".into());
                }
                let v = encode_range(&r);
                if cx.st().settings.get(TURNOVER_RANGE) != Some(&v) {
                    cx.commit(ChangeSet::one(Change::PutSetting {
                        key: TURNOVER_RANGE.into(),
                        value: v.clone(),
                    }));
                }
                cx.say("Freshened");
                Nav::Answer(FRESHEN, Answer::Text(v))
            }
        })
    }
}

const FRESHEN: u32 = 800;

/// The daypart distribution, ruled: a row per weekday between rules,
/// a column per daypart with blanks for none, totals to the right and along the foot.
fn daypart_lines(dd: &[[u32; 9]; 7], r: &Range) -> Vec<String> {
    let blank = |n: u32| if n == 0 { String::new() } else { n.to_string() };
    const DAYS: [&str; 7] = [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];
    let rule = format!("   {}", "─".repeat(11 + 9 * 6));
    let mut v = vec![
        format!("From {}", r.text()),
        String::new(),
        format!("{:13}{}", "", "   DPT".repeat(9)),
        format!(
            "{:13}{}    Totals",
            "",
            (1..=9).map(|i| format!("{i:>6}")).collect::<String>()
        ),
        rule.clone(),
    ];
    let mut cols = [0u32; 9];
    for (d, row) in dd.iter().enumerate() {
        for (i, n) in row.iter().enumerate() {
            cols[i] += n;
        }
        v.push(format!(
            "   │{:>9}│{}{:>8}",
            DAYS[d],
            row.iter()
                .map(|n| format!("{:>5}│", blank(*n)))
                .collect::<String>(),
            row.iter().sum::<u32>()
        ));
        v.push(rule.clone());
    }
    v.push(format!(
        "{:>13}{}{:>9}",
        "Totals ",
        cols.iter().map(|n| format!("{n:>6}")).collect::<String>(),
        cols.iter().sum::<u32>()
    ));
    v
}

impl Screen for AnalysisForm {
    fn section(&self) -> Section {
        Section::Search
    }
    fn title(&self) -> String {
        match self.kind {
            Kindof::Frequency => "Frequency graph",
            Kindof::Dayparts => "Daypart distribution",
            Kindof::MostPlayed => "Most frequently played",
            Kindof::Rotation => "Rotation history",
            Kindof::ArtistTitle => "Artist/title analyses",
            Kindof::Composition => "Schedule composition",
            Kindof::CategoryPlay => "Category play analysis",
            Kindof::Freshen => "Freshen: for what date/hour range?",
        }
        .into()
    }
    fn status(&self, _: &StationState) -> String {
        match (&self.list, self.sel_at) {
            (Some((name, l)), _) => format!("Songs from the list \"{name}\" ({})", l.len()),
            (None, Some(_)) => "F2 runs   Alt-G takes a saved browse list".into(),
            _ => "F2 runs".into(),
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                // Remember the window's settings.
                if self.kind != Kindof::Freshen {
                    let v: Vec<String> = (0..self.form.fields.len())
                        .map(|i| {
                            if self.range_at.is_some_and(|r| i >= r && i < r + 5)
                                || self.sel_at.is_some_and(|s| i >= s && i < s + 7)
                            {
                                String::new()
                            } else {
                                self.form.get(i)
                            }
                        })
                        .collect();
                    let key = self.setting_key();
                    let value = v.join("|");
                    if cx.st().settings.get(&key) != Some(&value) {
                        cx.commit(ChangeSet::one(Change::PutSetting { key, value }));
                    }
                }
                match self.run(cx) {
                    Ok(nav) => nav,
                    Err(e) => {
                        cx.say(e);
                        Nav::Stay
                    }
                }
            }
            Some(Action::GetList) if self.sel_at.is_some() => crate::screens::browse::pick_list(cx),
            Some(Action::PickList) => Nav::Stay,
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let Some(l) = crate::screens::browse::picked_list(cx, id, a) {
            let name = cx
                .st()
                .browse_lists
                .iter()
                .find(|(_, v)| **v == l)
                .map(|(k, _)| k.clone())
                .unwrap_or_default();
            self.list = Some((name, l.songs));
        }
        Nav::Stay
    }
    fn modal(&self) -> bool {
        true
    }
    fn draw(&self, d: &mut Draw) {
        // A window over the menu asks what to analyse and for which dates
        //; one column when the fields fit, two when they do not.
        let a = d.area;
        let n = self.form.fields.len();
        let cols = n.div_ceil(a.h.saturating_sub(4).max(1));
        let rows = n.div_ceil(cols);
        // Wide enough for the longest field, as typed.
        let widest = self
            .form
            .fields
            .iter()
            .map(|f| match &f.kind {
                Kind::Text(m) | Kind::Upper(m) | Kind::Digits(m) | Kind::Secret(m) => *m,
                Kind::Toggle(o) => o.iter().map(|t| t.len()).max().unwrap_or(0),
                Kind::Fixed => f.value.len(),
            })
            .max()
            .unwrap_or(0);
        let w = if cols == 1 {
            (26 + widest + 6).clamp(40, a.w - 2)
        } else {
            a.w - 2
        };
        let r = centered(a, w, rows + 4);
        let top = dialog(&mut d.cv, r, Some(&self.title()));
        self.form
            .draw_columns(&mut d.cv, r.x + 2, top + 1, 26, rows, (r.w - 4) / cols);
    }
}

// ------------------------------------------------------------------ paged text

/// Text pages stepped with F3/F4: one per song when individual.
#[derive(Debug)]
pub struct Paged {
    title: String,
    pages: Vec<(String, Vec<String>)>,
    page: usize,
    list: ListState,
    job: Option<JobId>,
}

impl Paged {
    fn new(title: &str, pages: Vec<(String, Vec<String>)>) -> Paged {
        Paged {
            title: title.into(),
            pages,
            page: 0,
            list: ListState::default(),
            job: None,
        }
    }
}

impl Screen for Paged {
    fn section(&self) -> Section {
        Section::FrequencyGraph
    }
    fn title(&self) -> String {
        self.title.clone()
    }
    fn status(&self, _: &StationState) -> String {
        if self.pages.len() > 1 {
            format!(
                "{} of {}   F3 / F4 step through the songs",
                self.page + 1,
                self.pages.len()
            )
        } else {
            "F9 files it".into()
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let Some(a) = a else { return Nav::Stay };
        match a {
            Action::Back => Nav::Pop,
            Action::PrevItem => {
                self.page = self.page.saturating_sub(1);
                Nav::Stay
            }
            Action::NextItem => {
                self.page = (self.page + 1).min(self.pages.len().saturating_sub(1));
                Nav::Stay
            }
            Action::Export => file_prompt(&self.title, cx.env.today),
            a => {
                let n = self.pages.get(self.page).map_or(0, |p| p.1.len());
                self.list.act(a, n);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let (FILE_AS, Answer::Text(path)) = (id, a) {
            let lines = self
                .pages
                .iter()
                .flat_map(|(w, l)| std::iter::once(w.clone()).chain(l.iter().cloned()))
                .collect();
            self.job = Some(file_job(cx, path, lines));
        }
        Nav::Stay
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        filed(cx, &mut self.job, id, u);
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let a = d.area;
        d.cv.fill(a.x, a.y, a.w, a.h, BODY);
        let Some((who, lines)) = self.pages.get(self.page) else {
            return;
        };
        d.cv.text(a.x, a.y, &fit(who, a.w), HEADER);
        for (line, i) in self.list.visible(lines.len(), a.h - 1).enumerate() {
            d.cv.text_max(a.x, a.y + 1 + line, &fit(&lines[i], a.w), BODY, a.w);
        }
    }
}

// ------------------------------------------------------------------ frequency graph

#[derive(Debug)]
pub struct Frequency {
    pages: Vec<(String, Vec<(Date, u32)>)>,
    page: usize,
    scale: usize,
    list: ListState,
    hours: (u8, u8),
    job: Option<JobId>,
}

impl Frequency {
    fn lines(&self) -> Vec<String> {
        let scale = analysis::SCALES[self.scale];
        self.pages
            .get(self.page)
            .map(|(_, rows)| {
                rows.iter()
                    .rev()
                    .map(|(d, n)| {
                        format!(
                            "{} {}  {:<61} {:>4}",
                            &d.weekday().short()[..2],
                            d,
                            analysis::bar(*n, scale),
                            n
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl Screen for Frequency {
    fn section(&self) -> Section {
        Section::FrequencyGraph
    }
    fn title(&self) -> String {
        "Frequency graph".into()
    }
    fn status(&self, _: &StationState) -> String {
        format!(
            "Scale {} plays   F5 / F6 scale{}",
            analysis::SCALES[self.scale],
            if self.pages.len() > 1 {
                format!(
                    "   {} of {}: F3 / F4 step through the songs",
                    self.page + 1,
                    self.pages.len()
                )
            } else {
                String::new()
            }
        )
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let Some(a) = a else { return Nav::Stay };
        match a {
            Action::Back => return Nav::Pop,
            Action::PrevItem => self.page = self.page.saturating_sub(1),
            Action::NextItem => self.page = (self.page + 1).min(self.pages.len().saturating_sub(1)),
            Action::ScaleDown => self.scale = self.scale.saturating_sub(1),
            Action::ScaleUp => self.scale = (self.scale + 1).min(analysis::SCALES.len() - 1),
            Action::Export => return file_prompt("frequency graph", cx.env.today),
            a => {
                let n = self.pages.get(self.page).map_or(0, |p| p.1.len());
                self.list.act(a, n);
            }
        }
        Nav::Stay
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let (FILE_AS, Answer::Text(path)) = (id, a) {
            let mut lines = vec![self.pages[self.page].0.clone()];
            lines.extend(self.lines());
            self.job = Some(file_job(cx, path, lines));
        }
        Nav::Stay
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        filed(cx, &mut self.job, id, u);
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        // The song and which of the songs it is, then a
        // ruler of plays over the bars, the date and day before each bar and its count after.
        let a = d.area;
        let scale = analysis::SCALES[self.scale];
        let per = (scale / 60).max(1);
        let who = self
            .pages
            .get(self.page)
            .map(|p| p.0.as_str())
            .unwrap_or("");
        d.cv.text_max(
            a.x + 1,
            a.y,
            &format!("{who}   hours {}–{}", self.hours.0, self.hours.1),
            crate::widgets::LABEL,
            a.w - 2,
        );
        if self.pages.len() > 1 {
            let n = format!("{} of {}", self.page + 1, self.pages.len());
            d.cv.text(a.x + a.w - n.len() - 2, a.y + 1, &n, BODY);
        }
        let bx = a.x + 15;
        let ticks = 60.min(a.w.saturating_sub(15 + 3));
        let cx = a.x + a.w - 3;
        d.cv.text(cx + 2, a.y + 2, "#", crate::widgets::LABEL);
        d.cv.text(a.x, a.y + 3, "Date       Day", crate::widgets::LABEL);
        for t in (10..=ticks).step_by(10) {
            d.cv.put(bx + t - 1, a.y + 3, '|', crate::widgets::LABEL);
            let plays = (t as u32 * per).to_string();
            d.cv.text(bx + t - plays.len(), a.y + 2, &plays, crate::widgets::LABEL);
        }
        let rows = self
            .pages
            .get(self.page)
            .map(|(_, rows)| rows.as_slice())
            .unwrap_or(&[]);
        let n = rows.len();
        for (line, i) in self.list.visible(n, a.h.saturating_sub(4)).enumerate() {
            let (date, plays) = rows[n - 1 - i];
            let y = a.y + 4 + line;
            let style = if i == self.list.cursor { CURSOR } else { BODY };
            d.cv.text(a.x, y, &format!("{date} {}", date.weekday().label()), style);
            let mut bar: Vec<char> = analysis::bar(plays, scale).chars().collect();
            if bar.len() > ticks {
                bar.truncate(ticks);
                bar[ticks - 1] = '*';
            }
            for (k, c) in bar.iter().enumerate() {
                d.cv.put(bx + k, y, *c, crate::widgets::BRIGHT);
            }
            d.cv.text(cx, y, &format!("{plays:>3}"), BODY);
        }
    }
}

// ------------------------------------------------------------------ most frequently played

#[derive(Debug)]
pub struct Ranking {
    rows: Vec<analysis::Ranked>,
    rank: Rank,
    range: Range,
    list: ListState,
    job: Option<JobId>,
}

impl Screen for Ranking {
    fn section(&self) -> Section {
        Section::Ranking
    }
    fn title(&self) -> String {
        "Most frequently played".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Enter: history map   F9 files it".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let Some(a) = a else { return Nav::Stay };
        match a {
            Action::Back => Nav::Pop,
            Action::Open if !self.rows.is_empty() => {
                let r = &self.rows[self.list.cursor];
                let sel = match (self.rank, r.id) {
                    (Rank::Ids, Some(id)) => Selection::Song(id),
                    (Rank::Artist1 | Rank::Artists, _) => Selection::Artist(r.name.clone()),
                    (Rank::Titles, _) => Selection::Title(r.name.clone()),
                    _ => Selection::Ids(
                        cx.st()
                            .library
                            .values()
                            .filter(|s| s.album.as_deref() == Some(r.name.as_str()))
                            .map(|s| s.id)
                            .collect(),
                    ),
                };
                Nav::Push(history::for_selection(cx, &sel, Display::Combined))
            }
            Action::Export => file_prompt("most frequently played", cx.env.today),
            a => {
                self.list.act(a, self.rows.len());
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let (FILE_AS, Answer::Text(path)) = (id, a) {
            let lines = reports::most_played(cx.st(), &self.rows, self.rank, &self.range, None);
            self.job = Some(file_job(cx, path, lines));
        }
        Nav::Stay
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        filed(cx, &mut self.job, id, u);
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        // The range on top, then ruled columns.
        let st = d.st;
        let a = d.area;
        let ids = self.rank == Rank::Ids;
        d.cv.text_max(
            a.x + 1,
            a.y,
            &format!("From {}", self.range.text()),
            crate::widgets::LABEL,
            a.w - 2,
        );
        let header = if ids {
            format!(
                " Rank  Plays  {:<8}{:<8}{:<21}{}",
                "ID", "CLPack", "Title", "Artists"
            )
        } else {
            format!(
                " Rank  Plays  {:<42}# of songs",
                match self.rank {
                    Rank::Albums => "Albums",
                    Rank::Titles => "Titles",
                    _ => "Artists",
                }
            )
        };
        d.cv.text_max(a.x, a.y + 1, &header, crate::widgets::LABEL, a.w);
        let n = self.rows.len();
        for (line, i) in self.list.visible(n, a.h.saturating_sub(2)).enumerate() {
            let r = &self.rows[i];
            let text = if ids {
                let s = r.id.and_then(|x| st.library.get(&x));
                format!(
                    " {:>4} │{:>5} │{:<7}│{:<7}│{}│{}",
                    i + 1,
                    r.plays,
                    r.name,
                    s.map(|s| format!(
                        "{}{}{:>4}",
                        s.category.as_char(),
                        s.level,
                        s.packet.unwrap_or(0)
                    ))
                    .unwrap_or_default(),
                    fit(s.map(|s| s.title.as_str()).unwrap_or(""), 20),
                    s.map(|s| match &s.artist2 {
                        Some(b) => format!("{}/{b}", s.artist1),
                        None => s.artist1.clone(),
                    })
                    .unwrap_or_default()
                )
            } else {
                format!(
                    " {:>4} │{:>5} │{}│{:>5}",
                    i + 1,
                    r.plays,
                    fit(&r.name, 41),
                    r.songs
                )
            };
            let style = if i == self.list.cursor { CURSOR } else { BODY };
            d.cv.text_max(a.x, a.y + 2 + line, &text, style, a.w);
        }
    }
}

// ------------------------------------------------------------------ projected turnovers

pub fn turnovers(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(Turnovers::new(cx)))
}

#[derive(Debug)]
pub struct Turnovers {
    range: Range,
    rows: Vec<Turnover>,
    list: ListState,
    job: Option<JobId>,
}

impl Turnovers {
    fn new(cx: &mut Ctx) -> Turnovers {
        let range = turnover_range(cx.st(), cx.env.today);
        Turnovers {
            rows: analysis::projected(cx.st(), &range),
            range,
            list: ListState::default(),
            job: None,
        }
    }
}

impl Screen for Turnovers {
    fn section(&self) -> Section {
        Section::Turnovers
    }
    fn title(&self) -> String {
        "Projected turnovers".into()
    }
    fn status(&self, _: &StationState) -> String {
        "F7 freshen  Enter calculator  F5 new  F9 file".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let Some(a) = a else { return Nav::Stay };
        match a {
            Action::Back => Nav::Pop,
            Action::Freshen => Nav::Push(Box::new(AnalysisForm::new(cx, Kindof::Freshen))),
            Action::Open if !self.rows.is_empty() => {
                Nav::Push(Box::new(Calculator::new(Some(self.rows[self.list.cursor]))))
            }
            Action::Hypothetical => Nav::Push(Box::new(Calculator::new(None))),
            Action::Export => file_prompt("projected turnovers", cx.env.today),
            a => {
                self.list.act(a, self.rows.len());
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        match (id, a) {
            (FRESHEN, Answer::Text(v)) => {
                if let Some(r) = parse_range(&v) {
                    self.range = r;
                    self.rows = analysis::projected(cx.st(), &r);
                }
            }
            (FILE_AS, Answer::Text(path)) => {
                let lines = reports::projected(cx.st(), &self.rows, &self.range);
                self.job = Some(file_job(cx, path, lines));
            }
            _ => {}
        }
        Nav::Stay
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        filed(cx, &mut self.job, id, u);
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        // The range on top, then ruled columns under two
        // heading lines built from the rows' own widths.
        #[allow(clippy::too_many_arguments)]
        fn cols(
            a: &str,
            b: &str,
            c: &str,
            d: &str,
            e: &str,
            f: &str,
            g: &str,
            h: &str,
            i: &str,
            j: &str,
            k: &str,
        ) -> String {
            format!("{a:<5}|{b:>5}|{c:>8}|{d:>8}|{e:>6}|{f:>9}|{g:>5}|{h:>5}|{i:>4}|{j:>5}|{k:>5}|")
        }
        let a = d.area;
        let range = format!("From {}", self.range.text());
        d.cv.text(
            a.x + (a.w.saturating_sub(range.len())) / 2,
            a.y,
            &range,
            crate::widgets::LABEL,
        );
        let top = cols(
            "",
            "# of",
            "Songs in",
            "# of",
            "% Day-",
            "Effective",
            "Req.",
            "Req.",
            "Turn",
            "over",
            "",
        );
        d.cv.text(a.x, a.y + 2, &top, crate::widgets::LABEL);
        let head = cols(
            "CT/LV", "Songs", "packets", "packets", "parted", "# songs", "/hour", "/day", "Days",
            "Hours", "Mins",
        );
        d.cv.text(a.x, a.y + 3, &head, crate::widgets::LABEL);
        // The rows, with the cursor's highlighted; the headings say what each column is, so no
        // counter covers them.
        let n = self.rows.len();
        for (line, i) in self.list.visible(n, a.h - 4).enumerate() {
            let t = &self.rows[i];
            let mins = t.turnover_minutes().unwrap_or(0);
            let key = format!(
                "{}{} {}",
                if t.recycled { 'R' } else { ' ' },
                t.key.cat.as_char(),
                t.key.level
            );
            let row = cols(
                &key,
                &t.songs.to_string(),
                &t.in_packets.to_string(),
                &t.packets.to_string(),
                &format!("{:.1}", t.dayparted * 100.0),
                &format!("{:.1}", t.effective()),
                &format!("{:.1}", t.per_hour()),
                &format!("{:.0}", t.per_day()),
                &(mins / 1440).to_string(),
                &(mins % 1440 / 60).to_string(),
                &(mins % 60).to_string(),
            );
            let style = if i == self.list.cursor {
                crate::widgets::CURSOR
            } else {
                BODY
            };
            d.cv.text(a.x, a.y + 4 + line, &row, style);
        }
    }
}

/// The rotation calculator: what-if fields, F2 recalculates. Nothing is saved.
#[derive(Debug)]
pub struct Calculator {
    form: Form,
    base: Turnover,
}

impl Calculator {
    fn new(t: Option<Turnover>) -> Calculator {
        let blank = Turnover {
            key: LevelKey::new(CatCode::new('A').unwrap(), 1),
            recycled: false,
            songs: 0,
            in_packets: 0,
            packets: 0,
            dayparted: 0.0,
            requests: 0.0,
            hours: 1,
        };
        let base = t.unwrap_or(blank);
        let v = |x: String| if t.is_some() { x } else { String::new() };
        let mut c = Calculator {
            form: Form::new(vec![
                Field::new("Category/level", Kind::Fixed, &v(base.key.to_string())),
                Field::new(
                    "Recycled (R)",
                    Kind::Upper(1),
                    if base.recycled { "R" } else { "" },
                ),
                Field::new("Songs", Kind::Digits(5), &v(base.songs.to_string())),
                Field::new(
                    "Songs in packets",
                    Kind::Digits(5),
                    &v(base.in_packets.to_string()),
                ),
                Field::new("Packets", Kind::Digits(5), &v(base.packets.to_string())),
                Field::new(
                    "% dayparted",
                    Kind::Text(6),
                    &v(format!("{:.1}", base.dayparted * 100.0)),
                ),
                Field::new(
                    "Requests per hour",
                    Kind::Text(6),
                    &v(format!("{:.2}", base.per_hour())),
                ),
                Field::new("Effective songs", Kind::Fixed, ""),
                Field::new("Average turnover", Kind::Fixed, ""),
            ]),
            base,
        };
        c.recalc();
        c
    }

    fn recalc(&mut self) -> Option<String> {
        let num = |i: usize| self.form.get(i).trim().parse::<f64>().ok();
        let songs = num(2).unwrap_or(0.0) as u32;
        let in_packets = (num(3).unwrap_or(0.0) as u32).min(songs);
        let t = Turnover {
            songs,
            in_packets,
            packets: num(4).unwrap_or(0.0) as u32,
            dayparted: (num(5).unwrap_or(0.0) / 100.0).clamp(0.0, 1.0),
            requests: num(6).unwrap_or(0.0),
            hours: 1,
            recycled: self.form.get(1) == "R",
            ..self.base
        };
        self.form.set(7, &format!("{:.1}", t.effective()));
        let text = match t.turnover_minutes() {
            Some(m) => {
                let (d, h, mm) = dhm(m);
                format!("{d} days {h} hours {mm} minutes")
            }
            None => "no requests".into(),
        };
        self.form.set(8, &text);
        Some(text)
    }
}

impl Screen for Calculator {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Rotation calculator".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Change the figures, F2 recalculates; nothing is saved".into()
    }
    fn key(&mut self, _: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                self.recalc();
                Nav::Stay
            }
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 70, 13);
        dialog(&mut d.cv, r, Some("Rotation calculator"));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 24);
    }
}

// ------------------------------------------------------------------ category exposure

pub fn exposure(cx: &mut Ctx) -> Nav {
    let st = cx.st();
    let range = turnover_range(st, cx.env.today);
    let ex = analysis::exposure(st, &range);
    let mut lines = vec![
        format!("From {} (the projected turnovers range)", range.text()),
        String::new(),
        format!(
            "{:<5}{:<24}{:>9}{:>9}{:>9}{:>9}",
            "CAT", "Name", "Level 1", "Level 2", "Level 3", "Total"
        ),
    ];
    for (code, c) in &st.policy.categories {
        let lv: Vec<f64> = (1..=3)
            .map(|l| ex.get(&LevelKey::new(*code, l)).copied().unwrap_or(0.0) * 100.0)
            .collect();
        lines.push(format!(
            "{:<5}{}{:>8.2}%{:>8.2}%{:>8.2}%{:>8.2}%",
            code.as_char(),
            fit(&c.name, 24),
            lv[0],
            lv[1],
            lv[2],
            lv.iter().sum::<f64>()
        ));
    }
    Nav::Push(Report::boxed("Category exposure", lines))
}

// ------------------------------------------------------------------ library statistics

/// One page of library statistics: the codes of one characteristic, or of a few shown together
/// (tempo with its start and end, texture's start and end), or the runtime averages.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Page {
    Stats(&'static str, &'static [Stat]),
    Runtime,
}

/// The pages in the order of the Library statistics menus; F3 and F4 step through
/// them.
const PAGES: [Page; 14] = [
    Page::Stats("Energy", &[Stat::Energy]),
    Page::Stats("Mood", &[Stat::Mood]),
    Page::Stats("Tempo", &[Stat::Tempo, Stat::TempoStart, Stat::TempoEnd]),
    Page::Stats("Texture", &[Stat::TextureStart, Stat::TextureEnd]),
    Page::Stats("BPM", &[Stat::Bpm]),
    Page::Stats("Artist group", &[Stat::ArtistGroups]),
    Page::Stats("Sound code", &[Stat::SoundCodes]),
    Page::Stats("Role", &[Stat::Roles]),
    Page::Stats("Type", &[Stat::Type]),
    Page::Stats("Era", &[Stat::Era]),
    Page::Stats("Content", &[Stat::Content]),
    Page::Stats("Opener", &[Stat::Opener]),
    Page::Runtime,
    Page::Stats("Media", &[Stat::Media]),
];

/// Where a characteristic's code names are kept: `{word}_name_{code}` (Q-158).
fn name_word(stat: Stat) -> Option<&'static str> {
    Some(match stat {
        Stat::Energy => "energy",
        Stat::Mood => "mood",
        Stat::TextureStart | Stat::TextureEnd => "texture",
        Stat::Type => "type",
        Stat::Era => "era",
        Stat::ArtistGroups => "artist_group",
        Stat::SoundCodes => "sound",
        Stat::Roles => "role",
        _ => return None,
    })
}

/// The mark before a group's codes when a page shows more than one characteristic.
fn part_mark(stat: Stat) -> &'static str {
    match stat {
        Stat::TempoStart | Stat::TextureStart => "Start:",
        Stat::TempoEnd | Stat::TextureEnd => "End:",
        _ => "",
    }
}

/// Open library statistics on one characteristic (a menu option, or a rule screen's F6).
pub fn stats_for(cx: &mut Ctx, stat: Stat) -> Nav {
    let i = PAGES
        .iter()
        .position(|p| matches!(p, Page::Stats(_, s) if s.contains(&stat)))
        .unwrap_or(0);
    Nav::Push(Box::new(LibraryStats::new(cx, i)))
}

/// Average runtimes by category and level.
pub fn runtime_stats(cx: &mut Ctx) -> Nav {
    let i = PAGES.iter().position(|p| *p == Page::Runtime).unwrap_or(0);
    Nav::Push(Box::new(LibraryStats::new(cx, i)))
}

/// Freshen computations: the date range the weighted figures and the turnovers use.
pub fn freshen(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(AnalysisForm::new(cx, Kindof::Freshen)))
}

/// Artist distribution: a window of the library's artists; Enter shows the one under
/// the cursor across the categories and levels.
pub fn artist_distribution(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(ArtistWindow {
        artists: artists(cx.st()),
        list: ListState::default(),
    }))
}

fn artists(st: &StationState) -> Vec<String> {
    let mut v: Vec<String> = st
        .library
        .values()
        .flat_map(|s| std::iter::once(s.artist1.clone()).chain(s.artist2.clone()))
        .collect();
    v.sort_by_key(|a| a.to_lowercase());
    v.dedup();
    v
}

#[derive(Debug)]
pub struct ArtistWindow {
    artists: Vec<String>,
    list: ListState,
}

impl Screen for ArtistWindow {
    fn section(&self) -> Section {
        Section::LibraryStats
    }
    fn title(&self) -> String {
        "Artist distribution".into()
    }
    fn modal(&self) -> bool {
        true
    }
    fn status(&self, _: &StationState) -> String {
        "Enter shows the artist's songs across the categories and levels".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let Some(a) = a else { return Nav::Stay };
        match a {
            Action::Back => Nav::Pop,
            Action::Open => match self.artists.get(self.list.cursor) {
                Some(name) => {
                    let st = cx.snapshot();
                    Nav::Push(CatLevelDist::boxed(&st, "Artist", name, &|s| {
                        s.has_artist(name)
                    }))
                }
                None => Nav::Stay,
            },
            a => {
                self.list.act(a, self.artists.len());
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(
            d.area,
            40,
            d.area.h.saturating_sub(2).min(self.artists.len() + 4),
        );
        dialog(&mut d.cv, r, Some("Artists"));
        let rows = r.h.saturating_sub(2);
        for (line, i) in self.list.visible(self.artists.len(), rows).enumerate() {
            let style = if i == self.list.cursor { CURSOR } else { BODY };
            d.cv.text(
                r.x + 2,
                r.y + 1 + line,
                &fit(&self.artists[i], r.w - 4),
                style,
            );
        }
    }
}

#[derive(Debug)]
pub struct LibraryStats {
    page: usize,
    exposure: BTreeMap<LevelKey, f64>,
    /// Each row's characteristic and code; empty on the runtime page.
    rows: Vec<(Stat, analysis::CodeStat)>,
    list: ListState,
    job: Option<JobId>,
}

impl LibraryStats {
    fn new(cx: &mut Ctx, page: usize) -> LibraryStats {
        let range = turnover_range(cx.st(), cx.env.today);
        let mut s = LibraryStats {
            page,
            exposure: analysis::exposure(cx.st(), &range),
            rows: Vec::new(),
            list: ListState::default(),
            job: None,
        };
        s.load(cx.st());
        s
    }

    fn load(&mut self, st: &StationState) {
        self.rows = match PAGES[self.page] {
            Page::Stats(_, stats) => stats
                .iter()
                .flat_map(|stat| {
                    analysis::library_stats(st, *stat, &self.exposure)
                        .into_iter()
                        .map(move |r| (*stat, r))
                })
                .collect(),
            Page::Runtime => Vec::new(),
        };
        self.list = ListState::default();
    }

    fn label(&self) -> &'static str {
        match PAGES[self.page] {
            Page::Stats(l, _) => l,
            Page::Runtime => "Runtime",
        }
    }

    /// The page's lines, each with the row it shows, if any.
    fn body(&self, st: &StationState) -> Vec<(String, Option<usize>)> {
        if PAGES[self.page] == Page::Runtime {
            return self.runtime_lines(st);
        }
        let word = self.label();
        let mut v = vec![
            (String::new(), None),
            (format!("{:>43}", "Weighted"), None),
            (
                format!(
                    "{:<26}{:>6}{:>5}{:>6}",
                    format!("{word} designates"),
                    "Count",
                    "%",
                    "%"
                ),
                None,
            ),
        ];
        let mut last: Option<Stat> = None;
        for (i, (stat, r)) in self.rows.iter().enumerate() {
            let mark = if last != Some(*stat) {
                part_mark(*stat)
            } else {
                ""
            };
            if last.is_some() && last != Some(*stat) {
                v.push((String::new(), None));
            }
            last = Some(*stat);
            let what = if r.code.is_empty() {
                format!("{mark:<7}  No {}", word.to_lowercase())
            } else {
                let name = name_word(*stat)
                    .and_then(|w| st.settings.get(&format!("{w}_name_{}", r.code)))
                    .map(String::as_str)
                    .unwrap_or("");
                format!("{mark:<7}{:>2} {name}", r.code)
            };
            v.push((
                format!(
                    "{}{:>6}{:>4.0}%{:>5.0}%",
                    fit(&what, 26),
                    r.count,
                    r.share * 100.0 + 0.0,
                    r.weighted * 100.0 + 0.0
                ),
                Some(i),
            ));
        }
        v.push((String::new(), None));
        v.push((
            format!(
                "{:^43}",
                format!("Total songs in library {}", st.library.len())
            ),
            None,
        ));
        v
    }

    fn runtime_lines(&self, st: &StationState) -> Vec<(String, Option<usize>)> {
        let avg = analysis::runtime_averages(st);
        let mut v = vec![
            (format!("{:23}{:-^30}", "", " Average runtimes "), None),
            (
                format!(
                    "{:<23}{:>10}{:>10}{:>10}",
                    "CAT Category name", "Level 1", "Level 2", "Level 3"
                ),
                None,
            ),
        ];
        for (i, (code, c)) in st.policy.categories.iter().enumerate() {
            let lv: Vec<String> = (1..=3)
                .map(|l| {
                    avg.get(&LevelKey::new(*code, l))
                        .map(|s| juggler_core::Runtime(*s).to_string())
                        .unwrap_or_default()
                })
                .collect();
            v.push((
                format!(
                    " {} {}{:>10}{:>10}{:>10}",
                    code.as_char(),
                    fit(&c.name, 20),
                    lv[0],
                    lv[1],
                    lv[2]
                ),
                Some(i),
            ));
        }
        v
    }

    /// The library's average runtime, and the average weighted by exposure.
    fn runtime_totals(&self, st: &StationState) -> (juggler_core::Runtime, juggler_core::Runtime) {
        let avg = analysis::runtime_averages(st);
        let n = st.library.len().max(1) as u64;
        let all: u64 = st.library.values().map(|s| s.runtime.0 as u64).sum::<u64>() / n;
        let weighted: f64 = self
            .exposure
            .iter()
            .map(|(k, e)| e * avg.get(k).copied().unwrap_or(0) as f64)
            .sum();
        (
            juggler_core::Runtime(all as u32),
            juggler_core::Runtime(weighted.round() as u32),
        )
    }

    fn lines(&self, st: &StationState) -> Vec<String> {
        let mut v: Vec<String> = self.body(st).into_iter().map(|(t, _)| t).collect();
        if PAGES[self.page] == Page::Runtime {
            let (all, weighted) = self.runtime_totals(st);
            v.push(String::new());
            v.push(format!(
                "Average runtime {all}   weighted average runtime {weighted}"
            ));
        }
        v
    }

    fn row_count(&self, st: &StationState) -> usize {
        match PAGES[self.page] {
            Page::Runtime => st.policy.categories.len(),
            Page::Stats(..) => self.rows.len(),
        }
    }
}

impl Screen for LibraryStats {
    fn section(&self) -> Section {
        Section::LibraryStats
    }
    fn title(&self) -> String {
        format!("{} analysis", self.label())
    }
    fn status(&self, _: &StationState) -> String {
        if PAGES[self.page] == Page::Runtime {
            "F3 / F4 another analysis   F9 file".into()
        } else {
            "F3 / F4 another analysis   Enter the code across categories   F9 file".into()
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let Some(a) = a else { return Nav::Stay };
        let st = cx.snapshot();
        let n = PAGES.len();
        match a {
            Action::Back => Nav::Pop,
            Action::PrevItem => {
                self.page = (self.page + n - 1) % n;
                self.load(&st);
                Nav::Stay
            }
            Action::NextItem => {
                self.page = (self.page + 1) % n;
                self.load(&st);
                Nav::Stay
            }
            Action::Open if !self.rows.is_empty() => {
                let (stat, row) = &self.rows[self.list.cursor];
                let stat = *stat;
                let code = row.code.clone();
                let named = name_word(stat)
                    .and_then(|w| st.settings.get(&format!("{w}_name_{code}")))
                    .map(|n| format!("{code} {n}"))
                    .unwrap_or_else(|| code.clone());
                Nav::Push(if code.is_empty() {
                    CatLevelDist::boxed(&st, stat.label(), "none", &|s| !stat.coded(s))
                } else {
                    CatLevelDist::boxed(&st, stat.label(), &named, &|s| stat.has(s, &code))
                })
            }
            Action::Export => file_prompt(&self.title(), cx.env.today),
            a => {
                self.list.act(a, self.row_count(&st));
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let (FILE_AS, Answer::Text(path)) = (id, a) {
            let st = cx.snapshot();
            let mut lines = vec![self.title()];
            lines.extend(self.lines(&st));
            self.job = Some(file_job(cx, path, lines));
        }
        Nav::Stay
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        filed(cx, &mut self.job, id, u);
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let st = d.st;
        let a = d.area;
        let body = self.body(st);
        let runtime = PAGES[self.page] == Page::Runtime;
        // Each analysis in a box in the middle; the runtime table
        // is screen-wide with the averages beside it.
        let w = if runtime { a.w.min(78) } else { 47 };
        let h = if runtime {
            a.h
        } else {
            (body.len() + 2).min(a.h)
        };
        let r = Rect {
            x: a.x + (a.w - w) / 2,
            y: a.y + (a.h - h) / 2,
            w,
            h,
        };
        dialog(&mut d.cv, r, Some(&self.title()));
        let avail = r.h - 2;
        let at = body
            .iter()
            .position(|(_, i)| *i == Some(self.list.cursor))
            .unwrap_or(0);
        let top = if body.len() <= avail {
            0
        } else {
            (at + 3).saturating_sub(avail).min(body.len() - avail)
        };
        for (line, (t, row)) in body.iter().skip(top).take(avail).enumerate() {
            let style = match row {
                Some(i) if *i == self.list.cursor => CURSOR,
                Some(_) => BODY,
                None => crate::widgets::LABEL,
            };
            d.cv.text(r.x + 2, r.y + 1 + line, &fit(t, r.w - 4), style);
        }
        if runtime {
            let (all, weighted) = self.runtime_totals(st);
            let x = r.x + 58;
            for y in r.y + 1..r.y + r.h - 1 {
                d.cv.put(x, y, '│', BODY);
            }
            for (k, t) in [
                "Average".to_string(),
                "runtime:".into(),
                String::new(),
                format!("{all}"),
                String::new(),
                String::new(),
                "Weighted average".into(),
                "runtime:".into(),
                String::new(),
                format!("{weighted}"),
            ]
            .iter()
            .enumerate()
            {
                let s = if k == 3 || k == 9 {
                    crate::widgets::BRIGHT
                } else {
                    crate::widgets::LABEL
                };
                d.cv.text(
                    x + 1 + (r.w - 61).saturating_sub(t.len()) / 2,
                    r.y + 4 + k,
                    t,
                    s,
                );
            }
        }
    }
}

/// A characteristic's or an artist's spread over the categories and levels.
pub(crate) fn distribution(
    st: &StationState,
    name: &str,
    pred: &dyn Fn(&juggler_core::library::Song) -> bool,
) -> Vec<String> {
    let dist = analysis::distribution(st, pred);
    let mut v = vec![
        format!("Category/level distribution: {name}"),
        String::new(),
        format!(
            "{:<5}{:<24}{:>6}{:>6}{:>6}{:>9}{:>9}{:>8}",
            "CAT", "Name", "1", "2", "3", "In cat", "Songs", "% of cat"
        ),
    ];
    let (mut codes, mut songs) = (0u32, 0u32);
    for (code, (lv, total)) in &dist {
        let n: u32 = lv.iter().sum();
        codes += n;
        songs += total;
        let name = st
            .policy
            .categories
            .get(code)
            .map(|c| c.name.as_str())
            .unwrap_or("");
        v.push(format!(
            "{:<5}{}{:>6}{:>6}{:>6}{:>9}{:>9}{:>7}%",
            code.as_char(),
            fit(name, 24),
            lv[0],
            lv[1],
            lv[2],
            n,
            total,
            (n * 100).checked_div(*total).unwrap_or(0)
        ));
    }
    v.push(String::new());
    v.push(format!(
        "Codes in library {codes}   songs in library {songs}   code % of library {}%",
        (codes * 100).checked_div(songs).unwrap_or(0)
    ));
    v
}

/// Category/level distribution: how many songs with a code or by an artist each level
/// of each category holds, beside the category's songs, and the library's totals at the right.
#[derive(Debug)]
struct CatLevelDist {
    /// What is counted ("Energy", "Artist") and its value ("2 Soft").
    what: String,
    value: String,
    rows: Vec<(CatCode, [u32; 3], u32)>,
    lines: Vec<String>,
    job: Option<JobId>,
}

/// An artist's category/level distribution, as the special artists screen opens it.
pub(crate) fn artist_spread(st: &StationState, name: &str) -> Box<dyn Screen> {
    CatLevelDist::boxed(st, "Artist", name, &|s| s.has_artist(name))
}

impl CatLevelDist {
    fn boxed(
        st: &StationState,
        what: &str,
        value: &str,
        pred: &dyn Fn(&juggler_core::library::Song) -> bool,
    ) -> Box<dyn Screen> {
        let rows = analysis::distribution(st, pred)
            .into_iter()
            .map(|(c, (lv, total))| (c, lv, total))
            .collect();
        Box::new(CatLevelDist {
            what: what.into(),
            value: value.into(),
            rows,
            lines: distribution(st, &format!("{what} {value}"), pred),
            job: None,
        })
    }

    fn totals(&self) -> (u32, u32) {
        self.rows.iter().fold((0, 0), |(c, s), (_, lv, t)| {
            (c + lv.iter().sum::<u32>(), s + t)
        })
    }
}

impl Screen for CatLevelDist {
    fn section(&self) -> Section {
        Section::Report
    }
    fn title(&self) -> String {
        "Category/level distribution".into()
    }
    fn status(&self, _: &StationState) -> String {
        "F9 files it; Esc returns".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Export) => file_prompt(&self.title(), cx.env.today),
            _ => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let (FILE_AS, Answer::Text(path)) = (id, a) {
            self.job = Some(file_job(cx, path, self.lines.clone()));
        }
        Nav::Stay
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        filed(cx, &mut self.job, id, u);
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        use crate::widgets::{BRIGHT, LABEL};
        let st = d.st;
        let a = d.area;
        d.cv.fill(a.x, a.y, a.w, a.h, BODY);
        // The categories, a rule, the counts; a rule, then what is counted and the library.
        let (x, dx) = (a.x, a.x + 20);
        let px = dx + 40;
        for y in a.y..a.y + a.h {
            d.cv.put(dx, y, '│', BODY);
            d.cv.put(px, y, '│', BODY);
        }
        let head = |l: [&str; 6]| {
            format!(
                "{:>5}{:>6}{:>6}{:>7}{:>7}{:>7}",
                l[0], l[1], l[2], l[3], l[4], l[5]
            )
        };
        d.cv.text(
            dx + 1,
            a.y,
            &format!(
                "{:^17}{:>7}{:>7}{:>7}",
                "-Codes in level-", "Codes", "Songs", "% of"
            ),
            LABEL,
        );
        d.cv.text(x + 1, a.y + 1, "Cat Category name", LABEL);
        d.cv.text(
            dx + 1,
            a.y + 1,
            &head(["1", "2", "3", "in cat", "in cat", "cat"]),
            LABEL,
        );
        let blank = |n: u32| if n == 0 { String::new() } else { n.to_string() };
        for (i, (c, lv, total)) in self.rows.iter().take(a.h.saturating_sub(2)).enumerate() {
            let y = a.y + 2 + i;
            let name = st
                .policy
                .categories
                .get(c)
                .map(|c| c.name.as_str())
                .unwrap_or("");
            d.cv.text(
                x + 1,
                y,
                &format!(" {} {}", c.as_char(), fit(name, 16)),
                BRIGHT,
            );
            let n: u32 = lv.iter().sum();
            let pct = format!("{}%", (n * 100).checked_div(*total).unwrap_or(0));
            let row = head([
                &blank(lv[0]),
                &blank(lv[1]),
                &blank(lv[2]),
                &n.to_string(),
                &total.to_string(),
                &pct,
            ]);
            d.cv.text(dx + 1, y, &row, BODY);
        }
        let pw = (a.x + a.w).saturating_sub(px + 1);
        d.cv.text(px + 1, a.y + 2, &fit(&self.what, pw), LABEL);
        d.cv.text(px + 1, a.y + 3, &fit(&self.value, pw), BRIGHT);
        let (codes, songs) = self.totals();
        let pct = format!("{}%", (codes * 100).checked_div(songs).unwrap_or(0));
        let what = if self.what == "Artist" {
            "Songs"
        } else {
            "Codes"
        };
        for (k, (label, v)) in [
            (format!("{what} in library:"), codes.to_string()),
            ("Songs in library:".to_string(), songs.to_string()),
            (format!("{}% of library:", &what[..what.len() - 1]), pct),
        ]
        .iter()
        .enumerate()
        {
            let y = a.y + 10 + 3 * k;
            d.cv.text(px + 1, y, &fit(label, pw), LABEL);
            d.cv.text(px + 1 + pw.saturating_sub(v.len()), y + 1, v, BRIGHT);
        }
    }
}
