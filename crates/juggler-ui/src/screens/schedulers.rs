//! Schedulers: the day scheduler (a run in a job, with Esc to stop), its settings, the
//! not-scheduled report, the unscheduler, and the audit trail.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use juggler_core::engine::{
    self, Audit, Outcome, Progress, Range, RunOptions, RunResult, Unscheduled, Which, audit_rounds,
};
use juggler_core::policy::Category;
use juggler_core::report::{days_setting, not_scheduled_cell, scheduler_summary, setting};
use juggler_core::rotation::{Kick, ShuffleSetting};
use juggler_core::rules::{PriorityList, SegueAcross, Slot};
use juggler_core::station::RunRecord;
use juggler_core::{
    CatCode, Change, ChangeSet, Date, DateHour, LevelKey, SeededRng, StationState, Weekday,
};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, JobId, JobUpdate, Nav, Rect, Screen};
use crate::screens::{centered, library, manual};
use crate::widgets::{
    BODY, BRIGHT, DIM, Field, Form, Grid, Kind, LABEL, ListState, PANEL, WARN, dialog, dotted,
    draw_list, fit,
};

pub fn day(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(DayScheduler::new(cx)))
}
pub fn not_scheduled(cx: &mut Ctx) -> Nav {
    let today = cx.env.today;
    let from = today.add_days(-days_setting(cx.st(), setting::DAYS_BACK));
    let to = today.add_days(days_setting(cx.st(), setting::DAYS_AHEAD));
    // The latest day first; the cursor starts on today.
    let mut list = ListState::default();
    list.cursor = (to.0 - today.0).max(0) as usize;
    Nav::Push(Box::new(NotScheduled { from, to, list }))
}
pub fn unscheduler(cx: &mut Ctx) -> Nav {
    let t = cx.env.today.to_string();
    Nav::Push(Box::new(Unscheduler {
        form: Form::new(vec![
            Field::new("Start date", Kind::Text(10), &t),
            Field::new("End date", Kind::Text(10), &t),
            Field::new("Unschedule from pass", Kind::Digits(2), ""),
            Field::new("Unschedule category", Kind::Upper(1), "*"),
        ]),
    }))
}
pub fn audit(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(AuditTrail::new(cx.st())))
}

// ------------------------------------------------------------------ day scheduler

/// What a run job hands back.
pub struct RunDone {
    pub result: RunResult,
    pub record: RunRecord,
}

#[derive(Debug)]
pub struct DayScheduler {
    form: Form,
    job: Option<JobId>,
    stop: Arc<AtomicBool>,
    progress: Option<Progress>,
    last: Option<String>,
    /// Filing the run's reports.
    filing: Option<JobId>,
}

/// How filing the run's reports ended.
#[derive(Debug)]
struct Filed(Result<String, String>);

const SHUFFLE_FIELD: usize = 4;
const KICK_FIELD: usize = 5;
const RECYCLE_FIELD: usize = 6;
const NO_REPEAT_FIELD: usize = 7;

impl DayScheduler {
    fn new(cx: &Ctx) -> DayScheduler {
        let today = cx.env.today;
        let (first, last, _) = scheduler_summary(cx.st(), today);
        let from = first.unwrap_or(today);
        let to = Date(from.0.saturating_add(6).min(last.0.max(from.0)));
        DayScheduler {
            form: Form::new(vec![
                Field::new("From date", Kind::Text(10), &from.to_string()),
                Field::new("From hour", Kind::Digits(2), "0"),
                Field::new("To date", Kind::Text(10), &to.to_string()),
                Field::new("To hour", Kind::Digits(2), "23"),
                Field::new("Shuffle", Kind::Toggle(vec!["yes", "no"]), "yes"),
                Field::new("Kick", Kind::Toggle(vec!["yes", "no"]), "yes"),
                Field::new(
                    "Recycle",
                    Kind::Toggle(vec!["yes", "no"]),
                    if cx.st().recycle.on { "yes" } else { "no" },
                ),
                Field::new(
                    "No-repeat",
                    Kind::Toggle(vec!["yes", "no"]),
                    if cx.st().no_repeat.on { "yes" } else { "no" },
                ),
            ]),
            job: None,
            filing: None,
            stop: Arc::new(AtomicBool::new(false)),
            progress: None,
            last: None,
        }
    }

    fn range(&self) -> Result<Range, String> {
        let date =
            |i: usize| Date::parse(&self.form.get(i)).ok_or("Dates are YYYY-MM-DD".to_string());
        let hour = |i: usize| {
            self.form
                .get(i)
                .parse::<u8>()
                .ok()
                .filter(|h| *h < 24)
                .ok_or("Hours are 0–23".to_string())
        };
        Range::new(
            DateHour::new(date(0)?, hour(1)?),
            DateHour::new(date(2)?, hour(3)?),
        )
    }

    fn start(&mut self, cx: &mut Ctx) -> Nav {
        let range = match self.range() {
            Ok(r) => r,
            Err(e) => {
                cx.say(e);
                return Nav::Stay;
            }
        };
        let options = RunOptions {
            kick: self.form.get(KICK_FIELD) == "yes",
            shuffle: self.form.get(SHUFFLE_FIELD) == "yes",
        };
        // Recycle and no-repeat are station settings; the toggles here switch them (        // 417).
        let recycle = self.form.get(RECYCLE_FIELD) == "yes";
        let no_repeat = self.form.get(NO_REPEAT_FIELD) == "yes";
        let mut cs = ChangeSet::default();
        if cx.st().recycle.on != recycle {
            let mut r = cx.st().recycle.clone();
            r.on = recycle;
            cs.push(Change::SetRecycle(Box::new(r)));
        }
        if cx.st().no_repeat.on != no_repeat {
            let mut n = cx.st().no_repeat;
            n.on = no_repeat;
            cs.push(Change::SetNoRepeat(n));
        }
        cx.commit(cs);
        let seed = cx.next_seed();
        let st = cx.snapshot();
        let now = cx.env.now.clone();
        self.stop = Arc::new(AtomicBool::new(false));
        let stop = self.stop.clone();
        self.progress = None;
        self.last = None;
        self.job = Some(cx.spawn(Box::new(move |post| {
            let started = now();
            let mut n = 0u32;
            let result =
                engine::schedule_with(&st, range, &options, &mut SeededRng::new(seed), &mut |p| {
                    n += 1;
                    if n.is_multiple_of(64) {
                        post(JobUpdate::Progress(p));
                    }
                    !stop.load(Ordering::Relaxed)
                });
            let c = result.counters;
            let record = RunRecord {
                from: range.from,
                to: range.to,
                kick: options.kick,
                shuffle: options.shuffle,
                seed,
                scheduled: c.scheduled,
                unscheduled: c.unscheduled,
                started,
                ended: now(),
            };
            post(JobUpdate::Done(Arc::new(RunDone { result, record })));
        })));
        Nav::Stay
    }
}

