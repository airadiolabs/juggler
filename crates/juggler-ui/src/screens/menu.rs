//! Numbered menus. An option is chosen by its digit, the function key with the same number,
//! arrows plus Enter, or its first letter; the keys come from the profile (SPEC section 4).

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Ctx, Draw, Nav, Rect, Screen};
use crate::screens::{
    across, analysis, backup, browse, clocks, history, library, libutils, notes, packets, policy,
    printlog, reports, schedulers, songinfo, stations, themes, users, utilities,
};
use crate::theme::{Role, Style};
use juggler_core::analysis::Stat;

pub enum Target {
    Menu(&'static MenuDef),
    Open(fn(&mut Ctx) -> Nav),
}

pub struct MenuDef {
    pub section: Section,
    pub title: &'static str,
    pub options: &'static [(&'static str, &'static str, Target)],
}

/// Where a menu's options sit: one column, or two when there are more than five, the first
/// holding the larger half; the back key after the last option, as on a DOS menu screen.
struct Layout {
    /// Each option's column and row.
    at: Vec<(usize, usize)>,
    /// Where "Esc - Back" goes.
    back: (usize, usize),
    /// Width of the cursor bar, from the label.
    bar: usize,
}

/// Columns from an option's key to its label: "1. Library".
const KEY_W: usize = 3;

fn layout(def: &MenuDef, area: Rect) -> Layout {
    let n = def.options.len();
    // Menu::key's Left and Right count the columns the same way.
    let two = n > 5;
    let left = if two { (n + 2) / 2 } else { n };
    // Rows in the tallest column, counting the back line.
    let tall = if two { left.max(n - left + 1) } else { n + 1 };
    let usable = area.h.saturating_sub(3);
    let step = if tall * 2 - 1 <= usable { 2 } else { 1 };
    let y0 = area.y + 1 + usable.saturating_sub((tall - 1) * step + 1) / 2;
    let label_w = def.options.iter().map(|o| o.0.len()).max().unwrap_or(0);
    let bar = label_w + 4;
    let col_w = KEY_W + bar;
    let (x0, x1) = if two {
        let gap = area.w.saturating_sub(col_w * 2) / 3;
        (area.x + gap, area.x + gap * 2 + col_w)
    } else {
        (area.x + area.w.saturating_sub(col_w) / 2, 0)
    };
    let mut at = Vec::with_capacity(n);
    for i in 0..n {
        if i < left {
            at.push((x0, y0 + i * step));
        } else {
            at.push((x1, y0 + (i - left) * step));
        }
    }
    let back = if two {
        (x1, y0 + (n - left) * step)
    } else {
        (x0, y0 + n * step)
    };
    Layout { at, back, bar }
}

pub static MAIN: MenuDef = MenuDef {
    section: Section::MainMenu,
    title: "Main menu",
    options: &[
        (
            "Library",
            "songs, reorder, daypart grids, artists, packets",
            Target::Menu(&LIBRARY),
        ),
        (
            "Music policy",
            "categories, priorities, rules, dayparts, policies",
            Target::Menu(&POLICY),
        ),
        (
            "Clocks",
            "clocks, breaknotes, clock assignments",
            Target::Menu(&CLOCKS),
        ),
        (
            "Schedulers",
            "day, manual, not scheduled, unschedule, audit",
            Target::Menu(&SCHEDULERS),
        ),
        (
            "Utilities",
            "station parameters, import/export, repeat hours",
            Target::Menu(&UTILITIES),
        ),
        (
            "Analysis",
            "history, turnovers, library statistics, exposure",
            Target::Menu(&ANALYSIS),
        ),
        (
            "Print the log",
            "logs, work sheet, formats, automation files",
            Target::Open(printlog::open),
        ),
        (
            "Reports",
            "directories and report formats",
            Target::Open(reports::open),
        ),
        (
            "Backup/restore",
            "back up the station, restore a backup",
            Target::Menu(&BACKUP),
        ),
    ],
};

pub static BACKUP: MenuDef = MenuDef {
    section: Section::BackupMenu,
    title: "Backup/restore",
    options: &[
        (
            "Back up now",
            "the station as saved, to the backup directory",
            Target::Open(backup::back_up_now),
        ),
        (
            "Backup options",
            "where backups go and how many are kept",
            Target::Open(backup::options),
        ),
        (
            "Restore",
            "replace the station with a backup",
            Target::Open(backup::restore),
        ),
    ],
};

pub static ANALYSIS: MenuDef = MenuDef {
    section: Section::AnalysisMenu,
    title: "Analysis",
    options: &[
        (
            "Historical analysis",
            "where and how often songs and artists play",
            Target::Menu(&HISTORICAL),
        ),
        (
            "Projected turnovers",
            "rotation per category/level; calculator",
            Target::Open(analysis::turnovers),
        ),
        (
            "Library statistics",
            "how the library is coded, plain, weighted",
            Target::Menu(&LIBRARY_STATS),
        ),
        (
            "Category play analysis",
            "composition, supply and request",
            Target::Open(analysis::category_play),
        ),
        (
            "Category exposure",
            "each category/level's share of the clocks",
            Target::Open(analysis::exposure),
        ),
    ],
};

/// The Library statistics menu and its three submenus.
pub static LIBRARY_STATS: MenuDef = MenuDef {
    section: Section::LibraryStatsMenu,
    title: "Library statistics",
    options: &[
        (
            "Segue coding",
            "energy, mood, tempo, texture, BPM",
            Target::Menu(&SEGUE_STATS),
        ),
        (
            "Artist distribution",
            "an artist or an artist group across categories",
            Target::Menu(&ARTIST_STATS),
        ),
        (
            "Characteristic coding",
            "sound codes, roles, type, era, content, opener, runtime",
            Target::Menu(&CODE_STATS),
        ),
        (
            "Freshen computations",
            "the date range the weighted figures use",
            Target::Open(analysis::freshen),
        ),
    ],
};

pub static SEGUE_STATS: MenuDef = MenuDef {
    section: Section::SegueStatsMenu,
    title: "Segue coding analysis",
    options: &[
        (
            "Energy",
            "",
            Target::Open(|cx| analysis::stats_for(cx, Stat::Energy)),
        ),
        (
            "Mood",
            "",
            Target::Open(|cx| analysis::stats_for(cx, Stat::Mood)),
        ),
        (
            "Tempo",
            "",
            Target::Open(|cx| analysis::stats_for(cx, Stat::Tempo)),
        ),
        (
            "Texture",
            "",
            Target::Open(|cx| analysis::stats_for(cx, Stat::TextureStart)),
        ),
        (
            "Beats per minute",
            "",
            Target::Open(|cx| analysis::stats_for(cx, Stat::Bpm)),
        ),
    ],
};

pub static ARTIST_STATS: MenuDef = MenuDef {
    section: Section::ArtistStatsMenu,
    title: "Artist distribution",
    options: &[
        (
            "Artist",
            "one artist's songs across categories and levels",
            Target::Open(analysis::artist_distribution),
        ),
        (
            "Artist group",
            "",
            Target::Open(|cx| analysis::stats_for(cx, Stat::ArtistGroups)),
        ),
    ],
};

pub static CODE_STATS: MenuDef = MenuDef {
    section: Section::CodeStatsMenu,
    title: "Characteristic coding analysis",
    options: &[
        (
            "Sound code",
            "",
            Target::Open(|cx| analysis::stats_for(cx, Stat::SoundCodes)),
        ),
        (
            "Role",
            "",
            Target::Open(|cx| analysis::stats_for(cx, Stat::Roles)),
        ),
        (
            "Type",
            "",
            Target::Open(|cx| analysis::stats_for(cx, Stat::Type)),
        ),
        (
            "Era",
            "",
            Target::Open(|cx| analysis::stats_for(cx, Stat::Era)),
        ),
        (
            "Content",
            "",
            Target::Open(|cx| analysis::stats_for(cx, Stat::Content)),
        ),
        (
            "Opener",
            "",
            Target::Open(|cx| analysis::stats_for(cx, Stat::Opener)),
        ),
        ("Runtime", "", Target::Open(analysis::runtime_stats)),
        (
            "Media",
            "",
            Target::Open(|cx| analysis::stats_for(cx, Stat::Media)),
        ),
    ],
};

/// The Log formats menu, opened from Print the log with F4.
pub static LOG_FORMATS: MenuDef = MenuDef {
    section: Section::LogFormatsMenu,
    title: "Log formats",
    options: &[
        (
            "Format 1",
            "",
            Target::Open(|cx| printlog::format_parts(cx, 1)),
        ),
        (
            "Format 2",
            "",
            Target::Open(|cx| printlog::format_parts(cx, 2)),
        ),
        (
            "Format 3",
            "",
            Target::Open(|cx| printlog::format_parts(cx, 3)),
        ),
        (
            "Work sheet",
            "",
            Target::Open(|cx| printlog::format_parts(cx, 0)),
        ),
    ],
};

pub static HISTORICAL: MenuDef = MenuDef {
    section: Section::HistoricalMenu,
    title: "Historical analysis",
    options: &[
        (
            "History map",
            "dates and hours played",
            Target::Open(history::open),
        ),
        (
            "Frequency graph",
            "plays per date",
            Target::Open(analysis::frequency),
        ),
        (
            "Daypart distribution",
            "plays per weekday and daypart",
            Target::Open(analysis::dayparts),
        ),
        (
            "Most frequently played",
            "songs, artists, albums or titles ranked",
            Target::Open(analysis::most_played),
        ),
        (
            "Rotation history",
            "daypart and hour rotation per song",
            Target::Open(analysis::rotation),
        ),
        (
            "Artist/title analyses",
            "plays and closest separation",
            Target::Open(analysis::artist_title),
        ),
        (
            "Schedule composition",
            "hour by hour coding of the schedule",
            Target::Open(analysis::composition),
        ),
    ],
};

pub static LIBRARY: MenuDef = MenuDef {
    section: Section::LibraryMenu,
    title: "Library",
    // Library management.
    options: &[
        (
            "Add songs",
            "a new song card",
            Target::Open(library::add_song),
        ),
        (
            "Show/change",
            "find songs by ID, artist, title or category",
            Target::Open(library::search),
        ),
        (
            "Mass changer",
            "change up to 100 songs in one table",
            Target::Open(notes::mass_changer),
        ),
        (
            "Browse/conditional changer",
            "find songs by any field; change them",
            Target::Open(browse::open),
        ),
        (
            "Delete songs",
            "by ID, by category or a browse list",
            Target::Open(libutils::delete),
        ),
        (
            "Packet management",
            "packeted songs, target and current plays",
            Target::Open(packets::open),
        ),
        (
            "Theme management",
            "add, rename, delete; theme reports",
            Target::Open(themes::manage),
        ),
        (
            "Reorder a category/level",
            "the stack of a category/level",
            Target::Open(library::reorder),
        ),
        (
            "Library management utilities",
            "parameters, notes, artists",
            Target::Menu(&LIBRARY_UTILITIES),
        ),
    ],
};

pub static POLICY: MenuDef = MenuDef {
    section: Section::PolicyMenu,
    title: "Music policy",
    // Music policy: the rules in four groups of their own.
    options: &[
        (
            "Categories",
            "codes, names, search depth, pass order",
            Target::Open(policy::categories),
        ),
        (
            "Priorities",
            "the rule list of each category",
            Target::Open(policy::priorities),
        ),
        (
            "Rotation rules",
            "separation, play window, yesterday, dayparts",
            Target::Menu(&ROTATION_RULES),
        ),
        (
            "Segue rules",
            "energy, mood, tempo, texture, beats per minute",
            Target::Menu(&SEGUE_RULES),
        ),
        (
            "Artist/title/album rules",
            "separation, special artists, groups",
            Target::Menu(&ARTIST_RULES),
        ),
        (
            "Characteristic rules",
            "sound code, role, type, era, media",
            Target::Menu(&CHARACTERISTIC_RULES),
        ),
        (
            "Twofer/theme/timing",
            "songs the theme, twofer and timing runs use",
            Target::Open(themes::settings),
        ),
        (
            "Policy assignments",
            "which policy each hour uses; copy a policy",
            Target::Open(policy::assignments),
        ),
        (
            "Print rules/policies",
            "rules and policies to a text file",
            Target::Open(reports::print_setup),
        ),
    ],
};

pub static ROTATION_RULES: MenuDef = MenuDef {
    section: Section::RotationRulesMenu,
    title: "Rotation rules",
    options: &[
        (
            "Minimum-maximum separation",
            "how soon a song may come back",
            Target::Open(policy::min_max_separation),
        ),
        (
            "Rotation/play window",
            "other dayparts and hours, last play window",
            Target::Open(policy::play_window),
        ),
        (
            "Yesterday rules",
            "song, title and artist an hour either side",
            Target::Open(policy::yesterday_rules),
        ),
        (
            "Prior day rules",
            "the same for an earlier day",
            Target::Open(policy::prior_day_rules),
        ),
        (
            "AM/PM drive protection",
            "hours that may not repeat each other",
            Target::Open(policy::am_pm_drive),
        ),
        (
            "Define station dayparts",
            "daypart numbers; F5 regions",
            Target::Open(policy::dayparts),
        ),
        (
            "Standard dayparting",
            "daypart restriction grids",
            Target::Open(library::grids),
        ),
    ],
};

pub static SEGUE_RULES: MenuDef = MenuDef {
    section: Section::SegueRulesMenu,
    title: "Segue rules",
    options: &[
        (
            "Energy",
            "levels 1–5 in a row and in threes",
            Target::Open(policy::energy),
        ),
        (
            "Mood",
            "levels 1–5 in a row and in threes",
            Target::Open(policy::mood),
        ),
        (
            "Tempo",
            "which tempo may follow which",
            Target::Open(policy::tempo),
        ),
        (
            "Texture",
            "how a song may open after one ends",
            Target::Open(policy::texture),
        ),
        (
            "Beats per minute",
            "the difference allowed in each range",
            Target::Open(policy::bpm),
        ),
    ],
};

pub static ARTIST_RULES: MenuDef = MenuDef {
    section: Section::ArtistRulesMenu,
    title: "Artist rules",
    options: &[
        (
            "Artist/title/album separation",
            "hours and minutes between plays",
            Target::Open(policy::separation_rules),
        ),
        (
            "Special artist separation",
            "artists who need their own spacing",
            Target::Open(policy::special_artist),
        ),
        (
            "Artist group separation",
            "artists who count as one",
            Target::Open(policy::artist_group),
        ),
        (
            "Edit artist name/notes",
            "spelling and notes, everywhere at once",
            Target::Open(library::artists),
        ),
    ],
};

pub static CHARACTERISTIC_RULES: MenuDef = MenuDef {
    section: Section::CharacteristicRulesMenu,
    title: "Characteristic rules",
    options: &[
        (
            "Sound code",
            "codes in a row and spacing",
            Target::Open(policy::sound_code),
        ),
        (
            "Role",
            "roles in a row and spacing",
            Target::Open(policy::role),
        ),
        (
            "Type",
            "which type may follow which",
            Target::Open(policy::type_rule),
        ),
        (
            "Era",
            "which era may follow which",
            Target::Open(policy::era),
        ),
        (
            "Content quota",
            "songs with content each hour",
            Target::Open(policy::content_quota),
        ),
        (
            "Media protection",
            "the same medium back to back",
            Target::Open(policy::media_protection),
        ),
    ],
};

pub static CLOCKS: MenuDef = MenuDef {
    section: Section::ClocksMenu,
    title: "Clocks",
    // Clocks, less the talent planner (left out) and copying
    // clocks (between stations, under Utilities); breaknotes, which are often edited from
    // the clock, have an option of their own.
    options: &[
        (
            "Edit/delete clocks",
            "the clocks, by code",
            Target::Open(clocks::clocks),
        ),
        (
            "Add clocks",
            "a new clock by its code",
            Target::Open(clocks::add),
        ),
        (
            "Clock assignments",
            "nine 7 × 24 clock grids",
            Target::Open(clocks::assignment),
        ),
        (
            "Print clocks",
            "clocks and grids to a text file",
            Target::Open(reports::print_setup),
        ),
        (
            "Breaknotes",
            "shared breaknotes",
            Target::Open(clocks::breaknotes),
        ),
        (
            "Clock parameters",
            "grid rotation and dates",
            Target::Open(clocks::grid_schedule),
        ),
    ],
};

pub static SCHEDULERS: MenuDef = MenuDef {
    section: Section::SchedulersMenu,
    title: "Schedulers",
    options: &[
        (
            "Day scheduler",
            "schedule up to 7 days",
            Target::Open(schedulers::day),
        ),
        (
            "Manual scheduler",
            "edit one day",
            Target::Open(crate::screens::manual::open_today),
        ),
        (
            "Not scheduled",
            "empty positions by hour",
            Target::Open(schedulers::not_scheduled),
        ),
        (
            "Unscheduler",
            "take songs back out",
            Target::Open(schedulers::unscheduler),
        ),
        (
            "Audit trail",
            "why each position got its song",
            Target::Open(schedulers::audit),
        ),
    ],
};

/// Utilities, with each option in the place of the classic one doing the same job: station
/// parameters, the import/export interface, a print item, repeat hours, copying to other
/// stations; then the station list and users (Q-159).
pub static UTILITIES: MenuDef = MenuDef {
    section: Section::UtilitiesMenu,
    title: "Utilities",
    options: &[
        (
            "Station parameters",
            "identity, log window, display",
            Target::Open(utilities::parameters),
        ),
        (
            "Import/export",
            "songs and setup in; logs and plays out",
            Target::Menu(&IMPORT_EXPORT),
        ),
        (
            "Print setup",
            "rules, clocks, breaknotes and grids as text",
            Target::Open(reports::print_setup),
        ),
        (
            "Repeat hours",
            "copy scheduled hours to other dates",
            Target::Open(utilities::repeat),
        ),
        (
            "Other stations",
            "copy songs, clocks and hours between stations",
            Target::Menu(&OTHER_STATIONS),
        ),
        (
            "Stations",
            "open, add, copy, archive or delete stations",
            Target::Open(stations::open_list),
        ),
        (
            "Users",
            "names, passwords, rights on a shared station",
            Target::Open(users::open),
        ),
    ],
};

/// Utilities → Import/export: the interface item.
pub static IMPORT_EXPORT: MenuDef = MenuDef {
    section: Section::ImportExportMenu,
    title: "Import/export",
    options: &[
        (
            "Import",
            "songs from CSV, setup from TOML",
            Target::Open(utilities::import),
        ),
        ("Export", "logs to files", Target::Open(utilities::export)),
    ],
};

/// Utilities → Other stations (SPEC section 33).
pub static OTHER_STATIONS: MenuDef = MenuDef {
    section: Section::OtherStationsMenu,
    title: "Other stations",
    options: &[
        (
            "Copy songs",
            "by ID, by category or a browse list",
            Target::Open(across::songs),
        ),
        (
            "Copy clocks",
            "tagged clocks and their breaknotes",
            Target::Open(across::clocks),
        ),
        (
            "Simulcast or repeat",
            "scheduled hours, by song ID",
            Target::Open(across::hours),
        ),
    ],
};

/// Utilities → Library utilities (SPEC section 28, Q-135).
pub static LIBRARY_UTILITIES: MenuDef = MenuDef {
    section: Section::LibraryUtilitiesMenu,
    title: "Library management utilities",
    // Library management utilities.
    options: &[
        (
            "Library parameters",
            "ID type, diggable packets, address label",
            Target::Open(libutils::parameters),
        ),
        (
            "Custom field ordering",
            "the song card fields Tab visits, in order",
            Target::Open(songinfo::orders),
        ),
        (
            "Available ID numbers",
            "the song ID numbers not in use",
            Target::Open(libutils::available),
        ),
        (
            "Note reports",
            "the notes, with the songs and artists they are on",
            Target::Open(notes::reports),
        ),
        (
            "Edit artist name/notes",
            "spelling and notes, everywhere at once",
            Target::Open(library::artists),
        ),
    ],
};

pub struct Menu {
    def: &'static MenuDef,
    cursor: usize,
}

impl std::fmt::Debug for Menu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Menu({}, {})", self.def.title, self.cursor)
    }
}

