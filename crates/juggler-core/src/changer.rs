//! The conditional changer (SPEC section 17): add, delete or replace field values on every song
//! of a browse list, as one change set.

use std::collections::BTreeSet;

use crate::browse::Item;
use crate::change::{Change, ChangeSet};
use crate::ids::{CatCode, LevelKey, SongId};
use crate::library::{ADDRESS_MAX, ALBUM_MAX, Song};
use crate::station::StationState;
use crate::time::{Date, Runtime};

/// What to change. Each field's value is typed as on the song card.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Op {
    Add(Vec<(Item, String)>),
    /// `history`: unschedule the songs from every generated hour (Q-89).
    Delete {
        fields: Vec<(Item, String)>,
        history: bool,
    },
    /// (field, what, with).
    Replace(Vec<(Item, String, String)>),
}

/// The fields the changer may touch (Q-89).
pub fn changeable(item: Item) -> bool {
    !matches!(
        item,
        Item::Id
            | Item::Title
            | Item::Artist
            | Item::Artist1
            | Item::DateAdded
            | Item::LastEdited
            | Item::Entered
    ) && item.score().is_none()
}

fn deletable(item: Item) -> bool {
    changeable(item) && !matches!(item, Item::Category | Item::Level | Item::PercentBack)
}

/// The most codes a field holds, for fields of several codes.
fn codes_max(item: Item) -> Option<usize> {
    match item {
        Item::SoundCodes => Some(5),
        Item::Roles | Item::ArtistGroups => Some(2),
        _ => None,
    }
}

fn code_ok(item: Item, c: char) -> bool {
    match item {
        Item::Roles => c.is_ascii_uppercase(),
        _ => c.is_ascii_alphabetic(),
    }
}

fn label(item: Item) -> &'static str {
    item.label()
}