impl Screen for DayScheduler {
    fn section(&self) -> Section {
        Section::DayScheduler
    }
    fn title(&self) -> String {
        "Day scheduler".into()
    }
    fn status(&self, _: &StationState) -> String {
        if self.job.is_some() {
            "Scheduling… Esc stops; everything placed so far is kept".into()
        } else {
            "F10 starts.  Enter on Kick, Shuffle, Recycle or No-repeat opens settings.  F3 passes, F4 segue, F5 DST".into()
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        if self.job.is_some() {
            if a == Some(Action::Back) {
                self.stop.store(true, Ordering::Relaxed);
                cx.say("Stopping…");
            }
            return Nav::Stay;
        }
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Start) => self.start(cx),
            Some(Action::Open) if self.form.focus == KICK_FIELD => {
                Nav::Push(Box::new(KickSettings::new(cx.st())))
            }
            Some(Action::Open) if self.form.focus == SHUFFLE_FIELD => {
                Nav::Push(Box::new(ShuffleSettings::new(cx.st())))
            }
            Some(Action::Open) if self.form.focus == RECYCLE_FIELD => {
                Nav::Push(Box::new(RecycleForm::new(cx.st())))
            }
            Some(Action::Open) if self.form.focus == NO_REPEAT_FIELD => {
                Nav::Push(Box::new(NoRepeatGrid::new(cx.st())))
            }
            Some(Action::PassOrder) => Nav::Push(Box::new(PassOrder::new(cx.st()))),
            Some(Action::RollingThemes) => crate::screens::themes::rolling(cx),
            Some(Action::Daylight) => Nav::Push(Box::new(DaylightForm::new(cx.st()))),
            Some(Action::SegueAcross) => Nav::Push(Box::new(SegueAcrossForm::new(cx.st()))),
            Some(Action::Export) => Nav::Push(crate::screens::runreports::options(cx.st())),
            Some(Action::Open) => Nav::Stay,
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        if self.filing == Some(id) {
            if let JobUpdate::Done(any) = u
                && let Some(Filed(r)) = any.downcast_ref::<Filed>()
            {
                self.filing = None;
                match r {
                    Ok(m) | Err(m) => cx.say(m.clone()),
                }
            }
            return Nav::Stay;
        }
        if Some(id) != self.job {
            return Nav::Stay;
        }
        match u {
            JobUpdate::Progress(p) => self.progress = Some(*p),
            JobUpdate::Done(any) => {
                self.job = None;
                if let Some(done) = any.downcast_ref::<RunDone>() {
                    let mut cs = done.result.changes.clone();
                    cs.push(Change::PutRun(done.record.clone()));
                    cx.commit(cs);
                    let c = done.result.counters;
                    self.last = Some(format!(
                        "{} {} placed, {} left empty, {} kicks, {} shuffles; seed {}",
                        if c.interrupted { "Stopped:" } else { "Done:" },
                        c.scheduled,
                        c.unscheduled,
                        c.kicks,
                        c.shuffles,
                        done.record.seed
                    ));
                    // The summary dates move on.
                    let fresh = DayScheduler::new(cx);
                    self.form.set(0, &fresh.form.get(0));
                    self.form.set(2, &fresh.form.get(2));
                    // The report options: file what they ask for, then perhaps
                    // open the manual scheduler.
                    let (from, to) = (done.record.from, done.record.to);
                    let reports = crate::screens::runreports::after_run(cx.st(), from, to);
                    if !reports.is_empty() {
                        let dir = cx.env.dir.join("reports");
                        let n = reports.len();
                        self.filing = Some(cx.spawn(Box::new(move |post| {
                            let mut r = std::fs::create_dir_all(&dir)
                                .map_err(|e| format!("{}: {e}", dir.display()));
                            for (stem, lines) in &reports {
                                if r.is_err() {
                                    break;
                                }
                                let path = dir.join(format!("{stem}-{}.txt", from.date));
                                let mut text = lines.join("\n");
                                text.push('\n');
                                r = std::fs::write(&path, text)
                                    .map_err(|e| format!("{}: {e}", path.display()));
                            }
                            let r = r.map(|_| format!("Filed {n} reports in {}", dir.display()));
                            post(JobUpdate::Done(Arc::new(Filed(r))));
                        })));
                    }
                    if crate::screens::runreports::manual_after(cx.st()) && !c.interrupted {
                        return Nav::Push(crate::screens::manual::open_at_violation(cx, from.date));
                    }
                }
            }
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        use crate::widgets::{Slot, SlotLook};
        // Four areas: what can be scheduled at the
        // top left, the scheduling settings at the top right, the range below them, and the
        // screen's keys at the bottom right.
        let a = d.area;
        let (first, last, avail) = scheduler_summary(d.st, d.today);
        let vx = a.x + a.w * 4 / 7;
        let hy = a.y + 7;
        let line = BODY;
        d.cv.text(a.x, hy, &"─".repeat(a.w), line);
        d.cv.put(a.x - 1, hy, '╟', line);
        d.cv.put(a.x + a.w, hy, '╢', line);
        for y in a.y..a.y + a.h {
            d.cv.put(vx, y, if y == hy { '┼' } else { '│' }, line);
        }

        // Top left: what can be scheduled; for display only.
        let day = |x: Date| format!("{} {x}", x.weekday().label());
        let rows = [
            (
                "First unscheduled day",
                first.map(day).unwrap_or_else(|| "none".into()),
            ),
            ("Last eligible day", day(last)),
            ("Days available", avail.to_string()),
        ];
        for (i, (label, value)) in rows.into_iter().enumerate() {
            let y = a.y + 2 + i;
            d.cv.text(a.x + 2, y, &dotted(label, 23), LABEL);
            d.cv.text_max(a.x + 25, y, &value, BRIGHT, vx - a.x - 26);
        }

        // Top right: each setting's value before its name; Enter edits the one under the cursor.
        let tx = vx + 8 - a.x;
        let mut slots: Vec<Slot> = [SHUFFLE_FIELD, KICK_FIELD, RECYCLE_FIELD, NO_REPEAT_FIELD]
            .iter()
            .enumerate()
            .map(|(i, &field)| Slot {
                field,
                label: (tx + 5, 1 + i),
                look: SlotLook::Plain,
                value: (tx, 1 + i),
                width: 3,
            })
            .collect();
        let edit = crate::app::legend(d.keymap, self.section())
            .into_iter()
            .find(|(_, _, acts)| acts.contains(&Action::Open))
            .map(|(keys, _, _)| keys);
        if let Some(keys) = edit {
            d.cv.text(a.x + tx, a.y + 6, &format!("{keys} - Edit setting"), BODY);
        }

        // Bottom left: the range, centred in its area.
        let lw = vx - a.x;
        let row = 4 + 11 + 4 + 3; // "Wed " + date + " at " + hour
        let rx = (lw.saturating_sub(row)) / 2;
        for (i, (word, date_field, hour_field)) in
            [("From", 0, 1), ("To", 2, 3)].into_iter().enumerate()
        {
            let y = hy + 2 + i * 4;
            d.cv.text(a.x + (lw.saturating_sub(word.len())) / 2, y, word, LABEL);
            if let Some(x) = Date::parse(self.form.get(date_field).trim()) {
                d.cv.text(a.x + rx, y + 2, x.weekday().label(), LABEL);
            }
            d.cv.text(a.x + rx + 16, y + 2, "at", LABEL);
            slots.push(Slot {
                field: date_field,
                label: (0, 0),
                look: SlotLook::Hidden,
                value: (rx + 4, hy - a.y + 2 + i * 4 + 2),
                width: 11,
            });
            slots.push(Slot {
                field: hour_field,
                label: (0, 0),
                look: SlotLook::Hidden,
                value: (rx + 19, hy - a.y + 2 + i * 4 + 2),
                width: 3,
            });
        }
        self.form.draw_slots(&mut d.cv, a.x, a.y, &slots);

        // Under the range: the run as it goes, or how the last one ended.
        let (px, py, pw) = (a.x + 2, hy + 11, lw.saturating_sub(4));
        if let Some(p) = self.progress.filter(|_| self.job.is_some()) {
            let pass = format!("Pass {}  {} hour {:02}", p.pass, p.at.date, p.at.hour);
            d.cv.text_max(px, py, &pass, BRIGHT, pw);
            let done = format!(
                "Scheduled {}   not scheduled {}",
                p.scheduled, p.unscheduled
            );
            d.cv.text_max(px, py + 1, &done, BRIGHT, pw);
        } else if self.job.is_some() {
            d.cv.text(px, py, "Starting…", BRIGHT);
        } else if let Some(l) = &self.last {
            d.cv.text_max(px, py, l, BRIGHT, pw);
        }

        // Bottom right: the screen's keys, from the profile.
        crate::screens::draw_keys(
            d,
            self.section(),
            vx + 3,
            hy + 2,
            a.x + a.w - vx - 4,
            a.y + a.h,
        );
    }
}

/// Daylight saving (Q-108): the spring forward and fall back dates and hours.
#[derive(Debug)]
pub struct DaylightForm {
    form: Form,
}

impl DaylightForm {
    fn new(st: &StationState) -> DaylightForm {
        use juggler_core::dst;
        let get = |k: &str, default: String| st.settings.get(k).cloned().unwrap_or(default);
        DaylightForm {
            form: Form::new(vec![
                Field::new(
                    "Spring forward date",
                    Kind::Text(10),
                    &get(dst::SPRING, String::new()),
                ),
                Field::new(
                    "Spring forward hour",
                    Kind::Digits(2),
                    &get(dst::SPRING_HOUR, dst::SPRING_DEFAULT.to_string()),
                ),
                Field::new(
                    "Fall back date",
                    Kind::Text(10),
                    &get(dst::FALL, String::new()),
                ),
                Field::new(
                    "Fall back hour",
                    Kind::Digits(2),
                    &get(dst::FALL_HOUR, dst::FALL_DEFAULT.to_string()),
                ),
            ]),
        }
    }

