//! Imports. Each one is a pure function from the current state and the file's text to a change
//! set, so the caller decides when to read the file and when to commit.

use std::collections::{BTreeMap, BTreeSet};

use juggler_core::clock::{Breaknote, Clock, ClockPos};
use juggler_core::ids::LEVELS;
use juggler_core::library::{
    ADDRESS_MAX, ALBUM_MAX, CHART_FIELDS, EXTRA_FIELDS, RESEARCH_NOTE_MAX, Song, TITLE_MAX,
};
use juggler_core::policy::{Category, Depth};
use juggler_core::rotation::Kick;
use juggler_core::*;

/// The song CSV columns (SPEC section 10), plus the optional `address`.
pub const SONG_COLUMNS: &[&str] = &[
    "id",
    "title",
    "artist1",
    "artist2",
    "album",
    "category",
    "level",
    "packet",
    "runtime",
    "intro1",
    "intro2",
    "intro3",
    "ending",
    "energy",
    "mood",
    "tempo",
    "texture",
    "bpm",
    "sound_codes",
    "roles",
    "artist_groups",
    "opener",
    "era",
    "type",
    "pattern",
    "media",
    "daypart_grid",
    "percent_back",
    "address",
    "packet_target",
    "content",
    "key_chord",
    "artists",
    "composers",
    "publishers",
    "arrangers",
    "licence",
    "label",
    "record",
    "promoter",
    "country",
    "this_week",
    "last_week",
    "weeks_on",
    "weeks_at_peak",
    "peak_position",
    "peak_month",
    "peak_year",
    "year_end_rank",
    "chart_note",
    "rotation",
    "chart_debut",
    "test_again",
    "research_note",
];
pub const SONG_REQUIRED: &[&str] = &["id", "title", "artist1", "category", "level", "runtime"];

/// Station setting that allows letters in song IDs. Default: numbers only (SPEC section 5).
pub const SONG_ID_TYPE: &str = "song_id_type";

#[derive(Debug, Default)]
pub struct SongImport {
    pub changes: ChangeSet,
    pub added: usize,
    pub updated: usize,
    pub unchanged: usize,
    /// (line number in the file, reason)
    pub rejects: Vec<(u64, String)>,
}

/// Import or update songs from CSV text. Rows that fail validation are reported with their
/// line numbers and skipped; the rest are imported. New songs enter at the bottom of their
/// stack, and so does a song whose category or level changes.
pub fn songs_csv(st: &StationState, text: &str, today: Date) -> Result<SongImport, String> {
    let mut rdr = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .flexible(true)
        .from_reader(text.as_bytes());
    let header: Vec<String> = rdr
        .headers()
        .map_err(|e| format!("header: {e}"))?
        .iter()
        .map(|h| h.to_ascii_lowercase())
        .collect();
    let mut problems = Vec::new();
    for h in &header {
        if !SONG_COLUMNS.contains(&h.as_str()) {
            problems.push(format!("unknown column `{h}`"));
        }
    }
    for r in SONG_REQUIRED {
        if !header.iter().any(|h| h == r) {
            problems.push(format!("required column `{r}` is missing"));
        }
    }
    if !problems.is_empty() {
        return Err(format!("line 1: {}", problems.join("; ")));
    }
    let alnum = st
        .settings
        .get(SONG_ID_TYPE)
        .is_some_and(|v| v == "alphanumeric");
    let mut out = SongImport::default();
    let mut seen: BTreeMap<SongId, u64> = BTreeMap::new();
    let mut stacks: BTreeMap<LevelKey, Vec<SongId>> = BTreeMap::new();
    let mut new_on_top: BTreeMap<LevelKey, usize> = BTreeMap::new();
    // Every packet belongs to one category/level.
    let mut packets: BTreeMap<SongId, (u16, LevelKey)> = st
        .library
        .values()
        .filter_map(|s| Some((s.id, (s.packet?, s.key()))))
        .collect();
    for rec in rdr.records() {
        let rec = match rec {
            Ok(r) => r,
            Err(e) => {
                let line = e.position().map(|p| p.line()).unwrap_or(0);
                out.rejects.push((line, format!("unreadable row: {e}")));
                continue;
            }
        };
        let line = rec.position().map(|p| p.line()).unwrap_or(0);
        if rec.len() != header.len() {
            out.rejects.push((
                line,
                format!("{} fields, header has {}", rec.len(), header.len()),
            ));
            continue;
        }
        let mut row: BTreeMap<&str, &str> =
            header.iter().map(|h| h.as_str()).zip(rec.iter()).collect();
        // Q-132: a song being updated keeps what the file has no column for.
        let old = SongId::new(row.get("id").copied().unwrap_or(""))
            .ok()
            .and_then(|id| st.library.get(&id))
            .map(song_values);
        if let Some(old) = &old {
            for (k, v) in old {
                row.entry(k).or_insert(v.as_str());
            }
        }
        let song = match song_from_row(st, &row, alnum) {
            Ok(s) => s,
            Err(e) => {
                out.rejects.push((line, e));
                continue;
            }
        };
        if let Some(first) = seen.get(&song.id) {
            out.rejects
                .push((line, format!("song {} is already on line {first}", song.id)));
            continue;
        }
        if let Some(p) = song.packet
            && let Some((_, (_, k))) = packets
                .iter()
                .find(|(id, (q, k))| **id != song.id && *q == p && *k != song.key())
        {
            out.rejects.push((
                line,
                format!("packet {p} is used in {k}; a packet holds one category/level"),
            ));
            continue;
        }
        seen.insert(song.id, line);
        match song.packet {
            Some(p) => {
                packets.insert(song.id, (p, song.key()));
            }
            None => {
                packets.remove(&song.id);
            }
        }
        let mut song = song;
        match st.library.get(&song.id) {
            None => {
                song.date_added = Some(today);
                song.last_edited = Some(today);
                // Q-11: a new song enters at the top of its stack; the user shuffles
                // new songs in later. New songs keep their file order at the top.
                let n = new_on_top.entry(song.key()).or_insert(0);
                stack_of(st, &mut stacks, song.key()).insert(*n, song.id);
                *n += 1;
                out.added += 1;
            }
            Some(old) => {
                song.date_added = old.date_added;
                song.last_edited = old.last_edited;
                // What a CSV row has no column for stays as it was.
                song.notes = old.notes.clone();
                song.themes = old.themes.clone();
                song.future_moves = old.future_moves.clone();
                song.alternate = old.alternate;
                song.research.rows = old.research.rows;
                song.entered = old.entered;
                song.history = old.history.clone();
                song.drop_alternate_if_own();
                // Q-125: no packets with alternates.
                if song.alternate.is_some() && song.packet.is_some() {
                    out.rejects.push((
                        line,
                        format!(
                            "song {} has an alternate category and cannot be packeted",
                            song.id
                        ),
                    ));
                    continue;
                }
                if song.key_chord.is_none() {
                    song.key_chord = old.key_chord;
                }
                if song == *old {
                    out.unchanged += 1;
                    continue;
                }
                song.last_edited = Some(today);
                if old.key() != song.key() {
                    stack_of(st, &mut stacks, old.key()).retain(|i| *i != song.id);
                    let to = stack_of(st, &mut stacks, song.key());
                    to.retain(|i| *i != song.id);
                    to.push(song.id);
                }
                out.updated += 1;
            }
        }
        out.changes.push(Change::PutSong(Box::new(song)));
    }
    for (key, songs) in stacks {
        out.changes.push(Change::SetStack { key, songs });
    }
    Ok(out)
}

