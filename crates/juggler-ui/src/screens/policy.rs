//! Music policy: categories, priorities, rule settings, station dayparts and policy
//! assignments. Every policy screen edits one of the nine policies; F3 / F4 move between them
//! (SPEC section 14).

use std::collections::BTreeMap;

use juggler_core::analysis::Stat;
use juggler_core::daypart::StationDayparts;
use juggler_core::policy::{
    Category, Dayparted, Depth, POLICIES, POLICY_NAME_MAX, PolicyGrid, PolicySet, PropKind,
    Proportion,
};
use juggler_core::rules::{
    EnergySettings, PriorityList, REGISTRY, RuleId, RuleRef, RuleSettings, SoundSettings, Spacing,
    TempoTable, info,
};
use juggler_core::{CatCode, Change, ChangeSet, LevelKey, StationState};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, Nav, Rect, Screen};
use crate::screens::centered;
use crate::widgets::{
    BODY, BRIGHT, CURSOR, DIM, Field, Form, Grid, Kind, LABEL, ListState, PANEL, PANEL_BRIGHT,
    dialog, draw_list, fit, panel,
};

pub fn categories(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(Categories::new(cx.st(), current_policy(cx))))
}
pub fn priorities(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(Priorities::new(cx.st(), current_policy(cx))))
}
pub fn assignments(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(PolicyGridScreen::new(&cx.st().policy.grid)))
}

// ------------------------------------------------------------------ policies

/// The policy the policy screens open on: the one last shown, kept while the app runs.
pub fn current_policy(cx: &Ctx) -> u8 {
    cx.env.policy
}

/// F3 / F4: the previous or next policy, wrapping.
pub fn stepped(cx: &mut Ctx, n: u8, a: Action) -> u8 {
    let n = match a {
        Action::PrevPolicy if n <= 1 => POLICIES,
        Action::PrevPolicy => n - 1,
        _ if n >= POLICIES => 1,
        _ => n + 1,
    };
    cx.env.policy = n;
    n
}

/// "Policy 2 Nights" for titles.
fn policy_name(st: &StationState, n: u8) -> String {
    let name = &st.policy.set(n).name;
    if name.is_empty() {
        format!("Policy {n}")
    } else {
        format!("Policy {n} {name}")
    }
}

/// The policy bar on the last row of `area`: the policy shown, then in brackets the
/// policies whose settings for this screen are identical; assigned ones bright, others dim.
fn policy_bar(d: &mut Draw, area: Rect, n: u8, same: &[u8]) {
    // As every rule screen ends: the station on the left; on the right the
    // policy and, each in its own place, the policies set the same, bright if they are used.
    let y = area.y + area.h - 1;
    d.cv.fill(area.x, y, area.w, 1, BODY);
    let station = format!("{}   {}", d.st.info.call_letters, d.st.info.slogan);
    d.cv.text_max(area.x + 1, y, &station, BODY, area.w / 2);
    let label = format!("{} (", policy_name(d.st, n));
    let width = label.chars().count() + 2 * POLICIES as usize;
    let mut x = (area.x + area.w)
        .saturating_sub(width + 1)
        .max(area.x + area.w / 2);
    x += d.cv.text_max(x, y, &label, BODY, area.x + area.w - x);
    for m in 1..=POLICIES {
        if x + 2 > area.x + area.w {
            break;
        }
        if same.contains(&m) {
            let style = if d.st.policy.grid.assigned(m) {
                BRIGHT
            } else {
                DIM
            };
            d.cv.text(x, y, &m.to_string(), style);
        }
        x += 2;
    }
    if x <= area.x + area.w {
        d.cv.text(x - 1, y, ")", BODY);
    }
}

/// The area above the policy bar.
fn above_bar(a: Rect) -> Rect {
    Rect {
        h: a.h.saturating_sub(1),
        ..a
    }
}

/// Policy-scoped changes re-addressed to another policy.
fn retarget(cs: &ChangeSet, to: u8) -> ChangeSet {
    let mut out = ChangeSet::default();
    for c in &cs.changes {
        out.push(match c.clone() {
            Change::SetDepth { key, depth, .. } => Change::SetDepth {
                policy: to,
                key,
                depth,
            },
            Change::SetProportion { cat, prop, .. } => Change::SetProportion {
                policy: to,
                cat,
                prop,
            },
            Change::SetDayparted { cat, handling, .. } => Change::SetDayparted {
                policy: to,
                cat,
                handling,
            },
            Change::SetPriority { cat, list, .. } => Change::SetPriority {
                policy: to,
                cat,
                list,
            },
            _ => continue,
        });
    }
    out
}

fn list_numbers(v: &[u8]) -> String {
    v.iter()
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Ask whether a change should go to the policies that were identical before it.
/// Only policies assigned somewhere in the grid are offered (Q-67).
fn ask_copy(others: &[u8]) -> Nav {
    Nav::Confirm {
        text: format!(
            "This was set the same in policy {}. Copy the change there too?",
            list_numbers(others)
        ),
        id: COPY_SAME,
    }
}

/// Confirmation id shared by the policy screens for "copy the change to identical policies".
const COPY_SAME: u32 = 90;

/// One rule screen's share of the rule settings, for "identical" and for copying a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    MinSep,
    MaxSep,
    PlayWindow,
    Cutoff,
    /// Yesterday song, title, artist; prior day song, title, artist.
    DayBack(usize),
    PriorDays,
    AmPm,
    Artist(usize),
    Title(usize),
    Album(usize),
    Special,
    Group(usize),
    Sound(usize),
    Role(usize),
    Energy(usize),
    Mood(usize),
    Tempo(usize),
    Texture(usize),
    Bpm(usize),
    Kind(usize),
    Era(usize),
    Content,
}

fn day_back(r: &RuleSettings, i: usize) -> &std::collections::BTreeMap<CatCode, u32> {
    match i {
        0 => &r.yesterday,
        1 => &r.yesterday_title,
        2 => &r.yesterday_artist,
        i => &r.prior_day[i - 3],
    }
}

fn day_back_mut(r: &mut RuleSettings, i: usize) -> &mut std::collections::BTreeMap<CatCode, u32> {
    match i {
        0 => &mut r.yesterday,
        1 => &mut r.yesterday_title,
        2 => &mut r.yesterday_artist,
        i => &mut r.prior_day[i - 3],
    }
}

fn part_eq(p: Part, a: &RuleSettings, b: &RuleSettings) -> bool {
    match p {
        Part::MinSep => a.min_separation == b.min_separation,
        Part::MaxSep => a.max_separation == b.max_separation,
        Part::PlayWindow => a.play_window == b.play_window,
        Part::Cutoff => a.history_cutoff == b.history_cutoff,
        Part::DayBack(i) => day_back(a, i) == day_back(b, i),
        Part::PriorDays => a.prior_days == b.prior_days,
        Part::AmPm => a.am_pm == b.am_pm,
        Part::Artist(i) => a.artist[i] == b.artist[i],
        Part::Title(i) => a.title[i] == b.title[i],
        Part::Album(i) => a.album[i] == b.album[i],
        Part::Special => a.special_artist == b.special_artist,
        Part::Group(i) => a.artist_group[i] == b.artist_group[i],
        Part::Sound(i) => a.sound[i] == b.sound[i],
        Part::Role(i) => a.role[i] == b.role[i],
        Part::Energy(i) => a.energy[i] == b.energy[i],
        Part::Mood(i) => a.mood[i] == b.mood[i],
        Part::Tempo(i) => a.tempo[i] == b.tempo[i],
        Part::Texture(i) => a.texture[i] == b.texture[i],
        Part::Bpm(i) => a.bpm[i] == b.bpm[i],
        Part::Kind(i) => a.kind[i] == b.kind[i],
        Part::Era(i) => a.era[i] == b.era[i],
        Part::Content => a.content == b.content,
    }
}

fn copy_part(p: Part, from: &RuleSettings, to: &mut RuleSettings) {
    match p {
        Part::MinSep => to.min_separation = from.min_separation.clone(),
        Part::MaxSep => to.max_separation = from.max_separation.clone(),
        Part::PlayWindow => to.play_window = from.play_window.clone(),
        Part::Cutoff => to.history_cutoff = from.history_cutoff.clone(),
        Part::DayBack(i) => *day_back_mut(to, i) = day_back(from, i).clone(),
        Part::PriorDays => to.prior_days = from.prior_days,
        Part::AmPm => to.am_pm = from.am_pm,
        Part::Artist(i) => to.artist[i] = from.artist[i].clone(),
        Part::Title(i) => to.title[i] = from.title[i].clone(),
        Part::Album(i) => to.album[i] = from.album[i].clone(),
        Part::Special => to.special_artist = from.special_artist.clone(),
        Part::Group(i) => to.artist_group[i] = from.artist_group[i].clone(),
        Part::Sound(i) => to.sound[i] = from.sound[i].clone(),
        Part::Role(i) => to.role[i] = from.role[i].clone(),
        Part::Energy(i) => to.energy[i] = from.energy[i],
        Part::Mood(i) => to.mood[i] = from.mood[i],
        Part::Tempo(i) => to.tempo[i] = from.tempo[i].clone(),
        Part::Texture(i) => to.texture[i] = from.texture[i].clone(),
        Part::Bpm(i) => to.bpm[i] = from.bpm[i].clone(),
        Part::Kind(i) => to.kind[i] = from.kind[i].clone(),
        Part::Era(i) => to.era[i] = from.era[i].clone(),
        Part::Content => to.content = from.content,
    }
}

fn same_part(st: &StationState, n: u8, p: Part) -> Vec<u8> {
    let mine = &st.policy.set(n).rules;
    (1..=POLICIES)
        .filter(|m| part_eq(p, &st.policy.set(*m).rules, mine))
        .collect()
}

/// Save new rule settings for policy `n`. If other policies had this part set identically,
/// returns the change that copies the new part to them, for the caller to offer.
fn save_rules(cx: &mut Ctx, n: u8, p: Part, new: RuleSettings) -> Option<(Vec<u8>, ChangeSet)> {
    let others: Vec<u8> = same_part(cx.st(), n, p)
        .into_iter()
        .filter(|m| *m != n && cx.st().policy.grid.assigned(*m))
        .collect();
    let changed = !part_eq(p, &cx.st().policy.set(n).rules, &new);
    let mut cs = ChangeSet::default();
    for m in &others {
        let mut r = cx.st().policy.set(*m).rules.clone();
        copy_part(p, &new, &mut r);
        cs.push(Change::SetRuleSettings {
            policy: *m,
            rules: Box::new(r),
        });
    }
    cx.commit(ChangeSet::one(Change::SetRuleSettings {
        policy: n,
        rules: Box::new(new),
    }));
    (changed && !others.is_empty()).then_some((others, cs))
}
pub fn dayparts(cx: &mut Ctx) -> Nav {
    let mut grid = Grid::week(1);
    for d in 0..7 {
        for h in 0..24 {
            let v = cx.st().dayparts.cells[d][h];
            grid.cells[d][h] = if v == 0 { String::new() } else { v.to_string() };
        }
    }
    Nav::Push(Box::new(Dayparts { grid }))
}

// ------------------------------------------------------------------ categories

/// The categories screen, edited in place: a row for each of the station's twenty
/// categories, with its code, name, and for each level a proportion and a search depth. The
/// songs per level and per category are counted beside them and cannot be typed over.
#[derive(Debug)]
pub struct Categories {
    policy: u8,
    /// The saved category on each row; rows past the end are blank.
    codes: Vec<CatCode>,
    grid: Grid,
    pending: Option<ChangeSet>,
    /// The dayparted song handling window over the levels, while it is open.
    dayparted: Option<DaypartedWindow>,
    /// The copy to identical policies asked for came from the dayparted window.
    dayparted_copy: bool,
}

/// Each saved category's handling, as edited, and the row the cursor is on.
#[derive(Debug)]
struct DaypartedWindow {
    handling: Vec<Dayparted>,
    r: usize,
}
/// Rows on the screen: the most categories a station holds (Q-33).
const CATEGORY_ROWS: usize = 20;
const CATEGORY_NAME_MAX: usize = 16;
/// Grid columns: code, name, then proportion and depth for each level.
const COL_NAME: usize = 1;
const COL_LEVELS: usize = 2;

/// A category's settings in one policy: depth per level, proportions, dayparted handling.
type CatPart = ([Option<Depth>; 3], Option<Proportion>, Dayparted);

fn cat_part(set: &PolicySet, c: CatCode) -> CatPart {
    (
        [1, 2, 3].map(|l| set.depth.get(&LevelKey::new(c, l)).copied()),
        set.proportions.get(&c).copied(),
        set.dayparted.get(&c).copied().unwrap_or_default(),
    )
}

/// What the categories screen compares across policies: every category's part.
fn categories_part(st: &StationState, set: &PolicySet) -> Vec<CatPart> {
    st.policy
        .categories
        .keys()
        .map(|c| cat_part(set, *c))
        .collect()
}

pub fn proportion_text(p: Option<&Proportion>) -> String {
    match p {
        None => "-".into(),
        Some(p) => {
            let v: Vec<String> = p
                .levels
                .iter()
                .map(|n| if *n == 0 { "".into() } else { n.to_string() })
                .collect();
            let mark = match p.kind {
                PropKind::Percent => "%",
                PropKind::Turnover => "#",
            };
            format!("{}{mark}", v.join("/").trim_end_matches('/'))
        }
    }
}

fn depth_cell(d: Option<&Depth>) -> String {
    match d {
        Some(Depth::Count(n)) => format!("{n}#"),
        Some(d) => d.to_string(),
        None => String::new(),
    }
}

/// A depth as typed: a count, with or without its `#`, or a percentage.
fn depth_typed(s: &str) -> Result<Option<Depth>, String> {
    Depth::parse(s.trim().trim_end_matches('#'))
}

/// The proportion typed across a row's three levels. Level 1's mark, `%` or `#`, says which
/// kind all three are; a row without one is in percentages.
fn proportion_typed(cells: [&str; 3]) -> Result<Option<Proportion>, String> {
    let mut levels = [0u8; 3];
    for (l, v) in levels.iter_mut().zip(cells) {
        let n = v.trim().trim_end_matches(['%', '#']);
        if n.is_empty() {
            continue;
        }
        *l = n
            .parse::<u8>()
            .ok()
            .filter(|n| *n <= 100)
            .ok_or("A proportion is 0–100, then % or #")?;
    }
    if levels.iter().all(|n| *n == 0) {
        return Ok(None);
    }
    let mark = |c: &str| c.trim().chars().last().filter(|m| *m == '%' || *m == '#');
    let kind = match mark(cells[0]).or_else(|| cells.iter().find_map(|c| mark(c))) {
        Some('#') => PropKind::Turnover,
        _ => PropKind::Percent,
    };
    Ok(Some(Proportion { kind, levels }))
}

impl Categories {
    fn new(st: &StationState, policy: u8) -> Categories {
        let codes: Vec<CatCode> = st.policy.categories.keys().copied().collect();
        let mut grid = Grid::new(
            (0..CATEGORY_ROWS).map(|_| String::new()).collect(),
            (0..COL_LEVELS + 6).map(|_| String::new()).collect(),
            4,
        );
        grid.maxes = vec![1, CATEGORY_NAME_MAX, 4, 4, 4, 4, 4, 4];
        let mut c = Categories {
            policy,
            codes,
            grid,
            pending: None,
            dayparted: None,
            dayparted_copy: false,
        };
        c.grid.cells = c.cells(st);
        c
    }

    /// The rows as saved.
    fn cells(&self, st: &StationState) -> Vec<Vec<String>> {
        let set = st.policy.set(self.policy);
        (0..CATEGORY_ROWS)
            .map(|r| {
                let Some(c) = self.codes.get(r) else {
                    return vec![String::new(); COL_LEVELS + 6];
                };
                let mut row = vec![c.to_string(), st.policy.categories[c].name.clone()];
                let prop = set.proportions.get(c);
                for l in 0..3u8 {
                    row.push(
                        prop.map(|p| p.levels[l as usize])
                            .filter(|n| *n > 0)
                            .map(|n| match prop.unwrap().kind {
                                PropKind::Percent => format!("{n}%"),
                                PropKind::Turnover => format!("{n}#"),
                            })
                            .unwrap_or_default(),
                    );
                    row.push(depth_cell(set.depth.get(&LevelKey::new(*c, l + 1))));
                }
                row
            })
            .collect()
    }

    fn dirty(&self, st: &StationState) -> bool {
        self.grid.cells != self.cells(st)
    }

    fn songs(st: &StationState, c: CatCode) -> usize {
        st.library.values().filter(|s| s.category == c).count()
    }

    /// The rows read back: the station's changes (categories added, renamed or deleted) and
    /// this policy's (depths and proportions), or the cell at fault and why.
    #[allow(clippy::type_complexity)]
    fn read(&self, st: &StationState) -> Result<(ChangeSet, ChangeSet), ((usize, usize), String)> {
        let set = st.policy.set(self.policy);
        let (mut station, mut policy) = (ChangeSet::default(), ChangeSet::default());
        let mut seen: Vec<CatCode> = Vec::new();
        let mut put: Vec<Category> = Vec::new();
        for (r, row) in self.grid.cells.iter().enumerate() {
            let old = self.codes.get(r).copied();
            let typed = row[0].trim();
            if typed.is_empty() {
                if let Some(o) = old {
                    let n = Self::songs(st, o);
                    if n > 0 {
                        return Err(((r, 0), format!("Category {o} still has {n} songs")));
                    }
                    station.push(Change::RemoveCategory(o));
                } else if row[1..].iter().any(|c| !c.trim().is_empty()) {
                    return Err(((r, 0), "Type the category's code first".into()));
                }
                continue;
            }
            let code = CatCode::parse(typed).map_err(|e| ((r, 0), e.to_string()))?;
            if seen.contains(&code) {
                return Err(((r, 0), format!("Category {code} is on the screen already")));
            }
            seen.push(code);
            let was = old.and_then(|o| st.policy.categories.get(&o));
            if let Some(o) = old
                && o != code
            {
                let n = Self::songs(st, o);
                if n > 0 {
                    return Err((
                        (r, 0),
                        format!("Category {o} has {n} songs; its code cannot change"),
                    ));
                }
                station.push(Change::RemoveCategory(o));
            }
            let name = row[COL_NAME].trim().to_string();
            let same = was.is_some_and(|c| c.code == code && c.name == name);
            if !same {
                put.push(Category {
                    code,
                    name,
                    display_order: was.map(|c| c.display_order).unwrap_or(r as u16 + 1),
                    pass: was.and_then(|c| c.pass),
                });
            }
            let fresh = was.is_none_or(|c| c.code != code);
            for l in 0..3u8 {
                let col = COL_LEVELS + 2 * l as usize + 1;
                let depth = depth_typed(&row[col]).map_err(|e| ((r, col), e))?;
                let key = LevelKey::new(code, l + 1);
                if fresh || set.depth.get(&key).copied() != depth {
                    policy.push(Change::SetDepth {
                        policy: self.policy,
                        key,
                        depth,
                    });
                }
            }
            let cells = [0, 2, 4].map(|i| row[COL_LEVELS + i].as_str());
            let prop = proportion_typed(cells).map_err(|e| ((r, COL_LEVELS), e.to_string()))?;
            if fresh || set.proportions.get(&code).copied() != prop {
                policy.push(Change::SetProportion {
                    policy: self.policy,
                    cat: code,
                    prop,
                });
            }
        }
        if seen.len() > CATEGORY_ROWS {
            return Err(((0, 0), "A station has at most 20 categories (Q-33)".into()));
        }
        station
            .changes
            .extend(put.into_iter().map(Change::PutCategory));
        Ok((station, policy))
    }