    fn changes(&self, st: &StationState) -> Result<ChangeSet, String> {
        use juggler_core::dst;
        let mut cs = ChangeSet::default();
        for (i, key) in [dst::SPRING, dst::SPRING_HOUR, dst::FALL, dst::FALL_HOUR]
            .into_iter()
            .enumerate()
        {
            let v = self.form.get(i).trim().to_string();
            if i % 2 == 0 && !v.is_empty() {
                let d = Date::parse(&v).ok_or("Dates are YYYY-MM-DD")?;
                dst::check_sunday(d)?;
            }
            if i % 2 == 1 && !v.parse::<u8>().is_ok_and(|h| h < 24) {
                return Err("Hours are 0–23".into());
            }
            if st.settings.get(key).map(String::as_str).unwrap_or("") != v {
                cs.push(Change::PutSetting {
                    key: key.into(),
                    value: v,
                });
            }
        }
        Ok(cs)
    }
}

impl Screen for DaylightForm {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Daylight saving time adjustment".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Sundays only. The spring hour is generated empty, the fall hour twice. F2 saves".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.changes(cx.st()) {
                Ok(cs) => {
                    cx.commit(cs);
                    Nav::Pop
                }
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        use crate::widgets::{Slot, SlotLook};
        // A row a season with its date and day, and what
        // the adjustment does under a line. Ours keeps the hour of each change too (Q-108).
        let r = centered(d.area, 58, 17);
        let top = dialog(&mut d.cv, r, Some("Daylight saving time adjustment"));
        let (season, date, hour, day) = (3, 21, 35, 42);
        for (x, h) in [
            (season, "Season"),
            (date, "Date"),
            (hour, "Hour"),
            (day, "Day"),
        ] {
            d.cv.text(r.x + x, top + 1, h, LABEL);
        }
        let mut slots = Vec::new();
        for (i, name) in ["Spring forward", "Fall back"].into_iter().enumerate() {
            let y = top + 3 + 2 * i;
            d.cv.text(r.x + season, y, name, LABEL);
            for (field, x, width) in [(2 * i, date, 11), (2 * i + 1, hour, 3)] {
                slots.push(Slot {
                    field,
                    label: (0, 0),
                    look: SlotLook::Hidden,
                    value: (x, y - r.y),
                    width,
                });
            }
            if let Some(x) = Date::parse(self.form.get(2 * i).trim()) {
                d.cv.text(r.x + day, y, x.weekday().label(), LABEL);
            }
        }
        self.form.draw_slots(&mut d.cv, r.x, r.y, &slots);
        let y = top + 7;
        // In the dialog frame's own colour, so the line joins it.
        let frame = crate::theme::Style::new(crate::theme::Role::White, crate::theme::Role::ListBg);
        d.cv.text(r.x, y, &format!("├{}┤", "─".repeat(r.w - 2)), frame);
        let help = [
            "Enter this year's two Sundays. In spring the clock",
            "skips an hour, so that hour is generated empty. In",
            "the fall one hour comes twice, so it is generated",
            "twice: its clock runs two times over.",
        ];
        for (i, l) in help.iter().enumerate() {
            d.cv.text_max(r.x + 3, y + 2 + i, l, BODY, r.w - 6);
        }
    }
}

/// Kick settings: per category and weekday, how many songs and at what hour.
#[derive(Debug)]
pub struct KickSettings {
    cats: Vec<CatCode>,
    grid: Grid,
}

impl KickSettings {
    fn new(st: &StationState) -> KickSettings {
        let cats: Vec<CatCode> = st.policy.categories.keys().copied().collect();
        // Two columns a weekday: the count and the hour.
        let mut grid = Grid::new(
            cats.iter()
                .map(|c| format!("{c} {}", st.policy.categories[c].name))
                .collect(),
            (0..7)
                .flat_map(|_| ["#".to_string(), "at".to_string()])
                .collect(),
            2,
        );
        for (r, c) in cats.iter().enumerate() {
            for day in Weekday::ALL {
                if let Some(k) = st.kicks.get(&(*c, day)) {
                    grid.cells[r][2 * day.index()] = k.count.to_string();
                    grid.cells[r][2 * day.index() + 1] = k.hour.to_string();
                }
            }
        }
        KickSettings { cats, grid }
    }
}

impl Screen for KickSettings {
    fn section(&self) -> Section {
        Section::TextGrid
    }
    fn title(&self) -> String {
        "Kick settings".into()
    }
    fn status(&self, _: &StationState) -> String {
        "#: songs moved from the top of the stack to the bottom, 1–99; at: the hour, 0–23".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut cs = ChangeSet::default();
                for (r, cat) in self.cats.iter().enumerate() {
                    for day in Weekday::ALL {
                        let c = 2 * day.index();
                        let n = self.grid.cells[r][c].trim().to_string();
                        let h = self.grid.cells[r][c + 1].trim().to_string();
                        let kick = if n.is_empty() && h.is_empty() {
                            None
                        } else {
                            let count = n.parse::<u8>().ok().filter(|n| (1..=99).contains(n));
                            let hour = h.parse::<u8>().ok().filter(|h| *h < 24);
                            match (count, hour) {
                                (Some(count), Some(hour)) => Some(Kick { count, hour }),
                                (count, _) => {
                                    self.grid.r = r;
                                    self.grid.c = if count.is_none() { c } else { c + 1 };
                                    cx.say("A kick needs both: # 1–99 and at 0–23");
                                    return Nav::Stay;
                                }
                            }
                        };
                        if cx.st().kicks.get(&(*cat, day)).copied() != kick {
                            cs.push(Change::SetKick {
                                cat: *cat,
                                day,
                                kick,
                            });
                        }
                    }
                }
                cx.commit(cs);
                Nav::Pop
            }
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        // The weekdays across, "#" and "at" under each.
        let a = d.area;
        let (x, lw, cw) = (a.x + 1, 20, 4);
        d.cv.text(x, a.y + 2, "Cat Category name", LABEL);
        for (i, day) in crate::widgets::WEEKDAYS.iter().enumerate() {
            d.cv.text(x + lw + i * 2 * cw + 2, a.y + 1, day, LABEL);
        }
        self.grid.draw(&mut d.cv, x, a.y + 2, lw, cw, &|_, _| PANEL);
    }
}