/// The area an option enters, and the name others see (Q-113).
fn area(def: &MenuDef, i: usize) -> Option<(juggler_core::share::Kind, &'static str)> {
    use juggler_core::share::Kind;
    let name = def.options.get(i)?.0;
    // By name, not position, so that reordering a menu keeps each option's area.
    let kind = match (def.title, name) {
        ("Main menu", "Library" | "Music policy" | "Clocks" | "Print the log") => Kind::Edit,
        ("Main menu", "Analysis" | "Backup/restore") => Kind::Read,
        ("Schedulers", "Day scheduler" | "Manual scheduler" | "Unscheduler") => Kind::Schedule,
        ("Schedulers", "Not scheduled" | "Audit trail") => Kind::Read,
        ("Utilities", "Station parameters") => Kind::Edit,
        ("Utilities", "Repeat hours") => Kind::Schedule,
        ("Import/export", "Import") => Kind::Exclusive,
        ("Import/export", "Export") => Kind::Read,
        ("Backup/restore", "Restore") => Kind::Exclusive,
        _ => return None,
    };
    Some((kind, name))
}

impl Menu {
    pub fn main() -> Menu {
        Menu::of(&MAIN)
    }

    /// A menu opened from a screen rather than from another menu.
    pub fn of(def: &'static MenuDef) -> Menu {
        Menu { def, cursor: 0 }
    }