    fn save(&mut self, cx: &mut Ctx) -> Nav {
        let (station, policy) = match self.read(cx.st()) {
            Ok(v) => v,
            Err(((r, c), e)) => {
                (self.grid.r, self.grid.c) = (r, c);
                cx.say(e);
                return Nav::Stay;
            }
        };
        for p in &policy.changes {
            if let Change::SetProportion {
                prop: Some(p), cat, ..
            } = p
                && p.kind == PropKind::Percent
            {
                let sum: u32 = p.levels.iter().map(|n| *n as u32).sum();
                if sum != 100 {
                    cx.say(format!(
                        "{cat}'s percentages add to {sum}; they are scaled to 100"
                    ));
                }
            }
        }
        // Policies that had the categories set identically may take the change too.
        let st = cx.st();
        let mine = categories_part(st, st.policy.set(self.policy));
        let others: Vec<u8> = (1..=POLICIES)
            .filter(|m| {
                *m != self.policy
                    && st.policy.grid.assigned(*m)
                    && categories_part(st, st.policy.set(*m)) == mine
            })
            .collect();
        if !station.changes.is_empty() {
            cx.commit(station);
        }
        if policy.changes.is_empty() {
            return Nav::Pop;
        }
        cx.commit(policy.clone());
        if !others.is_empty() {
            let mut copy = ChangeSet::default();
            for m in &others {
                copy.changes.extend(retarget(&policy, *m).changes);
            }
            self.pending = Some(copy);
            return ask_copy(&others);
        }
        Nav::Pop
    }

    /// The dayparted window's keys: Up and Down move between the categories, Space and Left/Right
    /// change the handling, F2 saves, Esc closes it.
    fn dayparted_key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        let Some(w) = self.dayparted.as_mut() else {
            return Nav::Stay;
        };
        let n = w.handling.len();
        let step = |w: &mut DaypartedWindow, by: usize| {
            let h = &mut w.handling[w.r];
            let at = Dayparted::ALL.iter().position(|d| d == h).unwrap_or(0);
            *h = Dayparted::ALL[(at + by) % Dayparted::ALL.len()];
        };
        match a {
            Some(Action::Back) => self.dayparted = None,
            Some(Action::Up) => w.r = w.r.saturating_sub(1),
            Some(Action::Down) => w.r = (w.r + 1).min(n.saturating_sub(1)),
            Some(Action::Home | Action::FirstRow) => w.r = 0,
            Some(Action::End | Action::LastRow) => w.r = n.saturating_sub(1),
            Some(Action::Right) if n > 0 => step(w, 1),
            Some(Action::Left) if n > 0 => step(w, Dayparted::ALL.len() - 1),
            None if k.text == Some(' ') && n > 0 => step(w, 1),
            Some(Action::Commit) => return self.save_dayparted(cx),
            _ => {}
        }
        Nav::Stay
    }

    /// Save the window's handling for this policy, then offer it to the policies that had the
    /// categories set identically.
    fn save_dayparted(&mut self, cx: &mut Ctx) -> Nav {
        let Some(w) = self.dayparted.take() else {
            return Nav::Stay;
        };
        let st = cx.st();
        let set = st.policy.set(self.policy);
        let mut cs = ChangeSet::default();
        for (c, h) in self.codes.iter().zip(&w.handling) {
            if set.dayparted.get(c).copied().unwrap_or_default() != *h {
                cs.push(Change::SetDayparted {
                    policy: self.policy,
                    cat: *c,
                    handling: *h,
                });
            }
        }
        if cs.changes.is_empty() {
            return Nav::Stay;
        }
        let mine = categories_part(st, set);
        let others: Vec<u8> = (1..=POLICIES)
            .filter(|m| {
                *m != self.policy
                    && st.policy.grid.assigned(*m)
                    && categories_part(st, st.policy.set(*m)) == mine
            })
            .collect();
        cx.commit(cs.clone());
        cx.say("Dayparted song handling saved");
        if others.is_empty() {
            return Nav::Stay;
        }
        let mut copy = ChangeSet::default();
        for m in &others {
            copy.changes.extend(retarget(&cs, *m).changes);
        }
        self.pending = Some(copy);
        self.dayparted_copy = true;
        ask_copy(&others)
    }
}

impl Screen for Categories {
    fn section(&self) -> Section {
        Section::Categories
    }
    fn title(&self) -> String {
        "Categories".into()
    }
    fn status(&self, _: &StationState) -> String {
        if self.dayparted.is_some() {
            return "Dayparted songs: Space changes the handling; F2 saves, Esc leaves".into();
        }
        match self.grid.c {
            0 => "A letter or digit; clear an empty category's code to delete it".into(),
            COL_NAME => "The category's name".into(),
            c if (c - COL_LEVELS).is_multiple_of(2) => {
                "Proportion: a number, then % for percentages or # for turnover ratios".into()
            }
            _ => "Depth: 3# or 25%, blank none".into(),
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        if self.dayparted.is_some() {
            return self.dayparted_key(cx, a, k);
        }
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => self.save(cx),
            Some(Action::Analysis) => crate::screens::analysis::turnovers(cx),
            Some(
                Action::PrevPolicy | Action::NextPolicy | Action::Dayparted | Action::PassOrder,
            ) if self.dirty(cx.st()) => {
                cx.say("F2 saves the changes first, or Esc leaves them");
                Nav::Stay
            }
            Some(a @ (Action::PrevPolicy | Action::NextPolicy)) => {
                let n = stepped(cx, self.policy, a);
                let (r, c) = (self.grid.r, self.grid.c);
                *self = Categories::new(cx.st(), n);
                (self.grid.r, self.grid.c) = (r, c);
                Nav::Stay
            }
            Some(Action::PassOrder) => crate::screens::schedulers::pass_order(cx),
            Some(Action::Dayparted) => {
                let set = cx.st().policy.set(self.policy);
                let handling: Vec<Dayparted> = self
                    .codes
                    .iter()
                    .map(|c| set.dayparted.get(c).copied().unwrap_or_default())
                    .collect();
                let r = self.grid.r.min(handling.len().saturating_sub(1));
                self.dayparted = Some(DaypartedWindow { handling, r });
                Nav::Stay
            }
            None => {
                let Some(ch) = k.text else {
                    return Nav::Stay;
                };
                let col = self.grid.c;
                let fits = match col {
                    0 => ch.is_ascii_alphanumeric() || ch == ' ',
                    COL_NAME => !ch.is_control(),
                    _ => ch.is_ascii_digit() || ch == '%' || ch == '#',
                };
                if !fits {
                    return Nav::Stay;
                }
                if ch == ' ' {
                    // Space over a code deletes it; in a name it is a space.
                    let cell = &mut self.grid.cells[self.grid.r][col];
                    if col == 0 {
                        cell.clear();
                    } else if cell.chars().count() < CATEGORY_NAME_MAX {
                        cell.push(' ');
                    }
                    return Nav::Stay;
                }
                self.grid.upper = col != COL_NAME;
                self.grid.act(a, k);
                Nav::Stay
            }
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if id == COPY_SAME && std::mem::take(&mut self.dayparted_copy) {
            // From the dayparted window: the categories stay on screen.
            if a == Answer::Yes
                && let Some(cs) = self.pending.take()
            {
                cx.commit(cs);
            }
            return Nav::Stay;
        }
        answer_copy(cx, id, a, &mut self.pending)
    }
    fn draw(&self, d: &mut Draw) {
        // For each level its proportion, search depth and
        // song count, then the category's total, and at the foot the station, the policy and
        // the station's total.
        let st = d.st;
        let a = above_bar(d.area);
        let count = |r: usize, l: u8| {
            self.codes
                .get(r)
                .filter(|c| self.grid.cells[r][0] == c.to_string())
                .and_then(|c| st.stacks.get(&LevelKey::new(*c, l)))
                .map(|s| s.len())
                .unwrap_or(0)
        };
        let x = a.x;
        let level_x = |l: usize| x + 22 + 17 * l;
        let rule = |cv: &mut crate::grid::Canvas, y: usize| {
            for l in 0..4 {
                cv.text(level_x(l) - 1, y, "│", BODY);
            }
        };
        for l in 0..3 {
            d.cv.text(level_x(l) + 4, a.y, &format!("Level {}", l + 1), LABEL);
            d.cv.text(level_x(l), a.y + 1, "Prop Depth Count", LABEL);
        }
        d.cv.text(level_x(3), a.y, "Cat", LABEL);
        d.cv.text(level_x(3), a.y + 1, "Total", LABEL);
        d.cv.text(x + 1, a.y + 1, "Cat Category name", LABEL);
        rule(&mut d.cv, a.y);
        rule(&mut d.cv, a.y + 1);
        let rows = a.h.saturating_sub(2).max(1);
        let first = (self.grid.r + 1).saturating_sub(rows);
        for (i, r) in (first..CATEGORY_ROWS.min(first + rows)).enumerate() {
            let y = a.y + 2 + i;
            let cells = &self.grid.cells[r];
            let style = |c: usize| {
                if (r, c) == (self.grid.r, self.grid.c) {
                    CURSOR
                } else {
                    BRIGHT
                }
            };
            d.cv.text(x + 2, y, &fit(&cells[0], 1), style(0));
            d.cv.text(x + 4, y, &fit(&cells[1], CATEGORY_NAME_MAX), style(1));
            for l in 0..3 {
                let lx = level_x(l);
                let (p, dp) = (COL_LEVELS + 2 * l, COL_LEVELS + 2 * l + 1);
                d.cv.text(lx, y, &format!("{:>4}", cells[p]), style(p));
                d.cv.text(lx + 5, y, &format!("{:>5}", cells[dp]), style(dp));
                let n = count(r, l as u8 + 1);
                if n > 0 {
                    d.cv.text(lx + 11, y, &format!("{n:>5}"), BODY);
                }
            }
            let total: usize = (1..=3).map(|l| count(r, l)).sum();
            if !cells[0].is_empty() {
                d.cv.text(level_x(3), y, &format!("{total:>5}"), BODY);
            }
            rule(&mut d.cv, y);
        }
        if let Some(w) = &self.dayparted {
            // Over levels 1 and 2, each field beside its category's row.
            let (wx, ww) = (level_x(0) - 1, 2 * 17 + 1);
            d.cv.fill(wx, a.y, ww, a.h, BODY);
            for y in a.y..a.y + a.h {
                d.cv.text(wx, y, "│", BODY);
                d.cv.text(wx + ww - 1, y, "│", BODY);
            }
            let t = "Dayparted song handling";
            d.cv.text(wx + (ww - t.len()) / 2, a.y, t, LABEL);
            for (i, r) in (first..CATEGORY_ROWS.min(first + rows)).enumerate() {
                let y = a.y + 2 + i;
                d.cv.text(wx + 1, y, "····", DIM);
                if let Some(h) = w.handling.get(r) {
                    let style = if r == w.r { CURSOR } else { BRIGHT };
                    d.cv.text(wx + 5, y, &format!("{:<18}", h.label()), style);
                }
            }
        }
        let total: usize = st.stacks.values().map(|s| s.len()).sum();
        let t = format!("Total {total:>5}");
        let mine = categories_part(st, st.policy.set(self.policy));
        let same: Vec<u8> = (1..=POLICIES)
            .filter(|m| categories_part(st, st.policy.set(*m)) == mine)
            .collect();
        let bar = Rect {
            w: d.area.w.saturating_sub(t.len() + 2),
            ..d.area
        };
        policy_bar(d, bar, self.policy, &same);
        let y = d.area.y + d.area.h - 1;
        d.cv.fill(bar.x + bar.w, y, t.len() + 2, 1, BODY);
        d.cv.text(bar.x + bar.w + 1, y, &t, BODY);
    }
}

// ------------------------------------------------------------------ priorities

/// Every entry a priority list can hold, in registry order.
pub fn registry_entries() -> Vec<RuleRef> {
    let mut out = Vec::new();
    for r in REGISTRY.iter().filter(|r| r.listable) {
        if r.takes_n {
            out.extend((1..=r.max_n).map(|n| RuleRef::other(r.id, n)));
        } else {
            out.push(RuleRef::new(r.id));
            if r.preferred {
                out.push(RuleRef::preferred(r.id));
            }
        }
    }
    out
}

/// The rules that can go on a priority list, as the Rules window lists them
///: the markers first, then every rule not on the list yet, by name.
pub fn rules_window(have: &PriorityList) -> Vec<RuleRef> {
    let mut out: Vec<RuleRef> = registry_entries()
        .into_iter()
        .filter(|r| !have.contains(*r))
        .collect();
    let rule = |r: &RuleRef| {
        !matches!(
            r.rule,
            RuleId::FallbackPoint | RuleId::MaxSeparationOverride
        )
    };
    out.sort_by_key(|r| (rule(r), rule_label(*r).to_lowercase()));
    out
}

pub fn rule_label(r: RuleRef) -> String {
    let i = info(r.rule);
    let mut s = i.name.to_string();
    if r.n > 0 {
        if r.rule == RuleId::PlayWindow {
            s.push_str(&format!(" ({} back)", r.n));
        } else {
            s.push_str(&format!(" ({} other)", r.n));
        }
    }
    if r.preferred {
        s.push_str(" Preferred");
    }
    s
}

#[derive(Debug)]
pub struct Priorities {
    policy: u8,
    pending: Option<ChangeSet>,
    cats: Vec<CatCode>,
    lists: BTreeMap<CatCode, PriorityList>,
    ci: usize,
    right: bool,
    /// Row in the right pane: unbreakable rows, then the dividing line, then breakable rows.
    row: usize,
    carrying: bool,
    dirty: bool,
    /// The Rules window, open while a rule is being inserted.
    adding: Option<ListState>,
}

const COPY_TO: u32 = 2;

impl Priorities {
    fn new(st: &StationState, policy: u8) -> Priorities {
        let cats: Vec<CatCode> = st.policy.categories.keys().copied().collect();
        let set = st.policy.set(policy);
        let lists = cats
            .iter()
            .map(|c| (*c, set.priorities.get(c).cloned().unwrap_or_default()))
            .collect();
        Priorities {
            policy,
            pending: None,
            cats,
            lists,
            ci: 0,
            right: false,
            row: 0,
            carrying: false,
            adding: None,
            dirty: false,
        }
    }

    fn answer_copy(&mut self, cx: &mut Ctx, id: u32, a: &Answer) -> Option<Nav> {
        if id != COPY_SAME {
            return None;
        }
        if *a == Answer::Yes
            && let Some(cs) = self.pending.take()
        {
            cx.commit(cs);
        }
        Some(Nav::Pop)
    }

    fn list(&mut self) -> Option<&mut PriorityList> {
        let c = *self.cats.get(self.ci)?;
        self.lists.get_mut(&c)
    }

    /// The rules that can go on this list, as the Rules window lists them:
    /// the markers first, then every rule not on the list yet, by name.
    fn unused(&self) -> Vec<RuleRef> {
        rules_window(&self.list_ref().cloned().unwrap_or_default())
    }

    fn list_ref(&self) -> Option<&PriorityList> {
        self.cats.get(self.ci).and_then(|c| self.lists.get(c))
    }

    /// The rule at `row` of the list, if the row holds one.
    fn at(&self, row: usize) -> Option<RuleRef> {
        let l = self.list_ref()?;
        let u = l.unbreakable.len();
        if row < u {
            Some(l.unbreakable[row])
        } else {
            row.checked_sub(u + 1)
                .and_then(|i| l.breakable.get(i).copied())
        }
    }

    fn rows(&self) -> usize {
        self.cats
            .get(self.ci)
            .and_then(|c| self.lists.get(c))
            .map(|l| l.unbreakable.len() + 1 + l.breakable.len())
            .unwrap_or(1)
    }

    /// Take the entry at `row` out; returns it and whether it was unbreakable.
    fn take(&mut self, row: usize) -> Option<RuleRef> {
        let l = self.list()?;
        let u = l.unbreakable.len();
        if row < u {
            Some(l.unbreakable.remove(row))
        } else if row > u && row - u - 1 < l.breakable.len() {
            Some(l.breakable.remove(row - u - 1))
        } else {
            None
        }
    }