fn stack_of<'a>(
    st: &StationState,
    stacks: &'a mut BTreeMap<LevelKey, Vec<SongId>>,
    key: LevelKey,
) -> &'a mut Vec<SongId> {
    stacks
        .entry(key)
        .or_insert_with(|| st.stacks.get(&key).cloned().unwrap_or_default())
}

/// Validate one song's fields, keyed by CSV column name. The song card uses this too, so a
/// song typed in is checked exactly as an imported one.
pub fn song_from_row(
    st: &StationState,
    row: &BTreeMap<&str, &str>,
    alnum: bool,
) -> Result<Song, String> {
    let get = |k: &str| row.get(k).copied().unwrap_or("");
    let opt = |k: &str| Some(get(k)).filter(|v| !v.is_empty()).map(str::to_string);
    let text = |k: &str, max: usize, required: bool| -> Result<Option<String>, String> {
        let v = get(k);
        if v.is_empty() {
            return if required {
                Err(format!("{k} is required"))
            } else {
                Ok(None)
            };
        }
        if v.chars().count() > max {
            return Err(format!("{k} is longer than {max} characters"));
        }
        Ok(Some(v.to_string()))
    };
    let num = |k: &str, lo: u32, hi: u32| -> Result<Option<u32>, String> {
        let v = get(k);
        if v.is_empty() {
            return Ok(None);
        }
        let n: u32 = v
            .parse()
            .map_err(|_| format!("{k} `{v}` is not a number"))?;
        if n < lo || n > hi {
            return Err(format!("{k} {n} is outside {lo}–{hi}"));
        }
        Ok(Some(n))
    };
    let codes = |k: &str, max: usize, ok: fn(char) -> bool| -> Result<String, String> {
        let v = get(k);
        if v.chars().count() > max || !v.chars().all(ok) {
            return Err(format!("{k} `{v}`: up to {max} codes"));
        }
        let distinct: BTreeSet<char> = v.chars().collect();
        if distinct.len() != v.chars().count() {
            return Err(format!("{k} `{v}` repeats a code"));
        }
        Ok(v.to_string())
    };

    let id = SongId::new(get("id"))?;
    if !alnum && !id.is_numeric() {
        return Err(format!(
            "song id `{id}` must be numbers only (station setting {SONG_ID_TYPE})"
        ));
    }
    let category = CatCode::parse(get("category"))?;
    if !st.policy.categories.contains_key(&category) {
        return Err(format!("unknown category {category}"));
    }
    let level = num("level", 1, LEVELS as u32)?.ok_or("level is required")? as u8;
    let runtime = Runtime::parse(get("runtime"))
        .ok_or_else(|| format!("runtime `{}` is not m:ss", get("runtime")))?;
    if runtime.0 == 0 {
        return Err("runtime is required".into());
    }
    let tempo = opt("tempo");
    if let Some(t) = &tempo
        && (t.len() != 2 || !t.chars().all(|c| "SMF".contains(c.to_ascii_uppercase())))
    {
        return Err(format!("tempo `{t}`: two letters from S, M, F"));
    }
    let texture = opt("texture");
    if let Some(t) = &texture
        && (t.len() != 2 || !t.chars().all(|c| ('1'..='5').contains(&c)))
    {
        return Err(format!("texture `{t}`: two digits 1–5"));
    }
    let short = |k: &str| -> Result<Option<String>, String> { text(k, 4, false) };
    let mut s = Song::new(
        id,
        &text("title", TITLE_MAX, true)?.unwrap_or_default(),
        &text("artist1", 64, true)?.unwrap_or_default(),
        category,
        level,
        runtime,
    );
    s.artist2 = text("artist2", 64, false)?;
    s.album = text("album", ALBUM_MAX, false)?;
    s.packet = num("packet", 0, 9999)?.map(|n| n as u16);
    for (i, k) in ["intro1", "intro2", "intro3"].iter().enumerate() {
        s.intros[i] = num(k, 0, 999)?.map(|n| n as u16);
    }
    s.ending = short("ending")?;
    s.energy = num("energy", 1, 5)?.map(|n| n as u8);
    s.mood = num("mood", 1, 5)?.map(|n| n as u8);
    s.tempo = tempo.map(|t| t.to_ascii_uppercase());
    s.texture = texture;
    s.bpm = num("bpm", 1, 250)?.map(|n| n as u8);
    s.sound_codes = codes("sound_codes", 5, |c| c.is_ascii_alphabetic())?;
    s.roles = codes("roles", 2, |c| c.is_ascii_uppercase())?;
    s.artist_groups = codes("artist_groups", 2, |c| c.is_ascii_alphabetic())?;
    s.opener = short("opener")?;
    s.era = short("era")?;
    s.kind = short("type")?;
    s.pattern = short("pattern")?;
    s.media = short("media")?;
    s.daypart_grid = num("daypart_grid", 1, 250)?.map(|n| n as u8);
    if let Some(g) = s.daypart_grid.filter(|g| !st.daypart_grids.contains_key(g)) {
        return Err(format!("unknown daypart grid {g}"));
    }
    s.percent_back = num("percent_back", 1, 100)?.unwrap_or(100) as u8;
    s.packet_target = num("packet_target", 1, 99)?.unwrap_or(1) as u8;
    if s.packet == Some(0) {
        s.packet = None;
    }
    s.address = text("address", ADDRESS_MAX, false)?;
    s.content = match get("content").trim().to_ascii_lowercase().as_str() {
        "" | "no" | "n" | "0" => false,
        "yes" | "y" | "1" | "x" => true,
        v => return Err(format!("content `{v}`: yes or blank")),
    };
    s.key_chord = juggler_core::library::KeyChord::parse(get("key_chord"))?;
    for (i, (code, ..)) in EXTRA_FIELDS.iter().enumerate() {
        s.extra.set(i, get(code))?;
    }
    for (i, (code, ..)) in CHART_FIELDS.iter().enumerate() {
        s.chart.set(i, get(code))?;
    }
    s.research.test_again = match get("test_again") {
        "" => None,
        v => Some(Date::parse(v).ok_or_else(|| format!("test_again `{v}` is not YYYY-MM-DD"))?),
    };
    s.research.note = text("research_note", RESEARCH_NOTE_MAX, false)?.unwrap_or_default();
    Ok(s)
}