/// Check a typed value for a field and normalise it.
fn check(st: &StationState, item: Item, v: &str) -> Result<String, String> {
    let v = v.trim();
    let bad = |why: &str| format!("{}: `{v}` {why}", label(item));
    let num = |lo: u32, hi: u32| -> Result<String, String> {
        let n: u32 = v.parse().map_err(|_| bad("is not a number"))?;
        if n < lo || n > hi {
            return Err(bad(&format!("is outside {lo}–{hi}")));
        }
        Ok(n.to_string())
    };
    let short = |max: usize| -> Result<String, String> {
        if v.chars().count() > max {
            Err(bad(&format!("is longer than {max} characters")))
        } else {
            Ok(v.to_string())
        }
    };
    if v.is_empty() {
        return Err(format!("{}: a value is needed", label(item)));
    }
    if let Some(i) = item.extra() {
        return short(crate::library::EXTRA_FIELDS[i].2);
    }
    if let Some(i) = item.chart() {
        let mut c = crate::library::Chart::default();
        c.set(i, v).map_err(|e| bad(&e))?;
        return Ok(c.get(i));
    }
    match item {
        Item::TestAgain => {
            return crate::time::Date::parse(v)
                .map(|d| d.to_string())
                .ok_or_else(|| bad("is not YYYY-MM-DD"));
        }
        Item::ResearchNote => return short(crate::library::RESEARCH_NOTE_MAX),
        _ => {}
    }
    match item {
        Item::Category => {
            let c = CatCode::parse(v)?;
            if !st.policy.categories.contains_key(&c) {
                return Err(bad("is not a category"));
            }
            Ok(c.to_string())
        }
        Item::Level => num(1, crate::ids::LEVELS as u32),
        Item::Packet => num(1, 9999),
        Item::PacketTarget => num(1, 99),
        Item::Runtime => Runtime::parse(v)
            .filter(|r| r.0 > 0)
            .map(|r| r.to_string())
            .ok_or_else(|| bad("is not m:ss")),
        Item::Intro1 | Item::Intro2 | Item::Intro3 => num(0, 999),
        Item::Energy | Item::Mood => num(1, 5),
        Item::Bpm => num(1, 250),
        Item::Tempo => {
            let t = v.to_ascii_uppercase();
            if t.len() == 2 && t.chars().all(|c| "SMF".contains(c)) {
                Ok(t)
            } else {
                Err(bad("needs two letters from S, M, F"))
            }
        }
        Item::Texture => {
            if v.len() == 2 && v.chars().all(|c| ('1'..='5').contains(&c)) {
                Ok(v.to_string())
            } else {
                Err(bad("needs two digits 1–5"))
            }
        }
        Item::SoundCodes | Item::Roles | Item::ArtistGroups => {
            let max = codes_max(item).unwrap_or(1);
            let distinct: BTreeSet<char> = v.chars().collect();
            if v.chars().count() > max
                || !v.chars().all(|c| code_ok(item, c))
                || distinct.len() != v.chars().count()
            {
                return Err(bad(&format!("needs up to {max} different codes")));
            }
            Ok(v.to_string())
        }
        Item::Ending | Item::Opener | Item::Era | Item::Type | Item::Pattern | Item::Media => {
            short(4)
        }
        Item::KeyChord => crate::library::KeyChord::parse(v)
            .map(|k| k.map(|k| k.to_string()).unwrap_or_default())
            .map_err(|e| bad(&e)),
        Item::DaypartGrid => {
            let g = num(1, 250)?;
            if !st.daypart_grids.contains_key(&g.parse::<u8>().unwrap_or(0)) {
                return Err(bad("is not a daypart grid"));
            }
            Ok(g)
        }
        Item::PercentBack => num(1, 100),
        Item::Content => match v.to_ascii_uppercase().as_str() {
            "Y" | "YES" => Ok("Y".into()),
            "N" | "NO" => Ok("N".into()),
            _ => Err(bad("needs Y or N")),
        },
        Item::Address => short(ADDRESS_MAX),
        Item::Album => {
            short(ALBUM_MAX)?;
            existing(st, v, |s| s.album.as_deref())
                .ok_or_else(|| bad("is not an album in the library"))
        }
        Item::Artist2 => existing(st, v, |s| Some(s.artist1.as_str()))
            .or_else(|| existing(st, v, |s| s.artist2.as_deref()))
            .ok_or_else(|| bad("is not an artist in the library")),
        _ => Err(format!("{} cannot be changed", label(item))),
    }
}

/// A name already in the library, matched with case ignored (Q-89).
fn existing<'a>(
    st: &'a StationState,
    v: &str,
    get: impl Fn(&'a Song) -> Option<&'a str>,
) -> Option<String> {
    st.library
        .values()
        .filter_map(get)
        .find(|n| n.eq_ignore_ascii_case(v))
        .map(str::to_string)
}