    /// Put an entry at `row` (rows at or above the line are unbreakable).
    fn put(&mut self, row: usize, r: RuleRef) -> usize {
        let Some(l) = self.list() else { return 0 };
        let u = l.unbreakable.len();
        if row <= u {
            l.unbreakable.insert(row.min(u), r);
            row.min(u)
        } else {
            let i = (row - u - 1).min(l.breakable.len());
            l.breakable.insert(i, r);
            u + 1 + i
        }
    }
}

impl Screen for Priorities {
    fn section(&self) -> Section {
        Section::Priorities
    }
    fn title(&self) -> String {
        "Priorities".into()
    }
    fn status(&self, _: &StationState) -> String {
        if self.carrying {
            "Carrying: arrows move the rule, across the line too; Alt-M drops".into()
        } else {
            "Tab switches between categories and the list.  = marks a category with the same list."
                .into()
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        // The Rules window takes the keys while it is open.
        if self.adding.is_some() {
            let n = self.unused().len();
            match a {
                Some(Action::Back) => self.adding = None,
                Some(Action::Open) => {
                    let pick = self.adding.take().map(|l| l.cursor).unwrap_or(0);
                    if let Some(r) = self.unused().get(pick).copied() {
                        let row = if self.right { self.row } else { self.rows() };
                        self.row = self.put(row, r);
                        self.right = true;
                        self.dirty = true;
                    }
                }
                Some(a) => {
                    if let Some(list) = &mut self.adding {
                        list.act(a, n);
                    }
                }
                None => {}
            }
            return Nav::Stay;
        }
        if a == Some(Action::EditRule) {
            return match self.at(self.row).filter(|_| self.right) {
                Some(r) => edit_rule(cx, r),
                None => {
                    cx.say("Put the cursor on a rule in the list, then F5");
                    Nav::Stay
                }
            };
        }
        if self.cats.is_empty() {
            return if a == Some(Action::Back) {
                Nav::Pop
            } else {
                Nav::Stay
            };
        }
        let rows = self.rows();
        match a {
            Some(Action::Analysis) => crate::screens::analysis::turnovers(cx),
            Some(Action::Back) => Nav::Pop,
            Some(a @ (Action::PrevPolicy | Action::NextPolicy)) => {
                if self.dirty {
                    cx.say("Save this policy's lists first (F2), or leave with Esc");
                    return Nav::Stay;
                }
                let n = stepped(cx, self.policy, a);
                let (ci, right) = (self.ci, self.right);
                *self = Priorities::new(cx.st(), n);
                self.ci = ci.min(self.cats.len().saturating_sub(1));
                self.right = right;
                Nav::Stay
            }
            Some(Action::Commit) => {
                // Each list must be valid: a rule once, markers among the breakable rules.
                for (c, l) in &self.lists {
                    if let Err(e) = l.validate() {
                        if let Some(i) = self.cats.iter().position(|x| x == c) {
                            self.ci = i;
                        }
                        cx.say(format!("{c}: {e}"));
                        return Nav::Stay;
                    }
                }
                let st = cx.st();
                let set = st.policy.set(self.policy);
                let mut cs = ChangeSet::default();
                for (c, l) in &self.lists {
                    if set.priorities.get(c).cloned().unwrap_or_default() != *l {
                        cs.push(Change::SetPriority {
                            policy: self.policy,
                            cat: *c,
                            list: l.clone(),
                        });
                    }
                }
                // Priority lists identical in other policies may take the change too.
                let others: Vec<u8> = (1..=POLICIES)
                    .filter(|m| {
                        *m != self.policy
                            && st.policy.grid.assigned(*m)
                            && st.policy.set(*m).priorities == set.priorities
                    })
                    .collect();
                let changed = !cs.is_empty();
                cx.commit(cs.clone());
                self.dirty = false;
                if changed && !others.is_empty() {
                    let mut copy = ChangeSet::default();
                    for m in &others {
                        copy.changes.extend(retarget(&cs, *m).changes);
                    }
                    self.pending = Some(copy);
                    return ask_copy(&others);
                }
                Nav::Pop
            }
            Some(Action::NextField) | Some(Action::PrevField) => {
                self.right = !self.right;
                self.carrying = false;
                Nav::Stay
            }
            Some(Action::Up) | Some(Action::Down) | Some(Action::Home) | Some(Action::End) => {
                let a = a.unwrap();
                if !self.right {
                    let n = self.cats.len();
                    self.ci = match a {
                        Action::Up => self.ci.saturating_sub(1),
                        Action::Down => (self.ci + 1).min(n - 1),
                        Action::Home => 0,
                        _ => n - 1,
                    };
                    self.row = 0;
                    return Nav::Stay;
                }
                let to = match a {
                    Action::Up => self.row.saturating_sub(1),
                    Action::Down => (self.row + 1).min(rows - 1),
                    Action::Home => 0,
                    _ => rows - 1,
                };
                if self.carrying && to != self.row {
                    if let Some(r) = self.take(self.row) {
                        self.row = self.put(to, r);
                        self.dirty = true;
                    }
                } else {
                    self.row = to;
                }
                Nav::Stay
            }
            Some(Action::Carry) if self.right => {
                let u = self.list().map(|l| l.unbreakable.len()).unwrap_or(0);
                self.carrying = !self.carrying && self.row != u;
                Nav::Stay
            }
            Some(Action::Insert) => {
                self.adding = Some(ListState::default());
                Nav::Stay
            }
            Some(Action::Delete) if self.right => {
                if self.take(self.row).is_some() {
                    self.dirty = true;
                    self.row = self.row.min(self.rows() - 1);
                }
                Nav::Stay
            }
            Some(Action::CopyList) => {
                let items = self
                    .cats
                    .iter()
                    .filter(|c| **c != self.cats[self.ci])
                    .map(|c| format!("{c} {}", cx.st().policy.categories[c].name))
                    .collect();
                Nav::Pick {
                    title: "Copy this list to".into(),
                    items,
                    cursor: 0,
                    id: COPY_TO,
                }
            }
            _ => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let Some(nav) = self.answer_copy(cx, id, &a) {
            return nav;
        }
        let Answer::Picked(i) = a else {
            return Nav::Stay;
        };
        if id == COPY_TO {
            let me = self.cats[self.ci];
            let others: Vec<CatCode> = self.cats.iter().copied().filter(|c| *c != me).collect();
            if let Some(t) = others.get(i) {
                let l = self.lists[&me].clone();
                self.lists.insert(*t, l);
                self.dirty = true;
            }
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        // The categories down the left; the list in a box,
        // unbreakable rules first, then the breakable ones in order, then its end; the
        // screen's keys on the right.
        let full = d.area;
        let a = above_bar(full);
        let (lw, bx, bw) = (19, a.x + 20, 42);
        d.cv.text(a.x + 1, a.y, "Cat Category name", LABEL);
        let me = self.cats.get(self.ci).and_then(|c| self.lists.get(c));
        for (i, c) in self.cats.iter().enumerate().take(a.h - 1) {
            let same = me.is_some_and(|m| i != self.ci && self.lists.get(c) == Some(m));
            let text = format!(
                "{}{} {}",
                if same { '=' } else { ' ' },
                c,
                d.st.policy.categories[c].name
            );
            let style = if i == self.ci {
                if self.right { PANEL_BRIGHT } else { CURSOR }
            } else {
                BODY
            };
            d.cv.text(a.x, a.y + 1 + i, &fit(&text, lw), style);
        }
        let frame = crate::theme::Style::new(crate::theme::Role::Body, crate::theme::Role::ListBg);
        d.cv.single_frame(bx, a.y, bw, a.h, frame);
        let inner = bw - 2;
        let center = |t: &str| format!("{:^w$}", t, w = inner);
        d.cv.text(
            bx + 1,
            a.y + 1,
            &center("Unbreakable rules (unordered)"),
            LABEL,
        );
        crate::screens::draw_keys(
            d,
            self.section(),
            bx + bw + 1,
            a.y + 1,
            a.x + a.w - bx - bw - 1,
            a.y + a.h,
        );
        let same: Vec<u8> = (1..=POLICIES)
            .filter(|m| d.st.policy.set(*m).priorities == d.st.policy.set(self.policy).priorities)
            .collect();
        policy_bar(d, full, self.policy, &same);
        let Some(l) = me else { return };
        let mut lines: Vec<(String, bool)> = l
            .unbreakable
            .iter()
            .map(|r| (rule_label(*r), false))
            .collect();
        lines.push(("Breakable rules (in order of importance)".into(), true));
        lines.extend(
            l.breakable
                .iter()
                .enumerate()
                .map(|(i, r)| (format!("{:>2} {}", i + 1, rule_label(*r)), false)),
        );
        let rows = a.h.saturating_sub(4);
        for (i, (t, divider)) in lines.iter().enumerate().take(rows) {
            let style = if self.right && i == self.row {
                CURSOR
            } else if *divider {
                LABEL
            } else {
                BODY
            };
            let mark = if self.carrying && self.right && i == self.row {
                "» "
            } else {
                ""
            };
            let t = if *divider {
                center(t)
            } else {
                format!("{mark}{t}")
            };
            d.cv.text(bx + 1, a.y + 2 + i, &fit(&t, inner), style);
        }
        if lines.len() < rows {
            d.cv.text(bx + 1, a.y + 2 + lines.len(), &center("End of list"), LABEL);
        }
        if lines.len() == 1 && self.adding.is_none() {
            d.cv.text(bx + 1, a.y + 5, &center("Ins inserts a rule"), DIM);
        }
        // The Rules window on the right.
        if let Some(list) = &self.adding {
            let unused = self.unused();
            let r = Rect {
                x: a.x + a.w - 36,
                y: a.y,
                w: 36,
                h: a.h,
            };
            dialog(&mut d.cv, r, None);
            let inner = Rect {
                x: r.x + 1,
                y: r.y + 1,
                w: r.w - 2,
                h: r.h - 2,
            };
            draw_list(&mut d.cv, inner, "Rules", list, unused.len(), &|i| {
                (rule_label(unused[i]), BODY)
            });
        }
    }
}

// ------------------------------------------------------------------ rule settings

/// Rules with no settings beyond their place on the list.
#[derive(Debug)]
pub struct RuleInfo {
    id: RuleId,
}

impl Screen for RuleInfo {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Placeholder
    }
    fn title(&self) -> String {
        info(self.id).name.into()
    }
    fn key(&mut self, _: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        if a == Some(Action::Back) {
            Nav::Pop
        } else {
            Nav::Stay
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 66, 6);
        dialog(&mut d.cv, r, Some(info(self.id).name));
        let text = match self.id {
            RuleId::DaypartRestriction => "Uses each song's daypart grid; nothing to set here.",
            _ => "Takes effect by being on a priority list; \"N other\" is chosen there.",
        };
        d.cv.text_max(r.x + 2, r.y + 2, text, BODY, r.w - 4);
    }
}

/// Every special artist named in any policy (the list is shared).
fn special_names(st: &StationState) -> Vec<String> {
    let mut names: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for set in &st.policy.sets {
        names.extend(set.rules.special_artist.keys().cloned());
    }
    names.into_iter().collect()
}

#[derive(Debug)]
pub struct EnergyForm {
    slot: usize,
    policy: u8,
    form: Form,
    pending: Option<ChangeSet>,
    /// The same form serves Mood, which works exactly as Energy.
    mood: bool,
}

impl EnergyForm {
    fn new(st: &StationState, slot: usize, policy: u8) -> EnergyForm {
        Self::build(st, slot, policy, false)
    }

    fn mood(st: &StationState, slot: usize, policy: u8) -> EnergyForm {
        Self::build(st, slot, policy, true)
    }

    fn stored(&self, r: &RuleSettings) -> Option<EnergySettings> {
        if self.mood {
            r.mood[self.slot]
        } else {
            r.energy[self.slot]
        }
    }

    fn part(&self) -> Part {
        if self.mood {
            Part::Mood(self.slot)
        } else {
            Part::Energy(self.slot)
        }
    }

    fn build(st: &StationState, slot: usize, policy: u8, mood: bool) -> EnergyForm {
        let r = &st.policy.set(policy).rules;
        let e = if mood { r.mood[slot] } else { r.energy[slot] };
        let word = if mood { "mood" } else { "energy" };
        let v = |f: &dyn Fn(&EnergySettings) -> String| e.as_ref().map(f).unwrap_or_default();
        // In order: each level's name and maximum in a row along its
        // line, then the highest and lowest total of any three songs, then the steps.
        let mut fields: Vec<Field> = Vec::new();
        for i in 0..5 {
            let name = st
                .settings
                .get(&level_name_key(word, i))
                .cloned()
                .unwrap_or_default();
            fields.push(Field::new(
                &format!("Name of {word} {}", i + 1),
                Kind::Text(LEVEL_NAME_MAX),
                &name,
            ));
            fields.push(Field::new(
                &format!("Max in a row, {word} {}", i + 1),
                Kind::Digits(1),
                &v(&|e| e.max_in_row[i].map(|x| x.to_string()).unwrap_or_default()),
            ));
        }
        fields.push(Field::new(
            "Highest total of 3",
            Kind::Digits(2),
            &v(&|e| e.total_max.to_string()),
        ));
        fields.push(Field::new(
            "Lowest total of 3",
            Kind::Digits(2),
            &v(&|e| e.total_min.to_string()),
        ));
        fields.push(Field::new(
            "Largest step down",
            Kind::Digits(1),
            &v(&|e| e.step_down.to_string()),
        ));
        fields.push(Field::new(
            "Largest step up",
            Kind::Digits(1),
            &v(&|e| e.step_up.to_string()),
        ));
        EnergyForm {
            slot,
            policy,
            form: Form::new(fields),
            pending: None,
            mood,
        }
    }

    fn word(&self) -> &'static str {
        if self.mood { "mood" } else { "energy" }
    }

    /// The level names as typed, against the station's settings.
    fn name_changes(&self, st: &StationState) -> ChangeSet {
        let mut cs = ChangeSet::default();
        for i in 0..5 {
            let key = level_name_key(self.word(), i);
            let v = self.form.get(2 * i).trim().to_string();
            if st.settings.get(&key).map(String::as_str).unwrap_or("") != v {
                cs.push(Change::PutSetting { key, value: v });
            }
        }
        cs
    }

    fn read(&self) -> Result<Option<EnergySettings>, String> {
        let rule_fields = (0..5).map(|i| 2 * i + 1).chain(10..14);
        if rule_fields
            .into_iter()
            .all(|i| self.form.get(i).trim().is_empty())
        {
            return Ok(None);
        }
        let n = |i: usize| {
            self.form
                .get(i)
                .trim()
                .parse::<u8>()
                .map_err(|_| format!("{} is needed", self.form.fields[i].label))
        };
        let mut max_in_row = [None; 5];
        for (i, m) in max_in_row.iter_mut().enumerate() {
            *m = match self.form.get(2 * i + 1).trim() {
                "" | "0" => None,
                "1" => Some(1),
                "2" => Some(2),
                _ => return Err("Max in a row is blank, 1 or 2".into()),
            };
        }
        let e = EnergySettings {
            max_in_row,
            total_max: n(10)?,
            total_min: n(11)?,
            step_down: n(12)?,
            step_up: n(13)?,
        };
        if e.total_min > e.total_max || e.step_up > 4 || e.step_down > 4 {
            return Err("Totals low to high; steps 0–4".into());
        }
        Ok(Some(e))
    }
}

impl Screen for EnergyForm {
    fn section(&self) -> Section {
        Section::RuleForm
    }
    fn title(&self) -> String {
        format!(
            "{}{}",
            if self.mood { "Mood" } else { "Energy" },
            if self.slot == 1 { "  Preferred" } else { "" }
        )
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            // Triplet sequences and the optimum.
            Some(Action::Export) => {
                let what = if self.mood { "Mood" } else { "Energy" };
                let rules = &cx.st().policy.set(self.policy).rules;
                let set = if self.mood {
                    &rules.mood
                } else {
                    &rules.energy
                };
                match set[self.slot] {
                    Some(e) => Nav::Push(crate::screens::report::Report::boxed(
                        format!("{what} triplets, policy {}", self.policy),
                        juggler_core::policytools::triplet_report(self.policy, what, &e),
                    )),
                    None => {
                        cx.say("Save the rule's settings first (F2)");
                        Nav::Stay
                    }
                }
            }
            Some(Action::Analysis) => crate::screens::analysis::stats_for(
                cx,
                if self.mood { Stat::Mood } else { Stat::Energy },
            ),
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read() {
                Ok(e) => {
                    let names = self.name_changes(cx.st());
                    if !names.changes.is_empty() {
                        cx.commit(names);
                    }
                    let mut r = cx.st().policy.set(self.policy).rules.clone();
                    if self.mood {
                        r.mood[self.slot] = e;
                    } else {
                        r.energy[self.slot] = e;
                    }
                    match save_rules(cx, self.policy, self.part(), r) {
                        Some((others, cs)) => {
                            self.pending = Some(cs);
                            ask_copy(&others)
                        }
                        None => Nav::Pop,
                    }
                }
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(a @ (Action::PrevPolicy | Action::NextPolicy)) => {
                if self.read() != Ok(self.stored(&cx.st().policy.set(self.policy).rules))
                    || !self.name_changes(cx.st()).changes.is_empty()
                {
                    cx.say("Save this policy's settings first (F2), or leave with Esc");
                    return Nav::Stay;
                }
                let n = stepped(cx, self.policy, a);
                *self = EnergyForm::build(cx.st(), self.slot, n, self.mood);
                Nav::Stay
            }
            Some(Action::Preferred) => {
                *self = EnergyForm::build(cx.st(), 1 - self.slot, self.policy, self.mood);
                Nav::Stay
            }
            Some(Action::CopyNormalPreferred) => {
                let mut r = cx.st().policy.set(self.policy).rules.clone();
                if self.mood {
                    r.mood[1 - self.slot] = r.mood[self.slot];
                } else {
                    r.energy[1 - self.slot] = r.energy[self.slot];
                }
                cx.commit(ChangeSet::one(Change::SetRuleSettings {
                    policy: self.policy,
                    rules: Box::new(r),
                }));
                cx.say("Copied to the other slot");
                Nav::Stay
            }
            Some(Action::PickList) => Nav::Stay,
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if id == COPY_SAME
            && a == Answer::Yes
            && let Some(cs) = self.pending.take()
        {
            cx.commit(cs);
        }
        Nav::Pop
    }
    fn status(&self, _: &StationState) -> String {
        "Max in a row: 1 or 2, blank for any. Level names are the same in every policy".into()
    }
    fn draw(&self, d: &mut Draw) {
        use crate::widgets::{Slot, SlotLook};
        // The levels down the left with their names and
        // maximum in a row; the totals of any three songs and the steps on the right.
        let a = above_bar(d.area);
        let word = if self.mood { "Mood" } else { "Energy" };
        let (lx, nx, mx, rx) = (8, 17, 36, 48);
        d.cv.text(a.x + mx - 2, a.y + 2, "Maximum in", LABEL);
        d.cv.text(a.x + lx, a.y + 3, word, LABEL);
        d.cv.text(a.x + nx + 2, a.y + 3, "Name", LABEL);
        d.cv.text(a.x + mx, a.y + 3, "a row", LABEL);
        let mut slots = Vec::new();
        for i in 0..5 {
            let y = 5 + 2 * i;
            d.cv.text(a.x + lx + 2, a.y + y, &format!("{} ....", i + 1), LABEL);
            slots.push(Slot {
                field: 2 * i,
                label: (0, 0),
                look: SlotLook::Hidden,
                value: (nx, y),
                width: LEVEL_NAME_MAX + 1,
            });
            slots.push(Slot {
                field: 2 * i + 1,
                label: (0, 0),
                look: SlotLook::Hidden,
                value: (mx + 2, y),
                width: 2,
            });
        }
        for (k, (top, y)) in [("Maximum", 5), ("Minimum", 9)].into_iter().enumerate() {
            d.cv.text(a.x + rx, a.y + y, top, LABEL);
            d.cv.text(a.x + rx, a.y + y + 1, &format!("{word} total"), LABEL);
            d.cv.text(a.x + rx, a.y + y + 2, "any 3 songs", LABEL);
            slots.push(Slot {
                field: 10 + k,
                label: (0, 0),
                look: SlotLook::Hidden,
                value: (rx + word.len() + 7, y + 1),
                width: 3,
            });
        }
        d.cv.text(a.x + rx, a.y + 13, "Maximum step:", LABEL);
        for (k, (w, x)) in [("Down", rx + 1), ("Up", rx + 8)].into_iter().enumerate() {
            d.cv.text(a.x + x, a.y + 14, w, LABEL);
            slots.push(Slot {
                field: 12 + k,
                label: (0, 0),
                look: SlotLook::Hidden,
                value: (x, 15),
                width: 2,
            });
        }
        self.form.draw_slots(&mut d.cv, a.x, a.y, &slots);
        d.cv.text(
            a.x + lx,
            a.y + 17,
            &format!("Blank every rule field to turn {word} off."),
            BODY,
        );
        let same = same_part(d.st, self.policy, self.part());
        policy_bar(d, d.area, self.policy, &same);
    }
}

const TEMPOS: [&str; 9] = ["SS", "SM", "SF", "MS", "MM", "MF", "FS", "FM", "FF"];

#[derive(Debug)]
pub struct TempoScreen {
    slot: usize,
    policy: u8,
    grid: Grid,
    pending: Option<ChangeSet>,
}

impl TempoScreen {
    fn new(st: &StationState, slot: usize, policy: u8) -> TempoScreen {
        let labels: Vec<String> = TEMPOS.iter().map(|s| s.to_string()).collect();
        let mut grid = Grid::new(labels.clone(), labels, 1);
        grid.mark = Some("X");
        if let Some(t) = &st.policy.set(policy).rules.tempo[slot] {
            for (a, b) in &t.forbidden {
                let i = TEMPOS.iter().position(|x| x.as_bytes() == a);
                let j = TEMPOS.iter().position(|x| x.as_bytes() == b);
                if let (Some(i), Some(j)) = (i, j) {
                    grid.cells[i][j] = "X".into();
                }
            }
        }
        TempoScreen {
            slot,
            policy,
            grid,
            pending: None,
        }
    }