/// A song as a CSV row: every song column's value, as an import would read it back.
pub fn song_values(s: &Song) -> BTreeMap<&'static str, String> {
    let o = |v: &Option<String>| v.clone().unwrap_or_default();
    let n = |v: Option<u16>| v.map(|x| x.to_string()).unwrap_or_default();
    let b = |v: Option<u8>| v.map(|x| x.to_string()).unwrap_or_default();
    let mut m: BTreeMap<&'static str, String> = [
        ("id", s.id.to_string()),
        ("title", s.title.clone()),
        ("artist1", s.artist1.clone()),
        ("artist2", o(&s.artist2)),
        ("album", o(&s.album)),
        ("category", s.category.to_string()),
        ("level", s.level.to_string()),
        ("packet", n(s.packet)),
        ("runtime", s.runtime.to_string()),
        ("intro1", n(s.intros[0])),
        ("intro2", n(s.intros[1])),
        ("intro3", n(s.intros[2])),
        ("ending", o(&s.ending)),
        ("energy", b(s.energy)),
        ("mood", b(s.mood)),
        ("tempo", o(&s.tempo)),
        ("texture", o(&s.texture)),
        ("bpm", b(s.bpm)),
        ("sound_codes", s.sound_codes.clone()),
        ("roles", s.roles.clone()),
        ("artist_groups", s.artist_groups.clone()),
        ("opener", o(&s.opener)),
        ("era", o(&s.era)),
        ("type", o(&s.kind)),
        ("pattern", o(&s.pattern)),
        ("media", o(&s.media)),
        ("daypart_grid", b(s.daypart_grid)),
        ("percent_back", s.percent_back.to_string()),
        ("address", o(&s.address)),
        ("packet_target", s.packet_target.to_string()),
        ("content", if s.content { "yes" } else { "" }.into()),
        (
            "key_chord",
            s.key_chord.map(|k| k.to_string()).unwrap_or_default(),
        ),
    ]
    .into_iter()
    .collect();
    for (i, (code, ..)) in EXTRA_FIELDS.iter().enumerate() {
        m.insert(code, s.extra.get(i).to_string());
    }
    for (i, (code, ..)) in CHART_FIELDS.iter().enumerate() {
        m.insert(code, s.chart.get(i));
    }
    m.insert(
        "test_again",
        s.research
            .test_again
            .map(|d| d.to_string())
            .unwrap_or_default(),
    );
    m.insert("research_note", s.research.note.clone());
    m
}

// ------------------------------------------------------------------ setup file