/// The field's current text, as typed on the song card; empty when blank.
fn get(s: &Song, item: Item) -> String {
    let o = |v: &Option<String>| v.clone().unwrap_or_default();
    let n = |v: Option<u16>| v.map(|x| x.to_string()).unwrap_or_default();
    let b = |v: Option<u8>| v.map(|x| x.to_string()).unwrap_or_default();
    if let Some(i) = item.extra() {
        return s.extra.get(i).to_string();
    }
    if let Some(i) = item.chart() {
        return s.chart.get(i);
    }
    match item {
        Item::TestAgain => {
            return s
                .research
                .test_again
                .map(|d| d.to_string())
                .unwrap_or_default();
        }
        Item::ResearchNote => return s.research.note.clone(),
        _ => {}
    }
    match item {
        Item::Category => s.category.to_string(),
        Item::Level => s.level.to_string(),
        Item::Packet => n(s.packet),
        Item::PacketTarget => s.packet_target.to_string(),
        Item::Artist2 => o(&s.artist2),
        Item::Album => o(&s.album),
        Item::Runtime => s.runtime.to_string(),
        Item::Intro1 => n(s.intros[0]),
        Item::Intro2 => n(s.intros[1]),
        Item::Intro3 => n(s.intros[2]),
        Item::Ending => o(&s.ending),
        Item::Energy => b(s.energy),
        Item::Mood => b(s.mood),
        Item::Tempo => o(&s.tempo),
        Item::Texture => o(&s.texture),
        Item::Bpm => b(s.bpm),
        Item::SoundCodes => s.sound_codes.clone(),
        Item::Roles => s.roles.clone(),
        Item::ArtistGroups => s.artist_groups.clone(),
        Item::Opener => o(&s.opener),
        Item::Era => o(&s.era),
        Item::Type => o(&s.kind),
        Item::Pattern => o(&s.pattern),
        Item::Media => o(&s.media),
        Item::KeyChord => s.key_chord.map(|k| k.to_string()).unwrap_or_default(),
        Item::DaypartGrid => b(s.daypart_grid),
        Item::PercentBack => s.percent_back.to_string(),
        Item::Content => if s.content { "Y" } else { "N" }.into(),
        Item::Address => o(&s.address),
        _ => String::new(),
    }
}

/// Set a field from checked text; empty clears it.
fn set(s: &mut Song, item: Item, v: &str) {
    let o = || (!v.is_empty()).then(|| v.to_string());
    let n16 = || v.parse::<u16>().ok();
    let n8 = || v.parse::<u8>().ok();
    if let Some(i) = item.extra() {
        s.extra.0[i] = v.to_string();
        return;
    }
    if let Some(i) = item.chart() {
        let _ = s.chart.set(i, v);
        return;
    }
    match item {
        Item::TestAgain => {
            s.research.test_again = crate::time::Date::parse(v);
            return;
        }
        Item::ResearchNote => {
            s.research.note = v.to_string();
            return;
        }
        _ => {}
    }
    match item {
        Item::Category => {
            if let Ok(c) = CatCode::parse(v) {
                s.category = c;
            }
        }
        Item::Level => s.level = n8().unwrap_or(s.level),
        Item::Packet => s.packet = n16(),
        Item::PacketTarget => s.packet_target = n8().unwrap_or(1),
        Item::Artist2 => s.artist2 = o(),
        Item::Album => s.album = o(),
        Item::Runtime => s.runtime = Runtime::parse(v).unwrap_or(s.runtime),
        Item::Intro1 => s.intros[0] = n16(),
        Item::Intro2 => s.intros[1] = n16(),
        Item::Intro3 => s.intros[2] = n16(),
        Item::Ending => s.ending = o(),
        Item::Energy => s.energy = n8(),
        Item::Mood => s.mood = n8(),
        Item::Tempo => s.tempo = o(),
        Item::Texture => s.texture = o(),
        Item::Bpm => s.bpm = n8(),
        Item::SoundCodes => s.sound_codes = v.to_string(),
        Item::Roles => s.roles = v.to_string(),
        Item::ArtistGroups => s.artist_groups = v.to_string(),
        Item::Opener => s.opener = o(),
        Item::Era => s.era = o(),
        Item::Type => s.kind = o(),
        Item::Pattern => s.pattern = o(),
        Item::Media => s.media = o(),
        Item::KeyChord => s.key_chord = crate::library::KeyChord::parse(v).ok().flatten(),
        Item::DaypartGrid => s.daypart_grid = n8(),
        Item::PercentBack => s.percent_back = n8().unwrap_or(100),
        Item::Content => s.content = v == "Y",
        Item::Address => s.address = o(),
        _ => {}
    }
}

/// Does the field hold `what`? `*` (or a field filled with `*`) is any value.
fn holds(s: &Song, item: Item, what: &str) -> bool {
    let cur = get(s, item);
    if cur.is_empty() {
        return false;
    }
    if !what.is_empty() && what.chars().all(|c| c == '*') {
        return true;
    }
    match codes_max(item) {
        Some(_) => what.chars().all(|c| cur.contains(c)),
        None => cur.eq_ignore_ascii_case(what),
    }
}