    fn table(&self) -> TempoTable {
        let mut t = TempoTable::default();
        for (from, row) in TEMPOS.iter().zip(&self.grid.cells) {
            for (to, cell) in TEMPOS.iter().zip(row) {
                if !cell.is_empty() {
                    let a: [u8; 2] = from.as_bytes().try_into().unwrap();
                    let b: [u8; 2] = to.as_bytes().try_into().unwrap();
                    t.forbidden.insert((a, b));
                }
            }
        }
        t
    }
}

impl Screen for TempoScreen {
    fn section(&self) -> Section {
        Section::TempoGrid
    }
    fn title(&self) -> String {
        format!("Tempo{}", if self.slot == 1 { "  Preferred" } else { "" })
    }
    fn status(&self, _: &StationState) -> String {
        "Rows: the earlier song's tempo; columns: the next song's. Space forbids a transition."
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Analysis) => crate::screens::analysis::stats_for(cx, Stat::Tempo),
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut r = cx.st().policy.set(self.policy).rules.clone();
                r.tempo[self.slot] = Some(self.table());
                match save_rules(cx, self.policy, Part::Tempo(self.slot), r) {
                    Some((others, cs)) => {
                        self.pending = Some(cs);
                        ask_copy(&others)
                    }
                    None => Nav::Pop,
                }
            }
            Some(a @ (Action::PrevPolicy | Action::NextPolicy)) => {
                let stored = cx.st().policy.set(self.policy).rules.tempo[self.slot]
                    .clone()
                    .unwrap_or_default();
                if self.table() != stored {
                    cx.say("Save this policy's table first (F2), or leave with Esc");
                    return Nav::Stay;
                }
                let n = stepped(cx, self.policy, a);
                *self = TempoScreen::new(cx.st(), self.slot, n);
                Nav::Stay
            }
            Some(Action::Preferred) => {
                *self = TempoScreen::new(cx.st(), 1 - self.slot, self.policy);
                Nav::Stay
            }
            Some(Action::CopyNormalPreferred) => {
                let mut r = cx.st().policy.set(self.policy).rules.clone();
                r.tempo[1 - self.slot] = Some(self.table());
                cx.commit(ChangeSet::one(Change::SetRuleSettings {
                    policy: self.policy,
                    rules: Box::new(r),
                }));
                cx.say("Copied to the other slot");
                Nav::Stay
            }
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if id == COPY_SAME
            && a == Answer::Yes
            && let Some(cs) = self.pending.take()
        {
            cx.commit(cs);
        }
        Nav::Pop
    }
    fn draw(&self, d: &mut Draw) {
        // The following song's tempo across the top, the
        // previous song's down the left.
        let a = d.area;
        let (gx, lw, cw) = (a.x + 26, 5, 3);
        d.cv.text(gx + lw + 6, a.y + 3, "Following song", LABEL);
        d.cv.text(gx + lw + 10, a.y + 4, "tempo", LABEL);
        for (i, w) in ["Previous", "song", "tempo"].into_iter().enumerate() {
            d.cv.text(gx - 10, a.y + 9 + 2 * i, w, LABEL);
        }
        self.grid.draw(&mut d.cv, gx, a.y + 6, lw, cw, &|_, _| BODY);
        let same = same_part(d.st, self.policy, Part::Tempo(self.slot));
        policy_bar(d, d.area, self.policy, &same);
    }
}

// ------------------------------------------------------------------ station dayparts

#[derive(Debug)]
pub struct Dayparts {
    grid: Grid,
}

impl Screen for Dayparts {
    fn section(&self) -> Section {
        Section::StationDayparts
    }
    fn title(&self) -> String {
        "Station dayparts".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Type a daypart 1–9 in each hour; F8 copies the previous day".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::DaypartRegions) => regions(cx),
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut d = StationDayparts::default();
                for (day, row) in d.cells.iter_mut().enumerate() {
                    for (h, c) in row.iter_mut().enumerate() {
                        *c = self.grid.cells[day][h]
                            .parse::<u8>()
                            .ok()
                            .filter(|n| (1..=9).contains(n))
                            .unwrap_or(0);
                    }
                }
                cx.commit(ChangeSet::one(Change::SetDayparts(d)));
                Nav::Pop
            }
            None if k.text.is_some_and(|c| !c.is_ascii_digit() || c == '0') => Nav::Stay,
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let a = d.area;
        let r = Rect {
            x: a.x + 1,
            y: a.y + 1,
            w: 6 + 24 * 3 + 2,
            h: 11,
        };
        panel(&mut d.cv, r, "Station dayparts");
        self.grid
            .draw(&mut d.cv, r.x + 2, r.y + 1, 5, 3, &|_, _| PANEL);
    }
}

// ------------------------------------------------------------------ policy assignment

/// The 7 × 24 policy grid, policy names and copy policy.
#[derive(Debug)]
pub struct PolicyGridScreen {
    grid: Grid,
    copy_from: Option<u8>,
}

const GRID_COPY_FROM: u32 = 1;
const GRID_COPY_TO: u32 = 2;
const GRID_COPY: u32 = 3;

impl PolicyGridScreen {
    fn new(g: &PolicyGrid) -> PolicyGridScreen {
        // The screen draws the hours itself, and rules a line between the days.
        let mut grid = Grid::week(1);
        grid.col_labels = vec![String::new(); 24];
        grid.spaced = true;
        for d in 0..7 {
            for h in 0..24 {
                grid.cells[d][h] = g.cells[d][h].to_string();
            }
        }
        PolicyGridScreen {
            grid,
            copy_from: None,
        }
    }

    fn read(&self) -> PolicyGrid {
        let mut g = PolicyGrid::default();
        for (d, row) in g.cells.iter_mut().enumerate() {
            for (h, c) in row.iter_mut().enumerate() {
                *c = self.grid.cells[d][h]
                    .parse::<u8>()
                    .ok()
                    .filter(|n| (1..=POLICIES).contains(n))
                    .unwrap_or(1);
            }
        }
        g
    }

    fn names(st: &StationState) -> Vec<String> {
        (1..=POLICIES).map(|n| policy_name(st, n)).collect()
    }
}

impl Screen for PolicyGridScreen {
    fn section(&self) -> Section {
        Section::PolicyGrid
    }
    fn title(&self) -> String {
        "Policy assignments".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Type a policy 1–9 in each hour; a blank hour is policy 1. F5 names, Alt-C copies a policy"
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                cx.commit(ChangeSet::one(Change::SetPolicyGrid(self.read())));
                Nav::Pop
            }
            Some(Action::PolicyNames) => Nav::Push(Box::new(PolicyNames::new(cx.st()))),
            Some(Action::CopyPolicy) => Nav::Pick {
                title: "Copy which policy".into(),
                items: Self::names(cx.st()),
                cursor: 0,
                id: GRID_COPY_FROM,
            },
            None if k.text.is_some_and(|c| !c.is_ascii_digit() || c == '0') => Nav::Stay,
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        match (id, a) {
            (GRID_COPY_FROM, Answer::Picked(i)) => {
                let from = i as u8 + 1;
                self.copy_from = Some(from);
                Nav::Pick {
                    title: format!("Copy policy {from} to"),
                    items: Self::names(cx.st()),
                    cursor: 0,
                    id: GRID_COPY_TO,
                }
            }
            (GRID_COPY_TO, Answer::Picked(i)) => {
                let to = i as u8 + 1;
                match self.copy_from {
                    Some(from) if from != to => {
                        self.copy_from = Some(from * 10 + to);
                        Nav::Confirm {
                            text: format!(
                                "Copy every rule setting, priority list, depth and proportion\nof policy {from} to policy {to}? Policy {to}'s own are replaced."
                            ),
                            id: GRID_COPY,
                        }
                    }
                    _ => {
                        cx.say("Pick a different policy to copy to");
                        Nav::Stay
                    }
                }
            }
            (GRID_COPY, Answer::Yes) => {
                if let Some(ft) = self.copy_from.take() {
                    let (from, to) = (ft / 10, ft % 10);
                    let cs = juggler_core::report::copy_policy(cx.st(), from, to);
                    cx.commit(cs);
                    cx.say(format!("Policy {from} copied to policy {to}"));
                }
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        // The hours of the day over the week, a policy in
        // each hour, ruled; F5 shows the policies' names.
        let a = d.area;
        let (lw, cw) = (6, 2);
        let x = a.x + (a.w - lw - 24 * cw) / 2;
        for (i, w) in ["Hours", "of", "day"].into_iter().enumerate() {
            d.cv.text(x + lw - 2 - w.len(), a.y + 1 + i, w, LABEL);
        }
        self.grid.draw(&mut d.cv, x, a.y + 4, lw, cw, &|_, _| PANEL);
        for r in 0..=7 {
            d.cv.text(x + lw - 1, a.y + 4 + 2 * r, &"─".repeat(24 * cw + 1), BODY);
        }
        crate::screens::draw_hour_heads(d, x + lw, a.y + 1, cw);
        let foot = format!("{}   {}", d.st.info.call_letters, d.st.info.slogan);
        d.cv.text_max(a.x + 1, a.y + a.h - 1, &foot, BODY, a.w - 2);
    }
}

/// Names for the nine policies.
#[derive(Debug)]
pub struct PolicyNames {
    form: Form,
}

impl PolicyNames {
    fn new(st: &StationState) -> PolicyNames {
        PolicyNames {
            form: Form::new(
                (1..=POLICIES)
                    .map(|n| {
                        Field::new(
                            &format!("Policy {n}"),
                            Kind::Text(POLICY_NAME_MAX),
                            &st.policy.set(n).name,
                        )
                    })
                    .collect(),
            ),
        }
    }
}

impl Screen for PolicyNames {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Policy names".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut cs = ChangeSet::default();
                for n in 1..=POLICIES {
                    let name = self.form.get((n - 1) as usize).trim().to_string();
                    if name != cx.st().policy.set(n).name {
                        cs.push(Change::SetPolicyName { policy: n, name });
                    }
                }
                cx.commit(cs);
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
        let r = centered(d.area, 46, 13);
        dialog(&mut d.cv, r, Some("Policy names"));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 12);
    }
}

// ------------------------------------------------------------------ milestone 2b rule screens

/// What a policy rule screen does after saving: offer to copy, or close.
fn after_save(saved: Option<(Vec<u8>, ChangeSet)>, pending: &mut Option<ChangeSet>) -> Nav {
    match saved {
        Some((others, cs)) => {
            *pending = Some(cs);
            ask_copy(&others)
        }
        None => Nav::Pop,
    }
}

fn answer_copy(cx: &mut Ctx, id: u32, a: Answer, pending: &mut Option<ChangeSet>) -> Nav {
    if id == COPY_SAME
        && a == Answer::Yes
        && let Some(cs) = pending.take()
    {
        cx.commit(cs);
    }
    Nav::Pop
}

/// Texture: rows are the previous song's ending texture, columns the next song's
/// starting texture; Space forbids a transition.
#[derive(Debug)]
pub struct TextureScreen {
    slot: usize,
    policy: u8,
    grid: Grid,
    pending: Option<ChangeSet>,
}

impl TextureScreen {
    fn new(st: &StationState, slot: usize, policy: u8) -> TextureScreen {
        // The rows' names are the station's (Q-158), and the screen draws the codes across
        // itself, above its ruled lines.
        let mut grid = Grid::new(vec![String::new(); 5], vec![String::new(); 5], 1);
        grid.spaced = true;
        grid.mark = Some("N");
        for (a, b) in &st.policy.set(policy).rules.texture[slot] {
            grid.cells[(*a - 1) as usize][(*b - 1) as usize] = "N".into();
        }
        TextureScreen {
            slot,
            policy,
            grid,
            pending: None,
        }
    }

    fn table(&self) -> std::collections::BTreeSet<(u8, u8)> {
        let mut out = std::collections::BTreeSet::new();
        for (i, row) in self.grid.cells.iter().enumerate() {
            for (j, c) in row.iter().enumerate() {
                if !c.is_empty() {
                    out.insert((i as u8 + 1, j as u8 + 1));
                }
            }
        }
        out
    }
}

impl Screen for TextureScreen {
    fn section(&self) -> Section {
        Section::TextureGrid
    }
    fn title(&self) -> String {
        format!("Texture{}", if self.slot == 1 { "  Preferred" } else { "" })
    }
    fn status(&self, _: &StationState) -> String {
        "Rows: the earlier song's ending texture; columns: the next song's start. Space forbids."
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Analysis) => crate::screens::analysis::stats_for(cx, Stat::TextureStart),
            Some(Action::GridName) => {
                let row = self.grid.r;
                Nav::Prompt {
                    label: format!("Name of texture {}", row + 1),
                    value: cx
                        .st()
                        .settings
                        .get(&level_name_key("texture", row))
                        .cloned()
                        .unwrap_or_default(),
                    max: LEVEL_NAME_MAX,
                    id: TEXTURE_NAME,
                }
            }
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut r = cx.st().policy.set(self.policy).rules.clone();
                r.texture[self.slot] = self.table();
                let saved = save_rules(cx, self.policy, Part::Texture(self.slot), r);
                after_save(saved, &mut self.pending)
            }
            Some(a @ (Action::PrevPolicy | Action::NextPolicy)) => {
                if self.table() != cx.st().policy.set(self.policy).rules.texture[self.slot] {
                    cx.say("Save this policy's table first (F2), or leave with Esc");
                    return Nav::Stay;
                }
                let n = stepped(cx, self.policy, a);
                *self = TextureScreen::new(cx.st(), self.slot, n);
                Nav::Stay
            }
            Some(Action::Preferred) => {
                *self = TextureScreen::new(cx.st(), 1 - self.slot, self.policy);
                Nav::Stay
            }
            Some(Action::CopyNormalPreferred) => {
                let mut r = cx.st().policy.set(self.policy).rules.clone();
                r.texture[1 - self.slot] = self.table();
                cx.commit(ChangeSet::one(Change::SetRuleSettings {
                    policy: self.policy,
                    rules: Box::new(r),
                }));
                cx.say("Copied to the other slot");
                Nav::Stay
            }
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if id == TEXTURE_NAME {
            if let Answer::Text(t) = a {
                cx.commit(ChangeSet::one(Change::PutSetting {
                    key: level_name_key("texture", self.grid.r),
                    value: t.trim().to_string(),
                }));
            }
            return Nav::Stay;
        }
        answer_copy(cx, id, a, &mut self.pending)
    }
    fn draw(&self, d: &mut Draw) {
        // Each ending texture with its name down the left,
        // the opening textures across, ruled; N forbids that segue.
        let a = d.area;
        let (nx, gx, cw) = (a.x + 17, a.x + 38, 4);
        d.cv.text(gx + 1, a.y + 3, "Following song opens", LABEL);
        d.cv.text(nx + 2, a.y + 6, "Name", LABEL);
        for (i, w) in ["Previous", "song", "ends"].into_iter().enumerate() {
            d.cv.text(a.x + 6, a.y + 10 + 2 * i, w, LABEL);
        }
        for c in 0..5 {
            d.cv.text(gx + 2 + c * cw, a.y + 6, &(c + 1).to_string(), LABEL);
        }
        self.grid
            .draw(&mut d.cv, gx + 2, a.y + 7, 0, cw, &|_, _| BODY);
        for r in 0..5 {
            let name =
                d.st.settings
                    .get(&level_name_key("texture", r))
                    .cloned()
                    .unwrap_or_default();
            d.cv.text_max(
                nx,
                a.y + 8 + 2 * r,
                &format!("{} {name}", r + 1),
                LABEL,
                gx - nx - 2,
            );
        }
        for r in 0..=5 {
            d.cv.text(
                nx - 1,
                a.y + 7 + 2 * r,
                &"─".repeat(gx - nx + 2 + 5 * cw),
                BODY,
            );
        }
        for c in 0..=5 {
            for y in a.y + 7..a.y + 18 {
                d.cv.put(
                    gx + c * cw,
                    y,
                    if (y - a.y) % 2 == 1 { '┼' } else { '│' },
                    BODY,
                );
            }
        }
        let same = same_part(d.st, self.policy, Part::Texture(self.slot));
        policy_bar(d, d.area, self.policy, &same);
    }
}

/// Type and Era: a 9 × 9 table. N forbids a previous code followed by a next
/// code; a number 2–9 where a code meets itself is the most in a row (N there: one).
#[derive(Debug)]
pub struct CodeTableScreen {
    slot: usize,
    policy: u8,
    era: bool,
    grid: Grid,
    pending: Option<ChangeSet>,
}

impl CodeTableScreen {
    fn new(st: &StationState, slot: usize, policy: u8, era: bool) -> CodeTableScreen {
        // The rows' names are the station's (Q-158); the screen draws them itself.
        let labels: Vec<String> = (1..=9).map(|n| n.to_string()).collect();
        let mut grid = Grid::new(vec![String::new(); 9], labels, 1);
        grid.upper = true;
        let r = &st.policy.set(policy).rules;
        let t = if era { &r.era[slot] } else { &r.kind[slot] };
        for (a, b) in &t.forbidden {
            grid.cells[(*a - 1) as usize][(*b - 1) as usize] = "N".into();
        }
        for (i, m) in t.max_in_row.iter().enumerate() {
            if let Some(m) = m {
                grid.cells[i][i] = if *m == 1 { "N".into() } else { m.to_string() };
            }
        }
        CodeTableScreen {
            slot,
            policy,
            era,
            grid,
            pending: None,
        }
    }

    fn table(&self) -> Result<juggler_core::rules::CodeTable, String> {
        let mut t = juggler_core::rules::CodeTable::default();
        for (i, row) in self.grid.cells.iter().enumerate() {
            for (j, c) in row.iter().enumerate() {
                match (c.as_str(), i == j) {
                    ("", _) => {}
                    ("N", false) => {
                        t.forbidden.insert((i as u8 + 1, j as u8 + 1));
                    }
                    ("N", true) => t.max_in_row[i] = Some(1),
                    (n, true) => {
                        t.max_in_row[i] = Some(
                            n.parse::<u8>()
                                .ok()
                                .filter(|n| (2..=9).contains(n))
                                .ok_or("Where a code meets itself: N or 2–9")?,
                        )
                    }
                    (_, false) => return Err("Only N between different codes".into()),
                }
            }
        }
        Ok(t)
    }

    fn part(&self) -> Part {
        if self.era {
            Part::Era(self.slot)
        } else {
            Part::Kind(self.slot)
        }
    }

    fn word(&self) -> &'static str {
        if self.era { "era" } else { "type" }
    }

    fn stored(&self, st: &StationState) -> juggler_core::rules::CodeTable {
        let r = &st.policy.set(self.policy).rules;
        if self.era {
            r.era[self.slot].clone()
        } else {
            r.kind[self.slot].clone()
        }
    }
}

impl Screen for CodeTableScreen {
    fn section(&self) -> Section {
        Section::CodeTable
    }
    fn title(&self) -> String {
        format!(
            "{} rule{}",
            if self.era { "Era" } else { "Type" },
            if self.slot == 1 { "  Preferred" } else { "" }
        )
    }
    fn status(&self, _: &StationState) -> String {
        "Rows: the earlier song; columns: the next. N forbids; on the diagonal, the most in a row"
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Analysis) => crate::screens::analysis::stats_for(
                cx,
                if self.era { Stat::Era } else { Stat::Type },
            ),
            Some(Action::Back) => Nav::Pop,
            Some(Action::PrevPolicy | Action::NextPolicy | Action::Preferred)
                if self.table().as_ref() != Ok(&self.stored(cx.st())) =>
            {
                cx.say("F2 saves the changes first, or Esc leaves them");
                Nav::Stay
            }
            Some(a @ (Action::PrevPolicy | Action::NextPolicy)) => {
                let n = stepped(cx, self.policy, a);
                *self = CodeTableScreen::new(cx.st(), self.slot, n, self.era);
                Nav::Stay
            }
            Some(Action::Preferred) => {
                *self = CodeTableScreen::new(cx.st(), 1 - self.slot, self.policy, self.era);
                Nav::Stay
            }
            Some(Action::CopyNormalPreferred) => match self.table() {
                Ok(t) => {
                    let mut r = cx.st().policy.set(self.policy).rules.clone();
                    if self.era {
                        r.era[1 - self.slot] = t;
                    } else {
                        r.kind[1 - self.slot] = t;
                    }
                    cx.commit(ChangeSet::one(Change::SetRuleSettings {
                        policy: self.policy,
                        rules: Box::new(r),
                    }));
                    cx.say("Copied to the other slot");
                    Nav::Stay
                }
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(Action::GridName) => {
                let row = self.grid.r;
                Nav::Prompt {
                    label: format!("Name of {} {}", self.word(), row + 1),
                    value: cx
                        .st()
                        .settings
                        .get(&level_name_key(self.word(), row))
                        .cloned()
                        .unwrap_or_default(),
                    max: LEVEL_NAME_MAX,
                    id: CODE_NAME,
                }
            }
            Some(Action::Commit) => match self.table() {
                Ok(t) => {
                    let mut r = cx.st().policy.set(self.policy).rules.clone();
                    if self.era {
                        r.era[self.slot] = t;
                    } else {
                        r.kind[self.slot] = t;
                    }
                    let saved = save_rules(cx, self.policy, self.part(), r);
                    after_save(saved, &mut self.pending)
                }
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            None if k
                .text
                .is_some_and(|c| !(c.eq_ignore_ascii_case(&'n') || ('2'..='9').contains(&c))) =>
            {
                Nav::Stay
            }
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if id == CODE_NAME {
            if let Answer::Text(t) = a {
                cx.commit(ChangeSet::one(Change::PutSetting {
                    key: level_name_key(self.word(), self.grid.r),
                    value: t.trim().to_string(),
                }));
            }
            return Nav::Stay;
        }
        answer_copy(cx, id, a, &mut self.pending)
    }
    fn draw(&self, d: &mut Draw) {
        // The following song's code across, the
        // previous song's down the left with its name; where a code meets itself, the most in
        // a row.
        let a = d.area;
        let word = if self.era { "Era" } else { "Type" };
        let (nx, gx, cw) = (a.x + 17, a.x + 38, 2);
        d.cv.text(
            gx + 2,
            a.y + 4,
            &format!("Following song {}", word.to_lowercase()),
            LABEL,
        );
        d.cv.text(nx + 6, a.y + 6, "Name", LABEL);
        for (i, w) in ["Previous", "song", &word.to_lowercase()]
            .into_iter()
            .enumerate()
        {
            d.cv.text(a.x + 5, a.y + 8 + 2 * i, w, LABEL);
        }
        self.grid.draw(&mut d.cv, gx, a.y + 6, 0, cw, &|_, _| BODY);
        for r in 0..9 {
            let name =
                d.st.settings
                    .get(&level_name_key(self.word(), r))
                    .cloned()
                    .unwrap_or_default();
            d.cv.text_max(
                nx,
                a.y + 7 + r,
                &format!("{} {name}", r + 1),
                LABEL,
                gx - nx - 2,
            );
        }
        let same = same_part(d.st, self.policy, self.part());
        policy_bar(d, d.area, self.policy, &same);
    }
}

/// Beats per minute: up to five ranges, each from a BPM with a maximum percent
/// difference.
#[derive(Debug)]
pub struct BpmForm {
    slot: usize,
    policy: u8,
    form: Form,
    pending: Option<ChangeSet>,
}

impl BpmForm {
    fn new(st: &StationState, slot: usize, policy: u8) -> BpmForm {
        let ranges = &st.policy.set(policy).rules.bpm[slot];
        let mut fields = Vec::new();
        for i in 0..5 {
            let (from, pct) = ranges
                .get(i)
                .map(|(f, p)| (f.to_string(), p.to_string()))
                .unwrap_or_default();
            fields.push(Field::new(
                &format!("Range {} from BPM", i + 1),
                Kind::Digits(3),
                &from,
            ));
            fields.push(Field::new("  maximum difference %", Kind::Digits(3), &pct));
        }
        BpmForm {
            slot,
            policy,
            form: Form::new(fields),
            pending: None,
        }
    }