/// Shuffle settings: a once-only hour, and at most one weekly shuffle, per category
/// and level.
#[derive(Debug)]
pub struct ShuffleSettings {
    keys: Vec<LevelKey>,
    grid: Grid,
}

impl ShuffleSettings {
    /// Q-18: one row per category and level. Level 1 always shows, other levels when they
    /// hold songs or already have a shuffle.
    fn new(st: &StationState) -> ShuffleSettings {
        let keys: Vec<LevelKey> = st
            .policy
            .categories
            .keys()
            .flat_map(|c| (1..=3).map(move |l| LevelKey::new(*c, l)))
            .filter(|k| {
                k.level == 1
                    || st.stacks.get(k).is_some_and(|s| !s.is_empty())
                    || st.shuffles.contains_key(k)
            })
            .collect();
        // The once-only hour, then a column a weekday: the weekly shuffle is its hour in its
        // day's column.
        let mut grid = Grid::new(
            keys.iter()
                .map(|k| format!("{k} {}", st.policy.categories[&k.cat].name))
                .collect(),
            std::iter::once("Once".to_string())
                .chain(crate::widgets::WEEKDAYS.iter().map(|d| d.to_string()))
                .collect(),
            2,
        );
        for (r, k) in keys.iter().enumerate() {
            if let Some(s) = st.shuffles.get(k) {
                if let Some(h) = s.once_pending() {
                    grid.cells[r][0] = h.to_string();
                }
                if let Some((d, h)) = s.weekly {
                    grid.cells[r][1 + d.index()] = h.to_string();
                }
            }
        }
        ShuffleSettings { keys, grid }
    }
}

impl Screen for ShuffleSettings {
    fn section(&self) -> Section {
        Section::TextGrid
    }
    fn title(&self) -> String {
        "Shuffle settings".into()
    }
    fn status(&self, _: &StationState) -> String {
        "An hour 0–23. Once: the next time a run reaches it. One weekly shuffle a row".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut cs = ChangeSet::default();
                for (r, key) in self.keys.iter().enumerate() {
                    let mut hours = Vec::new();
                    for c in 0..8 {
                        let v = self.grid.cells[r][c].trim();
                        if v.is_empty() {
                            continue;
                        }
                        match v.parse::<u8>().ok().filter(|h| *h < 24) {
                            Some(h) => hours.push((c, h)),
                            None => {
                                (self.grid.r, self.grid.c) = (r, c);
                                cx.say(format!("`{v}`: an hour 0–23"));
                                return Nav::Stay;
                            }
                        }
                    }
                    let once = hours.iter().find(|(c, _)| *c == 0).map(|(_, h)| *h);
                    let mut days = hours.iter().filter(|(c, _)| *c > 0);
                    let weekly = days.next().map(|(c, h)| (Weekday::from_index(c - 1), *h));
                    if let Some((c, _)) = days.next() {
                        (self.grid.r, self.grid.c) = (r, *c);
                        cx.say("One weekly shuffle a row: clear the other day");
                        return Nav::Stay;
                    }
                    let old = cx.st().shuffles.get(key).copied().unwrap_or_default();
                    let mut new = ShuffleSetting {
                        weekly,
                        once,
                        once_fired: old.once_fired,
                    };
                    if once != old.once_pending() {
                        new.once_fired = None;
                    }
                    if new != old {
                        cs.push(Change::SetShuffle {
                            key: *key,
                            setting: new,
                        });
                    }
                }
                cx.commit(cs);
                Nav::Pop
            }
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        // "Once only", then the weekdays.
        let a = d.area;
        let (x, lw, cw) = (a.x + 1, 22, 5);
        d.cv.text(x + lw + cw + 7, a.y + 1, "Standard weekly times", LABEL);
        d.cv.text(x, a.y + 2, "Cat Category name", LABEL);
        self.grid.draw(&mut d.cv, x, a.y + 2, lw, cw, &|_, _| PANEL);
    }
}

/// The pass order screen, from the day scheduler or the categories screen.
pub fn pass_order(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(PassOrder::new(cx.st())))
}

/// Pass order per category.
#[derive(Debug)]
pub struct PassOrder {
    cats: Vec<CatCode>,
    grid: Grid,
}

impl PassOrder {
    fn new(st: &StationState) -> PassOrder {
        let cats: Vec<CatCode> = st.policy.categories.keys().copied().collect();
        // The theme, twofer and timing schedulers take passes like categories (        // Q-101).
        let mut grid = Grid::new(
            cats.iter()
                .map(|c| format!("{c} {}", st.policy.categories[c].name))
                .chain([
                    "  Themes (special scheduler)".to_string(),
                    "  Twofers (special scheduler)".to_string(),
                    "  Timing (special scheduler)".to_string(),
                ])
                .collect(),
            vec!["Pass".into()],
            2,
        );
        for (r, c) in cats.iter().enumerate() {
            grid.cells[r][0] = st.policy.categories[c]
                .pass
                .map(|p| p.to_string())
                .unwrap_or_default();
        }
        for (k, s) in juggler_core::themes::Scheduler::ALL.into_iter().enumerate() {
            grid.cells[cats.len() + k][0] = juggler_core::themes::pass(st, s)
                .map(|p| p.to_string())
                .unwrap_or_default();
        }
        PassOrder { cats, grid }
    }
}