fn add_codes(cur: &str, add: &str, max: usize) -> String {
    let mut out: Vec<char> = cur.chars().collect();
    for c in add.chars() {
        if out.contains(&c) {
            continue;
        }
        if out.len() >= max {
            out.pop();
        }
        out.push(c);
    }
    out.into_iter().collect()
}

fn is_any(v: &str) -> bool {
    !v.is_empty() && v.chars().all(|c| c == '*')
}

/// The change set for `op` on `songs`, and how many songs it changes.
pub fn change(
    st: &StationState,
    songs: &[SongId],
    op: &Op,
    today: Date,
) -> Result<(ChangeSet, usize), String> {
    // Check every field first: the change is all or nothing.
    let fields: Vec<(Item, String, String)> = match op {
        Op::Add(f) => {
            let mut out = Vec::new();
            for (i, v) in f {
                if !changeable(*i) {
                    return Err(format!("{} cannot be changed", label(*i)));
                }
                if *i == Item::SongNotes || *i == Item::Themes {
                    out.push((*i, String::new(), note_ids(st, *i, v, false)?));
                    continue;
                }
                if codes_max(*i).is_some() {
                    for c in v.chars() {
                        if !code_ok(*i, c) {
                            return Err(format!("{}: `{c}` is not a code", label(*i)));
                        }
                    }
                    out.push((*i, String::new(), v.trim().to_string()));
                } else {
                    out.push((*i, String::new(), check(st, *i, v)?));
                }
            }
            out
        }
        Op::Delete { fields, .. } => {
            let mut out = Vec::new();
            for (i, v) in fields {
                if !deletable(*i) {
                    return Err(format!("{} cannot be deleted", label(*i)));
                }
                if v.trim().is_empty() {
                    return Err(format!("{}: a value or * is needed", label(*i)));
                }
                if (*i == Item::SongNotes || *i == Item::Themes) && !is_any(v.trim()) {
                    note_ids(st, *i, v, true)?;
                }
                out.push((*i, v.trim().to_string(), String::new()));
            }
            out
        }
        Op::Replace(f) => {
            let mut out = Vec::new();
            for (i, what, with) in f {
                if !changeable(*i) {
                    return Err(format!("{} cannot be changed", label(*i)));
                }
                if what.trim().is_empty() || with.trim().is_empty() {
                    return Err(format!(
                        "{}: fill it on both the what and with forms",
                        label(*i)
                    ));
                }
                let with = if *i == Item::SongNotes || *i == Item::Themes {
                    if !is_any(what.trim()) {
                        note_ids(st, *i, what, true)?;
                    }
                    note_ids(st, *i, with, false)?
                } else if codes_max(*i).is_some() {
                    with.trim().to_string()
                } else {
                    check(st, *i, with)?
                };
                out.push((*i, what.trim().to_string(), with));
            }
            out
        }
    };
    let history = matches!(op, Op::Delete { history: true, .. });

    let mut fin = Finisher::new(st, today);
    for id in songs {
        let Some(old) = st.library.get(id) else {
            continue;
        };
        let mut s = old.clone();
        for (item, what, with) in &fields {
            if *item == Item::SongNotes {
                note_op(&mut s.notes, crate::notes::SLOTS, op, what, with);
                continue;
            }
            if *item == Item::Themes {
                let mut v: Vec<u32> = s.themes.iter().map(|t| *t as u32).collect();
                note_op(&mut v, crate::themes::PER_SONG, op, what, with);
                s.themes = v.into_iter().map(|t| t as u16).collect();
                continue;
            }
            match op {
                Op::Add(_) => match codes_max(*item) {
                    Some(max) => {
                        let v = add_codes(&get(&s, *item), with, max);
                        set(&mut s, *item, &v);
                    }
                    None => set(&mut s, *item, with),
                },
                Op::Delete { .. } => {
                    if is_any(what) {
                        set(&mut s, *item, "");
                    } else if codes_max(*item).is_some() {
                        let v: String = get(&s, *item)
                            .chars()
                            .filter(|c| !what.contains(*c))
                            .collect();
                        set(&mut s, *item, &v);
                    } else if holds(&s, *item, what) {
                        set(&mut s, *item, "");
                    }
                }
                Op::Replace(_) => {
                    if !holds(&s, *item, what) {
                        continue;
                    }
                    match codes_max(*item) {
                        Some(max) if !is_any(what) => {
                            let kept: String = get(&s, *item)
                                .chars()
                                .filter(|c| !what.contains(*c))
                                .collect();
                            let v = add_codes(&kept, with, max);
                            set(&mut s, *item, &v);
                        }
                        _ => set(&mut s, *item, with),
                    }
                }
            }
        }
        fin.finish(old, s)?;
    }
    let (mut cs, mut changed) = fin.done();
    if history {
        let set: BTreeSet<SongId> = songs.iter().copied().collect();
        let mut hit = BTreeSet::new();
        for (at, h) in &st.log {
            if h.entries
                .iter()
                .any(|e| e.song.is_some_and(|x| set.contains(&x.0)))
            {
                let mut h2 = h.clone();
                for e in &mut h2.entries {
                    if let Some((x, _)) = e.song
                        && set.contains(&x)
                    {
                        hit.insert(x);
                        e.song = None;
                        e.dropped = None;
                    }
                }
                cs.push(Change::PutHour { at: *at, hour: h2 });
            }
        }
        changed = changed.max(hit.len());
    }
    Ok((cs, changed))
}