    fn open(&mut self, cx: &mut Ctx, i: usize) -> Nav {
        self.cursor = i;
        // Entering an area is checked against where the others are (SPEC section 22).
        if let Some((kind, name)) = area(self.def, i)
            && let Err(why) = cx.enter(juggler_core::share::Area::new(kind, name))
        {
            cx.say(why);
            return Nav::Stay;
        }
        match &self.def.options[i].2 {
            Target::Menu(def) => Nav::Push(Box::new(Menu { def, cursor: 0 })),
            Target::Open(f) => f(cx),
        }
    }
}

impl Screen for Menu {
    fn section(&self) -> Section {
        self.def.section
    }
    fn title(&self) -> String {
        self.def.title.into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let n = self.def.options.len();
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Up) => {
                self.cursor = (self.cursor + n - 1) % n;
                Nav::Stay
            }
            Some(Action::Down) => {
                self.cursor = (self.cursor + 1) % n;
                Nav::Stay
            }
            Some(Action::Home) => {
                self.cursor = 0;
                Nav::Stay
            }
            Some(Action::End) => {
                self.cursor = n - 1;
                Nav::Stay
            }
            // Across the columns of a two-column menu, to the same row or the nearest one.
            Some(Action::Right) if n > 5 => {
                let left = (n + 2) / 2;
                if self.cursor < left {
                    self.cursor = (self.cursor + left).min(n - 1);
                }
                Nav::Stay
            }
            Some(Action::Left) if n > 5 => {
                let left = (n + 2) / 2;
                if self.cursor >= left {
                    self.cursor -= left;
                }
                Nav::Stay
            }
            Some(Action::Open) => self.open(cx, self.cursor),
            Some(a) => match a.option_number().filter(|i| *i <= n) {
                Some(i) => self.open(cx, i - 1),
                None => Nav::Stay,
            },
            None => Nav::Stay,
        }
    }
    fn status(&self, _st: &juggler_core::StationState) -> String {
        // The highlighted option, said in full on the hint line.
        self.def
            .options
            .get(self.cursor)
            .map(|o| {
                if o.1.is_empty() {
                    o.0.to_string()
                } else {
                    format!("{}: {}", o.0, o.1)
                }
            })
            .unwrap_or_default()
    }
    fn draw(&self, d: &mut Draw) {
        let def = self.def;
        let main = std::ptr::eq(def, &MAIN);
        let a = d.area;
        // The main menu is a full screen of its own colour; the others are black.
        let (bg, label, key) = if main {
            (Role::Body, Role::White, Role::White)
        } else {
            (Role::ListBg, Role::Body, Role::White)
        };
        d.cv.fill(a.x, a.y, a.w, a.h, Style::new(label, bg));
        let l = layout(def, a);
        let option_keys = d.keymap.effective(def.section);
        let cursor = Style::new(Role::CursorFg, Role::CursorBg);
        for (i, (name, _, _)) in def.options.iter().enumerate() {
            let (x, y) = l.at[i];
            // The number shown is the option's first key in the profile, so the screen never
            // claims a key the profile does not bind.
            let k = option_keys
                .iter()
                .find(|(a, _)| a.option_number() == Some(i + 1))
                .map(|(_, c)| format!("{}.", c[0]))
                .unwrap_or_default();
            d.cv.text(x, y, &k, Style::new(key, bg));
            if i == self.cursor {
                d.cv.fill(x + KEY_W, y, l.bar, 1, cursor);
                d.cv.text(x + KEY_W, y, name, cursor);
            } else {
                d.cv.text(x + KEY_W, y, name, Style::new(label, bg));
            }
        }
        if let Some((_, chords)) = option_keys.iter().find(|(a, _)| *a == Action::Back) {
            let (x, y) = l.back;
            let k = chords[0].to_string();
            let kx = (x + KEY_W).saturating_sub(k.chars().count() + 3);
            d.cv.text(kx, y, &format!("{k} - "), Style::new(key, bg));
            let what = if main { "Exit" } else { "Back" };
            d.cv.text(x + KEY_W, y, what, Style::new(label, bg));
        }
        let foot = a.y + a.h - 1;
        // Who else is on the station, and where (SPEC section 22).
        if main && !d.others.is_empty() {
            let y = l.back.1 + 2;
            for (k, s) in d.others.iter().enumerate() {
                if y + k + 1 >= foot {
                    break;
                }
                let at = s
                    .area
                    .as_ref()
                    .map(|a| a.name.as_str())
                    .unwrap_or("at the menus");
                d.cv.text_max(
                    a.x + 2,
                    y + k,
                    &format!("{}: {at}", s.user),
                    Style::new(Role::Label, bg),
                    a.w.saturating_sub(4),
                );
            }
        }
    }
}