/// Q-43 default: until the policy and clock screens exist (milestone 1c), a station is set up
/// headless from a TOML file: station identity, categories with depth, kicks and shuffles,
/// breaknotes, clocks and the assignment grid. Entries are added or replaced; an
/// `[assignment]` table replaces the whole grid.
pub fn setup_toml(st: &StationState, text: &str) -> Result<ChangeSet, Vec<String>> {
    let doc: toml::Table = text.parse().map_err(|e| vec![format!("setup: {e}")])?;
    let mut errors = Vec::new();
    let mut cs = ChangeSet::default();
    let mut cats: BTreeSet<CatCode> = st.policy.categories.keys().copied().collect();
    let mut notes: BTreeSet<u32> = st.breaknotes.keys().copied().collect();
    let mut clocks: BTreeSet<ClockCode> = st.clocks.keys().copied().collect();

    for k in doc.keys() {
        if ![
            "station",
            "category",
            "breaknote",
            "clock",
            "assignment",
            "dayparts",
            "daypart_grid",
            "rules",
            "priority",
            "policy",
            "policy_grid",
            "grid",
            "grids",
            "no_repeat",
            "recycle",
        ]
        .contains(&k.as_str())
        {
            errors.push(format!("unknown section `{k}`"));
        }
    }
    if let Some(s) = doc.get("station").and_then(|v| v.as_table()) {
        let mut info = st.info.clone();
        if let Some(v) = s.get("call_letters").and_then(|v| v.as_str()) {
            info.call_letters = v.into();
        }
        if let Some(v) = s.get("slogan").and_then(|v| v.as_str()) {
            info.slogan = v.into();
        }
        cs.push(Change::SetStationInfo(info));
        if let Some(v) = s.get(SONG_ID_TYPE).and_then(|v| v.as_str()) {
            if v != "numeric" && v != "alphanumeric" {
                errors.push(format!(
                    "station.{SONG_ID_TYPE} is `numeric` or `alphanumeric`"
                ));
            }
            cs.push(Change::PutSetting {
                key: SONG_ID_TYPE.into(),
                value: v.into(),
            });
        }
    }
    for (i, c) in array(&doc, "category").iter().enumerate() {
        let at = format!("category {}", i + 1);
        let Some(code) = c
            .get("code")
            .and_then(|v| v.as_str())
            .and_then(|v| CatCode::parse(v).ok())
        else {
            errors.push(format!("{at}: `code` must be one letter or digit"));
            continue;
        };
        cats.insert(code);
        let pass = match c.get("pass").map(|v| v.as_integer()) {
            None => None,
            Some(Some(p)) if (1..=99).contains(&p) => Some(p as u8),
            Some(_) => {
                errors.push(format!("category {code}: pass is 1–99"));
                None
            }
        };
        let name = c
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let order = c
            .get("order")
            .and_then(|v| v.as_integer())
            .unwrap_or(i as i64 + 1) as u16;
        cs.push(Change::PutCategory(Category {
            code,
            name,
            display_order: order,
            pass,
        }));
        category_policy(1, code, c, &mut cs, &mut errors);
        if let Some(k) = c.get("kick").and_then(|v| v.as_table()) {
            for (day, v) in k {
                let Some(day) = Weekday::parse(day) else {
                    errors.push(format!("category {code}: kick day `{day}`"));
                    continue;
                };
                match v.as_str().and_then(count_at_hour) {
                    Some((count, hour)) if (1..=99).contains(&count) => cs.push(Change::SetKick {
                        cat: code,
                        day,
                        kick: Some(Kick { count, hour }),
                    }),
                    _ => errors.push(format!(
                        "category {code}: kick is \"COUNT@HOUR\", count 1–99, hour 0–23"
                    )),
                }
            }
        }
        if let Some(s) = c.get("shuffle").and_then(|v| v.as_table()) {
            // Q-18: a shuffle belongs to one level; `level` defaults to 1.
            let level = match s.get("level").map(|v| v.as_integer()) {
                None => 1,
                Some(Some(l)) if (1..=LEVELS as i64).contains(&l) => l as u8,
                Some(_) => {
                    errors.push(format!("category {code}: shuffle level is 1–3"));
                    1
                }
            };
            let key = LevelKey::new(code, level);
            let mut setting = st.shuffles.get(&key).copied().unwrap_or_default();
            if let Some(w) = s.get("weekly") {
                match w
                    .as_str()
                    .and_then(|w| w.split_once('@'))
                    .and_then(|(d, h)| {
                        Some((
                            Weekday::parse(d)?,
                            h.parse::<u8>().ok().filter(|h| *h < 24)?,
                        ))
                    }) {
                    Some(dh) => setting.weekly = Some(dh),
                    None => errors.push(format!("category {code}: weekly shuffle is \"DAY@HOUR\"")),
                }
            }
            if let Some(o) = s.get("once") {
                match o.as_integer().filter(|h| (0..24).contains(h)) {
                    Some(h) => {
                        setting.once = Some(h as u8);
                        setting.once_fired = None;
                    }
                    None => errors.push(format!(
                        "category {code}: once-only shuffle is an hour 0–23"
                    )),
                }
            }
            cs.push(Change::SetShuffle { key, setting });
        }
    }
    if cats.len() > 20 {
        // Q-33: at most 20 categories.
        errors.push(format!("{} categories; the limit is 20", cats.len()));
    }
    for (i, b) in array(&doc, "breaknote").iter().enumerate() {
        let id = b.get("id").and_then(|v| v.as_integer()).filter(|n| *n > 0);
        let runtime = b
            .get("runtime")
            .and_then(|v| v.as_str())
            .map(Runtime::parse)
            .unwrap_or(Some(Runtime(0)));
        let text = b
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        match (id, runtime) {
            (Some(id), Some(runtime))
                if text.chars().count() <= juggler_core::clock::BREAKNOTE_TEXT_MAX =>
            {
                notes.insert(id as u32);
                let stopset = b.get("stopset").and_then(|v| v.as_bool()).unwrap_or(false);
                cs.push(Change::PutBreaknote(Breaknote {
                    id: id as u32,
                    text,
                    runtime,
                    stopset,
                }));
            }
            _ => errors.push(format!(
                "breaknote {}: needs id > 0, runtime m:ss, text ≤ 76",
                i + 1
            )),
        }
    }
    for (i, c) in array(&doc, "clock").iter().enumerate() {
        let Some(code) = c
            .get("code")
            .and_then(|v| v.as_str())
            .and_then(|v| ClockCode::parse(v).ok())
        else {
            errors.push(format!("clock {}: `code` must be two characters", i + 1));
            continue;
        };
        clocks.insert(code);
        let name: String = c
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .chars()
            .take(juggler_core::clock::CLOCK_NAME_MAX)
            .collect();
        let mut positions = Vec::new();
        let mut rules = Vec::new();
        for p in c
            .get("positions")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
        {
            // Positions may carry rules: "G1{op=O;mo=3+}", "P*", "#3{at=16:00}".
            match p.as_str().map(juggler_core::clock::parse_position) {
                Some(Ok((pos, r))) => {
                    if let Some((fc, ..)) = r.fallback
                        && !cats.contains(&fc)
                    {
                        errors.push(format!("clock {code}: unknown fallback category {fc}"));
                    }
                    rules.push(r);
                    match pos {
                        ClockPos::Music { cat, .. } if !cats.contains(&cat) => {
                            errors.push(format!("clock {code}: unknown category {cat}"))
                        }
                        ClockPos::Breaknote(n) if !notes.contains(&n) => {
                            errors.push(format!("clock {code}: unknown breaknote #{n}"))
                        }
                        _ => {}
                    }
                    positions.push(pos);
                }
                Some(Err(e)) => errors.push(format!("clock {code}: {e}")),
                None => errors.push(format!(
                    "clock {code}: positions are strings like \"A1\" or \"#3\""
                )),
            }
        }
        if positions.len() > juggler_core::clock::CLOCK_POSITIONS_MAX {
            errors.push(format!("clock {code}: more than 99 positions"));
        }
        let artists: Vec<String> = c
            .get("artists")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if rules
            .iter()
            .any(|r| r.artist.is_some_and(|a| a as usize >= artists.len()))
        {
            errors.push(format!(
                "clock {code}: a position names an artist not in `artists`"
            ));
        }
        let policy = match c.get("policy").map(|v| v.as_integer()) {
            None => None,
            Some(Some(n)) if (1..=9).contains(&n) => Some(n as u8),
            Some(_) => {
                errors.push(format!("clock {code}: policy is 1–9"));
                None
            }
        };
        // Floating rules as their stored text (SPEC section 21).
        let floating = match c.get("floating").and_then(|v| v.as_str()) {
            None => Default::default(),
            Some(t) => juggler_core::floating::FloatRules::parse(t).unwrap_or_else(|e| {
                errors.push(format!("clock {code}: {e}"));
                Default::default()
            }),
        };
        let floats = positions.iter().filter(|p| **p == ClockPos::Float).count() as u32;
        if floats > floating.total_quota() {
            errors.push(format!(
                "clock {code}: total floating quota {} is less than its {floats} floating positions",
                floating.total_quota()
            ));
        }
        cs.push(Change::PutClock(Clock {
            rules,
            artists,
            policy,
            code,
            name,
            positions,
            floating,
            edited: None,
        }));
    }
    if let Some(a) = doc.get("assignment").and_then(|v| v.as_table()) {
        assignment_grid(1, "assignment", a, &clocks, &mut cs, &mut errors);
    }
    // Grids 2–9: `[[grid]] number = 2, name = "...", all = "AA", mon = "..."`.
    for (i, g) in array(&doc, "grid").iter().enumerate() {
        let Some(n) = g
            .get("number")
            .and_then(|v| v.as_integer())
            .filter(|n| (1..=9).contains(n))
            .map(|n| n as u8)
        else {
            errors.push(format!("grid {}: `number` 1–9 is required", i + 1));
            continue;
        };
        if let Some(name) = g.get("name").and_then(|v| v.as_str()) {
            cs.push(Change::SetGridName {
                grid: n,
                name: name.into(),
            });
        }
        let mut rows = (*g).clone();
        rows.remove("number");
        rows.remove("name");
        if !rows.is_empty() {
            assignment_grid(
                n,
                &format!("grid {n}"),
                &rows,
                &clocks,
                &mut cs,
                &mut errors,
            );
        }
    }
    setup_schedule(&doc, &cats, &mut cs, &mut errors);
    setup_rules(st, &doc, &cats, &mut cs, &mut errors);
    setup_policies(st, &doc, &cats, &mut cs, &mut errors);
    errors.dedup();
    if errors.is_empty() {
        Ok(cs)
    } else {
        Err(errors)
    }
}