    fn read(&self) -> Result<Vec<(u8, u8)>, String> {
        let mut out = Vec::new();
        for i in 0..5 {
            let (f, p) = (self.form.get(2 * i), self.form.get(2 * i + 1));
            let (f, p) = (f.trim(), p.trim());
            if f.is_empty() && p.is_empty() {
                continue;
            }
            let from = f
                .parse::<u8>()
                .ok()
                .filter(|n| *n >= 1)
                .ok_or("A range starts at a BPM 1–250")?;
            let pct = p
                .parse::<u8>()
                .ok()
                .filter(|n| (1..=100).contains(n))
                .ok_or("A difference is 1–100%")?;
            out.push((from, pct));
        }
        out.sort();
        Ok(out)
    }
}

impl Screen for BpmForm {
    fn section(&self) -> Section {
        Section::RuleForm
    }
    fn title(&self) -> String {
        format!(
            "Beats per Minute{}",
            if self.slot == 1 { "  Preferred" } else { "" }
        )
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Analysis) => crate::screens::analysis::stats_for(cx, Stat::Bpm),
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read() {
                Ok(v) => {
                    let mut r = cx.st().policy.set(self.policy).rules.clone();
                    r.bpm[self.slot] = v;
                    let saved = save_rules(cx, self.policy, Part::Bpm(self.slot), r);
                    after_save(saved, &mut self.pending)
                }
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(a @ (Action::PrevPolicy | Action::NextPolicy)) => {
                if self.read().as_ref() != Ok(&cx.st().policy.set(self.policy).rules.bpm[self.slot])
                {
                    cx.say("Save this policy's settings first (F2), or leave with Esc");
                    return Nav::Stay;
                }
                let n = stepped(cx, self.policy, a);
                *self = BpmForm::new(cx.st(), self.slot, n);
                Nav::Stay
            }
            Some(Action::Preferred) => {
                *self = BpmForm::new(cx.st(), 1 - self.slot, self.policy);
                Nav::Stay
            }
            Some(Action::CopyNormalPreferred) => {
                let mut r = cx.st().policy.set(self.policy).rules.clone();
                r.bpm[1 - self.slot] = r.bpm[self.slot].clone();
                cx.commit(ChangeSet::one(Change::SetRuleSettings {
                    policy: self.policy,
                    rules: Box::new(r),
                }));
                cx.say("Copied to the other slot");
                Nav::Stay
            }
            Some(Action::PickList) => Nav::Stay,
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        answer_copy(cx, id, a, &mut self.pending)
    }
    fn draw(&self, d: &mut Draw) {
        use crate::widgets::{Slot, SlotLook};
        // Each range as "from … to …", its limit beside it.
        // A range ends where the next one starts; the last runs to 250.
        let a = d.area;
        let (rx, px) = (20, 46);
        d.cv.text(a.x + px - 2, a.y + 4, "Maximum", LABEL);
        d.cv.text(a.x + rx + 2, a.y + 5, "Ranges", LABEL);
        d.cv.text(a.x + px - 6, a.y + 5, "percent difference", LABEL);
        let mut starts: Vec<u32> = (0..5)
            .filter_map(|i| self.form.get(2 * i).trim().parse().ok())
            .collect();
        starts.sort();
        let mut slots = Vec::new();
        for i in 0..5 {
            let y = 7 + 2 * i;
            slots.push(Slot {
                field: 2 * i,
                label: (0, 0),
                look: SlotLook::Hidden,
                value: (rx, y),
                width: 4,
            });
            slots.push(Slot {
                field: 2 * i + 1,
                label: (0, 0),
                look: SlotLook::Hidden,
                value: (px, y),
                width: 4,
            });
            d.cv.text(a.x + px + 5, a.y + y, "%", LABEL);
            if let Ok(from) = self.form.get(2 * i).trim().parse::<u32>() {
                let to = starts
                    .iter()
                    .find(|s| **s > from)
                    .map(|s| s - 1)
                    .unwrap_or(250);
                d.cv.text(a.x + rx + 5, a.y + y, &format!("to {to}"), LABEL);
            }
        }
        self.form.draw_slots(&mut d.cv, a.x, a.y, &slots);
        d.cv.text(
            a.x + rx,
            a.y + 18,
            "Each song's own range sets its limit.",
            BODY,
        );
        let same = same_part(d.st, self.policy, Part::Bpm(self.slot));
        policy_bar(d, d.area, self.policy, &same);
    }
}

const FRAMES: [&str; 4] = [
    "Entire day",
    "Current hour",
    "Current policy",
    "Hours listed",
];

/// Content quota.
#[derive(Debug)]
pub struct ContentForm {
    policy: u8,
    form: Form,
    pending: Option<ChangeSet>,
}

impl ContentForm {
    fn new(st: &StationState, policy: u8) -> ContentForm {
        use juggler_core::rules::QuotaFrame;
        let c = st.policy.set(policy).rules.content;
        let (frame, a, b) = match c.map(|c| c.frame) {
            None | Some(QuotaFrame::Day) => (FRAMES[0], String::new(), String::new()),
            Some(QuotaFrame::Hour) => (FRAMES[1], String::new(), String::new()),
            Some(QuotaFrame::Policy) => (FRAMES[2], String::new(), String::new()),
            Some(QuotaFrame::Hours(a, b)) => (FRAMES[3], a.to_string(), b.to_string()),
        };
        ContentForm {
            policy,
            pending: None,
            form: Form::new(vec![
                Field::new(
                    "Minimum content %",
                    Kind::Digits(3),
                    &c.map(|c| c.min.to_string()).unwrap_or_default(),
                ),
                Field::new(
                    "Maximum content %",
                    Kind::Digits(3),
                    &c.map(|c| c.max.to_string()).unwrap_or_default(),
                ),
                Field::new("Time frame", Kind::Toggle(FRAMES.to_vec()), frame),
                Field::new("  from hour (0–23)", Kind::Digits(2), &a),
                Field::new("  through hour", Kind::Digits(2), &b),
            ]),
        }
    }

    fn read(&self) -> Result<Option<juggler_core::rules::ContentQuota>, String> {
        use juggler_core::rules::{ContentQuota, QuotaFrame};
        let (min, max) = (self.form.get(0), self.form.get(1));
        if min.trim().is_empty() && max.trim().is_empty() {
            return Ok(None);
        }
        let pct = |v: &str| {
            v.trim()
                .parse::<u8>()
                .ok()
                .filter(|n| *n <= 100)
                .ok_or("Percentages are 0–100")
        };
        let (min, max) = (pct(&min)?, pct(&max)?);
        if min > max {
            return Err("The minimum is above the maximum".into());
        }
        let hour = |v: String| {
            v.trim()
                .parse::<u8>()
                .ok()
                .filter(|h| *h < 24)
                .ok_or("Hours are 0–23")
        };
        let frame = match self.form.get(2).as_str() {
            "Current hour" => QuotaFrame::Hour,
            "Current policy" => QuotaFrame::Policy,
            "Hours listed" => {
                let (a, b) = (hour(self.form.get(3))?, hour(self.form.get(4))?);
                if a > b {
                    return Err("The first hour comes before the last".into());
                }
                QuotaFrame::Hours(a, b)
            }
            _ => QuotaFrame::Day,
        };
        Ok(Some(ContentQuota { min, max, frame }))
    }
}

impl Screen for ContentForm {
    fn section(&self) -> Section {
        Section::RuleForm
    }
    fn title(&self) -> String {
        "Content quota rule".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Analysis) => crate::screens::analysis::stats_for(cx, Stat::Content),
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read() {
                Ok(c) => {
                    let mut r = cx.st().policy.set(self.policy).rules.clone();
                    r.content = c;
                    let saved = save_rules(cx, self.policy, Part::Content, r);
                    after_save(saved, &mut self.pending)
                }
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(a @ (Action::PrevPolicy | Action::NextPolicy)) => {
                if self.read() != Ok(cx.st().policy.set(self.policy).rules.content) {
                    cx.say("Save this policy's settings first (F2), or leave with Esc");
                    return Nav::Stay;
                }
                let n = stepped(cx, self.policy, a);
                *self = ContentForm::new(cx.st(), n);
                Nav::Stay
            }
            Some(Action::Preferred) => {
                cx.say("This rule has no Preferred variant");
                Nav::Stay
            }
            Some(Action::PickList) | Some(Action::CopyNormalPreferred) => Nav::Stay,
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        answer_copy(cx, id, a, &mut self.pending)
    }
    fn draw(&self, d: &mut Draw) {
        use crate::widgets::{Slot, SlotLook};
        // The requirements as sentences, the time frame
        // under them.
        let a = d.area;
        let x = 14;
        let lines: [(usize, &str, usize, Option<&str>); 5] = [
            (0, "Minimum content requirement", 4, Some("%")),
            (1, "Maximum content requirement", 4, Some("%")),
            (2, "Time frame:", 16, None),
            (3, "from hour", 3, None),
            (4, "through hour", 3, None),
        ];
        let mut slots = Vec::new();
        for (k, (field, label, width, after)) in lines.into_iter().enumerate() {
            let y = 6 + 2 * k;
            let lx = if field >= 3 { x + 4 } else { x };
            d.cv.text(a.x + lx, a.y + y, label, LABEL);
            let vx = lx + label.len() + 1;
            slots.push(Slot {
                field,
                label: (0, 0),
                look: SlotLook::Hidden,
                value: (vx, y),
                width,
            });
            if let Some(t) = after {
                d.cv.text(a.x + vx + width + 1, a.y + y, t, LABEL);
            }
        }
        self.form.draw_slots(&mut d.cv, a.x, a.y, &slots);
        d.cv.text(
            a.x + x,
            a.y + 17,
            "Songs meet the quota by their content flag.",
            BODY,
        );
        let same = same_part(d.st, self.policy, Part::Content);
        policy_bar(d, d.area, self.policy, &same);
    }
}

/// Media protection: one setting for the station, kept with policy 1.
#[derive(Debug)]
pub struct MediaForm {
    form: Form,
}

const MEDIA_SAME: [&str; 2] = ["No back-to-back", "Time separation"];

impl MediaForm {
    fn new(st: &StationState) -> MediaForm {
        let m = st.policy.set(1).rules.media.as_ref();
        let (same, time) = match m.map(|m| m.same) {
            Some(juggler_core::rules::MediaProtect::Seconds(s)) => {
                (MEDIA_SAME[1], juggler_store::rules_text::ms(s))
            }
            _ => (MEDIA_SAME[0], String::new()),
        };
        let mut fields = vec![
            Field::new(
                "Maximum media length (1–4)",
                Kind::Digits(1),
                &m.map(|m| m.length.to_string()).unwrap_or_default(),
            ),
            Field::new(
                "Protect same media",
                Kind::Toggle(MEDIA_SAME.to_vec()),
                same,
            ),
            Field::new("  time M:SS", Kind::Text(5), &time),
        ];
        // Each exception: its first character, back to back or a time, and the time.
        for i in 0..5 {
            let e = m.and_then(|m| m.exceptions.get(i));
            let (prot, time) = match e.map(|(_, p)| *p) {
                Some(juggler_core::rules::MediaProtect::Seconds(s)) => {
                    (MEDIA_SAME[1], juggler_store::rules_text::ms(s))
                }
                _ => (MEDIA_SAME[0], String::new()),
            };
            fields.push(Field::new(
                &format!("Exception {} character", i + 1),
                Kind::Text(1),
                &e.map(|(c, _)| c.to_string()).unwrap_or_default(),
            ));
            fields.push(Field::new(
                &format!("Exception {} protect", i + 1),
                Kind::Toggle(MEDIA_SAME.to_vec()),
                prot,
            ));
            fields.push(Field::new(
                &format!("Exception {} time", i + 1),
                Kind::Text(5),
                &time,
            ));
        }
        MediaForm {
            form: Form::new(fields),
        }
    }

    fn read(&self) -> Result<Option<juggler_core::rules::MediaSettings>, String> {
        use juggler_core::rules::{MediaProtect, MediaSettings};
        use juggler_store::rules_text::parse_ms;
        let len = self.form.get(0);
        if len.trim().is_empty() {
            return Ok(None);
        }
        let length = len
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|n| (1..=4).contains(n))
            .ok_or("The media length is 1–4")?;
        let same = if self.form.get(1) == MEDIA_SAME[1] {
            MediaProtect::Seconds(
                parse_ms(&self.form.get(2))
                    .filter(|s| *s > 0)
                    .ok_or("Time separation is M:SS")?,
            )
        } else {
            MediaProtect::BackToBack
        };
        let mut exceptions = Vec::new();
        for i in 0..5 {
            let f = 3 + 3 * i;
            let Some(c) = self.form.get(f).trim().chars().next() else {
                continue;
            };
            let p = if self.form.get(f + 1) == MEDIA_SAME[1] {
                MediaProtect::Seconds(
                    parse_ms(&self.form.get(f + 2))
                        .filter(|s| *s > 0)
                        .ok_or("An exception's time is M:SS")?,
                )
            } else {
                MediaProtect::BackToBack
            };
            exceptions.push((c, p));
        }
        Ok(Some(MediaSettings {
            length,
            same,
            exceptions,
        }))
    }
}

impl Screen for MediaForm {
    fn section(&self) -> Section {
        Section::RuleForm
    }
    fn title(&self) -> String {
        "Media protection".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Analysis) => crate::screens::analysis::stats_for(cx, Stat::Media),
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read() {
                Ok(m) => {
                    let mut r = cx.st().policy.set(1).rules.clone();
                    r.media = m;
                    cx.commit(ChangeSet::one(Change::SetRuleSettings {
                        policy: 1,
                        rules: Box::new(r),
                    }));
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
    fn draw(&self, d: &mut Draw) {
        use crate::widgets::{Slot, SlotLook};
        // The media length, the protection of the same
        // media, and the exceptions by their first character. One setting for the station.
        let a = d.area;
        let x = 20;
        let hidden = |field, value, width| Slot {
            field,
            label: (0, 0),
            look: SlotLook::Hidden,
            value,
            width,
        };
        let mut slots = vec![hidden(0, (x + 22, 2), 2)];
        d.cv.text(a.x + x, a.y + 2, "Maximum media length:", LABEL);
        d.cv.text(a.x + x, a.y + 4, "Protect same media:", LABEL);
        d.cv.text(a.x + x + 27, a.y + 5, "Mn:Sc", LABEL);
        slots.push(hidden(1, (x + 3, 6), 16));
        slots.push(hidden(2, (x + 27, 6), 6));
        d.cv.text(
            a.x + x,
            a.y + 9,
            "Except if the first character is one",
            LABEL,
        );
        d.cv.text(
            a.x + x + 2,
            a.y + 10,
            "of the following, then protect:",
            LABEL,
        );
        d.cv.text(a.x + x + 27, a.y + 12, "Mn:Sc", LABEL);
        for i in 0..5 {
            let (f, y) = (3 + 3 * i, 13 + i);
            slots.push(hidden(f, (x, y), 2));
            slots.push(hidden(f + 1, (x + 3, y), 16));
            slots.push(hidden(f + 2, (x + 27, y), 6));
        }
        self.form.draw_slots(&mut d.cv, a.x, a.y, &slots);
        let foot = format!("{}   {}", d.st.info.call_letters, d.st.info.slogan);
        d.cv.text_max(a.x + 1, a.y + a.h - 1, &foot, BODY, a.w - 2);
    }
}

/// AM/PM drive protection: letters A–H, up to two a cell, for yesterday and today.
#[derive(Debug)]
pub struct AmPmScreen {
    policy: u8,
    grid: Grid,
    pending: Option<ChangeSet>,
}

impl AmPmScreen {
    fn new(st: &StationState, policy: u8) -> AmPmScreen {
        use juggler_store::rules_text::letters;
        // The screen draws the hours itself, as the no-repeat grid does.
        let mut grid = Grid::new(
            vec!["Ystdy".into(), "Today".into()],
            vec![String::new(); 24],
            2,
        );
        grid.upper = true;
        grid.spaced = true;
        let am = st.policy.set(policy).rules.am_pm;
        for h in 0..24 {
            grid.cells[0][h] = letters(am.yesterday[h]);
            grid.cells[1][h] = letters(am.today[h]);
        }
        AmPmScreen {
            policy,
            grid,
            pending: None,
        }
    }

    fn read(&self) -> Result<juggler_core::rules::AmPm, String> {
        use juggler_store::rules_text::parse_letters;
        let mut am = juggler_core::rules::AmPm::default();
        for h in 0..24 {
            am.yesterday[h] = parse_letters(&self.grid.cells[0][h]).ok_or("Letters A–H")?;
            am.today[h] = parse_letters(&self.grid.cells[1][h]).ok_or("Letters A–H")?;
        }
        Ok(am)
    }
}

impl Screen for AmPmScreen {
    fn section(&self) -> Section {
        Section::TextGrid
    }
    fn title(&self) -> String {
        "AM/PM drive protection".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Hours sharing a letter protect each other; yesterday's letters protect today's hours"
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Analysis) => crate::screens::analysis::turnovers(cx),
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read() {
                Ok(am) => {
                    let mut r = cx.st().policy.set(self.policy).rules.clone();
                    r.am_pm = am;
                    let saved = save_rules(cx, self.policy, Part::AmPm, r);
                    after_save(saved, &mut self.pending)
                }
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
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
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        answer_copy(cx, id, a, &mut self.pending)
    }
    fn draw(&self, d: &mut Draw) {
        // The hours over yesterday's and today's rows,
        // ruled. Labels and 24 hours fill the body's width exactly.
        let a = d.area;
        let (x, lw, cw) = (a.x, 6, 3);
        self.grid.draw(&mut d.cv, x, a.y + 4, lw, cw, &|_, _| PANEL);
        for r in 0..=2 {
            d.cv.text(x + lw - 1, a.y + 4 + 2 * r, &"─".repeat(24 * cw), BODY);
        }
        crate::screens::draw_hour_heads(d, x + lw, a.y + 2, cw);
        let same = same_part(d.st, self.policy, Part::AmPm);
        policy_bar(d, d.area, self.policy, &same);
    }
}

/// Define prior day: for each weekday, which earlier weekday is its prior day.
#[derive(Debug)]
pub struct PriorDaysForm {
    policy: u8,
    form: Form,
    pending: Option<ChangeSet>,
}

const DAY_CHOICES: [&str; 8] = ["", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

impl PriorDaysForm {
    fn new(st: &StationState, policy: u8) -> PriorDaysForm {
        use juggler_core::time::Weekday;
        let p = st.policy.set(policy).rules.prior_days;
        PriorDaysForm {
            policy,
            pending: None,
            form: Form::new(
                Weekday::ALL
                    .iter()
                    .map(|d| {
                        Field::new(
                            &format!("On {}, prior day is", d.short()),
                            Kind::Toggle(DAY_CHOICES.to_vec()),
                            p[d.index()]
                                .map(|w| DAY_CHOICES[w.index() + 1])
                                .unwrap_or(""),
                        )
                    })
                    .collect(),
            ),
        }
    }

    fn read(&self) -> [Option<juggler_core::time::Weekday>; 7] {
        use juggler_core::time::Weekday;
        let mut out = [None; 7];
        for d in Weekday::ALL {
            let v = self.form.get(d.index());
            out[d.index()] = DAY_CHOICES
                .iter()
                .position(|c| !c.is_empty() && **c == v)
                .map(|i| Weekday::from_index(i - 1));
        }
        out
    }
}

impl Screen for PriorDaysForm {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::RuleForm
    }
    fn title(&self) -> String {
        format!("Define Prior Day  Policy {}", self.policy)
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Analysis) => crate::screens::analysis::turnovers(cx),
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut r = cx.st().policy.set(self.policy).rules.clone();
                r.prior_days = self.read();
                let saved = save_rules(cx, self.policy, Part::PriorDays, r);
                after_save(saved, &mut self.pending)
            }
            Some(Action::PickList) => Nav::Stay,
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        answer_copy(cx, id, a, &mut self.pending)
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 46, 12);
        dialog(&mut d.cv, r, Some(&self.title()));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 26);
        d.cv.text(
            r.x + 2,
            r.y + 10,
            "Blank: no prior day rules that day.",
            BODY,
        );
    }
}

