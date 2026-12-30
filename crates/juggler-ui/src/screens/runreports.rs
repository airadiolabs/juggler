//! The day scheduler's report options (SPEC section 31): what a run files when it
//! ends, and whether the manual scheduler opens after it.

use juggler_core::analysis::{Range, Span};
use juggler_core::logformat::{self, Which};
use juggler_core::reports::{ArtistTitle, CompItem, Composition, artist_title, composition};
use juggler_core::{Change, ChangeSet, DateHour, StationState};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Ctx, Draw, Nav, Screen};
use crate::screens::centered;
use crate::widgets::{BODY, Field, Form, Kind, dialog};

/// (setting key, label, choices) in form order (Q-145).
const OPTIONS: [(&str, &str, &[&str]); 8] = [
    ("run_manual", "Manual scheduler", &["none", "after"]),
    ("run_summary", "Schedule summary", &["none", "file"]),
    ("run_worksheet", "Work sheet", &["none", "file"]),
    ("run_log", "Log", &["none", "file"]),
    (
        "run_titles",
        "Title analysis",
        &["none", "alphabetical", "by frequency", "both"],
    ),
    (
        "run_artists",
        "Artist analysis",
        &["none", "alphabetical", "by frequency", "both"],
    ),
    (
        "run_titles_by_artist",
        "Titles by artist",
        &["none", "file"],
    ),
    ("run_composition", "Schedule composition", &["none", "file"]),
];

fn get(st: &StationState, i: usize) -> &str {
    st.settings
        .get(OPTIONS[i].0)
        .map(String::as_str)
        .filter(|v| OPTIONS[i].2.contains(v))
        .unwrap_or(OPTIONS[i].2[0])
}

/// Open the manual scheduler after a run?
pub fn manual_after(st: &StationState) -> bool {
    get(st, 0) == "after"
}

/// The reports a run over `from`–`to` files: (file stem, lines).
pub fn after_run(st: &StationState, from: DateHour, to: DateHour) -> Vec<(String, Vec<String>)> {
    let range = Range {
        from,
        to,
        span: Span::Wrap,
    };
    let mut out = Vec::new();
    let lines = |t: String| t.lines().map(str::to_string).collect::<Vec<_>>();
    if get(st, 1) == "file" {
        out.push((
            "schedule-summary".into(),
            juggler_core::policytools::schedule_summary(st, from.date, to.date),
        ));
    }
    if get(st, 2) == "file" {
        out.push((
            "work-sheet".into(),
            lines(logformat::render(
                st,
                &st.log_formats,
                &range,
                Which::Worksheet,
                false,
            )),
        ));
    }
    if get(st, 3) == "file" {
        out.push((
            "log".into(),
            lines(logformat::render(
                st,
                &st.log_formats,
                &range,
                Which::Grid,
                false,
            )),
        ));
    }
    let sorts = |v: &str| match v {
        "alphabetical" => (true, false),
        "by frequency" => (false, true),
        "both" => (true, true),
        _ => (false, false),
    };
    let (ta, tf) = sorts(get(st, 4));
    let (aa, af) = sorts(get(st, 5));
    let by_artist = get(st, 6) == "file";
    for (stem, opts) in [
        (
            "title-analysis",
            ArtistTitle {
                title_alpha: ta,
                title_freq: tf,
                artist_alpha: false,
                artist_freq: false,
                titles_by_artist: false,
                separate_days: false,
            },
        ),
        (
            "artist-analysis",
            ArtistTitle {
                title_alpha: false,
                title_freq: false,
                artist_alpha: aa,
                artist_freq: af,
                titles_by_artist: false,
                separate_days: false,
            },
        ),
        (
            "titles-by-artist",
            ArtistTitle {
                title_alpha: false,
                title_freq: false,
                artist_alpha: false,
                artist_freq: false,
                titles_by_artist: by_artist,
                separate_days: false,
            },
        ),
    ] {
        let any = opts.title_alpha
            || opts.title_freq
            || opts.artist_alpha
            || opts.artist_freq
            || opts.titles_by_artist;
        if any {
            out.push((stem.into(), artist_title(st, opts, &range)));
        }
    }
    if get(st, 7) == "file" {
        out.push((
            "schedule-composition".into(),
            composition(
                st,
                &Composition {
                    combined: true,
                    per_code: CompItem::ALL.to_vec(),
                },
                &range,
            ),
        ));
    }
    out
}

pub fn options(st: &StationState) -> Box<dyn Screen> {
    Box::new(RunOptions {
        form: Form::new(
            OPTIONS
                .iter()
                .enumerate()
                .map(|(i, (_, label, choices))| {
                    Field::new(label, Kind::Toggle(choices.to_vec()), get(st, i))
                })
                .collect(),
        ),
    })
}

/// The report options window.
#[derive(Debug)]
pub struct RunOptions {
    form: Form,
}

impl Screen for RunOptions {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Report options".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Space changes a field. Reports are filed in reports/ beside the station. F2 saves".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut cs = ChangeSet::default();
                for (i, (key, ..)) in OPTIONS.iter().enumerate() {
                    let v = self.form.get(i);
                    if cx.st().settings.get(*key) != Some(&v) {
                        cs.push(Change::PutSetting {
                            key: key.to_string(),
                            value: v,
                        });
                    }
                }
                cx.commit(cs);
                cx.say("Report options saved");
                Nav::Pop
            }
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 64, 13);
        dialog(&mut d.cv, r, Some("Report options"));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 24);
        d.cv.text(
            r.x + 2,
            r.y + 11,
            "Print and file both write a text file (Q-145).",
            BODY,
        );
    }
}