/// One clock assignment grid: `all` and per-day rows of 24 clock codes, `.` for none.
fn assignment_grid(
    grid_no: u8,
    what: &str,
    a: &toml::Table,
    clocks: &BTreeSet<ClockCode>,
    cs: &mut ChangeSet,
    errors: &mut Vec<String>,
) {
    let mut grid: BTreeMap<(Weekday, u8), Option<ClockCode>> = BTreeMap::new();
    let all = a
        .get("all")
        .and_then(|v| v.as_str())
        .map(ClockCode::parse)
        .transpose();
    let all = match all {
        Ok(c) => c,
        Err(e) => {
            errors.push(format!("{what}.all: {e}"));
            None
        }
    };
    for day in Weekday::ALL {
        for hour in 0..24 {
            grid.insert((day, hour), all);
        }
    }
    for (k, v) in a {
        if k == "all" {
            continue;
        }
        let Some(day) = Weekday::parse(k) else {
            errors.push(format!("{what}: unknown day `{k}`"));
            continue;
        };
        let cells: Vec<&str> = v.as_str().unwrap_or("").split_whitespace().collect();
        if cells.len() != 24 {
            errors.push(format!(
                "{what}.{k}: 24 clock codes separated by spaces, `.` for no clock"
            ));
            continue;
        }
        for (hour, c) in cells.iter().enumerate() {
            let code = if *c == "." {
                Ok(None)
            } else {
                ClockCode::parse(c).map(Some)
            };
            match code {
                Ok(code) => {
                    grid.insert((day, hour as u8), code);
                }
                Err(e) => errors.push(format!("{what}.{k}: {e}")),
            }
        }
    }
    for ((day, hour), clock) in grid {
        if let Some(c) = clock.filter(|c| !clocks.contains(c)) {
            errors.push(format!("{what}: unknown clock {c}"));
        }
        cs.push(Change::SetAssignment {
            grid: grid_no,
            day,
            hour,
            clock,
        });
    }
}

/// `[grids]` (rotation, anchor, dated overrides), `[no_repeat]` and `[recycle]` (M2c).
fn setup_schedule(
    doc: &toml::Table,
    cats: &BTreeSet<CatCode>,
    cs: &mut ChangeSet,
    errors: &mut Vec<String>,
) {
    if let Some(g) = doc.get("grids").and_then(|v| v.as_table()) {
        let days: Vec<u8> = g
            .get("rotation")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_integer())
                    .map(|n| n as u8)
                    .collect()
            })
            .unwrap_or_else(|| vec![1]);
        if days.is_empty() || days.len() > 99 || days.iter().any(|d| !(1..=9).contains(d)) {
            errors.push("grids.rotation: 1–99 grid numbers 1–9".into());
        }
        let anchor = g
            .get("anchor")
            .and_then(|v| v.as_str())
            .map(|d| Date::parse(d).ok_or(format!("grids.anchor: `{d}` is not YYYY-MM-DD")))
            .transpose();
        match anchor {
            Ok(a) => cs.push(Change::SetRotation {
                days,
                anchor: a.unwrap_or_else(|| juggler_core::clock::Grids::default().anchor),
            }),
            Err(e) => errors.push(e),
        }
        if let Some(d) = g.get("dates").and_then(|v| v.as_table()) {
            for (k, v) in d {
                match (
                    Date::parse(k),
                    v.as_integer().filter(|n| (1..=9).contains(n)),
                ) {
                    (Some(date), Some(n)) => cs.push(Change::SetGridDate {
                        date,
                        grid: Some(n as u8),
                    }),
                    _ => errors.push(format!("grids.dates.{k}: a date and a grid 1–9")),
                }
            }
        }
    }
    if let Some(n) = doc.get("no_repeat").and_then(|v| v.as_table()) {
        let mut nr = juggler_core::rotation::NoRepeat {
            on: n.get("on").and_then(|v| v.as_bool()).unwrap_or(true),
            ..Default::default()
        };
        if let Some(w) = n.get("week_start").and_then(|v| v.as_str()) {
            match Weekday::parse(w) {
                Some(d) => nr.week_start = d,
                None => errors.push(format!("no_repeat.week_start: `{w}` is not a day")),
            }
        }
        let row = |k: &str, v: &toml::Value, errors: &mut Vec<String>| -> Option<[u8; 24]> {
            let cells: Vec<&str> = v.as_str().unwrap_or("").split_whitespace().collect();
            let parsed: Option<Vec<u8>> = cells
                .iter()
                .map(|c| crate::rules_text::parse_letters(if *c == "." { "" } else { c }))
                .collect();
            match parsed {
                Some(p) if p.len() == 24 => Some(p.try_into().expect("24 cells")),
                _ => {
                    errors.push(format!(
                        "no_repeat.{k}: 24 cells separated by spaces, letters A–H, `.` for none"
                    ));
                    None
                }
            }
        };
        if let Some(all) = n.get("all").and_then(|v| row("all", v, errors)) {
            nr.cells = [all; 7];
        }
        for (k, v) in n {
            if ["all", "on", "week_start"].contains(&k.as_str()) {
                continue;
            }
            match Weekday::parse(k) {
                Some(day) => {
                    if let Some(r) = row(k, v, errors) {
                        nr.cells[day.index()] = r;
                    }
                }
                None => errors.push(format!("no_repeat: unknown day `{k}`")),
            }
        }
        cs.push(Change::SetNoRepeat(nr));
    }
    if let Some(r) = doc.get("recycle").and_then(|v| v.as_table()) {
        let b = |k: &str, d: bool| r.get(k).and_then(|v| v.as_bool()).unwrap_or(d);
        let range = |k: &str, errors: &mut Vec<String>| -> Option<(u8, u8)> {
            let s = r.get(k)?.as_str().unwrap_or("");
            let parsed = s.split_once('-').and_then(|(a, b)| {
                let (a, b): (u8, u8) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
                (a <= b && b < 24).then_some((a, b))
            });
            if parsed.is_none() {
                errors.push(format!("recycle.{k}: hours like \"9-16\" within one day"));
            }
            parsed
        };
        let mut rc = juggler_core::rotation::Recycle {
            on: b("on", true),
            dig_past: b("dig_past", true),
            restore: b("restore", true),
            protect_outside: b("protect_outside", false),
            respect_during: b("respect_during", false),
            ..Default::default()
        };
        if let Some(f) = range("from", errors) {
            rc.from = f;
        }
        if let Some(i) = range("into", errors) {
            rc.into = i;
        }
        for c in r
            .get("categories")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .chars()
        {
            match CatCode::new(c) {
                Ok(c) if cats.contains(&c) => {
                    rc.cats.insert(c);
                }
                _ => errors.push(format!("recycle.categories: unknown category {c}")),
            }
        }
        cs.push(Change::SetRecycle(Box::new(rc)));
    }
}