impl Screen for PassOrder {
    fn section(&self) -> Section {
        Section::TextGrid
    }
    fn title(&self) -> String {
        "Pass order".into()
    }
    fn status(&self, _: &StationState) -> String {
        "1–99; blank: never scheduled. Kicked categories first, deep ones last, timing last of all"
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut cs = ChangeSet::default();
                for (r, cat) in self.cats.iter().enumerate() {
                    let v = self.grid.cells[r][0].trim();
                    let pass = if v.is_empty() {
                        None
                    } else {
                        match v.parse::<u8>().ok().filter(|p| (1..=99).contains(p)) {
                            Some(p) => Some(p),
                            None => {
                                cx.say("Pass is 1–99 or blank");
                                return Nav::Stay;
                            }
                        }
                    };
                    let c: Category = cx.st().policy.categories[cat].clone();
                    if c.pass != pass {
                        cs.push(Change::PutCategory(Category { pass, ..c }));
                    }
                }
                for (k, s) in juggler_core::themes::Scheduler::ALL.into_iter().enumerate() {
                    let v = self.grid.cells[self.cats.len() + k][0].trim().to_string();
                    if !v.is_empty() && !v.parse::<u8>().is_ok_and(|p| (1..=99).contains(&p)) {
                        cx.say("Pass is 1–99 or blank");
                        return Nav::Stay;
                    }
                    if cx
                        .st()
                        .settings
                        .get(s.pass_key())
                        .map(String::as_str)
                        .unwrap_or("")
                        != v
                    {
                        cs.push(Change::PutSetting {
                            key: s.pass_key().into(),
                            value: v,
                        });
                    }
                }
                cx.commit(cs);
                Nav::Pop
            }
            None if k.text.is_some_and(|c| !c.is_ascii_digit()) => Nav::Stay,
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        // The pass before each category, then the special
        // schedulers.
        let a = d.area;
        let x = a.x + 4;
        self.grid.draw(&mut d.cv, x, a.y + 1, 0, 6, &|_, _| PANEL);
        d.cv.text(x + 6, a.y + 1, "Cat Category name", LABEL);
        for (r, l) in self.grid.row_labels.iter().enumerate() {
            d.cv.text_max(x + 6, a.y + 2 + r, l, BODY, a.w - 12);
        }
    }
}

/// Segue rules that still apply across a stopset breaknote.
#[derive(Debug)]
pub struct SegueAcrossForm {
    form: Form,
}

impl SegueAcrossForm {
    fn new(st: &StationState) -> SegueAcrossForm {
        // A station setting, kept with policy 1 (Q-62).
        let a = st.policy.set(1).rules.segue_across_stopsets;
        let yn = |b: bool| if b { "yes" } else { "no" };
        let t = || Kind::Toggle(vec!["no", "yes"]);
        SegueAcrossForm {
            form: Form::new(vec![
                // In order: by name, media last.
                Field::new("Beats per minute", t(), yn(a.bpm)),
                Field::new("Energy", t(), yn(a.energy)),
                Field::new("Era", t(), yn(a.era)),
                Field::new("Harmony", t(), yn(a.harmony)),
                Field::new("Mood", t(), yn(a.mood)),
                Field::new("Role, in a row", t(), yn(a.role)),
                Field::new("Sound code, in a row", t(), yn(a.sound)),
                Field::new("Tempo", t(), yn(a.tempo)),
                Field::new("Texture", t(), yn(a.texture)),
                Field::new("Type", t(), yn(a.kind)),
                Field::new("Media, back to back", t(), yn(a.media)),
            ]),
        }
    }
}

impl Screen for SegueAcrossForm {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Segue across stopsets".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut r = cx.st().policy.set(1).rules.clone();
                let y = |i: usize| self.form.get(i) == "yes";
                r.segue_across_stopsets = SegueAcross {
                    bpm: y(0),
                    energy: y(1),
                    era: y(2),
                    harmony: y(3),
                    mood: y(4),
                    role: y(5),
                    sound: y(6),
                    tempo: y(7),
                    texture: y(8),
                    kind: y(9),
                    media: y(10),
                };
                cx.commit(ChangeSet::one(Change::SetRuleSettings {
                    policy: 1,
                    rules: Box::new(r),
                }));
                Nav::Pop
            }
            Some(Action::PickList) => Nav::Stay,
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 36, 15);
        let top = dialog(&mut d.cv, r, Some("Segue across stopsets?"));
        self.form.draw(&mut d.cv, r.x + 2, top + 1, 24);
    }
}

// ------------------------------------------------------------------ not scheduled

#[derive(Debug)]
pub struct NotScheduled {
    from: Date,
    to: Date,
    list: ListState,
}

impl Screen for NotScheduled {
    fn section(&self) -> Section {
        Section::List
    }
    fn title(&self) -> String {
        "Not-scheduled report".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Enter opens the day in the manual scheduler; PgUp later days, PgDn earlier".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let n = (self.to.0 - self.from.0 + 1).max(0) as usize;
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Open) => Nav::Push(manual::open(
                cx,
                self.to.add_days(-(self.list.cursor as i32)),
            )),
            Some(a) => {
                self.list.act(a, n);
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        // A box of days, the latest first, and what the
        // marks mean below the box.
        let st = d.st;
        let a = d.area;
        let n = (self.to.0 - self.from.0 + 1).max(0) as usize;
        let legend = 3;
        let rows = a.h.saturating_sub(3 + 2 + legend + 1);
        let bx = a.x + (a.w - 65) / 2;
        let to = self.to;
        crate::screens::draw_day_box(d, bx, a.y, rows, &self.list, n, &|i| {
            let date = to.add_days(-(i as i32));
            let mut cells = [(' ', BODY); 24];
            for (h, cell) in cells.iter_mut().enumerate() {
                let c = not_scheduled_cell(st, DateHour::new(date, h as u8));
                let style = if c == 'N' || c == '*' || c == '#' {
                    WARN
                } else {
                    BRIGHT
                };
                *cell = (c, style);
            }
            (date, cells)
        });
        let ly = a.y + 3 + rows + 3;
        for (k, line) in [
            "N  the hour has not been generated   #    ten or more empty positions",
            "*  the whole hour is empty            1–9  that many empty positions",
            "   blank: nothing empty",
        ]
        .iter()
        .enumerate()
        {
            d.cv.text_max(bx + 2, ly + k, line, LABEL, a.w - 4);
        }
    }
}

// ------------------------------------------------------------------ unscheduler

#[derive(Debug)]
pub struct Unscheduler {
    form: Form,
}

impl Unscheduler {
    fn read(&self) -> Result<(Date, Date, Which), String> {
        let d = |i: usize| Date::parse(&self.form.get(i)).ok_or("Dates are YYYY-MM-DD".to_string());
        // A pass, or one category; a blank pass and "*" (or a blank category) is every category.
        let pass = self.form.get(2).trim().to_string();
        let cat = self.form.get(3).trim().to_string();
        let every = cat.is_empty() || cat == "*";
        let which = match (pass.is_empty(), every) {
            (false, false) => return Err("Give a pass or a category, not both".into()),
            (false, true) => Which::FromPass(pass.parse().map_err(|_| "Give a pass number")?),
            (true, true) => Which::FromPass(0),
            (true, false) => Which::Category(CatCode::parse(&cat)?),
        };
        Ok((d(0)?, d(1)?, which))
    }
}