// ------------------------------------------------------------------ daypart regions

pub fn regions(cx: &mut Ctx) -> Nav {
    let mut grid = Grid::week(1);
    grid.upper = true;
    for d in 0..7 {
        for h in 0..24 {
            let c = juggler_store::rules_text::region_char(cx.st().dayparts.regions[d][h]);
            grid.cells[d][h] = c.to_string();
        }
    }
    Nav::Push(Box::new(Regions { grid }))
}

/// Daypart regions: A–D, `*` for every region, `.` for hours the rotation rules
/// ignore.
#[derive(Debug)]
pub struct Regions {
    grid: Grid,
}

impl Screen for Regions {
    fn section(&self) -> Section {
        Section::RegionGrid
    }
    fn title(&self) -> String {
        "Daypart regions".into()
    }
    fn status(&self, _: &StationState) -> String {
        "A–D a region, * every region, . ignored by rotation rules; F5 sets which rules cross"
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Analysis) => crate::screens::analysis::turnovers(cx),
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut d = cx.st().dayparts.clone();
                for (day, row) in d.regions.iter_mut().enumerate() {
                    for (h, c) in row.iter_mut().enumerate() {
                        let ch = self.grid.cells[day][h].bytes().next().unwrap_or(b'*');
                        *c = juggler_store::rules_text::region_cell(ch);
                    }
                }
                cx.commit(ChangeSet::one(Change::SetDayparts(d)));
                Nav::Pop
            }
            Some(Action::RegionRules) => Nav::Push(Box::new(RegionRules::new(cx.st()))),
            None if k.text.is_some_and(|c| !"ABCDabcd*.".contains(c)) => Nav::Stay,
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let a = d.area;
        let r = Rect {
            x: a.x + 1,
            y: a.y + 1,
            w: 6 + 24 * 3 + 2,
            h: 11,
        };
        panel(&mut d.cv, r, "Daypart regions");
        self.grid
            .draw(&mut d.cv, r.x + 2, r.y + 1, 5, 3, &|_, _| PANEL);
    }
}

/// Which rotation rules look across daypart regions.
#[derive(Debug)]
pub struct RegionRules {
    form: Form,
}

impl RegionRules {
    fn new(st: &StationState) -> RegionRules {
        let a = st.dayparts.across;
        let yn = |b: bool| if b { "Yes" } else { "No" };
        let t = || Kind::Toggle(vec!["No", "Yes"]);
        RegionRules {
            form: Form::new(vec![
                Field::new("Daypart Rotation", t(), yn(a.daypart_rotation)),
                Field::new("Hour Rotation", t(), yn(a.hour_rotation)),
                Field::new("Play Window", t(), yn(a.play_window)),
                Field::new("Minimum/Maximum Separation", t(), yn(a.separation)),
            ]),
        }
    }
}

impl Screen for RegionRules {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::RuleForm
    }
    fn title(&self) -> String {
        "Rules across regions".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Analysis) => crate::screens::analysis::turnovers(cx),
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let mut d = cx.st().dayparts.clone();
                d.across = juggler_core::daypart::RegionAcross {
                    daypart_rotation: self.form.get(0) == "Yes",
                    hour_rotation: self.form.get(1) == "Yes",
                    play_window: self.form.get(2) == "Yes",
                    separation: self.form.get(3) == "Yes",
                };
                cx.commit(ChangeSet::one(Change::SetDayparts(d)));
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
        let r = centered(d.area, 58, 10);
        dialog(
            &mut d.cv,
            r,
            Some("Should this rule be respected from region to region?"),
        );
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 30);
        d.cv.text(
            r.x + 2,
            r.y + 7,
            "No: the rule works within each region.",
            BODY,
        );
    }
}

// ------------------------------------------------------------------ hour-and-minute grids

/// Save several parts of policy `n`'s rules at once. A policy that had a part set identically
/// gets that part copied too, if the user agrees: returns that change for the caller to offer.
fn save_parts(
    cx: &mut Ctx,
    n: u8,
    parts: &[Part],
    new: RuleSettings,
) -> Option<(Vec<u8>, ChangeSet)> {
    let old = cx.st().policy.set(n).rules.clone();
    let changed: Vec<Part> = parts
        .iter()
        .copied()
        .filter(|p| !part_eq(*p, &old, &new))
        .collect();
    let mut others: BTreeMap<u8, Vec<Part>> = BTreeMap::new();
    for p in &changed {
        for m in same_part(cx.st(), n, *p) {
            if m != n && cx.st().policy.grid.assigned(m) {
                others.entry(m).or_default().push(*p);
            }
        }
    }
    let mut cs = ChangeSet::default();
    for (m, ps) in &others {
        let mut r = cx.st().policy.set(*m).rules.clone();
        for p in ps {
            copy_part(*p, &new, &mut r);
        }
        cs.push(Change::SetRuleSettings {
            policy: *m,
            rules: Box::new(r),
        });
    }
    cx.commit(ChangeSet::one(Change::SetRuleSettings {
        policy: n,
        rules: Box::new(new),
    }));
    (!others.is_empty()).then(|| (others.into_keys().collect(), cs))
}

/// Rules kept as hours and minutes per category, three to a screen:
/// yesterday, prior day and artist/title/album separation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HmGroup {
    Yesterday,
    PriorDay,
    Separation,
}

impl HmGroup {
    fn name(self) -> &'static str {
        match self {
            HmGroup::Yesterday => "Yesterday rules",
            HmGroup::PriorDay => "Prior day rules",
            HmGroup::Separation => "Artist/title/album separation",
        }
    }

    fn heads(self) -> [&'static str; 3] {
        match self {
            HmGroup::Separation => ["Artist", "Title", "Album"],
            _ => ["Song", "Title", "Artist"],
        }
    }

    /// The three rules, in the preferred slot or the normal one.
    fn parts(self, slot: usize) -> [Part; 3] {
        match self {
            HmGroup::Yesterday => [Part::DayBack(0), Part::DayBack(1), Part::DayBack(2)],
            HmGroup::PriorDay => [Part::DayBack(3), Part::DayBack(4), Part::DayBack(5)],
            HmGroup::Separation => [Part::Artist(slot), Part::Title(slot), Part::Album(slot)],
        }
    }

    fn max(self) -> u32 {
        match self {
            HmGroup::Separation => juggler_core::rules::SEPARATION_MAX,
            _ => juggler_core::rules::YESTERDAY_MAX,
        }
    }
}

fn hm_part(r: &RuleSettings, p: Part) -> &BTreeMap<CatCode, u32> {
    match p {
        Part::DayBack(i) => day_back(r, i),
        Part::Artist(i) => &r.artist[i],
        Part::Title(i) => &r.title[i],
        Part::Album(i) => &r.album[i],
        _ => unreachable!("not an hour-and-minute rule"),
    }
}

fn hm_part_mut(r: &mut RuleSettings, p: Part) -> &mut BTreeMap<CatCode, u32> {
    match p {
        Part::DayBack(i) => day_back_mut(r, i),
        Part::Artist(i) => &mut r.artist[i],
        Part::Title(i) => &mut r.title[i],
        Part::Album(i) => &mut r.album[i],
        _ => unreachable!("not an hour-and-minute rule"),
    }
}

#[derive(Debug)]
pub struct HmGrid {
    group: HmGroup,
    policy: u8,
    /// Normal (0) or preferred (1) settings; only separation has both.
    slot: usize,
    cats: Vec<CatCode>,
    grid: Grid,
    pending: Option<ChangeSet>,
}

pub fn hm_grid(cx: &mut Ctx, group: HmGroup) -> Nav {
    Nav::Push(Box::new(HmGrid::new(cx.st(), group, current_policy(cx))))
}

impl HmGrid {
    fn new(st: &StationState, group: HmGroup, policy: u8) -> HmGrid {
        let cats: Vec<CatCode> = st.policy.categories.keys().copied().collect();
        let grid = Grid::new(
            cats.iter()
                .map(|c| format!("{c} {}", st.policy.categories[c].name))
                .collect(),
            (0..3)
                .flat_map(|_| ["Hr".to_string(), "Mn".to_string()])
                .collect(),
            2,
        );
        let mut g = HmGrid {
            group,
            policy,
            slot: 0,
            cats,
            grid,
            pending: None,
        };
        g.load(st);
        g
    }

    /// The grid's cells from the policy's saved settings.
    fn cells(&self, st: &StationState) -> Vec<Vec<String>> {
        let r = &st.policy.set(self.policy).rules;
        self.cats
            .iter()
            .map(|c| {
                self.group
                    .parts(self.slot)
                    .iter()
                    .flat_map(|p| match hm_part(r, *p).get(c) {
                        Some(s) => [(s / 3600).to_string(), (s % 3600 / 60).to_string()],
                        None => [String::new(), String::new()],
                    })
                    .collect()
            })
            .collect()
    }

    fn load(&mut self, st: &StationState) {
        self.grid.cells = self.cells(st);
    }

    fn dirty(&self, st: &StationState) -> bool {
        self.grid.cells != self.cells(st)
    }

    /// The settings the grid shows, or the first cell that is not a time, with why.
    fn read(&self, st: &StationState) -> Result<RuleSettings, ((usize, usize), String)> {
        let mut r = st.policy.set(self.policy).rules.clone();
        let max = self.group.max();
        for (k, p) in self.group.parts(self.slot).into_iter().enumerate() {
            let map = hm_part_mut(&mut r, p);
            for (row, c) in self.cats.iter().enumerate() {
                let (h, m) = (
                    self.grid.cells[row][2 * k].trim(),
                    self.grid.cells[row][2 * k + 1].trim(),
                );
                let num = |v: &str| {
                    if v.is_empty() {
                        Some(0)
                    } else {
                        v.parse::<u32>().ok()
                    }
                };
                let secs = match (num(h), num(m)) {
                    (Some(h), Some(m)) if m < 60 => h * 3600 + m * 60,
                    (Some(_), _) => return Err(((row, 2 * k + 1), "Minutes are 0–59".into())),
                    _ => return Err(((row, 2 * k), "Hours are a number".into())),
                };
                if secs > max {
                    return Err((
                        (row, 2 * k),
                        format!("At most {}:{:02}", max / 3600, max % 3600 / 60),
                    ));
                }
                // Blank or zero: the rule is off for this category.
                if secs == 0 {
                    map.remove(c);
                } else {
                    map.insert(*c, secs);
                }
            }
        }
        Ok(r)
    }

    /// The policies set the same as this one in all three rules.
    fn same(&self, st: &StationState) -> Vec<u8> {
        let parts = self.group.parts(self.slot);
        let mut same = same_part(st, self.policy, parts[0]);
        for p in &parts[1..] {
            let also = same_part(st, self.policy, *p);
            same.retain(|m| also.contains(m));
        }
        same
    }
}

impl Screen for HmGrid {
    fn section(&self) -> Section {
        // Only separation has a preferred variant (F8).
        if self.group == HmGroup::Separation {
            Section::RuleGrid
        } else {
            Section::PolicyGridRules
        }
    }
    fn title(&self) -> String {
        format!(
            "{}{}",
            self.group.name(),
            if self.slot == 1 { "  Preferred" } else { "" }
        )
    }
    fn status(&self, _: &StationState) -> String {
        match self.group {
            HmGroup::PriorDay => {
                "Hours and minutes, up to 7:59; blank: off. F5 says which day is the prior day"
                    .into()
            }
            HmGroup::Yesterday => "Hours and minutes, up to 7:59; blank: off. F2 saves".into(),
            HmGroup::Separation => {
                "Hours and minutes, up to 24:00; blank: off. F8 normal/preferred".into()
            }
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read(cx.st()) {
                Ok(new) => {
                    let parts = self.group.parts(self.slot);
                    match save_parts(cx, self.policy, &parts, new) {
                        Some((others, cs)) => {
                            self.pending = Some(cs);
                            ask_copy(&others)
                        }
                        None => Nav::Pop,
                    }
                }
                Err(((r, c), e)) => {
                    (self.grid.r, self.grid.c) = (r, c);
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(Action::PrevPolicy | Action::NextPolicy | Action::Preferred)
                if self.dirty(cx.st()) =>
            {
                cx.say("F2 saves the changes first, or Esc leaves them");
                Nav::Stay
            }
            Some(a @ (Action::PrevPolicy | Action::NextPolicy)) => {
                self.policy = stepped(cx, self.policy, a);
                self.load(cx.st());
                Nav::Stay
            }
            Some(Action::Preferred) if self.group == HmGroup::Separation => {
                self.slot = 1 - self.slot;
                self.load(cx.st());
                Nav::Stay
            }
            // The other slot's settings into the grid; F2 saves them here.
            Some(Action::CopyNormalPreferred) if self.group == HmGroup::Separation => {
                self.slot = 1 - self.slot;
                let cells = self.cells(cx.st());
                self.slot = 1 - self.slot;
                self.grid.cells = cells;
                cx.say(if self.slot == 1 {
                    "Copied from normal; F2 saves"
                } else {
                    "Copied from preferred; F2 saves"
                });
                Nav::Stay
            }
            Some(Action::PriorDays) if self.group == HmGroup::PriorDay => {
                Nav::Push(Box::new(PriorDaysForm::new(cx.st(), self.policy)))
            }
            Some(Action::Analysis) => crate::screens::analysis::turnovers(cx),
            None if k.text.is_some_and(|c| !c.is_ascii_digit()) => Nav::Stay,
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if id == COPY_SAME
            && a == Answer::Yes
            && let Some(cs) = self.pending.take()
        {
            cx.commit(cs);
        }
        Nav::Pop
    }
    fn draw(&self, d: &mut Draw) {
        // Each rule over its own "Hr Mn" pair, a line between them,
        // and the station and the policy at the foot.
        let a = d.area;
        let (x, lw, cw) = (a.x + 1, 22, 6);
        self.grid.draw(&mut d.cv, x, a.y + 2, lw, cw, &|_, _| PANEL);
        for k in 0..=3 {
            let sx = x + lw + 2 * cw * k - 1;
            for y in a.y + 1..a.y + a.h - 1 {
                d.cv.put(sx, y, '│', BODY);
            }
        }
        for (k, head) in self.group.heads().iter().enumerate() {
            let bx = x + lw + 2 * cw * k;
            d.cv.text(bx + (2 * cw - 1 - head.len()) / 2, a.y + 1, head, LABEL);
        }
        d.cv.text(x, a.y + 2, "Cat Category name", LABEL);
        policy_bar(d, a, self.policy, &self.same(d.st));
    }
}

// ------------------------------------------------------------------ menu openers

/// The rule screens as the rule menus open them.
pub fn yesterday_rules(cx: &mut Ctx) -> Nav {
    hm_grid(cx, HmGroup::Yesterday)
}
pub fn prior_day_rules(cx: &mut Ctx) -> Nav {
    hm_grid(cx, HmGroup::PriorDay)
}
pub fn separation_rules(cx: &mut Ctx) -> Nav {
    hm_grid(cx, HmGroup::Separation)
}
pub fn min_max_separation(cx: &mut Ctx) -> Nav {
    cat_grid(cx, CatGridKind::MinMax)
}
pub fn play_window(cx: &mut Ctx) -> Nav {
    cat_grid(cx, CatGridKind::Rotation)
}
pub fn am_pm_drive(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(AmPmScreen::new(cx.st(), current_policy(cx))))
}
pub fn energy(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(EnergyForm::new(cx.st(), 0, current_policy(cx))))
}
pub fn mood(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(EnergyForm::mood(cx.st(), 0, current_policy(cx))))
}
pub fn tempo(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(TempoScreen::new(cx.st(), 0, current_policy(cx))))
}
pub fn texture(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(TextureScreen::new(cx.st(), 0, current_policy(cx))))
}
pub fn bpm(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(BpmForm::new(cx.st(), 0, current_policy(cx))))
}
pub fn special_artist(cx: &mut Ctx) -> Nav {
    special_grid(cx)
}
pub fn artist_group(cx: &mut Ctx) -> Nav {
    group_grid(cx)
}
pub fn sound_code(cx: &mut Ctx) -> Nav {
    sound_grid(cx)
}
pub fn role(cx: &mut Ctx) -> Nav {
    role_grid(cx)
}
pub fn type_rule(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(CodeTableScreen::new(
        cx.st(),
        0,
        current_policy(cx),
        false,
    )))
}
pub fn era(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(CodeTableScreen::new(
        cx.st(),
        0,
        current_policy(cx),
        true,
    )))
}
pub fn content_quota(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(ContentForm::new(cx.st(), current_policy(cx))))
}
pub fn media_protection(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(MediaForm::new(cx.st())))
}

// ------------------------------------------------------------------ separation and window grids

/// Two more rule tables typed in place: minimum and maximum
/// separation per level in days, hours and minutes, and the last play window with the
/// days of history the rotation rules look back over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatGridKind {
    MinMax,
    Rotation,
}

impl CatGridKind {
    fn parts(self) -> [Part; 2] {
        match self {
            CatGridKind::MinMax => [Part::MinSep, Part::MaxSep],
            CatGridKind::Rotation => [Part::PlayWindow, Part::Cutoff],
        }
    }
}

#[derive(Debug)]
pub struct CatGrid {
    kind: CatGridKind,
    policy: u8,
    cats: Vec<CatCode>,
    grid: Grid,
    pending: Option<ChangeSet>,
}