/// A category's per-policy settings: `depth = { 1 = "25%" }`, `proportion = { kind = "%",
/// levels = [60, 30, 10] }` (`#` for turnover ratios) and `dayparted = "top" | "bottom" |
/// "random"`.
fn category_policy(
    policy: u8,
    code: CatCode,
    c: &toml::Table,
    cs: &mut ChangeSet,
    errors: &mut Vec<String>,
) {
    use juggler_core::policy::{Dayparted, PropKind, Proportion};
    if let Some(d) = c.get("depth").and_then(|v| v.as_table()) {
        for (lvl, v) in d {
            let level = match lvl.parse::<u8>() {
                Ok(l) if (1..=LEVELS).contains(&l) => l,
                _ => {
                    errors.push(format!("category {code}: depth level `{lvl}` is 1–3"));
                    continue;
                }
            };
            let s = match v {
                toml::Value::Integer(n) => n.to_string(),
                toml::Value::String(s) => s.clone(),
                _ => String::new(),
            };
            match Depth::parse(&s) {
                Ok(depth) => cs.push(Change::SetDepth {
                    policy,
                    key: LevelKey::new(code, level),
                    depth,
                }),
                Err(e) => errors.push(format!("category {code}: {e}")),
            }
        }
    }
    if let Some(p) = c.get("proportion").and_then(|v| v.as_table()) {
        let kind = match p.get("kind").and_then(|v| v.as_str()) {
            Some("%") | None => PropKind::Percent,
            Some("#") => PropKind::Turnover,
            Some(k) => {
                errors.push(format!("category {code}: proportion kind `{k}` is % or #"));
                PropKind::Percent
            }
        };
        let levels: Vec<i64> = p
            .get("levels")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_integer()).collect())
            .unwrap_or_default();
        if levels.is_empty() || levels.len() > 3 || levels.iter().any(|n| !(0..=100).contains(n)) {
            errors.push(format!(
                "category {code}: proportion levels are up to three numbers 0–100"
            ));
        } else {
            let mut l = [0u8; 3];
            for (i, n) in levels.iter().enumerate() {
                l[i] = *n as u8;
            }
            cs.push(Change::SetProportion {
                policy,
                cat: code,
                prop: Some(Proportion { kind, levels: l }),
            });
        }
    }
    if let Some(h) = c.get("dayparted").and_then(|v| v.as_str()) {
        match Dayparted::parse(h) {
            Some(handling) => cs.push(Change::SetDayparted {
                policy,
                cat: code,
                handling,
            }),
            None => errors.push(format!(
                "category {code}: dayparted is `top`, `bottom` or `random`"
            )),
        }
    }
}