impl Screen for Unscheduler {
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Unscheduler".into()
    }
    fn status(&self, _: &StationState) -> String {
        "F2 unschedules, after you confirm. A blank pass and * unschedule every category".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read() {
                Ok((from, to, which)) => Nav::Confirm {
                    text: format!(
                        "Unschedule {from} to {to}, {}?\nPlaced songs are removed and stacks go back to before {from}.",
                        match which {
                            Which::FromPass(0) => "every category".to_string(),
                            Which::FromPass(n) => format!("pass {n} onward"),
                            Which::Category(c) => format!("category {c}"),
                        }
                    ),
                    id: 1,
                },
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(Action::PickList) => Nav::Stay,
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, _: u32, a: Answer) -> Nav {
        if a != Answer::Yes {
            return Nav::Stay;
        }
        match self
            .read()
            .and_then(|(f, t, w)| engine::unschedule(cx.st(), f, t, w))
        {
            Ok(cs) => {
                let n = cs.changes.len();
                cx.commit(cs);
                cx.say(format!("Unscheduled ({n} changes)"));
                Nav::Pop
            }
            Err(e) => {
                cx.say(e);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        use crate::widgets::{Slot, SlotLook};
        // Two parts: the range on top, each date
        // under its heading with its weekday, and what to unschedule below.
        let a = d.area;
        let hy = a.y + 8;
        d.cv.text(a.x, hy, &"─".repeat(a.w), BODY);
        d.cv.put(a.x - 1, hy, '╟', BODY);
        d.cv.put(a.x + a.w, hy, '╢', BODY);
        let mut slots = Vec::new();
        for (i, (word, field)) in [("Start date", 0), ("End date", 1)].into_iter().enumerate() {
            let cx = a.w * (1 + 2 * i) / 4;
            d.cv.text(a.x + cx - word.len() / 2, a.y + 3, word, LABEL);
            let vx = cx - 7;
            slots.push(Slot {
                field,
                label: (0, 0),
                look: SlotLook::Hidden,
                value: (vx, 5),
                width: 11,
            });
            if let Some(x) = Date::parse(self.form.get(field).trim()) {
                d.cv.text(a.x + vx + 12, a.y + 5, x.weekday().label(), LABEL);
            }
        }
        let lx = a.w / 4 - 7;
        for (i, field) in [2, 3].into_iter().enumerate() {
            slots.push(Slot {
                field,
                label: (lx, 11 + 2 * i),
                look: SlotLook::Plain,
                value: (lx + 23, 11 + 2 * i),
                width: 3,
            });
        }
        d.cv.text(a.x + lx + 27, a.y + 11, "onward, or", LABEL);
        self.form.draw_slots(&mut d.cv, a.x, a.y, &slots);
    }
}

// ------------------------------------------------------------------ audit trail

#[derive(Debug, Default, Clone)]
struct AuditFind {
    cat: Option<CatCode>,
    hour: Option<u8>,
    pos: Option<u8>,
    song: Option<String>,
    rule: Option<String>,
    unscheduled: bool,
}

impl AuditFind {
    fn parse(s: &str) -> Result<AuditFind, String> {
        let mut f = AuditFind::default();
        for tok in s.split_whitespace() {
            match tok.split_once('=') {
                Some(("cat", v)) => f.cat = Some(CatCode::parse(v)?),
                Some(("hour", v)) => f.hour = Some(v.parse().map_err(|_| "hour=0-23")?),
                Some(("pos", v)) => {
                    f.pos = Some(v.parse::<u8>().map_err(|_| "pos=N")?.saturating_sub(1))
                }
                Some(("song", v)) => f.song = Some(v.to_uppercase()),
                Some(("rule", v)) => f.rule = Some(v.to_string()),
                None if tok == "unscheduled" => f.unscheduled = true,
                _ => {
                    return Err(format!(
                        "`{tok}`: cat=A hour=10 pos=2 song=123 rule=artist unscheduled"
                    ));
                }
            }
        }
        Ok(f)
    }

    fn matches(&self, slot: &Slot, a: &Audit) -> bool {
        self.cat.is_none_or(|c| a.key.is_some_and(|k| k.cat == c))
            && self.hour.is_none_or(|h| slot.0.hour == h)
            && self.pos.is_none_or(|p| slot.1 == p)
            && self
                .song
                .as_ref()
                .is_none_or(|s| matches!(a.outcome, Outcome::Placed(id) if id.as_str() == s))
            && self.rule.as_ref().is_none_or(|r| {
                a.tested.iter().any(|t| {
                    t.failures
                        .iter()
                        .any(|f| f.0.to_string().starts_with(r.as_str()))
                })
            })
            && (!self.unscheduled || matches!(a.outcome, Outcome::Unscheduled(_)))
    }
}

/// The audit trails: one for each day the day scheduler has scheduled, newest first,
/// in a window over the Schedulers menu.
#[derive(Debug)]
pub struct AuditTrail {
    days: Vec<Date>,
    list: ListState,
}

impl AuditTrail {
    fn new(st: &StationState) -> AuditTrail {
        let mut days: Vec<Date> = st.audits.keys().map(|(at, _)| at.date).collect();
        days.dedup();
        days.reverse();
        AuditTrail {
            days,
            list: ListState::default(),
        }
    }
}

impl Screen for AuditTrail {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::List
    }
    fn title(&self) -> String {
        "Audit trails".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Enter shows the day's audit trail: every position, the songs tested and why".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Open) => match self.days.get(self.list.cursor) {
                Some(day) => Nav::Push(Box::new(AuditDay::new(cx.st(), *day))),
                None => Nav::Stay,
            },
            Some(a) => {
                self.list.act(a, self.days.len());
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        let st = d.st;
        let r = centered(d.area, 50, 18);
        let top = dialog(&mut d.cv, r, Some("Audit trails"));
        if self.days.is_empty() {
            d.cv.text(r.x + 2, top + 1, "No automatic scheduling recorded.", DIM);
            return;
        }
        let inner = Rect {
            x: r.x + 1,
            y: top,
            w: r.w - 2,
            h: r.y + r.h - 1 - top,
        };
        let days = &self.days;
        draw_list(
            &mut d.cv,
            inner,
            "Day        Date        Positions  Empty",
            &self.list,
            days.len(),
            &|i| {
                let day = days[i];
                let range = (DateHour::new(day, 0), 0)..=(DateHour::new(day, 23), u8::MAX);
                let (mut n, mut empty) = (0, 0);
                for a in st.audits.range(range).map(|(_, a)| a) {
                    n += 1;
                    if matches!(a.outcome, Outcome::Unscheduled(_)) {
                        empty += 1;
                    }
                }
                (
                    format!(
                        "{:<10} {day}  {n:>9}  {empty:>5}",
                        weekday_name(day.weekday())
                    ),
                    BODY,
                )
            },
        );
    }
}

fn weekday_name(w: Weekday) -> &'static str {
    [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ][w.index()]
}

/// An hour as the station writes it: 12M, 1A … 12N, 1P … in 12-hour style, else 00–23.
fn hour_name(st: &StationState, h: u8) -> String {
    if juggler_core::report::get_setting(st, setting::TIME_STYLE) == "24h" {
        return format!("{h:02}");
    }
    let n = match h % 12 {
        0 => 12,
        n => n,
    };
    let half = match h {
        0 => "M",
        12 => "N",
        1..12 => "A",
        _ => "P",
    };
    format!("{n}{half}")
}

/// One line of a day's audit trail: what it says, how it is shown, the position it belongs
/// to and the song it names.
#[derive(Debug, Clone)]
struct TrailLine {
    text: String,
    style: crate::theme::Style,
    slot: Option<Slot>,
    song: Option<juggler_core::SongId>,
}

/// A day's audit trail as printed: each hour of each pass opened and
/// closed with its policy and clock, and in between every position, the songs tested for it
/// and the rule each failed, and what was scheduled.
#[derive(Debug)]
pub struct AuditDay {
    day: Date,
    lines: Vec<TrailLine>,
    list: ListState,
    find: AuditFind,
}