pub fn cat_grid(cx: &mut Ctx, kind: CatGridKind) -> Nav {
    Nav::Push(Box::new(CatGrid::new(cx.st(), kind, current_policy(cx))))
}

fn dhm_cells(s: Option<&u32>) -> [String; 3] {
    match s {
        Some(s) => [
            (s / 86_400).to_string(),
            (s % 86_400 / 3600).to_string(),
            (s % 3600 / 60).to_string(),
        ],
        None => Default::default(),
    }
}

fn hm_cells(s: u32) -> [String; 2] {
    [(s / 3600).to_string(), (s % 3600 / 60).to_string()]
}

impl CatGrid {
    fn new(st: &StationState, kind: CatGridKind, policy: u8) -> CatGrid {
        let cats: Vec<CatCode> = st.policy.categories.keys().copied().collect();
        let (cols, max): (Vec<&str>, usize) = match kind {
            CatGridKind::MinMax => ((0..6).flat_map(|_| ["Dy", "Hr", "Mn"]).collect(), 2),
            CatGridKind::Rotation => (vec!["Hr", "Mn", "Hr", "Mn", ""], 3),
        };
        let grid = Grid::new(
            cats.iter()
                .map(|c| format!("{c} {}", st.policy.categories[c].name))
                .collect(),
            cols.into_iter().map(String::from).collect(),
            max,
        );
        let mut g = CatGrid {
            kind,
            policy,
            cats,
            grid,
            pending: None,
        };
        g.grid.cells = g.cells(st);
        g
    }

    fn cells(&self, st: &StationState) -> Vec<Vec<String>> {
        let r = &st.policy.set(self.policy).rules;
        self.cats
            .iter()
            .map(|c| match self.kind {
                CatGridKind::MinMax => [&r.min_separation, &r.max_separation]
                    .iter()
                    .flat_map(|m| (1..=3).flat_map(|l| dhm_cells(m.get(&LevelKey::new(*c, l)))))
                    .collect(),
                CatGridKind::Rotation => {
                    let mut row: Vec<String> = match r.play_window.get(c) {
                        Some((b, a)) => hm_cells(*b).into_iter().chain(hm_cells(*a)).collect(),
                        None => vec![String::new(); 4],
                    };
                    row.push(
                        r.history_cutoff
                            .get(c)
                            .map(|d| d.to_string())
                            .unwrap_or_default(),
                    );
                    row
                }
            })
            .collect()
    }

    fn dirty(&self, st: &StationState) -> bool {
        self.grid.cells != self.cells(st)
    }

    /// The settings the grid shows, or the first cell that is wrong, with why.
    fn read(&self, st: &StationState) -> Result<RuleSettings, ((usize, usize), String)> {
        use juggler_core::rules::{MAX_SEPARATION_MAX, MIN_SEPARATION_MAX};
        let mut r = st.policy.set(self.policy).rules.clone();
        let num = |row: usize, col: usize| -> Result<u32, ((usize, usize), String)> {
            let v = self.grid.cells[row][col].trim();
            if v.is_empty() {
                Ok(0)
            } else {
                v.parse()
                    .map_err(|_| ((row, col), "A number, or blank".to_string()))
            }
        };
        for (row, c) in self.cats.iter().enumerate() {
            match self.kind {
                CatGridKind::MinMax => {
                    for (k, max) in [MIN_SEPARATION_MAX, MAX_SEPARATION_MAX]
                        .into_iter()
                        .enumerate()
                    {
                        for l in 1..=3u8 {
                            let col = 9 * k + 3 * (l as usize - 1);
                            let (dy, hr, mn) =
                                (num(row, col)?, num(row, col + 1)?, num(row, col + 2)?);
                            if hr > 23 {
                                return Err(((row, col + 1), "Hours are 0–23".into()));
                            }
                            if mn > 59 {
                                return Err(((row, col + 2), "Minutes are 0–59".into()));
                            }
                            let secs = dy * 86_400 + hr * 3600 + mn * 60;
                            if secs > max {
                                return Err(((row, col), format!("At most {} days", max / 86_400)));
                            }
                            let m = if k == 0 {
                                &mut r.min_separation
                            } else {
                                &mut r.max_separation
                            };
                            let key = LevelKey::new(*c, l);
                            if secs == 0 {
                                m.remove(&key);
                            } else {
                                m.insert(key, secs);
                            }
                        }
                    }
                }
                CatGridKind::Rotation => {
                    let mut side = [0u32; 2];
                    for (k, s) in side.iter_mut().enumerate() {
                        let (hr, mn) = (num(row, 2 * k)?, num(row, 2 * k + 1)?);
                        if mn > 59 {
                            return Err(((row, 2 * k + 1), "Minutes are 0–59".into()));
                        }
                        *s = hr * 3600 + mn * 60;
                    }
                    let max = juggler_core::rules::PLAY_WINDOW_MAX;
                    if let Some(k) = side.iter().position(|s| *s > max) {
                        return Err((
                            (row, 2 * k),
                            format!("At most {}:{:02}", max / 3600, max % 3600 / 60),
                        ));
                    }
                    if side == [0, 0] {
                        r.play_window.remove(c);
                    } else {
                        r.play_window.insert(*c, (side[0], side[1]));
                    }
                    match num(row, 4)? {
                        0 => {
                            r.history_cutoff.remove(c);
                        }
                        d @ 1..=250 => {
                            r.history_cutoff.insert(*c, d as u16);
                        }
                        _ => return Err(((row, 4), "Days are 1–250".into())),
                    }
                }
            }
        }
        Ok(r)
    }

    fn same(&self, st: &StationState) -> Vec<u8> {
        let [a, b] = self.kind.parts();
        let also = same_part(st, self.policy, b);
        same_part(st, self.policy, a)
            .into_iter()
            .filter(|m| also.contains(m))
            .collect()
    }
}

impl Screen for CatGrid {
    fn section(&self) -> Section {
        Section::PolicyGridRules
    }
    fn title(&self) -> String {
        match self.kind {
            CatGridKind::MinMax => "Minimum-maximum separation".into(),
            CatGridKind::Rotation => "Rotation/play window".into(),
        }
    }
    fn status(&self, _: &StationState) -> String {
        match self.kind {
            CatGridKind::MinMax => {
                "Days, hours and minutes per level; blank: off. F3/F4 policy".into()
            }
            CatGridKind::Rotation => {
                "Rotate through other dayparts and hours, and plays back: N on the priority list"
                    .into()
            }
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read(cx.st()) {
                Ok(new) => match save_parts(cx, self.policy, &self.kind.parts(), new) {
                    Some((others, cs)) => {
                        self.pending = Some(cs);
                        ask_copy(&others)
                    }
                    None => Nav::Pop,
                },
                Err(((r, c), e)) => {
                    (self.grid.r, self.grid.c) = (r, c);
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(Action::PrevPolicy | Action::NextPolicy) if self.dirty(cx.st()) => {
                cx.say("F2 saves the changes first, or Esc leaves them");
                Nav::Stay
            }
            Some(a @ (Action::PrevPolicy | Action::NextPolicy)) => {
                self.policy = stepped(cx, self.policy, a);
                self.grid.cells = self.cells(cx.st());
                Nav::Stay
            }
            Some(Action::Analysis) => crate::screens::analysis::turnovers(cx),
            None if k.text.is_some_and(|c| !c.is_ascii_digit()) => Nav::Stay,
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if id == COPY_SAME
            && a == Answer::Yes
            && let Some(cs) = self.pending.take()
        {
            cx.commit(cs);
        }
        Nav::Pop
    }
    fn draw(&self, d: &mut Draw) {
        // Headings over groups of columns, a line
        // between the groups, and the station and the policy at the foot.
        let a = d.area;
        let x = a.x + 1;
        // (left, width, row, text) for each heading.
        type Heading = (usize, usize, usize, String);
        let (lw, cw, seps, heads): (usize, usize, Vec<usize>, Vec<Heading>) = match self.kind {
            CatGridKind::MinMax => {
                let gx = x + 18;
                let mut heads = vec![
                    (gx, 26, a.y + 1, "Minimum separation".to_string()),
                    (gx + 27, 26, a.y + 1, "Maximum separation".to_string()),
                ];
                for l in 0..6 {
                    heads.push((gx + 9 * l, 8, a.y + 2, format!("Level {}", l % 3 + 1)));
                }
                // Full height before, between and after the two groups; the lines between
                // levels start under the group headings, below.
                (18, 3, vec![gx - 1, gx + 26, gx + 53], heads)
            }
            CatGridKind::Rotation => {
                let gx = x + 22;
                let heads = vec![
                    (gx, 19, a.y + 1, "Last play window".to_string()),
                    (gx, 10, a.y + 2, "before".to_string()),
                    (gx + 10, 10, a.y + 2, "after".to_string()),
                    (gx + 20, 9, a.y + 1, "History".to_string()),
                    (gx + 20, 9, a.y + 2, "days back".to_string()),
                ];
                (22, 5, vec![gx - 1, gx + 19, gx + 29], heads)
            }
        };
        self.grid.draw(&mut d.cv, x, a.y + 3, lw, cw, &|_, _| PANEL);
        for sx in seps {
            for y in a.y + 1..a.y + a.h - 1 {
                d.cv.put(sx, y, '│', BODY);
            }
        }
        if self.kind == CatGridKind::MinMax {
            // Between the levels, below the group headings only.
            let gx = x + 18;
            for l in [1, 2, 4, 5] {
                for y in a.y + 2..a.y + a.h - 1 {
                    d.cv.put(gx + 9 * l - 1, y, '│', BODY);
                }
            }
        }
        for (hx, w, y, t) in heads {
            d.cv.text(hx + w.saturating_sub(t.len()) / 2, y, &t, LABEL);
        }
        d.cv.text(x, a.y + 3, "Cat Category name", LABEL);
        policy_bar(d, a, self.policy, &self.same(d.st));
    }
}

/// Level names for energy, mood and texture: station settings, the same in every policy
/// (Q-158).
const LEVEL_NAME_MAX: usize = 16;

/// The prompts for a texture's name, and a type's or an era's.
const TEXTURE_NAME: u32 = 40;
const CODE_NAME: u32 = 45;

fn level_name_key(word: &str, i: usize) -> String {
    format!("{word}_name_{}", i + 1)
}

// ------------------------------------------------------------------ special artists, groups

/// Special artist separation: the artists protected from themselves, each with the
/// time typed beside it in days, hours and minutes. The list of names is every policy's; a
/// name blank in every policy leaves the list.
#[derive(Debug)]
pub struct SpecialGrid {
    policy: u8,
    names: Vec<String>,
    grid: Grid,
    pending: Option<ChangeSet>,
}

const ADD_SPECIAL: u32 = 41;
const PICK_SPECIAL: u32 = 42;

pub fn special_grid(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(SpecialGrid::new(cx.st(), current_policy(cx))))
}

/// Every artist on a song, sorted, once each.
fn library_artists(st: &StationState) -> Vec<String> {
    let mut names: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for s in st.library.values() {
        names.insert(s.artist1.clone());
        if let Some(a) = &s.artist2 {
            names.insert(a.clone());
        }
    }
    names.into_iter().filter(|n| !n.is_empty()).collect()
}

impl SpecialGrid {
    fn new(st: &StationState, policy: u8) -> SpecialGrid {
        let names = special_names(st);
        let mut grid = Grid::new(
            names.clone(),
            ["Dy", "Hr", "Mn"].map(String::from).to_vec(),
            2,
        );
        grid.upper = false;
        let mut g = SpecialGrid {
            policy,
            names,
            grid,
            pending: None,
        };
        g.grid.cells = g.cells(st);
        g
    }

    fn cells(&self, st: &StationState) -> Vec<Vec<String>> {
        let r = &st.policy.set(self.policy).rules;
        self.names
            .iter()
            .map(|n| dhm_cells(r.special_artist.get(n)).to_vec())
            .collect()
    }

    fn dirty(&self, st: &StationState) -> bool {
        self.grid.cells != self.cells(st)
    }

    fn read(&self, st: &StationState) -> Result<RuleSettings, ((usize, usize), String)> {
        let max = juggler_core::rules::SPECIAL_ARTIST_MAX;
        let mut r = st.policy.set(self.policy).rules.clone();
        for (row, name) in self.names.iter().enumerate() {
            let mut v = [0u32; 3];
            for (c, x) in v.iter_mut().enumerate() {
                let t = self.grid.cells[row][c].trim();
                *x = if t.is_empty() {
                    0
                } else {
                    t.parse()
                        .map_err(|_| ((row, c), "A number, or blank".to_string()))?
                };
            }
            if v[1] > 23 {
                return Err(((row, 1), "Hours are 0–23".into()));
            }
            if v[2] > 59 {
                return Err(((row, 2), "Minutes are 0–59".into()));
            }
            let secs = v[0] * 86_400 + v[1] * 3600 + v[2] * 60;
            if secs > max {
                return Err(((row, 0), format!("At most {} days", max / 86_400)));
            }
            if secs == 0 {
                r.special_artist.remove(name);
            } else {
                r.special_artist.insert(name.clone(), secs);
            }
        }
        Ok(r)
    }

    /// A new special artist, spelled as on the songs, with a minute's separation in this
    /// policy until one is typed.
    fn add(&mut self, cx: &mut Ctx, typed: &str) -> Nav {
        let want = typed.trim().to_lowercase();
        let Some(name) = library_artists(cx.st())
            .into_iter()
            .find(|a| a.to_lowercase() == want)
        else {
            cx.say(format!("No song has the artist `{}`", typed.trim()));
            return Nav::Stay;
        };
        let mut r = cx.st().policy.set(self.policy).rules.clone();
        r.special_artist.entry(name.clone()).or_insert(60);
        cx.commit(ChangeSet::one(Change::SetRuleSettings {
            policy: self.policy,
            rules: Box::new(r),
        }));
        *self = SpecialGrid::new(cx.st(), self.policy);
        self.grid.r = self.names.iter().position(|n| *n == name).unwrap_or(0);
        Nav::Stay
    }
}

impl Screen for SpecialGrid {
    fn section(&self) -> Section {
        Section::SpecialArtists
    }
    fn title(&self) -> String {
        "Special artist separation".into()
    }
    fn status(&self, _: &StationState) -> String {
        "Ins types an artist, F5 picks one. Blank in every policy: no longer special".into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        let name = self.names.get(self.grid.r).cloned();
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read(cx.st()) {
                Ok(new) => match save_rules(cx, self.policy, Part::Special, new) {
                    Some((others, cs)) => {
                        self.pending = Some(cs);
                        ask_copy(&others)
                    }
                    None => Nav::Pop,
                },
                Err(((r, c), e)) => {
                    (self.grid.r, self.grid.c) = (r, c);
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(Action::PrevPolicy | Action::NextPolicy | Action::Insert | Action::PickList)
                if self.dirty(cx.st()) =>
            {
                cx.say("F2 saves the changes first, or Esc leaves them");
                Nav::Stay
            }
            Some(a @ (Action::PrevPolicy | Action::NextPolicy)) => {
                let n = stepped(cx, self.policy, a);
                *self = SpecialGrid::new(cx.st(), n);
                Nav::Stay
            }
            Some(Action::Insert) => Nav::Prompt {
                label: "Special artist, as spelled on the songs".into(),
                value: String::new(),
                max: 64,
                id: ADD_SPECIAL,
            },
            Some(Action::PickList) => Nav::Pick {
                title: "Artists".into(),
                items: library_artists(cx.st()),
                cursor: 0,
                id: PICK_SPECIAL,
            },
            // A special artist: its distribution and its last plays.
            Some(Action::Analysis) => match name {
                Some(name) => Nav::Push(crate::screens::analysis::artist_spread(cx.st(), &name)),
                None => Nav::Stay,
            },
            Some(Action::PlayHistory) => match name {
                Some(name) => Nav::Push(crate::screens::report::Report::boxed(
                    format!("Play history: {name}"),
                    juggler_core::policytools::artist_play_report(cx.st(), &name),
                )),
                None => Nav::Stay,
            },
            None if k.text.is_some_and(|c| !c.is_ascii_digit()) => Nav::Stay,
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        match (id, a) {
            (ADD_SPECIAL, Answer::Text(t)) => self.add(cx, &t),
            (PICK_SPECIAL, Answer::Picked(i)) => {
                let name = library_artists(cx.st()).get(i).cloned().unwrap_or_default();
                self.add(cx, &name)
            }
            (id, a) => answer_copy(cx, id, a, &mut self.pending),
        }
    }
    fn draw(&self, d: &mut Draw) {
        // The artists down the left, the time beside each.
        let a = d.area;
        let (x, lw, cw) = (a.x + 5, 46, 4);
        d.cv.text(x + 3, a.y + 1, "Protect artist from self:", LABEL);
        d.cv.text(x + lw, a.y + 1, "By this time:", LABEL);
        self.grid.draw(&mut d.cv, x, a.y + 2, lw, cw, &|_, _| PANEL);
        if self.names.is_empty() {
            d.cv.text(
                x + 3,
                a.y + 4,
                "No special artists yet: Ins or F5 adds one.",
                DIM,
            );
        }
        policy_bar(
            d,
            a,
            self.policy,
            &same_part(d.st, self.policy, Part::Special),
        );
    }
}

/// Artist group separation: each group code with its name and the hours and minutes
/// between its songs. Names are the station's, the same in every policy (Q-158).
#[derive(Debug)]
pub struct GroupGrid {
    policy: u8,
    slot: usize,
    codes: Vec<char>,
    grid: Grid,
    pending: Option<ChangeSet>,
}

const NEW_GROUP: u32 = 43;
const GROUP_NAME_MAX: usize = 24;

pub fn group_grid(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(GroupGrid::new(cx.st(), current_policy(cx), 0)))
}

fn group_name_key(code: char) -> String {
    format!("artist_group_name_{code}")
}

impl GroupGrid {
    fn new(st: &StationState, policy: u8, slot: usize) -> GroupGrid {
        let r = &st.policy.set(policy).rules;
        let mut codes: std::collections::BTreeSet<char> =
            r.artist_group[slot].keys().copied().collect();
        codes.extend(st.library.values().flat_map(|s| s.artist_groups.chars()));
        let codes: Vec<char> = codes.into_iter().collect();
        let mut g = GroupGrid {
            policy,
            slot,
            grid: Self::grid(&codes),
            codes,
            pending: None,
        };
        g.grid.cells = g.cells(st);
        g
    }

    fn grid(codes: &[char]) -> Grid {
        let mut grid = Grid::new(
            codes.iter().map(|c| c.to_string()).collect(),
            ["Name", "Hr", "Mn"].map(String::from).to_vec(),
            2,
        );
        grid.upper = false;
        grid.widths = vec![GROUP_NAME_MAX + 2, 5, 5];
        grid.maxes = vec![GROUP_NAME_MAX, 2, 2];
        grid
    }

    fn cells(&self, st: &StationState) -> Vec<Vec<String>> {
        let r = &st.policy.set(self.policy).rules;
        self.codes
            .iter()
            .map(|c| {
                let name = st
                    .settings
                    .get(&group_name_key(*c))
                    .cloned()
                    .unwrap_or_default();
                let [h, m] = r.artist_group[self.slot]
                    .get(c)
                    .map(|s| hm_cells(*s))
                    .unwrap_or_default();
                vec![name, h, m]
            })
            .collect()
    }

    fn dirty(&self, st: &StationState) -> bool {
        self.grid.cells != self.cells(st)
    }

    fn name_changes(&self, st: &StationState) -> ChangeSet {
        let mut cs = ChangeSet::default();
        for (row, c) in self.codes.iter().enumerate() {
            let key = group_name_key(*c);
            let v = self.grid.cells[row][0].trim().to_string();
            if st.settings.get(&key).map(String::as_str).unwrap_or("") != v {
                cs.push(Change::PutSetting { key, value: v });
            }
        }
        cs
    }

    fn read(&self, st: &StationState) -> Result<RuleSettings, ((usize, usize), String)> {
        let max = juggler_core::rules::SEPARATION_MAX;
        let mut r = st.policy.set(self.policy).rules.clone();
        for (row, code) in self.codes.iter().enumerate() {
            let num = |c: usize| -> Result<u32, ((usize, usize), String)> {
                let t = self.grid.cells[row][c].trim();
                if t.is_empty() {
                    Ok(0)
                } else {
                    t.parse()
                        .map_err(|_| ((row, c), "A number, or blank".to_string()))
                }
            };
            let (h, m) = (num(1)?, num(2)?);
            if m > 59 {
                return Err(((row, 2), "Minutes are 0–59".into()));
            }
            let secs = h * 3600 + m * 60;
            if secs > max {
                return Err(((row, 1), "At most 24:00".into()));
            }
            let map = &mut r.artist_group[self.slot];
            if secs == 0 {
                map.remove(code);
            } else {
                map.insert(*code, secs);
            }
        }
        Ok(r)
    }
}

impl Screen for GroupGrid {
    fn section(&self) -> Section {
        Section::CodeRules
    }
    fn title(&self) -> String {
        format!(
            "Artist group separation{}",
            if self.slot == 1 { "  Preferred" } else { "" }
        )
    }
    fn status(&self, _: &StationState) -> String {
        "Hours and minutes, up to 24:00; blank: off. Ins adds a code; names are the station's"
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read(cx.st()) {
                Ok(new) => {
                    let names = self.name_changes(cx.st());
                    if !names.changes.is_empty() {
                        cx.commit(names);
                    }
                    match save_rules(cx, self.policy, Part::Group(self.slot), new) {
                        Some((others, cs)) => {
                            self.pending = Some(cs);
                            ask_copy(&others)
                        }
                        None => Nav::Pop,
                    }
                }
                Err(((r, c), e)) => {
                    (self.grid.r, self.grid.c) = (r, c);
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(Action::PrevPolicy | Action::NextPolicy | Action::Preferred)
                if self.dirty(cx.st()) =>
            {
                cx.say("F2 saves the changes first, or Esc leaves them");
                Nav::Stay
            }
            Some(a @ (Action::PrevPolicy | Action::NextPolicy)) => {
                let n = stepped(cx, self.policy, a);
                *self = GroupGrid::new(cx.st(), n, self.slot);
                Nav::Stay
            }
            Some(Action::Preferred) => {
                *self = GroupGrid::new(cx.st(), self.policy, 1 - self.slot);
                Nav::Stay
            }
            // The other slot's times into the grid; F2 saves them here.
            Some(Action::CopyNormalPreferred) => {
                let other = GroupGrid::new(cx.st(), self.policy, 1 - self.slot);
                for (row, c) in self.codes.iter().enumerate() {
                    if let Some(o) = other.codes.iter().position(|x| x == c) {
                        self.grid.cells[row][1] = other.grid.cells[o][1].clone();
                        self.grid.cells[row][2] = other.grid.cells[o][2].clone();
                    }
                }
                cx.say("Copied from the other slot; F2 saves");
                Nav::Stay
            }
            Some(Action::Insert) => Nav::Prompt {
                label: "New artist group code (one letter)".into(),
                value: String::new(),
                max: 1,
                id: NEW_GROUP,
            },
            Some(Action::Analysis) => crate::screens::analysis::stats_for(cx, Stat::ArtistGroups),
            // The name takes any character; the times take digits.
            None if self.grid.c > 0 && k.text.is_some_and(|c| !c.is_ascii_digit()) => Nav::Stay,
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let (NEW_GROUP, Answer::Text(t)) = (id, &a) {
            match t.trim().chars().next().map(|c| c.to_ascii_uppercase()) {
                Some(c) if c.is_ascii_alphanumeric() && !self.codes.contains(&c) => {
                    // Kept with what is typed so far: the new code joins the grid unsaved.
                    let pos = self.codes.partition_point(|x| *x < c);
                    self.codes.insert(pos, c);
                    let mut grid = Self::grid(&self.codes);
                    let mut cells = std::mem::take(&mut self.grid.cells);
                    cells.insert(pos, vec![String::new(); 3]);
                    grid.cells = cells;
                    (grid.r, grid.c) = (pos, 0);
                    self.grid = grid;
                }
                Some(c) if self.codes.contains(&c) => cx.say(format!("Code {c} is there already")),
                _ => cx.say("A code is one letter or digit"),
            }
            return Nav::Stay;
        }
        answer_copy(cx, id, a, &mut self.pending)
    }
    fn draw(&self, d: &mut Draw) {
        // Each group's code, its name and its time.
        let a = d.area;
        let (x, lw) = (a.x + 10, 6);
        // The grid's own headings would sit on the rule; the screen's go above it.
        self.grid
            .draw(&mut d.cv, x + 2, a.y + 2, lw, 4, &|_, _| PANEL);
        d.cv.text(x - 2, a.y + 2, &"─".repeat(lw + GROUP_NAME_MAX + 16), BODY);
        d.cv.text(x, a.y + 1, "Group", LABEL);
        d.cv.text(x + 2 + lw, a.y + 1, "Name", LABEL);
        d.cv.text(x + 2 + lw + GROUP_NAME_MAX + 2, a.y + 1, "Hr   Mn", LABEL);
        let same = same_part(d.st, self.policy, Part::Group(self.slot));
        policy_bar(d, a, self.policy, &same);
    }
}

// ------------------------------------------------------------------ sound codes and roles

/// Sound code and role: every code on its own row with its name, an hourly
/// maximum, a separation from the same code, and protection from up to four other codes.
#[derive(Debug)]
pub struct CodeGrid {
    role: bool,
    policy: u8,
    slot: usize,
    codes: Vec<char>,
    grid: Grid,
    /// The cells as loaded: protection left as it was keeps each code's own spacing.
    loaded: Vec<Vec<String>>,
    pending: Option<ChangeSet>,
}

const NEW_SOUND_CODE: u32 = 44;
const CODE_NAME_MAX: usize = 12;
/// Columns: name, hourly max, same-code number and unit, protected codes, number and unit.
const SAME_UNIT: usize = 3;
const PROTECT_UNIT: usize = 6;
const UNITS: [&str; 3] = ["Minutes", "Positions", "In a row"];

pub fn sound_grid(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(CodeGrid::new(
        cx.st(),
        false,
        current_policy(cx),
        0,
    )))
}

pub fn role_grid(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(CodeGrid::new(
        cx.st(),
        true,
        current_policy(cx),
        0,
    )))
}

fn spacing_cells(s: Spacing) -> [String; 2] {
    match s {
        Spacing::Minutes(n) => [n.to_string(), UNITS[0].into()],
        Spacing::Positions(n) => [n.to_string(), UNITS[1].into()],
        Spacing::InARow(n) => [n.to_string(), UNITS[2].into()],
    }
}

impl CodeGrid {
    fn word(&self) -> &'static str {
        if self.role { "role" } else { "sound" }
    }

    fn map<'r>(&self, r: &'r RuleSettings) -> &'r BTreeMap<char, SoundSettings> {
        if self.role {
            &r.role[self.slot]
        } else {
            &r.sound[self.slot]
        }
    }