/// `[[policy]]` entries for policies 1–9 and the `[policy_grid]` (milestone 2a). An entry may
/// start as a copy of another policy as this file leaves it (`copy = 1`), then set its name,
/// `[[policy.category]]` settings, `[policy.rules]` and `[[policy.priority]]`.
fn setup_policies(
    st: &StationState,
    doc: &toml::Table,
    cats: &BTreeSet<CatCode>,
    cs: &mut ChangeSet,
    errors: &mut Vec<String>,
) {
    for (i, p) in array(doc, "policy").iter().enumerate() {
        let Some(n) = p
            .get("number")
            .and_then(|v| v.as_integer())
            .filter(|n| (1..=9).contains(n))
            .map(|n| n as u8)
        else {
            errors.push(format!("policy {}: `number` 1–9 is required", i + 1));
            continue;
        };
        if let Some(from) = p.get("copy").and_then(|v| v.as_integer()) {
            if !(1..=9).contains(&from) {
                errors.push(format!("policy {n}: copy is a policy 1–9"));
            } else {
                let mut now = st.clone();
                now.apply(cs);
                for c in juggler_core::report::copy_policy(&now, from as u8, n).changes {
                    cs.push(c);
                }
            }
        }
        if let Some(name) = p.get("name").and_then(|v| v.as_str()) {
            cs.push(Change::SetPolicyName {
                policy: n,
                name: name.into(),
            });
        }
        for c in array(p, "category") {
            let Some(code) = c
                .get("code")
                .and_then(|v| v.as_str())
                .and_then(|c| CatCode::parse(c).ok())
                .filter(|c| cats.contains(c))
            else {
                errors.push(format!("policy {n}: category entries need a known `code`"));
                continue;
            };
            category_policy(n, code, c, cs, errors);
        }
        if let Some(t) = p.get("rules").and_then(|v| v.as_table()) {
            match crate::rules_text::decode(t) {
                Ok(r) => cs.push(Change::SetRuleSettings {
                    policy: n,
                    rules: Box::new(r),
                }),
                Err(e) => errors.extend(e.into_iter().map(|m| format!("policy {n}: {m}"))),
            }
        }
        for pr in array(p, "priority") {
            let Some(c) = pr
                .get("category")
                .and_then(|v| v.as_str())
                .and_then(|c| CatCode::parse(c).ok())
                .filter(|c| cats.contains(c))
            else {
                errors.push(format!(
                    "policy {n}: priority entries need a known `category`"
                ));
                continue;
            };
            match crate::rules_text::priority(pr) {
                Ok(list) => cs.push(Change::SetPriority {
                    policy: n,
                    cat: c,
                    list,
                }),
                Err(e) => errors.extend(e.into_iter().map(|m| format!("policy {n} {c}: {m}"))),
            }
        }
    }
    if let Some(t) = doc.get("policy_grid").and_then(|v| v.as_table()) {
        let mut g = st.policy.grid;
        let row_for = |k: &str, v: &toml::Value, errors: &mut Vec<String>| -> Option<[u8; 24]> {
            let b = v.as_str().unwrap_or("").as_bytes();
            if b.len() != 24 || !b.iter().all(|c| (b'1'..=b'9').contains(c)) {
                errors.push(format!("policy_grid.{k}: 24 digits, a policy 1–9 per hour"));
                return None;
            }
            let mut row = [1u8; 24];
            for (i, c) in b.iter().enumerate() {
                row[i] = c - b'0';
            }
            Some(row)
        };
        if let Some(all) = t.get("all").and_then(|v| row_for("all", v, errors)) {
            g.cells = [all; 7];
        }
        for (k, v) in t {
            if k == "all" {
                continue;
            }
            match Weekday::parse(k) {
                Some(day) => {
                    if let Some(row) = row_for(k, v, errors) {
                        g.cells[day.index()] = row;
                    }
                }
                None => errors.push(format!("policy_grid: unknown day `{k}`")),
            }
        }
        cs.push(Change::SetPolicyGrid(g));
    }
}

/// `[dayparts]`, `[[daypart_grid]]`, `[rules]` and `[[priority]]` (milestone 1b).
fn setup_rules(
    _st: &StationState,
    doc: &toml::Table,
    cats: &BTreeSet<CatCode>,
    cs: &mut ChangeSet,
    errors: &mut Vec<String>,
) {
    use juggler_core::daypart::{DaypartGrid, StationDayparts};
    if let Some(t) = doc.get("dayparts").and_then(|v| v.as_table()) {
        let mut d = StationDayparts::default();
        let row_for = |k: &str, v: &toml::Value, errors: &mut Vec<String>| -> Option<[u8; 24]> {
            let s = v.as_str().unwrap_or("");
            let b = s.as_bytes();
            if b.len() != 24 || !b.iter().all(|c| *c == b'.' || (b'1'..=b'9').contains(c)) {
                errors.push(format!(
                    "dayparts.{k}: 24 characters, a daypart 1–9 or `.` per hour"
                ));
                return None;
            }
            let mut row = [0u8; 24];
            for (i, c) in b.iter().enumerate() {
                row[i] = if *c == b'.' { 0 } else { c - b'0' };
            }
            Some(row)
        };
        if let Some(all) = t.get("all").and_then(|v| row_for("all", v, errors)) {
            d.cells = [all; 7];
        }
        for (k, v) in t {
            if k == "all" || k == "regions" || k == "region_across" {
                continue;
            }
            match Weekday::parse(k) {
                Some(day) => {
                    if let Some(row) = row_for(k, v, errors) {
                        d.cells[day.index()] = row;
                    }
                }
                None => errors.push(format!("dayparts: unknown day `{k}`")),
            }
        }
        // Daypart regions: 24 characters a day, A–D, `*` every region, `.` blank.
        if let Some(rt) = t.get("regions").and_then(|v| v.as_table()) {
            let region_row = |k: &str, v: &toml::Value, errors: &mut Vec<String>| {
                let b = v.as_str().unwrap_or("").as_bytes();
                if b.len() != 24 || !b.iter().all(|c| b"ABCD*.".contains(c)) {
                    errors.push(format!(
                        "dayparts.regions.{k}: 24 characters, A–D, * or . per hour"
                    ));
                    return None;
                }
                let mut row = [0u8; 24];
                for (i, c) in b.iter().enumerate() {
                    row[i] = crate::rules_text::region_cell(*c);
                }
                Some(row)
            };
            if let Some(all) = rt.get("all").and_then(|v| region_row("all", v, errors)) {
                d.regions = [all; 7];
            }
            for (k, v) in rt {
                if k == "all" {
                    continue;
                }
                match Weekday::parse(k) {
                    Some(day) => {
                        if let Some(row) = region_row(k, v, errors) {
                            d.regions[day.index()] = row;
                        }
                    }
                    None => errors.push(format!("dayparts.regions: unknown day `{k}`")),
                }
            }
        }
        if let Some(a) = t.get("region_across").and_then(|v| v.as_table()) {
            let b = |k: &str| a.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
            d.across = juggler_core::daypart::RegionAcross {
                daypart_rotation: b("daypart_rotation"),
                hour_rotation: b("hour_rotation"),
                play_window: b("play_window"),
                separation: b("separation"),
            };
        }
        cs.push(Change::SetDayparts(d));
    }
    for (i, g) in array(doc, "daypart_grid").iter().enumerate() {
        let Some(id) = g
            .get("id")
            .and_then(|v| v.as_integer())
            .filter(|n| (1..=250).contains(n))
        else {
            errors.push(format!("daypart_grid {}: id 1–250", i + 1));
            continue;
        };
        let mut restricted = [[false; 24]; 7];
        let hours = |k: &str, errors: &mut Vec<String>| -> Option<[bool; 24]> {
            let s = g.get(k)?.as_str().unwrap_or("?");
            let h = crate::rules_text::parse_hours(s);
            if h.is_none() {
                errors.push(format!("daypart_grid {id}.{k}: hours like \"0-5,22-23\""));
            }
            h
        };
        if let Some(all) = hours("restrict", errors) {
            restricted = [all; 7];
        }
        for day in Weekday::ALL {
            if let Some(row) = hours(day.short(), errors) {
                restricted[day.index()] = row;
            }
        }
        let name = g
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        cs.push(Change::PutDaypartGrid(DaypartGrid {
            id: id as u8,
            name,
            restricted,
        }));
    }
    if let Some(t) = doc.get("rules").and_then(|v| v.as_table()) {
        match crate::rules_text::decode(t) {
            Ok(r) => cs.push(Change::SetRuleSettings {
                policy: 1,
                rules: Box::new(r),
            }),
            Err(e) => errors.extend(e),
        }
    }
    for (i, p) in array(doc, "priority").iter().enumerate() {
        let Some(c) = p
            .get("category")
            .and_then(|v| v.as_str())
            .and_then(|c| CatCode::parse(c).ok())
        else {
            errors.push(format!("priority {}: `category` is required", i + 1));
            continue;
        };
        if !cats.contains(&c) {
            errors.push(format!("priority {}: unknown category {c}", i + 1));
            continue;
        }
        match crate::rules_text::priority(p) {
            Ok(list) => cs.push(Change::SetPriority {
                policy: 1,
                cat: c,
                list,
            }),
            Err(e) => errors.extend(e.into_iter().map(|m| format!("priority {c}: {m}"))),
        }
    }
}