impl AuditDay {
    fn new(st: &StationState, day: Date) -> AuditDay {
        let empty = PriorityList::default();
        let range = (DateHour::new(day, 0), 0)..=(DateHour::new(day, 23), u8::MAX);
        let mut slots: Vec<(&Slot, &Audit)> = st.audits.range(range).collect();
        // In the order the scheduler worked: pass by pass, each pass hour by hour.
        slots.sort_by_key(|((at, pos), a)| (a.pass, at.hour, *pos));
        let mut lines = Vec::new();
        let line = |text: String, style, slot, song| TrailLine {
            text,
            style,
            slot,
            song,
        };
        let mut open: Option<(u8, u8)> = None;
        let hour_line = |word: &str, at: DateHour, pass: u8| {
            let policy = st.policy.grid.cells[at.date.weekday().index()][at.hour as usize];
            let clock = st
                .log
                .get(&at)
                .map(|h| h.clock.to_string())
                .unwrap_or_else(|| "-".into());
            format!(
                "{word:<8} hour {:<4} Pass {pass:<3} Policy {policy}  Clock {clock}",
                hour_name(st, at.hour)
            )
        };
        for (slot, a) in &slots {
            let (at, pos) = **slot;
            if open != Some((a.pass, at.hour)) {
                if let Some((p, h)) = open {
                    lines.push(line(
                        hour_line("End of", DateHour::new(day, h), p),
                        LABEL,
                        None,
                        None,
                    ));
                }
                lines.push(line(hour_line("Start of", at, a.pass), LABEL, None, None));
                open = Some((a.pass, at.hour));
            }
            let key = a.key.map(|k| k.to_string()).unwrap_or_else(|| "?".into());
            let picked = a
                .key
                .map(|k| format!("Picked category {} level {}", k.cat, k.level))
                .unwrap_or_default();
            lines.push(line(
                format!(
                    " Position {} Hour {} Pass {}   {picked}",
                    pos + 1,
                    hour_name(st, at.hour),
                    a.pass
                ),
                BRIGHT,
                Some(**slot),
                None,
            ));
            let list = a
                .key
                .and_then(|k| st.policy.at(at).priorities.get(&k.cat))
                .unwrap_or(&empty);
            // The rounds end by saying what was scheduled, which the closing line below says
            // too; kept only when it also names a dropped rule or the override.
            for t in audit_rounds(a, list).into_iter().filter(|t| {
                let t = t.trim_start();
                !t.starts_with("scheduled") || t.contains(';') || t.contains("override")
            }) {
                let song = t
                    .split_whitespace()
                    .next()
                    .and_then(|w| juggler_core::SongId::new(w).ok())
                    .filter(|id| st.library.contains_key(id));
                lines.push(line(
                    format!("   {}", t.trim_start()),
                    BODY,
                    Some(**slot),
                    song,
                ));
            }
            let (text, style, song) = match a.outcome {
                Outcome::Placed(id) => (
                    format!("          ** Position {} scheduled {id}  {key} **", pos + 1),
                    BRIGHT,
                    Some(id),
                ),
                Outcome::Unscheduled(why) => (
                    format!(
                        "          ** Position {} not scheduled: {} **",
                        pos + 1,
                        match why {
                            Unscheduled::NoDepth => "no search depth",
                            Unscheduled::NoLevel => "no level to schedule",
                            Unscheduled::Rules => "every song failed an unbreakable rule",
                            Unscheduled::Timed => "left to the timing scheduler",
                        }
                    ),
                    WARN,
                    None,
                ),
            };
            lines.push(line(text, style, Some(**slot), song));
        }
        if let Some((p, h)) = open {
            lines.push(line(
                hour_line("End of", DateHour::new(day, h), p),
                LABEL,
                None,
                None,
            ));
        }
        AuditDay {
            day,
            lines,
            list: ListState::default(),
            find: AuditFind::default(),
        }
    }

    /// The next (or previous) position line whose position matches the find.
    fn seek(&mut self, st: &StationState, forward: bool) -> bool {
        let n = self.lines.len();
        let order: Vec<usize> = if forward {
            (self.list.cursor + 1..n).collect()
        } else {
            (0..self.list.cursor).rev().collect()
        };
        for i in order {
            let l = &self.lines[i];
            // A position's first line: the one that opens it.
            let first = l.slot.is_some() && (i == 0 || self.lines[i - 1].slot != l.slot);
            if first
                && let Some(s) = l.slot
                && self.find.matches(&s, &st.audits[&s])
            {
                self.list.cursor = i;
                return true;
            }
        }
        false
    }
}