/// Note numbers typed as `3` or `3 7`: each must exist unless `any_number` (deleting a note
/// number that is gone does no harm). Returned space-separated.
fn note_ids(st: &StationState, item: Item, v: &str, any_number: bool) -> Result<String, String> {
    let what = label(item);
    let mut out = Vec::new();
    for t in v
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|t| !t.is_empty())
    {
        let n: u32 = t
            .parse()
            .map_err(|_| format!("{what}: `{t}` is not a number"))?;
        let exists = match item {
            Item::Themes => u16::try_from(n).is_ok_and(|t| st.themes.contains_key(&t)),
            _ => st.notes.contains_key(&n),
        };
        if !any_number && !exists {
            return Err(format!("{what}: there is no {n}"));
        }
        out.push(n.to_string());
    }
    if out.is_empty() {
        return Err(format!("{what}: a number is needed"));
    }
    Ok(out.join(" "))
}

fn numbers(v: &str) -> Vec<u32> {
    v.split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|t| t.parse().ok())
        .collect()
}

/// Add, delete or replace song notes (SPEC section 19).
fn note_op(list: &mut Vec<u32>, max: usize, op: &Op, what: &str, with: &str) {
    match op {
        Op::Add(_) => {
            for n in numbers(with) {
                if list.contains(&n) {
                    continue;
                }
                if list.len() >= max {
                    list.pop();
                }
                list.push(n);
            }
        }
        Op::Delete { .. } => {
            if is_any(what) {
                list.clear();
            } else {
                let gone = numbers(what);
                list.retain(|n| !gone.contains(n));
            }
        }
        Op::Replace(_) => {
            let new = numbers(with);
            let Some(&first) = new.first() else { return };
            if is_any(what) {
                if !list.is_empty() {
                    *list = vec![first];
                }
            } else {
                // Pairs: the n-th number of what becomes the n-th of with.
                for (w, n) in numbers(what).into_iter().zip(new) {
                    if let Some(i) = list.iter().position(|x| *x == w) {
                        if list.contains(&n) {
                            list.remove(i);
                        } else {
                            list[i] = n;
                        }
                    }
                }
            }
        }
    }
}