    fn new(st: &StationState, role: bool, policy: u8, slot: usize) -> CodeGrid {
        let r = &st.policy.set(policy).rules;
        let mut codes: std::collections::BTreeSet<char> = ('A'..='Z').collect();
        if !role {
            codes.extend(r.sound[slot].keys());
            codes.extend(st.library.values().flat_map(|s| s.sound_codes.chars()));
        }
        let codes: Vec<char> = codes.into_iter().collect();
        let mut grid = Grid::new(
            codes.iter().map(|c| c.to_string()).collect(),
            ["Name", "Max #", "", "", "", "", ""]
                .map(String::from)
                .to_vec(),
            3,
        );
        grid.upper = false;
        grid.widths = vec![CODE_NAME_MAX + 2, 7, 4, 11, 6, 4, 10];
        grid.maxes = vec![CODE_NAME_MAX, 2, 3, 9, 4, 3, 9];
        grid.shown = 16;
        let mut g = CodeGrid {
            role,
            policy,
            slot,
            codes,
            grid,
            loaded: Vec::new(),
            pending: None,
        };
        g.loaded = g.cells(st);
        g.grid.cells = g.loaded.clone();
        g
    }

    fn cells(&self, st: &StationState) -> Vec<Vec<String>> {
        let r = &st.policy.set(self.policy).rules;
        self.codes
            .iter()
            .map(|c| {
                let name = st
                    .settings
                    .get(&code_name_key(self.word(), *c))
                    .cloned()
                    .unwrap_or_default();
                let s = self.map(r).get(c).cloned().unwrap_or_default();
                let same = s.same.map(spacing_cells).unwrap_or_default();
                let codes: String = s.protect.iter().map(|(c, _)| *c).collect();
                let prot = s
                    .protect
                    .first()
                    .map(|(_, sp)| spacing_cells(*sp))
                    .unwrap_or_default();
                vec![
                    name,
                    s.max_per_hour.map(|m| m.to_string()).unwrap_or_default(),
                    same[0].clone(),
                    same[1].clone(),
                    codes,
                    prot[0].clone(),
                    prot[1].clone(),
                ]
            })
            .collect()
    }

    fn dirty(&self, st: &StationState) -> bool {
        self.grid.cells != self.cells(st)
    }

    fn name_changes(&self, st: &StationState) -> ChangeSet {
        let mut cs = ChangeSet::default();
        for (row, c) in self.codes.iter().enumerate() {
            let key = code_name_key(self.word(), *c);
            let v = self.grid.cells[row][0].trim().to_string();
            if st.settings.get(&key).map(String::as_str).unwrap_or("") != v {
                cs.push(Change::PutSetting { key, value: v });
            }
        }
        cs
    }

    fn read(&self, st: &StationState) -> Result<RuleSettings, ((usize, usize), String)> {
        let mut r = st.policy.set(self.policy).rules.clone();
        let old = self.map(&r).clone();
        let mut out: BTreeMap<char, SoundSettings> = BTreeMap::new();
        for (row, code) in self.codes.iter().enumerate() {
            let cell = |c: usize| self.grid.cells[row][c].trim().to_string();
            let num = |c: usize| -> Result<Option<u16>, ((usize, usize), String)> {
                let t = cell(c);
                if t.is_empty() {
                    Ok(None)
                } else {
                    t.parse()
                        .map(Some)
                        .map_err(|_| ((row, c), "A number, or blank".to_string()))
                }
            };
            let spacing = |n: u16,
                           unit: &str,
                           col: usize|
             -> Result<Spacing, ((usize, usize), String)> {
                Ok(match unit {
                    "Minutes" => Spacing::Minutes(n),
                    "Positions" => Spacing::Positions(n.min(255) as u8),
                    "In a row" => Spacing::InARow(n.min(255) as u8),
                    _ => return Err(((row, col), "M minutes, P positions or I in a row".into())),
                })
            };
            let mut s = SoundSettings {
                max_per_hour: num(1)?.map(|m| m.min(255) as u8),
                ..Default::default()
            };
            if let Some(n) = num(2)?.filter(|n| *n > 0) {
                s.same = Some(spacing(n, &cell(SAME_UNIT), SAME_UNIT)?);
            }
            // Protection left as loaded keeps each code's own spacing.
            if self.grid.cells[row][4..] == self.loaded[row][4..] {
                s.protect = old.get(code).map(|o| o.protect.clone()).unwrap_or_default();
            } else {
                let codes: Vec<char> = cell(4).chars().filter(|c| !c.is_whitespace()).collect();
                if !codes.is_empty() {
                    let n = num(5)?
                        .filter(|n| *n > 0)
                        .ok_or(((row, 5), "How far apart".to_string()))?;
                    let sp = spacing(n, &cell(PROTECT_UNIT), PROTECT_UNIT)?;
                    if matches!(sp, Spacing::InARow(_)) {
                        return Err(((row, PROTECT_UNIT), "Minutes or positions".into()));
                    }
                    s.protect = codes.into_iter().map(|c| (c, sp)).collect();
                }
            }
            if s != SoundSettings::default() {
                out.insert(*code, s);
            }
        }
        if self.role {
            r.role[self.slot] = out;
        } else {
            r.sound[self.slot] = out;
        }
        Ok(r)
    }

    fn part(&self) -> Part {
        if self.role {
            Part::Role(self.slot)
        } else {
            Part::Sound(self.slot)
        }
    }
}

fn code_name_key(word: &str, code: char) -> String {
    format!("{word}_name_{code}")
}

impl Screen for CodeGrid {
    fn section(&self) -> Section {
        Section::CodeRules
    }
    fn title(&self) -> String {
        format!(
            "{}{}",
            if self.role { "Role" } else { "Sound code" },
            if self.slot == 1 { "  Preferred" } else { "" }
        )
    }
    fn status(&self, _: &StationState) -> String {
        "Units: M minutes, P positions, I in a row (Space steps). Up to four codes to protect from"
            .into()
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        let col = self.grid.c;
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read(cx.st()) {
                Ok(new) => {
                    let names = self.name_changes(cx.st());
                    if !names.changes.is_empty() {
                        cx.commit(names);
                    }
                    match save_rules(cx, self.policy, self.part(), new) {
                        Some((others, cs)) => {
                            self.pending = Some(cs);
                            ask_copy(&others)
                        }
                        None => Nav::Pop,
                    }
                }
                Err(((r, c), e)) => {
                    (self.grid.r, self.grid.c) = (r, c);
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(Action::PrevPolicy | Action::NextPolicy | Action::Preferred)
                if self.dirty(cx.st()) =>
            {
                cx.say("F2 saves the changes first, or Esc leaves them");
                Nav::Stay
            }
            Some(a @ (Action::PrevPolicy | Action::NextPolicy)) => {
                let n = stepped(cx, self.policy, a);
                *self = CodeGrid::new(cx.st(), self.role, n, self.slot);
                Nav::Stay
            }
            Some(Action::Preferred) => {
                *self = CodeGrid::new(cx.st(), self.role, self.policy, 1 - self.slot);
                Nav::Stay
            }
            // The other slot's settings into the grid, names kept; F2 saves them here.
            Some(Action::CopyNormalPreferred) => {
                let other = CodeGrid::new(cx.st(), self.role, self.policy, 1 - self.slot);
                for (row, cells) in self.grid.cells.iter_mut().enumerate() {
                    cells[1..].clone_from_slice(&other.grid.cells[row][1..]);
                }
                cx.say("Copied from the other slot; F2 saves");
                Nav::Stay
            }
            Some(Action::Insert) if !self.role => Nav::Prompt {
                label: "New sound code (one character)".into(),
                value: String::new(),
                max: 1,
                id: NEW_SOUND_CODE,
            },
            Some(Action::Insert) => {
                cx.say("Roles are the letters A–Z, all listed");
                Nav::Stay
            }
            Some(Action::Analysis) => crate::screens::analysis::stats_for(
                cx,
                if self.role {
                    Stat::Roles
                } else {
                    Stat::SoundCodes
                },
            ),
            // A unit cell: a letter chooses, Space steps through them.
            None if col == SAME_UNIT || col == PROTECT_UNIT => {
                let units: &[&str] = if col == SAME_UNIT {
                    &UNITS
                } else {
                    &UNITS[..2]
                };
                let cell = &mut self.grid.cells[self.grid.r][col];
                match k.text.map(|c| c.to_ascii_lowercase()) {
                    Some(' ') => {
                        let at = units
                            .iter()
                            .position(|u| u == cell)
                            .map_or(0, |i| (i + 1) % units.len());
                        *cell = units[at].to_string();
                    }
                    Some(c) => {
                        if let Some(u) =
                            units.iter().find(|u| u.to_ascii_lowercase().starts_with(c))
                        {
                            *cell = u.to_string();
                        }
                    }
                    None => {
                        self.grid.act(a, k);
                    }
                }
                Nav::Stay
            }
            // The name and the codes take any character; the numbers take digits.
            None if ![0, 4].contains(&col) && k.text.is_some_and(|c| !c.is_ascii_digit()) => {
                Nav::Stay
            }
            _ => {
                self.grid.act(a, k);
                Nav::Stay
            }
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if let (NEW_SOUND_CODE, Answer::Text(t)) = (id, &a) {
            match t.trim().chars().next() {
                Some(c) if !self.codes.contains(&c) => {
                    let pos = self.codes.partition_point(|x| *x < c);
                    self.codes.insert(pos, c);
                    self.grid.row_labels.insert(pos, c.to_string());
                    self.grid.cells.insert(pos, vec![String::new(); 7]);
                    self.loaded.insert(pos, vec![String::new(); 7]);
                    (self.grid.r, self.grid.c) = (pos, 0);
                }
                Some(c) => cx.say(format!("Code {c} is there already")),
                None => {}
            }
            return Nav::Stay;
        }
        answer_copy(cx, id, a, &mut self.pending)
    }
    fn draw(&self, d: &mut Draw) {
        // The code and its name, the hourly maximum, the
        // separation from the same code and the protection from others, a rule under the heads.
        let a = d.area;
        let (x, lw) = (a.x + 1, 6);
        let word = if self.role { "role" } else { "code" };
        self.grid.draw(&mut d.cv, x, a.y + 2, lw, 0, &|_, _| PANEL);
        d.cv.text(a.x, a.y + 2, &"─".repeat(a.w), BODY);
        d.cv.put(a.x - 1, a.y + 2, '╟', BODY);
        d.cv.put(a.x + a.w, a.y + 2, '╢', BODY);
        let (top, bottom) = if self.role {
            ("", "Role")
        } else {
            ("Sound", "Code")
        };
        d.cv.text(x, a.y, top, LABEL);
        d.cv.text(x, a.y + 1, bottom, LABEL);
        let col = |c: usize| x + lw + self.grid.widths[..c].iter().sum::<usize>();
        for (c, t, b) in [
            (0, "", "Name"),
            (1, "Hourly", "Max #"),
            (2, &format!("Same {word}") as &str, "separation"),
            (4, "Protect from", &format!("other {word}") as &str),
        ] {
            d.cv.text(col(c), a.y, t, LABEL);
            d.cv.text(col(c), a.y + 1, b, LABEL);
        }
        let same = same_part(d.st, self.policy, self.part());
        policy_bar(d, a, self.policy, &same);
    }
}

/// F5 on a priority list: the rule's own screen. Rules without screens say
/// where they are set instead.
fn edit_rule(cx: &mut Ctx, r: RuleRef) -> Nav {
    use RuleId::*;
    let open: fn(&mut Ctx) -> Nav = match r.rule {
        MinSeparation | MaxSeparationOverride => min_max_separation,
        PlayWindow => play_window,
        YesterdaySong | YesterdayTitle | YesterdayArtist => yesterday_rules,
        PriorDaySong | PriorDayTitle | PriorDayArtist => prior_day_rules,
        AmPmDrive => am_pm_drive,
        ArtistSeparation | TitleSeparation | AlbumSeparation => separation_rules,
        SpecialArtist => special_artist,
        ArtistGroupSeparation => artist_group,
        Energy => energy,
        Mood => mood,
        Tempo => tempo,
        Texture => texture,
        Bpm => bpm,
        SoundCode => sound_code,
        Role => role,
        Type => type_rule,
        Era => era,
        ContentQuota => content_quota,
        Media => media_protection,
        _ => {
            cx.say(match r.rule {
                DaypartRestriction => "No screen: each song's daypart grid sets it (Library)",
                DaypartRotation | HourRotation => {
                    "No screen: the station dayparts and the N other here set it"
                }
                PerfectHarmony | ReasonableHarmony => "No screen: each song's key sets it",
                RuntimeTesting => "No screen: station parameters set the timing limits",
                FallbackPoint => "A marker: clock fallbacks start below it",
                _ => "This rule has no screen; it works by being on the list",
            });
            return Nav::Stay;
        }
    };
    open(cx)
}