#[cfg(test)]
mod fit_tests {
    use super::*;
    use crate::grid::{MIN_COLS, MIN_ROWS};

    const ALL: [&MenuDef; 15] = [
        &MAIN,
        &BACKUP,
        &ANALYSIS,
        &HISTORICAL,
        &LIBRARY,
        &POLICY,
        &ROTATION_RULES,
        &SEGUE_RULES,
        &ARTIST_RULES,
        &CHARACTERISTIC_RULES,
        &CLOCKS,
        &SCHEDULERS,
        &UTILITIES,
        &OTHER_STATIONS,
        &LIBRARY_UTILITIES,
    ];

    /// On the 80 × 25 text screen, inside the frame, every menu's options and back line fit
    /// above its last row, no label runs into the next column, and each description fits the
    /// hint line.
    #[test]
    fn every_menu_fits_the_text_screen_unclipped() {
        let area = Rect {
            x: 1,
            y: 2,
            w: MIN_COLS - 2,
            h: MIN_ROWS - 3,
        };
        let mut wrong = Vec::new();
        for def in ALL {
            let l = layout(def, area);
            let foot = area.y + area.h - 1;
            for (i, (label, desc, _)) in def.options.iter().enumerate() {
                let (x, y) = l.at[i];
                if y >= foot || x + KEY_W + l.bar > area.x + area.w {
                    wrong.push(format!("{} / {label}: off the screen", def.title));
                }
                if label.len() + 2 + desc.len() > MIN_COLS - 16 {
                    wrong.push(format!("{} / {label}: \"{desc}\" too long", def.title));
                }
            }
            let (x0, _) = l.at[0];
            if let Some(&(x1, _)) = l.at.iter().find(|p| p.0 != x0)
                && x0 + KEY_W + l.bar >= x1
            {
                wrong.push(format!("{}: columns overlap", def.title));
            }
            if l.back.1 >= foot {
                wrong.push(format!("{}: back line off the screen", def.title));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}

#[cfg(test)]
mod frame_tests {
    use super::*;
    use crate::grid::{MIN_COLS, MIN_ROWS};
    use crate::testing::Harness;

    /// The frame round an 80 × 25 screen, or what broke it.
    fn frame_broken(g: &crate::grid::Grid) -> Option<String> {
        let (w, h) = (MIN_COLS, MIN_ROWS);
        let at = |x: usize, y: usize| g.get(x, y).map(|c| c.ch).unwrap_or(' ');
        let corners = [
            (0, 1, '╔'),
            (w - 1, 1, '╗'),
            (0, h - 1, '╚'),
            (w - 1, h - 1, '╝'),
        ];
        for (x, y, c) in corners {
            if at(x, y) != c {
                return Some(format!("corner ({x}, {y}) is {:?}", at(x, y)));
            }
        }
        // A divider across a screen may join the sides.
        for y in 2..h - 1 {
            for (x, join) in [(0, '╟'), (w - 1, '╢')] {
                if at(x, y) != '║' && at(x, y) != join {
                    return Some(format!("side ({x}, {y}) is {:?}", at(x, y)));
                }
            }
        }
        None
    }

    fn walk(def: &'static MenuDef, path: &mut Vec<String>, broken: &mut Vec<String>) {
        for (i, (label, _, target)) in def.options.iter().enumerate() {
            path.push((i + 1).to_string());
            match target {
                Target::Menu(sub) => walk(sub, path, broken),
                Target::Open(_) => {
                    let st = juggler_core::StationState::default();
                    let today = juggler_core::Date::from_ymd(2026, 10, 12).unwrap();
                    let mut h = Harness::new(st, today);
                    let keys: Vec<&str> = path.iter().map(String::as_str).collect();
                    h.keys(&keys);
                    if let Some(why) = frame_broken(&h.screen(MIN_COLS, MIN_ROWS)) {
                        broken.push(format!(
                            "{} ({}): {why}\n{}",
                            label,
                            path.join(" "),
                            h.screen(MIN_COLS, MIN_ROWS).text()
                        ));
                    }
                }
            }
            path.pop();
        }
    }

    /// Every screen a menu opens draws inside the frame on the 80 × 25 text screen.
    #[test]
    fn every_screen_keeps_the_frame() {
        let mut broken = Vec::new();
        walk(&MAIN, &mut Vec::new(), &mut broken);
        assert!(broken.is_empty(), "{}", broken.join("\n"));
    }
}