/// What every changed song needs after its fields: percent back, packets, stacks, the date.
struct Finisher<'a> {
    st: &'a StationState,
    today: Date,
    cs: ChangeSet,
    stacks: std::collections::BTreeMap<LevelKey, Vec<SongId>>,
    packets: std::collections::BTreeMap<u16, LevelKey>,
    changed: usize,
}

impl<'a> Finisher<'a> {
    fn new(st: &'a StationState, today: Date) -> Finisher<'a> {
        Finisher {
            st,
            today,
            cs: ChangeSet::default(),
            stacks: Default::default(),
            packets: st
                .library
                .values()
                .filter_map(|s| s.packet.map(|p| (p, s.key())))
                .collect(),
            changed: 0,
        }
    }

    fn finish(&mut self, old: &Song, mut s: Song) -> Result<(), String> {
        if s == *old {
            return Ok(());
        }
        let id = s.id;
        // Changing category, level or packet resets percentage back to 100.
        if (s.key() != old.key() || s.packet != old.packet) && s.percent_back == old.percent_back {
            s.percent_back = 100;
        }
        if let Some(p) = s.packet {
            match self.packets.get(&p) {
                Some(k) if *k != s.key() && old.packet != Some(p) => {
                    return Err(format!("Packet {p} is used in {k}"));
                }
                _ => {
                    self.packets.insert(p, s.key());
                }
            }
        }
        s.last_edited = Some(self.today);
        s.drop_alternate_if_own();
        if s.key() != old.key() {
            // As on the song card: to the bottom of the new stack.
            let st = self.st;
            let from = self
                .stacks
                .entry(old.key())
                .or_insert_with(|| st.stacks.get(&old.key()).cloned().unwrap_or_default());
            from.retain(|x| *x != id);
            let to = self
                .stacks
                .entry(s.key())
                .or_insert_with(|| st.stacks.get(&s.key()).cloned().unwrap_or_default());
            // It may stand there already, as its alternate.
            to.retain(|x| *x != id);
            to.push(id);
        }
        self.cs.push(Change::PutSong(Box::new(s)));
        self.changed += 1;
        Ok(())
    }

    fn done(mut self) -> (ChangeSet, usize) {
        for (key, songs) in std::mem::take(&mut self.stacks) {
            self.cs.push(Change::SetStack { key, songs });
        }
        (self.cs, self.changed)
    }
}

/// Fields that may be blanked in the mass changer.
fn clearable(item: Item) -> bool {
    !matches!(
        item,
        Item::Category | Item::Level | Item::Runtime | Item::PercentBack | Item::PacketTarget
    )
}

/// The mass changer (SPEC section 19): each row's fields set as typed, blank clears; all rows
/// or none. An error names the row (0-based) and the problem.
pub fn edit(
    st: &StationState,
    rows: &[(SongId, Vec<(Item, String)>)],
    today: Date,
) -> Result<(ChangeSet, usize), (usize, String)> {
    let mut fin = Finisher::new(st, today);
    for (r, (id, fields)) in rows.iter().enumerate() {
        let old = st
            .library
            .get(id)
            .ok_or_else(|| (r, format!("Song {id} is not in the library")))?;
        let mut s = old.clone();
        for (item, v) in fields {
            if !changeable(*item) || *item == Item::SongNotes || *item == Item::Themes {
                return Err((r, format!("{} cannot be changed here", label(*item))));
            }
            if v.trim().is_empty() {
                if !clearable(*item) {
                    return Err((r, format!("{}: a value is needed", label(*item))));
                }
                set(&mut s, *item, "");
            } else {
                let v = check(st, *item, v).map_err(|e| (r, e))?;
                set(&mut s, *item, &v);
            }
        }
        fin.finish(old, s).map_err(|e| (r, e))?;
    }
    Ok(fin.done())
}