fn array<'a>(doc: &'a toml::Table, key: &str) -> Vec<&'a toml::Table> {
    doc.get(key)
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|v| v.as_table()).collect())
        .unwrap_or_default()
}

fn count_at_hour(s: &str) -> Option<(u8, u8)> {
    let (c, h) = s.split_once('@')?;
    let h: u8 = h.trim().parse().ok()?;
    (h < 24).then_some((c.trim().parse().ok()?, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_category() -> StationState {
        let mut st = StationState::default();
        let setup = "[[category]]\ncode = \"A\"\nname = \"Power\"\npass = 1\ndepth = { 1 = 2 }\n";
        st.apply(&setup_toml(&st, setup).unwrap());
        st
    }

    #[test]
    fn imports_reports_rejects_with_line_numbers() {
        let st = with_category();
        let csv = "id,title,artist1,category,level,runtime,energy\n\
                   1,One,Artist,A,1,3:30,3\n\
                   2,Two,Artist,Z,1,3:30,\n\
                   3,Three,Artist,A,1,3:75,\n\
                   4,Four,Artist,A,4,3:30,\n\
                   x9,Five,Artist,A,1,3:30,\n\
                   1,Dup,Artist,A,1,3:30,\n\
                   6,\"Six, with comma\",Artist,A,1,4:00,6\n\
                   7,Seven,Artist,A,1,4:00,5\n";
        let today = Date::from_ymd(2026, 10, 8).unwrap();
        let r = songs_csv(&st, csv, today).unwrap();
        let lines: Vec<u64> = r.rejects.iter().map(|(l, _)| *l).collect();
        assert_eq!(lines, vec![3, 4, 5, 6, 7, 8], "{:?}", r.rejects);
        assert!(r.rejects[0].1.contains("unknown category Z"));
        assert!(r.rejects[3].1.contains("numbers only"));
        assert!(r.rejects[4].1.contains("line 2"));
        assert!(r.rejects[5].1.contains("energy 6"));
        assert_eq!(r.added, 2);
        let mut st2 = st.clone();
        st2.apply(&r.changes);
        let key = LevelKey::new(CatCode::new('A').unwrap(), 1);
        let ids: Vec<&str> = st2.stacks[&key].iter().map(|s| s.as_str()).collect();
        assert_eq!(
            ids,
            vec!["1", "7"],
            "new songs enter at the bottom in file order"
        );
        assert!(st2.verify().is_empty());
    }

    #[test]
    fn q11_new_songs_enter_at_the_top_in_file_order() {
        let mut st = with_category();
        let first = "id,title,artist1,category,level,runtime\n1,One,X,A,1,3:00\n2,Two,X,A,1,3:00\n";
        st.apply(&songs_csv(&st, first, Date(0)).unwrap().changes);
        let more =
            "id,title,artist1,category,level,runtime\n3,Three,X,A,1,3:00\n4,Four,X,A,1,3:00\n";
        st.apply(&songs_csv(&st, more, Date(1)).unwrap().changes);
        let ids: Vec<&str> = st.stacks[&LevelKey::new(CatCode::new('A').unwrap(), 1)]
            .iter()
            .map(|s| s.as_str())
            .collect();
        assert_eq!(ids, vec!["3", "4", "1", "2"]);
    }

    #[test]
    fn rejects_bad_headers_whole() {
        let e = songs_csv(&with_category(), "id,title,colour\n", Date(0)).unwrap_err();
        assert!(
            e.contains("unknown column `colour`") && e.contains("`artist1` is missing"),
            "{e}"
        );
    }

    #[test]
    fn update_moves_song_to_bottom_of_new_stack() {
        let mut st = with_category();
        st.apply(&setup_toml(&st, "[[category]]\ncode = \"B\"\npass = 2\n").unwrap());
        let csv = "id,title,artist1,category,level,runtime\n1,One,X,A,1,3:00\n2,Two,X,A,1,3:00\n3,Three,X,B,1,3:00\n";
        st.apply(&songs_csv(&st, csv, Date(0)).unwrap().changes);
        let r = songs_csv(
            &st,
            "id,title,artist1,category,level,runtime\n1,One,X,B,1,3:00\n2,Two,X,A,1,3:00\n",
            Date(1),
        )
        .unwrap();
        assert_eq!((r.added, r.updated, r.unchanged), (0, 1, 1));
        st.apply(&r.changes);
        let b: Vec<&str> = st.stacks[&LevelKey::new(CatCode::new('B').unwrap(), 1)]
            .iter()
            .map(|s| s.as_str())
            .collect();
        assert_eq!(b, vec!["3", "1"]);
        assert!(st.verify().is_empty());
        assert_eq!(
            st.library[&SongId::new("1").unwrap()].date_added,
            Some(Date(0))
        );
        assert_eq!(
            st.library[&SongId::new("1").unwrap()].last_edited,
            Some(Date(1))
        );
    }

    #[test]
    fn setup_file_validates_references() {
        let st = StationState::default();
        let bad =
            "[[clock]]\ncode = \"AA\"\npositions = [\"Q1\", \"#4\"]\n[assignment]\nall = \"ZZ\"\n";
        let e = setup_toml(&st, bad).unwrap_err().join("\n");
        assert!(e.contains("unknown category Q"), "{e}");
        assert!(e.contains("unknown breaknote #4"), "{e}");
        assert!(e.contains("unknown clock ZZ"), "{e}");
    }
}
