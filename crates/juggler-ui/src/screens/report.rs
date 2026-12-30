//! A scrolling text report (SPEC section 17): the printed analyses. Left and
//! Right pan wide reports; F9 files the report as text, written by a job.

use std::sync::Arc;

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, JobId, JobUpdate, Nav, Screen};
use crate::widgets::{BODY, HEADER, ListState, fit};

pub const FILE_AS: u32 = 900;

/// The prompt for filing a report: a path in the current directory named for it and the date.
pub fn file_prompt(stem: &str, today: juggler_core::Date) -> Nav {
    let slug: String = stem
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    Nav::Prompt {
        label: "File as".into(),
        value: format!("./{}-{today}.txt", slug.trim_matches('-')),
        max: 200,
        id: FILE_AS,
    }
}

#[derive(Debug)]
struct Filed(Result<String, String>);

/// Write `lines` to `path` in a job (never on the input path, rule 2).
pub fn file_job(cx: &mut Ctx, path: String, lines: Vec<String>) -> JobId {
    cx.spawn(Box::new(move |post| {
        let mut text = lines.join("\n");
        text.push('\n');
        let r = std::fs::write(&path, text)
            .map(|_| format!("Filed {path}"))
            .map_err(|e| format!("{path}: {e}"));
        post(JobUpdate::Done(Arc::new(Filed(r))));
    }))
}

/// Say how a filing job ended, if `u` is its report.
pub fn filed(cx: &mut Ctx, job: &mut Option<JobId>, id: JobId, u: &JobUpdate) {
    if *job == Some(id)
        && let JobUpdate::Done(any) = u
    {
        *job = None;
        if let Some(Filed(r)) = any.downcast_ref::<Filed>() {
            match r {
                Ok(m) | Err(m) => cx.say(m.clone()),
            }
        }
    }
}

/// Pan offset for Left/Right on a wide text.
pub fn pan(pan: &mut usize, a: Action) -> bool {
    match a {
        Action::Left => *pan = pan.saturating_sub(10),
        Action::Right => *pan += 10,
        _ => return false,
    }
    true
}

pub fn shifted(s: &str, pan: usize) -> String {
    s.chars().skip(pan).collect()
}

#[derive(Debug)]
pub struct Report {
    title: String,
    lines: Vec<String>,
    list: ListState,
    pan: usize,
    job: Option<JobId>,
}

impl Report {
    pub fn boxed(title: impl Into<String>, lines: Vec<String>) -> Box<dyn Screen> {
        Box::new(Report {
            title: title.into(),
            lines,
            list: ListState::default(),
            pan: 0,
            job: None,
        })
    }
}

impl Screen for Report {
    fn section(&self) -> Section {
        Section::Report
    }
    fn title(&self) -> String {
        self.title.clone()
    }
    fn status(&self, _: &juggler_core::StationState) -> String {
        format!(
            "Line {}   Left/Right pan   F9 files the report",
            self.list.counter(self.lines.len())
        )
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let Some(a) = a else { return Nav::Stay };
        match a {
            Action::Back => Nav::Pop,
            Action::Export => file_prompt(&self.title, cx.env.today),
            a => {
                if !pan(&mut self.pan, a) {
                    self.list.act(a, self.lines.len());
                }
                Nav::Stay
            }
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
        let a = d.area;
        d.cv.fill(a.x, a.y, a.w, a.h, BODY);
        d.cv.text(a.x, a.y, &fit(&self.title, a.w), HEADER);
        let rows = a.h.saturating_sub(1);
        for (line, i) in self.list.visible(self.lines.len(), rows).enumerate() {
            let style = if i == self.list.cursor {
                crate::widgets::CURSOR
            } else {
                BODY
            };
            d.cv.text_max(
                a.x,
                a.y + 1 + line,
                &fit(&shifted(&self.lines[i], self.pan), a.w),
                style,
                a.w,
            );
        }
    }
}