impl Screen for AuditDay {
    fn section(&self) -> Section {
        Section::AuditTrail
    }
    fn title(&self) -> String {
        format!(
            "Audit trail for {} {}",
            self.day.weekday().label(),
            self.day
        )
    }
    fn status(&self, _: &StationState) -> String {
        "F5 finds a position, F4/F3 the next or previous; Enter opens the song on the line".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        match a {
            // The schedule summary for the day.
            Some(Action::Analysis) => Nav::Push(crate::screens::report::Report::boxed(
                "Schedule summary",
                juggler_core::policytools::schedule_summary(cx.st(), self.day, self.day),
            )),
            Some(Action::Back) => Nav::Pop,
            Some(Action::Find) => Nav::Prompt {
                label: "Find (cat= hour= pos= song= rule= unscheduled)".into(),
                value: String::new(),
                max: 60,
                id: 1,
            },
            Some(Action::FindNext) | Some(Action::FindPrev) => {
                if !self.seek(cx.st(), a == Some(Action::FindNext)) {
                    cx.say("No more matches");
                }
                Nav::Stay
            }
            Some(Action::Open) => match self.lines.get(self.list.cursor).and_then(|l| l.song) {
                Some(id) => Nav::Push(library::card(cx.st(), vec![id], 0)),
                None => Nav::Stay,
            },
            Some(a) => {
                self.list.act(a, self.lines.len());
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, _: u32, a: Answer) -> Nav {
        if let Answer::Text(t) = a {
            match AuditFind::parse(&t) {
                Ok(f) => {
                    self.find = f;
                    self.list.cursor = 0;
                    if !self.seek(cx.st(), true) {
                        cx.say("No matches");
                    }
                }
                Err(e) => cx.say(e),
            }
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let a = d.area;
        if self.lines.is_empty() {
            d.cv.text(a.x + 1, a.y + 1, "No automatic scheduling recorded.", DIM);
            return;
        }
        for (row, i) in self.list.visible(self.lines.len(), a.h).enumerate() {
            let l = &self.lines[i];
            let style = if i == self.list.cursor {
                crate::widgets::CURSOR
            } else {
                l.style
            };
            d.cv.text(a.x, a.y + row, &fit(&l.text, a.w), style);
        }
    }
}

// ------------------------------------------------------------------ recycle and no-repeat

/// Recycle settings.
#[derive(Debug)]
pub struct RecycleForm {
    /// The categories, a yes/no field each, in this order; then the hours and the options.
    cats: Vec<CatCode>,
    form: Form,
}

impl RecycleForm {
    fn new(st: &StationState) -> RecycleForm {
        let r = &st.recycle;
        let yn = |b: bool| if b { "yes" } else { "no" };
        let t = || Kind::Toggle(vec!["yes", "no"]);
        let cats: Vec<CatCode> = st.policy.categories.keys().copied().collect();
        let mut fields: Vec<Field> = cats
            .iter()
            .map(|c| {
                let name = format!("{c} {}", st.policy.categories[c].name);
                Field::new(&name, t(), yn(r.cats.contains(c)))
            })
            .collect();
        fields.extend([
            Field::new(
                "From hours (9-16)",
                Kind::Text(5),
                &format!("{}-{}", r.from.0, r.from.1),
            ),
            Field::new(
                "Into hours (0-5)",
                Kind::Text(5),
                &format!("{}-{}", r.into.0, r.into.1),
            ),
            Field::new("Dig past recycled songs", t(), yn(r.dig_past)),
            Field::new("Restore the stack afterwards", t(), yn(r.restore)),
            Field::new("Protect against recycled plays", t(), yn(r.protect_outside)),
            Field::new("Respect min/max separation", t(), yn(r.respect_during)),
        ]);
        RecycleForm {
            cats,
            form: Form::new(fields),
        }
    }

    fn read(&self, st: &StationState) -> Result<juggler_core::rotation::Recycle, String> {
        let range = |i: usize| -> Result<(u8, u8), String> {
            let v = self.form.get(i);
            v.split_once('-')
                .and_then(|(a, b)| {
                    let (a, b): (u8, u8) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
                    (a <= b && b < 24).then_some((a, b))
                })
                .ok_or("Hours like 9-16, within one day".to_string())
        };
        let y = |i: usize| self.form.get(i) == "yes";
        let n = self.cats.len();
        Ok(juggler_core::rotation::Recycle {
            on: st.recycle.on,
            cats: (0..n).filter(|i| y(*i)).map(|i| self.cats[i]).collect(),
            from: range(n)?,
            into: range(n + 1)?,
            dig_past: y(n + 2),
            restore: y(n + 3),
            protect_outside: y(n + 4),
            respect_during: y(n + 5),
        })
    }
}

impl Screen for RecycleForm {
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Recycle".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read(cx.st()) {
                Ok(r) => {
                    cx.commit(ChangeSet::one(Change::SetRecycle(Box::new(r))));
                    Nav::Pop
                }
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(Action::PickList) => Nav::Stay,
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn status(&self, _: &StationState) -> String {
        "Space: yes or no. From hours earlier in the day than into are yesterday's".into()
    }
    fn draw(&self, d: &mut Draw) {
        use crate::widgets::{Slot, SlotLook};
        // Each category with its yes or no on the left;
        // the hours on the right, and under a line, how the recycling is done.
        let a = d.area;
        let vx = 31;
        for y in a.y..a.y + a.h {
            d.cv.put(a.x + vx, y, '│', BODY);
        }
        d.cv.text(a.x + 1, a.y + 1, "Cat Category name   Recycle?", LABEL);
        let n = self.cats.len();
        let mut slots: Vec<Slot> = (0..n)
            .map(|i| Slot {
                field: i,
                label: (2, 2 + i),
                look: SlotLook::Plain,
                value: (22, 2 + i),
                width: 3,
            })
            .collect();
        let rx = vx + 3;
        for (k, (word, y)) in [("From hours", 1), ("into hours", 2)]
            .into_iter()
            .enumerate()
        {
            d.cv.text(a.x + rx, a.y + y, word, LABEL);
            slots.push(Slot {
                field: n + k,
                label: (0, 0),
                look: SlotLook::Hidden,
                value: (rx + 12, y),
                width: 6,
            });
        }
        d.cv.text(
            a.x + vx,
            a.y + 4,
            &format!("├{}", "─".repeat(a.w - vx - 1)),
            BODY,
        );
        d.cv.put(a.x + a.w, a.y + 4, '╢', BODY);
        for k in 0..4 {
            slots.push(Slot {
                field: n + 2 + k,
                label: (rx, 6 + k),
                look: SlotLook::Leader(32),
                value: (rx + 32, 6 + k),
                width: 4,
            });
        }
        self.form.draw_slots(&mut d.cv, a.x, a.y, &slots);
        let help = [
            "Recycling plays songs from one part of",
            "yesterday into hours when few heard them,",
            "so those hours take nothing from the",
            "stack and its turnover lasts longer.",
        ];
        for (i, l) in help.iter().enumerate() {
            d.cv.text_max(a.x + rx, a.y + 12 + i, l, BODY, a.w - rx - 1);
        }
    }
}

/// The no-repeat grid: up to two letters A–H an hour; hours sharing a letter in
/// a week are one period.
#[derive(Debug)]
pub struct NoRepeatGrid {
    grid: Grid,
    week_start: Weekday,
}

impl NoRepeatGrid {
    fn new(st: &StationState) -> NoRepeatGrid {
        let mut grid = Grid::week(2);
        grid.upper = true;
        grid.spaced = true;
        // The screen draws the hours itself, in the station's time style.
        grid.col_labels = vec![String::new(); 24];
        for d in 0..7 {
            for h in 0..24 {
                grid.cells[d][h] = juggler_store::rules_text::letters(st.no_repeat.cells[d][h]);
            }
        }
        NoRepeatGrid {
            grid,
            week_start: st.no_repeat.week_start,
        }
    }
}

impl Screen for NoRepeatGrid {
    fn section(&self) -> Section {
        Section::NoRepeatGrid
    }
    fn title(&self) -> String {
        "No-repeat".into()
    }
    fn status(&self, _: &StationState) -> String {
        format!(
            "Letters A–H; hours sharing one are a period. The week starts {}; F5 changes it",
            self.week_start.label()
        )
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut n = cx.st().no_repeat;
                for d in 0..7 {
                    for h in 0..24 {
                        match juggler_store::rules_text::parse_letters(&self.grid.cells[d][h]) {
                            Some(b) => n.cells[d][h] = b,
                            None => {
                                (self.grid.r, self.grid.c) = (d, h);
                                cx.say("Letters A–H, two at most");
                                return Nav::Stay;
                            }
                        }
                    }
                }
                n.week_start = self.week_start;
                cx.commit(ChangeSet::one(Change::SetNoRepeat(n)));
                Nav::Pop
            }
            Some(Action::WeekStart) => {
                self.week_start = Weekday::from_index((self.week_start.index() + 1) % 7);
                Nav::Stay
            }
            None if k
                .text
                .is_some_and(|c| !('A'..='H').contains(&c.to_ascii_uppercase())) =>
            {
                Nav::Stay
            }
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        // The week's first day over the grid, the hours in
        // the station's time style, and a rule under each day.
        let a = d.area;
        let (x, lw, cw) = (a.x + 1, 5, 3);
        let start = format!(
            "The week starts with {}",
            [
                "Monday",
                "Tuesday",
                "Wednesday",
                "Thursday",
                "Friday",
                "Saturday",
                "Sunday"
            ][self.week_start.index()]
        );
        d.cv.text(x + (a.w - start.len()) / 2, a.y + 1, &start, LABEL);
        // The grid, then a rule above each day and under the last, then the hours over it.
        self.grid.draw(&mut d.cv, x, a.y + 4, lw, cw, &|_, _| PANEL);
        for r in 0..=7 {
            d.cv.text(x + lw - 1, a.y + 4 + 2 * r, &"─".repeat(24 * cw), BODY);
        }
        crate::screens::draw_hour_heads(d, x + lw, a.y + 2, cw);
        let name = format!("{}   {}", d.st.info.call_letters, d.st.info.slogan);
        d.cv.text_max(x, a.y + 20, &name, BODY, a.w - 2);
    }
}
