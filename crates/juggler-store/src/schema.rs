//! The station file schema: creating and migrating it, loading the working set, and applying
//! change sets.

use std::path::Path;

use juggler_core::clock::{Breaknote, Clock, ClockPos, PosRules};
use juggler_core::daypart::DaypartGrid;
use juggler_core::engine::Audit;
use juggler_core::library::Song;
use juggler_core::log::{Entry, GeneratedHour, Placed};
use juggler_core::policy::{Category, Dayparted, Depth, PropKind, Proportion};
use juggler_core::rotation::{Kick, ShuffleSetting};
use juggler_core::rules::RuleRef;
use juggler_core::station::RunRecord;
use juggler_core::*;
use rusqlite::{Connection, Row, Transaction, params};

use crate::{APPLICATION_ID, EARLIER_APPLICATION_ID, SCHEMA_VERSION, StoreError};

const V1: &str = "
    CREATE TABLE station (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        call_letters TEXT NOT NULL DEFAULT '',
        slogan TEXT NOT NULL DEFAULT ''
    );
    INSERT INTO station (id) VALUES (1);
    CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
";

const V2: &str = "
    CREATE TABLE song (
        id TEXT PRIMARY KEY, title TEXT NOT NULL, artist1 TEXT NOT NULL, artist2 TEXT,
        album TEXT, category TEXT NOT NULL, level INTEGER NOT NULL, packet INTEGER,
        runtime INTEGER NOT NULL, intro1 INTEGER, intro2 INTEGER, intro3 INTEGER, ending TEXT,
        energy INTEGER, mood INTEGER, tempo TEXT, texture TEXT, bpm INTEGER,
        sound_codes TEXT NOT NULL, roles TEXT NOT NULL, artist_groups TEXT NOT NULL,
        opener TEXT, era TEXT, type TEXT, pattern TEXT, media TEXT, daypart_grid INTEGER,
        percent_back INTEGER NOT NULL, address TEXT, date_added TEXT, last_edited TEXT
    ) WITHOUT ROWID;
    CREATE TABLE category (
        code TEXT PRIMARY KEY, name TEXT NOT NULL, display_order INTEGER NOT NULL, pass INTEGER
    ) WITHOUT ROWID;
    CREATE TABLE depth (
        category TEXT NOT NULL, level INTEGER NOT NULL, kind TEXT NOT NULL, value INTEGER NOT NULL,
        PRIMARY KEY (category, level)
    ) WITHOUT ROWID;
    CREATE TABLE breaknote (
        id INTEGER PRIMARY KEY, text TEXT NOT NULL, runtime INTEGER NOT NULL, stopset INTEGER NOT NULL
    );
    CREATE TABLE clock (code TEXT PRIMARY KEY, name TEXT NOT NULL, positions TEXT NOT NULL) WITHOUT ROWID;
    CREATE TABLE assignment (
        weekday INTEGER NOT NULL, hour INTEGER NOT NULL, clock TEXT NOT NULL,
        PRIMARY KEY (weekday, hour)
    ) WITHOUT ROWID;
    CREATE TABLE kick (
        category TEXT NOT NULL, weekday INTEGER NOT NULL, count INTEGER NOT NULL, hour INTEGER NOT NULL,
        PRIMARY KEY (category, weekday)
    ) WITHOUT ROWID;
    CREATE TABLE shuffle (
        category TEXT PRIMARY KEY, weekly_day INTEGER, weekly_hour INTEGER,
        once_hour INTEGER, once_fired TEXT
    ) WITHOUT ROWID;
    CREATE TABLE generated_hour (
        date TEXT NOT NULL, hour INTEGER NOT NULL, clock TEXT NOT NULL,
        PRIMARY KEY (date, hour)
    ) WITHOUT ROWID;
    CREATE TABLE log_entry (
        date TEXT NOT NULL, hour INTEGER NOT NULL, position INTEGER NOT NULL,
        requested TEXT NOT NULL, song TEXT, placed TEXT,
        PRIMARY KEY (date, hour, position)
    ) WITHOUT ROWID;
    CREATE TABLE stack (
        category TEXT NOT NULL, level INTEGER NOT NULL, ord INTEGER NOT NULL, song TEXT NOT NULL,
        PRIMARY KEY (category, level, ord)
    ) WITHOUT ROWID;
    CREATE TABLE snapshot (
        date TEXT NOT NULL, category TEXT NOT NULL, level INTEGER NOT NULL, songs TEXT NOT NULL,
        PRIMARY KEY (date, category, level)
    ) WITHOUT ROWID;
    CREATE TABLE kick_record (category TEXT NOT NULL, date TEXT NOT NULL, PRIMARY KEY (category, date)) WITHOUT ROWID;
    CREATE TABLE shuffle_record (category TEXT NOT NULL, date TEXT NOT NULL, PRIMARY KEY (category, date)) WITHOUT ROWID;
    CREATE TABLE run (
        id INTEGER PRIMARY KEY, range_from TEXT NOT NULL, range_to TEXT NOT NULL,
        kick INTEGER NOT NULL, shuffle INTEGER NOT NULL, seed TEXT NOT NULL,
        scheduled INTEGER NOT NULL, unscheduled INTEGER NOT NULL, started TEXT NOT NULL, ended TEXT NOT NULL
    );
";

const V3: &str = "
    ALTER TABLE log_entry ADD COLUMN dropped TEXT;
    CREATE TABLE daypart_grid (id INTEGER PRIMARY KEY, name TEXT NOT NULL, restricted TEXT NOT NULL);
    CREATE TABLE station_dayparts (id INTEGER PRIMARY KEY CHECK (id = 1), cells TEXT NOT NULL);
    CREATE TABLE rule_settings (id INTEGER PRIMARY KEY CHECK (id = 1), body TEXT NOT NULL);
    CREATE TABLE priority (
        category TEXT NOT NULL, unbreakable INTEGER NOT NULL, ord INTEGER NOT NULL, rule TEXT NOT NULL,
        PRIMARY KEY (category, unbreakable, ord)
    ) WITHOUT ROWID;
    CREATE TABLE audit (
        date TEXT NOT NULL, hour INTEGER NOT NULL, position INTEGER NOT NULL, record TEXT NOT NULL,
        PRIMARY KEY (date, hour, position)
    ) WITHOUT ROWID;
";

/// Q-18: shuffles are set per category and level. Existing shuffles become level 1.
const V4: &str = "
    CREATE TABLE shuffle4 (
        category TEXT NOT NULL, level INTEGER NOT NULL, weekly_day INTEGER, weekly_hour INTEGER,
        once_hour INTEGER, once_fired TEXT, PRIMARY KEY (category, level)
    ) WITHOUT ROWID;
    INSERT INTO shuffle4 SELECT category, 1, weekly_day, weekly_hour, once_hour, once_fired FROM shuffle;
    DROP TABLE shuffle;
    ALTER TABLE shuffle4 RENAME TO shuffle;
    CREATE TABLE shuffle_record4 (
        category TEXT NOT NULL, level INTEGER NOT NULL, date TEXT NOT NULL,
        PRIMARY KEY (category, level, date)
    ) WITHOUT ROWID;
    INSERT INTO shuffle_record4 SELECT category, 1, date FROM shuffle_record;
    DROP TABLE shuffle_record;
    ALTER TABLE shuffle_record4 RENAME TO shuffle_record;
";

/// Milestone 2a: nine policies. Depth, rule settings and priority lists gain a policy number and
/// what exists becomes policy 1; new tables hold policy names, the policy grid, proportions,
/// dayparted song handling and packet play counts.
const V5: &str = "
    CREATE TABLE depth5 (
        policy INTEGER NOT NULL, category TEXT NOT NULL, level INTEGER NOT NULL,
        kind TEXT NOT NULL, value INTEGER NOT NULL,
        PRIMARY KEY (policy, category, level)
    ) WITHOUT ROWID;
    INSERT INTO depth5 SELECT 1, category, level, kind, value FROM depth;
    DROP TABLE depth;
    ALTER TABLE depth5 RENAME TO depth;
    CREATE TABLE rule_settings5 (
        policy INTEGER PRIMARY KEY CHECK (policy BETWEEN 1 AND 9), body TEXT NOT NULL
    );
    INSERT INTO rule_settings5 SELECT 1, body FROM rule_settings;
    DROP TABLE rule_settings;
    ALTER TABLE rule_settings5 RENAME TO rule_settings;
    CREATE TABLE priority5 (
        policy INTEGER NOT NULL, category TEXT NOT NULL, unbreakable INTEGER NOT NULL,
        ord INTEGER NOT NULL, rule TEXT NOT NULL,
        PRIMARY KEY (policy, category, unbreakable, ord)
    ) WITHOUT ROWID;
    INSERT INTO priority5 SELECT 1, category, unbreakable, ord, rule FROM priority;
    DROP TABLE priority;
    ALTER TABLE priority5 RENAME TO priority;
    CREATE TABLE policy (
        policy INTEGER PRIMARY KEY CHECK (policy BETWEEN 1 AND 9), name TEXT NOT NULL
    );
    CREATE TABLE policy_grid (id INTEGER PRIMARY KEY CHECK (id = 1), cells TEXT NOT NULL);
    CREATE TABLE proportion (
        policy INTEGER NOT NULL, category TEXT NOT NULL, kind TEXT NOT NULL,
        level1 INTEGER NOT NULL, level2 INTEGER NOT NULL, level3 INTEGER NOT NULL,
        PRIMARY KEY (policy, category)
    ) WITHOUT ROWID;
    CREATE TABLE dayparted (
        policy INTEGER NOT NULL, category TEXT NOT NULL, handling TEXT NOT NULL,
        PRIMARY KEY (policy, category)
    ) WITHOUT ROWID;
    CREATE TABLE packet_plays (song TEXT PRIMARY KEY, plays INTEGER NOT NULL) WITHOUT ROWID;
    ALTER TABLE snapshot ADD COLUMN plays TEXT NOT NULL DEFAULT '';
    ALTER TABLE song ADD COLUMN packet_target INTEGER NOT NULL DEFAULT 1;
";

/// Milestone 2b: songs carry a content flag; the station dayparts carry daypart regions (`*`
/// everywhere until set, the same as having none) and which rotation rules look across them.
const V6: &str = "
    ALTER TABLE song ADD COLUMN content INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE station_dayparts ADD COLUMN regions TEXT NOT NULL DEFAULT '';
    ALTER TABLE station_dayparts ADD COLUMN region_across TEXT NOT NULL DEFAULT '';
";

/// Milestone 2c: position rules ride in the position text; clocks and generated hours carry
/// their artists and use-policy; nine assignment grids with names, a rotation and dated
/// overrides; no-repeat and recycle settings.
const V7: &str = "
    ALTER TABLE clock ADD COLUMN artists TEXT NOT NULL DEFAULT '';
    ALTER TABLE clock ADD COLUMN policy INTEGER;
    ALTER TABLE generated_hour ADD COLUMN artists TEXT NOT NULL DEFAULT '';
    ALTER TABLE generated_hour ADD COLUMN policy INTEGER;
    CREATE TABLE assignment7 (
        grid INTEGER NOT NULL, weekday INTEGER NOT NULL, hour INTEGER NOT NULL, clock TEXT NOT NULL,
        PRIMARY KEY (grid, weekday, hour)
    ) WITHOUT ROWID;
    INSERT INTO assignment7 SELECT 1, weekday, hour, clock FROM assignment;
    DROP TABLE assignment;
    ALTER TABLE assignment7 RENAME TO assignment;
    CREATE TABLE grid_name (grid INTEGER PRIMARY KEY CHECK (grid BETWEEN 1 AND 9), name TEXT NOT NULL);
    CREATE TABLE grid_rotation (id INTEGER PRIMARY KEY CHECK (id = 1), days TEXT NOT NULL, anchor TEXT NOT NULL);
    CREATE TABLE grid_date (date TEXT PRIMARY KEY, grid INTEGER NOT NULL) WITHOUT ROWID;
    CREATE TABLE no_repeat (
        id INTEGER PRIMARY KEY CHECK (id = 1), on_ INTEGER NOT NULL, cells TEXT NOT NULL,
        week_start INTEGER NOT NULL
    );
    CREATE TABLE recycle (id INTEGER PRIMARY KEY CHECK (id = 1), body TEXT NOT NULL);
";

/// Milestone 2d: saved browse lists and requests.
const V8: &str = "
    CREATE TABLE browse_list (name TEXT PRIMARY KEY, bookmark INTEGER NOT NULL, songs TEXT NOT NULL) WITHOUT ROWID;
    CREATE TABLE browse_request (name TEXT PRIMARY KEY, body TEXT NOT NULL) WITHOUT ROWID;
";

/// Milestone 2e: log formats and their assignment grid. Placed gains `reconciled` (text).
const V9: &str = "
    CREATE TABLE log_format (n INTEGER PRIMARY KEY CHECK (n BETWEEN 0 AND 3), body TEXT NOT NULL);
    CREATE TABLE log_format_grid (id INTEGER PRIMARY KEY CHECK (id = 1), cells TEXT NOT NULL);
";

/// Milestone 3a: song and artist notes.
const V10: &str = "
    ALTER TABLE song ADD COLUMN notes TEXT NOT NULL DEFAULT '';
    CREATE TABLE note (
        id INTEGER PRIMARY KEY CHECK (id BETWEEN 1 AND 9999), text TEXT NOT NULL,
        start TEXT, kill TEXT, kill_count INTEGER, anniversary TEXT, status TEXT NOT NULL,
        last_printed TEXT
    );
    CREATE TABLE artist_note (artist TEXT PRIMARY KEY, notes TEXT NOT NULL) WITHOUT ROWID;
";

fn note_list(v: &str) -> Vec<u32> {
    v.split(',').filter_map(|n| n.parse().ok()).collect()
}

fn note_text(v: &[u32]) -> String {
    v.iter()
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

/// Milestone 3b: themes, song themes, special scheduling settings per policy.
const V11: &str = "
    ALTER TABLE song ADD COLUMN themes TEXT NOT NULL DEFAULT '';
    CREATE TABLE theme (id INTEGER PRIMARY KEY CHECK (id BETWEEN 1 AND 999), name TEXT NOT NULL);
    CREATE TABLE special (
        policy INTEGER NOT NULL, scheduler TEXT NOT NULL, body TEXT NOT NULL,
        PRIMARY KEY (policy, scheduler)
    ) WITHOUT ROWID;
";

/// Milestone 3c: floating rules and priorities per clock.
const V12: &str = "
    ALTER TABLE clock ADD COLUMN floating TEXT NOT NULL DEFAULT '';
";

/// Milestone 4b: key/chord and future moves on songs.
const V13: &str = "
    ALTER TABLE song ADD COLUMN key_chord TEXT NOT NULL DEFAULT '';
    ALTER TABLE song ADD COLUMN future_moves TEXT NOT NULL DEFAULT '';
";

/// Milestone 4c: alternate assignments on songs.
const V14: &str = "
    ALTER TABLE song ADD COLUMN alternate TEXT NOT NULL DEFAULT '';
";

/// Milestone 4d: report formats, the standard ones inserted by [`prepare`].
const V15: &str = "
    CREATE TABLE report_format (n INTEGER PRIMARY KEY, body TEXT NOT NULL);
";

/// Milestone 5a: additional song information, in `EXTRA_FIELDS` order.
const V16: &str = "
    ALTER TABLE song ADD COLUMN extra_artists TEXT NOT NULL DEFAULT '';
    ALTER TABLE song ADD COLUMN extra_composers TEXT NOT NULL DEFAULT '';
    ALTER TABLE song ADD COLUMN extra_publishers TEXT NOT NULL DEFAULT '';
    ALTER TABLE song ADD COLUMN extra_arrangers TEXT NOT NULL DEFAULT '';
    ALTER TABLE song ADD COLUMN extra_licence TEXT NOT NULL DEFAULT '';
    ALTER TABLE song ADD COLUMN extra_label TEXT NOT NULL DEFAULT '';
    ALTER TABLE song ADD COLUMN extra_record TEXT NOT NULL DEFAULT '';
    ALTER TABLE song ADD COLUMN extra_promoter TEXT NOT NULL DEFAULT '';
    ALTER TABLE song ADD COLUMN extra_country TEXT NOT NULL DEFAULT '';
";

/// Milestone 5b: chart information, research and category history. Songs already here entered
/// their assignment on their date added (Q-138).
const V17: &str = "
    ALTER TABLE song ADD COLUMN chart TEXT NOT NULL DEFAULT '';
    ALTER TABLE song ADD COLUMN research TEXT NOT NULL DEFAULT '';
    ALTER TABLE song ADD COLUMN research_note TEXT NOT NULL DEFAULT '';
    ALTER TABLE song ADD COLUMN entered TEXT;
    ALTER TABLE song ADD COLUMN history TEXT NOT NULL DEFAULT '';
    UPDATE song SET entered = date_added;
";

/// Milestone 6b: the users of a shared station (SPEC section 34).
const V18: &str = "
    CREATE TABLE user (name TEXT PRIMARY KEY, display TEXT NOT NULL, hash TEXT NOT NULL, rights TEXT NOT NULL) WITHOUT ROWID;
";

/// The day each clock was last edited.
const V19: &str = "
    ALTER TABLE clock ADD COLUMN edited TEXT;
";

fn theme_list(v: &str) -> Vec<u16> {
    v.split(',').filter_map(|n| n.parse().ok()).collect()
}

/// Artists of a clock or hour, one per line.
fn artists(v: &str) -> Vec<String> {
    if v.is_empty() {
        Vec::new()
    } else {
        v.split('\n').map(str::to_string).collect()
    }
}

/// No-repeat cells: two characters an hour, `.` for none.
fn encode_no_repeat(n: &juggler_core::rotation::NoRepeat) -> String {
    use crate::rules_text::letters;
    n.cells
        .iter()
        .flatten()
        .map(|b| format!("{:.<2}", letters(*b)))
        .collect()
}

fn decode_no_repeat(v: &str) -> Option<[[u8; 24]; 7]> {
    use crate::rules_text::parse_letters;
    let b = v.as_bytes();
    if b.len() != 7 * 24 * 2 {
        return None;
    }
    let mut out = [[0u8; 24]; 7];
    for (i, pair) in b.chunks(2).enumerate() {
        let s: String = pair
            .iter()
            .filter(|c| **c != b'.')
            .map(|c| *c as char)
            .collect();
        out[i / 24][i % 24] = parse_letters(&s)?;
    }
    Some(out)
}

/// Recycle settings as one line: `on;cats;from;into;dig;restore;protect;respect`.
fn encode_recycle(r: &juggler_core::rotation::Recycle) -> String {
    let b = |x: bool| if x { "1" } else { "0" };
    let cats: String = r.cats.iter().map(|c| c.to_string()).collect();
    format!(
        "{};{cats};{}-{};{}-{};{};{};{};{}",
        b(r.on),
        r.from.0,
        r.from.1,
        r.into.0,
        r.into.1,
        b(r.dig_past),
        b(r.restore),
        b(r.protect_outside),
        b(r.respect_during)
    )
}

fn decode_recycle(v: &str) -> Option<juggler_core::rotation::Recycle> {
    let f: Vec<&str> = v.split(';').collect();
    if f.len() != 8 {
        return None;
    }
    let range = |s: &str| -> Option<(u8, u8)> {
        let (a, b) = s.split_once('-')?;
        Some((a.parse().ok()?, b.parse().ok()?))
    };
    let mut cats = std::collections::BTreeSet::new();
    for c in f[1].chars() {
        cats.insert(CatCode::new(c).ok()?);
    }
    Some(juggler_core::rotation::Recycle {
        on: f[0] == "1",
        cats,
        from: range(f[2])?,
        into: range(f[3])?,
        dig_past: f[4] == "1",
        restore: f[5] == "1",
        protect_outside: f[6] == "1",
        respect_during: f[7] == "1",
    })
}

pub(crate) fn prepare(conn: &Connection, path: &Path) -> Result<(), StoreError> {
    let app_id: i32 = conn.query_row("PRAGMA application_id", [], |r| r.get(0))?;
    let version: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let tables: i64 = conn.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
    if app_id != APPLICATION_ID && app_id != EARLIER_APPLICATION_ID && (app_id != 0 || tables != 0)
    {
        return Err(StoreError::NotAStationFile(path.to_path_buf()));
    }
    if version > SCHEMA_VERSION {
        return Err(StoreError::TooNew { found: version });
    }
    // WAL: readers never block the writer. FULL: a committed transaction survives power loss,
    // not only a process kill.
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "FULL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    if app_id == EARLIER_APPLICATION_ID {
        conn.pragma_update(None, "application_id", APPLICATION_ID)?;
    }
    for (v, sql) in [
        (1, V1),
        (2, V2),
        (3, V3),
        (4, V4),
        (5, V5),
        (6, V6),
        (7, V7),
        (8, V8),
        (9, V9),
        (10, V10),
        (11, V11),
        (12, V12),
        (13, V13),
        (14, V14),
        (15, V15),
        (16, V16),
        (17, V17),
        (18, V18),
        (19, V19),
    ] {
        if version < v {
            let mut sql = sql.to_string();
            if v == 15 {
                // New stations and upgraded ones get the standard formats (SPEC section 27).
                for (i, f) in juggler_core::directory::standard().iter().enumerate() {
                    sql.push_str(&format!(
                        "INSERT INTO report_format (n, body) VALUES ({}, '{}');",
                        i + 1,
                        f.encode().replace('\'', "''")
                    ));
                }
            }
            if v == 17 && version >= 15 {
                // The two later standard formats, on the first free rows from 15 (SPEC section 29).
                let mut used = std::collections::BTreeMap::new();
                let mut stmt = conn.prepare("SELECT n, body FROM report_format")?;
                let rows =
                    stmt.query_map([], |r| Ok((r.get::<_, u8>(0)?, r.get::<_, String>(1)?)))?;
                for row in rows {
                    let (n, body) = row?;
                    let name = juggler_core::directory::ReportFormat::parse(&body)
                        .map(|f| f.name)
                        .unwrap_or_default();
                    used.insert(n, name);
                }
                let mut next = 15u8;
                for f in juggler_core::directory::standard()
                    .into_iter()
                    .filter(|f| juggler_core::directory::STANDARD_LATER.contains(&f.name.as_str()))
                {
                    if used.values().any(|n| *n == f.name) {
                        continue;
                    }
                    while used.contains_key(&next) {
                        next += 1;
                    }
                    if next > juggler_core::directory::FORMATS_MAX {
                        break;
                    }
                    sql.push_str(&format!(
                        "INSERT INTO report_format (n, body) VALUES ({next}, '{}');",
                        f.encode().replace('\'', "''")
                    ));
                    used.insert(next, f.name.clone());
                }
            }
            conn.execute_batch(&format!(
                "BEGIN; {sql} PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = {v}; COMMIT;"
            ))?;
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ encoding helpers

fn bad(what: &str, v: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Text,
        format!("bad {what} `{v}` in station file").into(),
    )
}

fn date(v: &str) -> rusqlite::Result<Date> {
    Date::parse(v).ok_or_else(|| bad("date", v))
}
fn song_id(v: &str) -> rusqlite::Result<SongId> {
    SongId::new(v).map_err(|_| bad("song id", v))
}
fn cat(v: &str) -> rusqlite::Result<CatCode> {
    CatCode::parse(v).map_err(|_| bad("category", v))
}
fn clock_code(v: &str) -> rusqlite::Result<ClockCode> {
    ClockCode::parse(v).map_err(|_| bad("clock code", v))
}
fn positions(v: &str) -> rusqlite::Result<(Vec<ClockPos>, Vec<PosRules>)> {
    let mut ps = Vec::new();
    let mut rs = Vec::new();
    if v.is_empty() {
        return Ok((ps, rs));
    }
    for p in v.split(',') {
        let (pos, rules) =
            juggler_core::clock::parse_position(p).map_err(|_| bad("clock position", p))?;
        ps.push(pos);
        rs.push(rules);
    }
    Ok((ps, rs))
}
fn encode_positions(c: &Clock) -> String {
    c.positions
        .iter()
        .enumerate()
        .map(|(i, p)| juggler_core::clock::encode_position(*p, &c.rules_at(i)))
        .collect::<Vec<_>>()
        .join(",")
}
fn songs(v: &str) -> rusqlite::Result<Vec<SongId>> {
    if v.is_empty() {
        return Ok(Vec::new());
    }
    v.split(',').map(song_id).collect()
}
fn encode_songs(s: &[SongId]) -> String {
    s.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(",")
}
/// Packet play counts as `id:n,id:n`.
fn plays(v: &str) -> rusqlite::Result<Vec<(SongId, u8)>> {
    if v.is_empty() {
        return Ok(Vec::new());
    }
    v.split(',')
        .map(|p| {
            let (id, n) = p.split_once(':').ok_or_else(|| bad("packet plays", p))?;
            Ok((song_id(id)?, n.parse().map_err(|_| bad("packet plays", p))?))
        })
        .collect()
}
fn encode_plays(p: &[(SongId, u8)]) -> String {
    p.iter()
        .map(|(id, n)| format!("{}:{n}", id.as_str()))
        .collect::<Vec<_>>()
        .join(",")
}
fn prop_kind(v: &str) -> rusqlite::Result<PropKind> {
    match v {
        "percent" => Ok(PropKind::Percent),
        "turnover" => Ok(PropKind::Turnover),
        _ => Err(bad("proportion kind", v)),
    }
}

use crate::rules_text::{region_cell, region_char};

// ------------------------------------------------------------------ load

pub(crate) fn load(conn: &Connection) -> Result<StationState, StoreError> {
    let info = conn.query_row(
        "SELECT call_letters, slogan FROM station WHERE id = 1",
        [],
        |r| {
            Ok(StationInfo {
                call_letters: r.get(0)?,
                slogan: r.get(1)?,
            })
        },
    )?;
    let mut st = StationState {
        info,
        ..Default::default()
    };
    each(conn, "SELECT key, value FROM setting", |r| {
        st.settings.insert(r.get(0)?, r.get(1)?);
        Ok(())
    })?;
    each(conn, "SELECT * FROM song", |r| {
        let s = song_from_row(r)?;
        st.library.insert(s.id, s);
        Ok(())
    })?;
    each(
        conn,
        "SELECT code, name, display_order, pass FROM category",
        |r| {
            let code = cat(&r.get::<_, String>(0)?)?;
            st.policy.categories.insert(
                code,
                Category {
                    code,
                    name: r.get(1)?,
                    display_order: r.get(2)?,
                    pass: r.get(3)?,
                },
            );
            Ok(())
        },
    )?;
    each(
        conn,
        "SELECT policy, category, level, kind, value FROM depth",
        |r| {
            let key = LevelKey::new(cat(&r.get::<_, String>(1)?)?, r.get(2)?);
            let kind: String = r.get(3)?;
            let d = match kind.as_str() {
                "percent" => Depth::Percent(r.get(4)?),
                _ => Depth::Count(r.get(4)?),
            };
            st.policy.set_mut(r.get(0)?).depth.insert(key, d);
            Ok(())
        },
    )?;
    each(conn, "SELECT policy, name FROM policy", |r| {
        st.policy.set_mut(r.get(0)?).name = r.get(1)?;
        Ok(())
    })?;
    each(conn, "SELECT cells FROM policy_grid WHERE id = 1", |r| {
        let cells: String = r.get(0)?;
        let b = cells.as_bytes();
        if b.len() != 168 {
            return Err(bad("policy grid", &cells));
        }
        for (i, c) in b.iter().enumerate() {
            st.policy.grid.cells[i / 24][i % 24] = c.saturating_sub(b'0').clamp(1, 9);
        }
        Ok(())
    })?;
    each(
        conn,
        "SELECT policy, category, kind, level1, level2, level3 FROM proportion",
        |r| {
            let c = cat(&r.get::<_, String>(1)?)?;
            let p = Proportion {
                kind: prop_kind(&r.get::<_, String>(2)?)?,
                levels: [r.get(3)?, r.get(4)?, r.get(5)?],
            };
            st.policy.set_mut(r.get(0)?).proportions.insert(c, p);
            Ok(())
        },
    )?;
    each(
        conn,
        "SELECT policy, category, handling FROM dayparted",
        |r| {
            let c = cat(&r.get::<_, String>(1)?)?;
            let h: String = r.get(2)?;
            let h = Dayparted::parse(&h).ok_or_else(|| bad("dayparted handling", &h))?;
            st.policy.set_mut(r.get(0)?).dayparted.insert(c, h);
            Ok(())
        },
    )?;
    each(conn, "SELECT song, plays FROM packet_plays", |r| {
        st.packet_plays
            .insert(song_id(&r.get::<_, String>(0)?)?, r.get(1)?);
        Ok(())
    })?;
    each(
        conn,
        "SELECT id, text, runtime, stopset FROM breaknote",
        |r| {
            let b = Breaknote {
                id: r.get(0)?,
                text: r.get(1)?,
                runtime: Runtime(r.get(2)?),
                stopset: r.get(3)?,
            };
            st.breaknotes.insert(b.id, b);
            Ok(())
        },
    )?;
    each(
        conn,
        "SELECT code, name, positions, artists, policy, floating, edited FROM clock",
        |r| {
            let code = clock_code(&r.get::<_, String>(0)?)?;
            let (positions, rules) = positions(&r.get::<_, String>(2)?)?;
            st.clocks.insert(
                code,
                Clock {
                    code,
                    name: r.get(1)?,
                    positions,
                    rules,
                    artists: artists(&r.get::<_, String>(3)?),
                    policy: r.get(4)?,
                    floating: {
                        let f: String = r.get(5)?;
                        juggler_core::floating::FloatRules::parse(&f)
                            .map_err(|_| bad("floating rules", &f))?
                    },
                    edited: r
                        .get::<_, Option<String>>(6)?
                        .map(|d| date(&d))
                        .transpose()?,
                },
            );
            Ok(())
        },
    )?;
    each(
        conn,
        "SELECT grid, weekday, hour, clock FROM assignment",
        |r| {
            let g: u8 = r.get(0)?;
            let grid = if g <= 1 {
                &mut st.assignment
            } else {
                st.grids.more.entry(g).or_default()
            };
            grid.cells.insert(
                (Weekday::from_index(r.get::<_, u32>(1)? as usize), r.get(2)?),
                clock_code(&r.get::<_, String>(3)?)?,
            );
            Ok(())
        },
    )?;
    each(conn, "SELECT grid, name FROM grid_name", |r| {
        let g: u8 = r.get(0)?;
        if let Some(n) = st.grids.names.get_mut((g.clamp(1, 9) - 1) as usize) {
            *n = r.get(1)?;
        }
        Ok(())
    })?;
    each(
        conn,
        "SELECT days, anchor FROM grid_rotation WHERE id = 1",
        |r| {
            let days: String = r.get(0)?;
            let v: Vec<u8> = days
                .bytes()
                .map(|b| b.saturating_sub(b'0').clamp(1, 9))
                .collect();
            if !v.is_empty() {
                st.grids.rotation = v;
            }
            st.grids.anchor = date(&r.get::<_, String>(1)?)?;
            Ok(())
        },
    )?;
    each(conn, "SELECT date, grid FROM grid_date", |r| {
        st.grids
            .dates
            .insert(date(&r.get::<_, String>(0)?)?, r.get(1)?);
        Ok(())
    })?;
    each(
        conn,
        "SELECT on_, cells, week_start FROM no_repeat WHERE id = 1",
        |r| {
            let cells: String = r.get(1)?;
            st.no_repeat = juggler_core::rotation::NoRepeat {
                on: r.get(0)?,
                cells: decode_no_repeat(&cells).ok_or_else(|| bad("no-repeat grid", &cells))?,
                week_start: Weekday::from_index(r.get::<_, u32>(2)? as usize),
            };
            Ok(())
        },
    )?;
    each(conn, "SELECT body FROM recycle WHERE id = 1", |r| {
        let body: String = r.get(0)?;
        st.recycle = decode_recycle(&body).ok_or_else(|| bad("recycle", &body))?;
        Ok(())
    })?;
    each(conn, "SELECT name, bookmark, songs FROM browse_list", |r| {
        let songs: String = r.get(2)?;
        let songs = songs
            .split(',')
            .filter(|s| !s.is_empty())
            .map(|s| SongId::new(s).map_err(|_| bad("browse list song", s)))
            .collect::<Result<Vec<_>, _>>()?;
        st.browse_lists.insert(
            r.get(0)?,
            juggler_core::browse::List {
                songs,
                bookmark: r.get::<_, i64>(1)? as usize,
            },
        );
        Ok(())
    })?;
    each(
        conn,
        "SELECT id, text, start, kill, kill_count, anniversary, status, last_printed FROM note",
        |r| {
            let od = |i: usize| -> rusqlite::Result<Option<Date>> {
                r.get::<_, Option<String>>(i)?.map(|d| date(&d)).transpose()
            };
            let odh = |i: usize| -> rusqlite::Result<Option<DateHour>> {
                r.get::<_, Option<String>>(i)?
                    .map(|v| DateHour::parse(&v, 0).ok_or_else(|| bad("note hour", &v)))
                    .transpose()
            };
            let status: String = r.get(6)?;
            let n = juggler_core::notes::Note {
                id: r.get(0)?,
                text: r.get(1)?,
                start: od(2)?,
                kill: odh(3)?,
                kill_count: r.get(4)?,
                anniversary: od(5)?,
                status: juggler_core::notes::Status::parse(&status)
                    .ok_or_else(|| bad("note status", &status))?,
                last_printed: odh(7)?,
            };
            st.notes.insert(n.id, n);
            Ok(())
        },
    )?;
    each(conn, "SELECT id, name FROM theme", |r| {
        let id: u16 = r.get(0)?;
        st.themes.insert(
            id,
            juggler_core::themes::Theme {
                id,
                name: r.get(1)?,
            },
        );
        Ok(())
    })?;
    each(conn, "SELECT policy, scheduler, body FROM special", |r| {
        let policy: u8 = r.get(0)?;
        let which: String = r.get(1)?;
        let body: String = r.get(2)?;
        let set =
            juggler_core::themes::SpecialSet::parse(&body).map_err(|_| bad("special", &body))?;
        let w = juggler_core::themes::Scheduler::parse(&which)
            .ok_or_else(|| bad("special scheduler", &which))?;
        *st.policy.set_mut(policy).special.get_mut(w) = set;
        Ok(())
    })?;
    each(conn, "SELECT artist, notes FROM artist_note", |r| {
        st.artist_notes
            .insert(r.get(0)?, note_list(&r.get::<_, String>(1)?));
        Ok(())
    })?;
    each(conn, "SELECT n, body FROM log_format", |r| {
        let n: u32 = r.get(0)?;
        let body: String = r.get(1)?;
        st.log_formats.sets[n.min(3) as usize] = juggler_core::logformat::LogFormat::parse(&body)
            .map_err(|_| bad("log format", &body))?;
        Ok(())
    })?;
    each(
        conn,
        "SELECT cells FROM log_format_grid WHERE id = 1",
        |r| {
            let cells: String = r.get(0)?;
            let b = cells.as_bytes();
            if b.len() != 168 {
                return Err(bad("log format grid", &cells));
            }
            for d in 0..7 {
                for h in 0..24 {
                    st.log_formats.grid[d][h] = b[d * 24 + h].saturating_sub(b'0').min(3);
                }
            }
            Ok(())
        },
    )?;
    each(conn, "SELECT name, display, hash, rights FROM user", |r| {
        let rights: String = r.get(3)?;
        st.users.insert(
            r.get(0)?,
            juggler_core::users::User {
                name: r.get(1)?,
                hash: r.get(2)?,
                rights: juggler_core::users::Rights::parse(&rights),
            },
        );
        Ok(())
    })?;
    each(conn, "SELECT n, body FROM report_format", |r| {
        let body: String = r.get(1)?;
        let f = juggler_core::directory::ReportFormat::parse(&body)
            .map_err(|_| bad("report format", &body))?;
        st.report_formats.insert(r.get(0)?, f);
        Ok(())
    })?;
    each(conn, "SELECT name, body FROM browse_request", |r| {
        let body: String = r.get(1)?;
        let req = juggler_core::browse::Request::parse(&body)
            .map_err(|_| bad("browse request", &body))?;
        st.browse_requests.insert(r.get(0)?, req);
        Ok(())
    })?;
    each(
        conn,
        "SELECT category, weekday, count, hour FROM kick",
        |r| {
            st.kicks.insert(
                (
                    cat(&r.get::<_, String>(0)?)?,
                    Weekday::from_index(r.get::<_, u32>(1)? as usize),
                ),
                Kick {
                    count: r.get(2)?,
                    hour: r.get(3)?,
                },
            );
            Ok(())
        },
    )?;
    each(
        conn,
        "SELECT category, weekly_day, weekly_hour, once_hour, once_fired, level FROM shuffle",
        |r| {
            let weekly = match (r.get::<_, Option<u32>>(1)?, r.get::<_, Option<u8>>(2)?) {
                (Some(d), Some(h)) => Some((Weekday::from_index(d as usize), h)),
                _ => None,
            };
            let once_fired = r
                .get::<_, Option<String>>(4)?
                .map(|d| date(&d))
                .transpose()?;
            st.shuffles.insert(
                LevelKey::new(cat(&r.get::<_, String>(0)?)?, r.get(5)?),
                ShuffleSetting {
                    weekly,
                    once: r.get(3)?,
                    once_fired,
                },
            );
            Ok(())
        },
    )?;
    each(
        conn,
        "SELECT date, hour, clock, artists, policy FROM generated_hour",
        |r| {
            let at = DateHour::new(date(&r.get::<_, String>(0)?)?, r.get(1)?);
            st.log.insert(
                at,
                GeneratedHour {
                    clock: clock_code(&r.get::<_, String>(2)?)?,
                    entries: Vec::new(),
                    artists: artists(&r.get::<_, String>(3)?),
                    policy: r.get(4)?,
                },
            );
            Ok(())
        },
    )?;
    each(
        conn,
        "SELECT date, hour, position, requested, song, placed, dropped FROM log_entry
         ORDER BY date, hour, position",
        |r| {
            let at = DateHour::new(date(&r.get::<_, String>(0)?)?, r.get(1)?);
            let text: String = r.get(3)?;
            let (pos, rules) = juggler_core::clock::parse_position(&text)
                .map_err(|_| bad("log position", &text))?;
            let song = match (
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
            ) {
                (Some(s), Some(p)) => Some((
                    song_id(&s)?,
                    Placed::parse(&p).ok_or_else(|| bad("placement", &p))?,
                )),
                _ => None,
            };
            let dropped = r
                .get::<_, Option<String>>(6)?
                .map(|d| RuleRef::parse(&d).map_err(|_| bad("rule", &d)))
                .transpose()?;
            if let Some(h) = st.log.get_mut(&at) {
                h.entries.push(Entry {
                    pos,
                    rules,
                    song,
                    dropped,
                });
            }
            Ok(())
        },
    )?;
    each(
        conn,
        "SELECT category, level, song FROM stack ORDER BY category, level, ord",
        |r| {
            let key = LevelKey::new(cat(&r.get::<_, String>(0)?)?, r.get(1)?);
            st.stacks
                .entry(key)
                .or_default()
                .push(song_id(&r.get::<_, String>(2)?)?);
            Ok(())
        },
    )?;
    each(
        conn,
        "SELECT date, category, level, songs, plays FROM snapshot",
        |r| {
            let key = LevelKey::new(cat(&r.get::<_, String>(1)?)?, r.get(2)?);
            let d = date(&r.get::<_, String>(0)?)?;
            st.snapshots
                .insert((d, key), songs(&r.get::<_, String>(3)?)?);
            let p = plays(&r.get::<_, String>(4)?)?;
            if !p.is_empty() {
                st.snapshot_plays.insert((d, key), p);
            }
            Ok(())
        },
    )?;
    each(conn, "SELECT category, date FROM kick_record", |r| {
        st.kick_records.insert((
            cat(&r.get::<_, String>(0)?)?,
            date(&r.get::<_, String>(1)?)?,
        ));
        Ok(())
    })?;
    each(
        conn,
        "SELECT category, date, level FROM shuffle_record",
        |r| {
            st.shuffle_records.insert((
                LevelKey::new(cat(&r.get::<_, String>(0)?)?, r.get(2)?),
                date(&r.get::<_, String>(1)?)?,
            ));
            Ok(())
        },
    )?;
    each(
        conn,
        "SELECT range_from, range_to, kick, shuffle, seed, scheduled, unscheduled, started, ended FROM run ORDER BY id",
        |r| {
            let dh = |s: String| DateHour::parse(&s, 0).ok_or_else(|| bad("run range", &s));
            st.runs.push(RunRecord {
                from: dh(r.get(0)?)?,
                to: dh(r.get(1)?)?,
                kick: r.get(2)?,
                shuffle: r.get(3)?,
                seed: r
                    .get::<_, String>(4)?
                    .parse()
                    .map_err(|_| bad("seed", "?"))?,
                scheduled: r.get(5)?,
                unscheduled: r.get(6)?,
                started: r.get(7)?,
                ended: r.get(8)?,
            });
            Ok(())
        },
    )?;
    each(conn, "SELECT id, name, restricted FROM daypart_grid", |r| {
        let id: u8 = r.get(0)?;
        let cells: String = r.get(2)?;
        let b = cells.as_bytes();
        if b.len() != 168 {
            return Err(bad("daypart grid", &cells));
        }
        let mut restricted = [[false; 24]; 7];
        for (i, c) in b.iter().enumerate() {
            restricted[i / 24][i % 24] = *c == b'1';
        }
        st.daypart_grids.insert(
            id,
            DaypartGrid {
                id,
                name: r.get(1)?,
                restricted,
            },
        );
        Ok(())
    })?;
    each(
        conn,
        "SELECT cells, regions, region_across FROM station_dayparts WHERE id = 1",
        |r| {
            let cells: String = r.get(0)?;
            let b = cells.as_bytes();
            if b.len() != 168 {
                return Err(bad("station dayparts", &cells));
            }
            for (i, c) in b.iter().enumerate() {
                st.dayparts.cells[i / 24][i % 24] = c.saturating_sub(b'0');
            }
            let regions: String = r.get(1)?;
            if !regions.is_empty() {
                let b = regions.as_bytes();
                if b.len() != 168 {
                    return Err(bad("daypart regions", &regions));
                }
                for (i, c) in b.iter().enumerate() {
                    st.dayparts.regions[i / 24][i % 24] = region_cell(*c);
                }
            }
            let across: String = r.get(2)?;
            let on = |i: usize| across.as_bytes().get(i) == Some(&b'1');
            st.dayparts.across = juggler_core::daypart::RegionAcross {
                daypart_rotation: on(0),
                hour_rotation: on(1),
                play_window: on(2),
                separation: on(3),
            };
            Ok(())
        },
    )?;
    each(conn, "SELECT policy, body FROM rule_settings", |r| {
        let policy: u8 = r.get(0)?;
        let body: String = r.get(1)?;
        let t: toml::Table = body.parse().map_err(|_| bad("rule settings", "?"))?;
        let rules = t
            .get("rules")
            .and_then(|v| v.as_table())
            .ok_or_else(|| bad("rule settings", "?"))?;
        st.policy.set_mut(policy).rules =
            crate::rules_text::decode(rules).map_err(|e| bad("rule settings", &e.join("; ")))?;
        Ok(())
    })?;
    each(
        conn,
        "SELECT policy, category, unbreakable, rule FROM priority
         ORDER BY policy, category, unbreakable, ord",
        |r| {
            let c = cat(&r.get::<_, String>(1)?)?;
            let rule: String = r.get(3)?;
            let rule = RuleRef::parse(&rule).map_err(|_| bad("rule", &rule))?;
            let list = st
                .policy
                .set_mut(r.get(0)?)
                .priorities
                .entry(c)
                .or_default();
            if r.get::<_, bool>(2)? {
                list.unbreakable.push(rule)
            } else {
                list.breakable.push(rule)
            }
            Ok(())
        },
    )?;
    each(
        conn,
        "SELECT date, hour, position, record FROM audit",
        |r| {
            let at = DateHour::new(date(&r.get::<_, String>(0)?)?, r.get(1)?);
            let rec: String = r.get(3)?;
            let a = Audit::decode(&rec).map_err(|_| bad("audit record", &rec))?;
            st.audits.insert((at, r.get(2)?), a);
            Ok(())
        },
    )?;
    Ok(st)
}

fn each(
    conn: &Connection,
    sql: &str,
    mut f: impl FnMut(&Row) -> rusqlite::Result<()>,
) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare(sql)?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        f(r)?;
    }
    Ok(())
}

fn song_from_row(r: &Row) -> rusqlite::Result<Song> {
    let opt_date = |i: &str| -> rusqlite::Result<Option<Date>> {
        r.get::<_, Option<String>>(i)?.map(|d| date(&d)).transpose()
    };
    Ok(Song {
        id: song_id(&r.get::<_, String>("id")?)?,
        title: r.get("title")?,
        artist1: r.get("artist1")?,
        artist2: r.get("artist2")?,
        album: r.get("album")?,
        category: cat(&r.get::<_, String>("category")?)?,
        level: r.get("level")?,
        packet: r.get("packet")?,
        runtime: Runtime(r.get("runtime")?),
        intros: [r.get("intro1")?, r.get("intro2")?, r.get("intro3")?],
        ending: r.get("ending")?,
        energy: r.get("energy")?,
        mood: r.get("mood")?,
        tempo: r.get("tempo")?,
        texture: r.get("texture")?,
        bpm: r.get("bpm")?,
        sound_codes: r.get("sound_codes")?,
        roles: r.get("roles")?,
        artist_groups: r.get("artist_groups")?,
        opener: r.get("opener")?,
        era: r.get("era")?,
        kind: r.get("type")?,
        pattern: r.get("pattern")?,
        media: r.get("media")?,
        daypart_grid: r.get("daypart_grid")?,
        percent_back: r.get("percent_back")?,
        packet_target: r.get("packet_target")?,
        content: r.get("content")?,
        address: r.get("address")?,
        date_added: opt_date("date_added")?,
        last_edited: opt_date("last_edited")?,
        notes: note_list(&r.get::<_, String>("notes")?),
        themes: theme_list(&r.get::<_, String>("themes")?),
        key_chord: {
            let k: String = r.get("key_chord")?;
            juggler_core::library::KeyChord::parse(&k).map_err(|_| bad("key/chord", &k))?
        },
        future_moves: {
            let m: String = r.get("future_moves")?;
            juggler_core::library::FutureMove::parse_all(&m).map_err(|_| bad("future moves", &m))?
        },
        alternate: {
            let a: String = r.get("alternate")?;
            juggler_core::library::Alternate::parse(&a).map_err(|_| bad("alternate", &a))?
        },
        extra: {
            let mut e = juggler_core::library::Extra::default();
            for (i, (code, ..)) in juggler_core::library::EXTRA_FIELDS.iter().enumerate() {
                e.0[i] = r.get(format!("extra_{code}").as_str())?;
            }
            e
        },
        chart: {
            let c: String = r.get("chart")?;
            juggler_core::library::Chart::parse(&c).map_err(|_| bad("chart", &c))?
        },
        research: {
            let t: String = r.get("research")?;
            let n: String = r.get("research_note")?;
            juggler_core::library::Research::parse(&t, &n).map_err(|_| bad("research", &t))?
        },
        entered: opt_date("entered")?,
        history: {
            let h: String = r.get("history")?;
            juggler_core::library::Assignment::parse_all(&h).map_err(|_| bad("history", &h))?
        },
    })
}

// ------------------------------------------------------------------ apply

pub(crate) fn apply(tx: &Transaction, set: &ChangeSet) -> rusqlite::Result<()> {
    for change in &set.changes {
        apply_one(tx, change)?;
    }
    Ok(())
}

fn apply_one(tx: &Transaction, change: &Change) -> rusqlite::Result<()> {
    match change {
        Change::SetStationInfo(info) => {
            let info = info.clone().clamped();
            tx.execute(
                "UPDATE station SET call_letters = ?1, slogan = ?2 WHERE id = 1",
                params![info.call_letters, info.slogan],
            )?;
        }
        Change::PutSetting { key, value } => {
            tx.execute(
                "INSERT INTO setting (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )?;
        }
        Change::PutSong(s) => {
            tx.execute(
                "INSERT OR REPLACE INTO song VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                 ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33, ?34, ?35,
                 ?36, ?37, ?38, ?39, ?40, ?41, ?42, ?43, ?44, ?45, ?46, ?47, ?48, ?49, ?50, ?51, ?52)",
                params![
                    s.id.as_str(),
                    s.title,
                    s.artist1,
                    s.artist2,
                    s.album,
                    s.category.to_string(),
                    s.level,
                    s.packet,
                    s.runtime.0,
                    s.intros[0],
                    s.intros[1],
                    s.intros[2],
                    s.ending,
                    s.energy,
                    s.mood,
                    s.tempo,
                    s.texture,
                    s.bpm,
                    s.sound_codes,
                    s.roles,
                    s.artist_groups,
                    s.opener,
                    s.era,
                    s.kind,
                    s.pattern,
                    s.media,
                    s.daypart_grid,
                    s.percent_back,
                    s.address,
                    s.date_added.map(|d| d.to_string()),
                    s.last_edited.map(|d| d.to_string()),
                    s.packet_target,
                    s.content,
                    note_text(&s.notes),
                    s.themes
                        .iter()
                        .map(|t| t.to_string())
                        .collect::<Vec<_>>()
                        .join(","),
                    s.key_chord.map(|k| k.to_string()).unwrap_or_default(),
                    juggler_core::library::FutureMove::encode_all(&s.future_moves),
                    s.alternate.map(|a| a.encode()).unwrap_or_default(),
                    s.extra.0[0],
                    s.extra.0[1],
                    s.extra.0[2],
                    s.extra.0[3],
                    s.extra.0[4],
                    s.extra.0[5],
                    s.extra.0[6],
                    s.extra.0[7],
                    s.extra.0[8],
                    s.chart.encode(),
                    s.research.encode(),
                    s.research.note,
                    s.entered.map(|d| d.to_string()),
                    juggler_core::library::Assignment::encode_all(&s.history),
                ],
            )?;
        }
        Change::PutCategory(c) => {
            tx.execute(
                "INSERT OR REPLACE INTO category (code, name, display_order, pass) VALUES (?1, ?2, ?3, ?4)",
                params![c.code.to_string(), c.name, c.display_order, c.pass],
            )?;
        }
        Change::SetDepth { policy, key, depth } => {
            let (c, l) = (key.cat.to_string(), key.level);
            match depth {
                Some(d) => {
                    let (kind, v) = match d {
                        Depth::Count(n) => ("count", *n as u32),
                        Depth::Percent(p) => ("percent", *p as u32),
                    };
                    tx.execute(
                        "INSERT OR REPLACE INTO depth (policy, category, level, kind, value)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![policy, c, l, kind, v],
                    )?;
                }
                None => {
                    tx.execute(
                        "DELETE FROM depth WHERE policy = ?1 AND category = ?2 AND level = ?3",
                        params![policy, c, l],
                    )?;
                }
            }
        }
        Change::SetProportion { policy, cat, prop } => match prop {
            Some(p) => {
                let kind = match p.kind {
                    PropKind::Percent => "percent",
                    PropKind::Turnover => "turnover",
                };
                tx.execute(
                    "INSERT OR REPLACE INTO proportion (policy, category, kind, level1, level2, level3)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![policy, cat.to_string(), kind, p.levels[0], p.levels[1], p.levels[2]],
                )?;
            }
            None => {
                tx.execute(
                    "DELETE FROM proportion WHERE policy = ?1 AND category = ?2",
                    params![policy, cat.to_string()],
                )?;
            }
        },
        Change::SetDayparted {
            policy,
            cat,
            handling,
        } => {
            if *handling == Dayparted::default() {
                tx.execute(
                    "DELETE FROM dayparted WHERE policy = ?1 AND category = ?2",
                    params![policy, cat.to_string()],
                )?;
            } else {
                tx.execute(
                    "INSERT OR REPLACE INTO dayparted (policy, category, handling) VALUES (?1, ?2, ?3)",
                    params![policy, cat.to_string(), handling.code()],
                )?;
            }
        }
        Change::SetPolicyName { policy, name } => {
            let name: String = name
                .chars()
                .take(juggler_core::policy::POLICY_NAME_MAX)
                .collect();
            tx.execute(
                "INSERT OR REPLACE INTO policy (policy, name) VALUES (?1, ?2)",
                params![policy, name],
            )?;
        }
        Change::SetPolicyGrid(g) => {
            let cells: String = g
                .cells
                .iter()
                .flatten()
                .map(|n| (b'0' + n) as char)
                .collect();
            tx.execute(
                "INSERT OR REPLACE INTO policy_grid (id, cells) VALUES (1, ?1)",
                params![cells],
            )?;
        }
        Change::SetPacketPlays { song, plays } => {
            if *plays == 0 {
                tx.execute(
                    "DELETE FROM packet_plays WHERE song = ?1",
                    params![song.as_str()],
                )?;
            } else {
                tx.execute(
                    "INSERT OR REPLACE INTO packet_plays (song, plays) VALUES (?1, ?2)",
                    params![song.as_str(), plays],
                )?;
            }
        }
        Change::PutBreaknote(b) => {
            tx.execute(
                "INSERT OR REPLACE INTO breaknote (id, text, runtime, stopset) VALUES (?1, ?2, ?3, ?4)",
                params![b.id, b.text, b.runtime.0, b.stopset],
            )?;
        }
        Change::PutClock(c) => {
            tx.execute(
                "INSERT OR REPLACE INTO clock (code, name, positions, artists, policy, floating, edited)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    c.code.as_str(),
                    c.name,
                    encode_positions(c),
                    c.artists.join("\n"),
                    c.policy,
                    c.floating.encode(),
                    c.edited.map(|d| d.to_string())
                ],
            )?;
        }
        Change::SetAssignment {
            grid,
            day,
            hour,
            clock,
        } => match clock {
            Some(c) => {
                tx.execute(
                    "INSERT OR REPLACE INTO assignment (grid, weekday, hour, clock) VALUES (?1, ?2, ?3, ?4)",
                    params![grid.max(&1), day.index() as u32, hour, c.as_str()],
                )?;
            }
            None => {
                tx.execute(
                    "DELETE FROM assignment WHERE grid = ?1 AND weekday = ?2 AND hour = ?3",
                    params![grid.max(&1), day.index() as u32, hour],
                )?;
            }
        },
        Change::SetGridName { grid, name } => {
            tx.execute(
                "INSERT OR REPLACE INTO grid_name (grid, name) VALUES (?1, ?2)",
                params![grid.clamp(&1, &9), name],
            )?;
        }
        Change::SetRotation { days, anchor } => {
            let d: String = days
                .iter()
                .map(|g| (b'0' + g.clamp(&1, &9)) as char)
                .collect();
            tx.execute(
                "INSERT OR REPLACE INTO grid_rotation (id, days, anchor) VALUES (1, ?1, ?2)",
                params![d, anchor.to_string()],
            )?;
        }
        Change::SetGridDate { date, grid } => match grid {
            Some(g) => {
                tx.execute(
                    "INSERT OR REPLACE INTO grid_date (date, grid) VALUES (?1, ?2)",
                    params![date.to_string(), g],
                )?;
            }
            None => {
                tx.execute(
                    "DELETE FROM grid_date WHERE date = ?1",
                    params![date.to_string()],
                )?;
            }
        },
        Change::SetNoRepeat(n) => {
            tx.execute(
                "INSERT OR REPLACE INTO no_repeat (id, on_, cells, week_start) VALUES (1, ?1, ?2, ?3)",
                params![n.on, encode_no_repeat(n), n.week_start.index() as u32],
            )?;
        }
        Change::PutBrowseList { name, list } => match list {
            Some(l) => {
                let songs: Vec<&str> = l.songs.iter().map(|s| s.as_str()).collect();
                tx.execute(
                    "INSERT OR REPLACE INTO browse_list (name, bookmark, songs) VALUES (?1, ?2, ?3)",
                    params![name, l.bookmark as i64, songs.join(",")],
                )?;
            }
            None => {
                tx.execute("DELETE FROM browse_list WHERE name = ?1", params![name])?;
            }
        },
        Change::SetLogFormat { n, format } => {
            tx.execute(
                "INSERT OR REPLACE INTO log_format (n, body) VALUES (?1, ?2)",
                params![(*n).min(3), format.encode()],
            )?;
        }
        Change::PutNote(n) => {
            tx.execute(
                "INSERT OR REPLACE INTO note VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    n.id,
                    n.text,
                    n.start.map(|d| d.to_string()),
                    n.kill.map(|d| d.to_string()),
                    n.kill_count,
                    n.anniversary.map(|d| d.to_string()),
                    n.status.code(),
                    n.last_printed.map(|d| d.to_string()),
                ],
            )?;
        }
        Change::PutTheme(t) => {
            tx.execute(
                "INSERT OR REPLACE INTO theme (id, name) VALUES (?1, ?2)",
                params![t.id, t.name],
            )?;
        }
        Change::DeleteTheme(t) => {
            tx.execute("DELETE FROM theme WHERE id = ?1", params![t])?;
        }
        Change::SetSpecial { policy, which, set } => {
            tx.execute(
                "INSERT OR REPLACE INTO special (policy, scheduler, body) VALUES (?1, ?2, ?3)",
                params![policy, which.code(), set.encode()],
            )?;
        }
        Change::DeleteNote(n) => {
            tx.execute("DELETE FROM note WHERE id = ?1", params![n])?;
        }
        Change::SetArtistNotes { artist, notes } => {
            if notes.is_empty() {
                tx.execute("DELETE FROM artist_note WHERE artist = ?1", params![artist])?;
            } else {
                tx.execute(
                    "INSERT OR REPLACE INTO artist_note (artist, notes) VALUES (?1, ?2)",
                    params![artist, note_text(notes)],
                )?;
            }
        }
        Change::SetLogGrid(g) => {
            let cells: String = g
                .iter()
                .flat_map(|d| d.iter().map(|n| (b'0' + n.min(&3)) as char))
                .collect();
            tx.execute(
                "INSERT OR REPLACE INTO log_format_grid (id, cells) VALUES (1, ?1)",
                params![cells],
            )?;
        }
        Change::PutUser { name, user } => match user {
            Some(u) => {
                tx.execute(
                    "INSERT OR REPLACE INTO user (name, display, hash, rights) VALUES (?1, ?2, ?3, ?4)",
                    params![name, u.name, u.hash, u.rights.encode()],
                )?;
            }
            None => {
                tx.execute("DELETE FROM user WHERE name = ?1", params![name])?;
            }
        },
        Change::PutReportFormat { n, format } => match format {
            Some(f) => {
                tx.execute(
                    "INSERT OR REPLACE INTO report_format (n, body) VALUES (?1, ?2)",
                    params![n, f.encode()],
                )?;
            }
            None => {
                tx.execute("DELETE FROM report_format WHERE n = ?1", params![n])?;
            }
        },
        Change::PutBrowseRequest { name, request } => match request {
            Some(r) => {
                tx.execute(
                    "INSERT OR REPLACE INTO browse_request (name, body) VALUES (?1, ?2)",
                    params![name, r.encode()],
                )?;
            }
            None => {
                tx.execute("DELETE FROM browse_request WHERE name = ?1", params![name])?;
            }
        },
        Change::SetRecycle(r) => {
            tx.execute(
                "INSERT OR REPLACE INTO recycle (id, body) VALUES (1, ?1)",
                params![encode_recycle(r)],
            )?;
        }
        Change::SetKick { cat, day, kick } => match kick {
            Some(k) => {
                tx.execute(
                    "INSERT OR REPLACE INTO kick (category, weekday, count, hour) VALUES (?1, ?2, ?3, ?4)",
                    params![cat.to_string(), day.index() as u32, k.count, k.hour],
                )?;
            }
            None => {
                tx.execute(
                    "DELETE FROM kick WHERE category = ?1 AND weekday = ?2",
                    params![cat.to_string(), day.index() as u32],
                )?;
            }
        },
        Change::SetShuffle { key, setting } => {
            tx.execute(
                "INSERT OR REPLACE INTO shuffle (category, level, weekly_day, weekly_hour, once_hour, once_fired)
                 VALUES (?1, ?6, ?2, ?3, ?4, ?5)",
                params![
                    key.cat.to_string(),
                    setting.weekly.map(|w| w.0.index() as u32),
                    setting.weekly.map(|w| w.1),
                    setting.once,
                    setting.once_fired.map(|d| d.to_string()),
                    key.level
                ],
            )?;
        }
        Change::PutHour { at, hour } => {
            let d = at.date.to_string();
            tx.execute(
                "DELETE FROM log_entry WHERE date = ?1 AND hour = ?2",
                params![d, at.hour],
            )?;
            tx.execute(
                "INSERT OR REPLACE INTO generated_hour (date, hour, clock, artists, policy)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    d,
                    at.hour,
                    hour.clock.as_str(),
                    hour.artists.join("\n"),
                    hour.policy
                ],
            )?;
            let mut stmt = tx.prepare_cached(
                "INSERT INTO log_entry (date, hour, position, requested, song, placed, dropped)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for (i, e) in hour.entries.iter().enumerate() {
                stmt.execute(params![
                    d,
                    at.hour,
                    i as u32,
                    juggler_core::clock::encode_position(e.pos, &e.rules),
                    e.song.map(|s| s.0.as_str().to_string()),
                    e.song.map(|s| s.1.code()),
                    e.dropped.map(|r| r.to_string())
                ])?;
            }
        }
        Change::RemoveHour(at) => {
            let d = at.date.to_string();
            tx.execute(
                "DELETE FROM log_entry WHERE date = ?1 AND hour = ?2",
                params![d, at.hour],
            )?;
            tx.execute(
                "DELETE FROM generated_hour WHERE date = ?1 AND hour = ?2",
                params![d, at.hour],
            )?;
        }
        Change::SetStack { key, songs } => {
            let c = key.cat.to_string();
            tx.execute(
                "DELETE FROM stack WHERE category = ?1 AND level = ?2",
                params![c, key.level],
            )?;
            let mut stmt = tx.prepare_cached(
                "INSERT INTO stack (category, level, ord, song) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for (i, s) in songs.iter().enumerate() {
                stmt.execute(params![c, key.level, i as u32, s.as_str()])?;
            }
        }
        Change::PutSnapshot {
            date,
            key,
            songs,
            plays,
        } => {
            tx.execute(
                "INSERT OR REPLACE INTO snapshot (date, category, level, songs, plays)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    date.to_string(),
                    key.cat.to_string(),
                    key.level,
                    encode_songs(songs),
                    encode_plays(plays)
                ],
            )?;
        }
        Change::RemoveSnapshot { date, key } => {
            tx.execute(
                "DELETE FROM snapshot WHERE date = ?1 AND category = ?2 AND level = ?3",
                params![date.to_string(), key.cat.to_string(), key.level],
            )?;
        }
        Change::RecordKick { cat, date } => {
            tx.execute(
                "INSERT OR IGNORE INTO kick_record (category, date) VALUES (?1, ?2)",
                params![cat.to_string(), date.to_string()],
            )?;
        }
        Change::ClearKickRecord { cat, date } => {
            tx.execute(
                "DELETE FROM kick_record WHERE category = ?1 AND date = ?2",
                params![cat.to_string(), date.to_string()],
            )?;
        }
        Change::RecordShuffle { key, date } => {
            tx.execute(
                "INSERT OR IGNORE INTO shuffle_record (category, level, date) VALUES (?1, ?2, ?3)",
                params![key.cat.to_string(), key.level, date.to_string()],
            )?;
        }
        Change::ClearShuffleRecord { key, date } => {
            tx.execute(
                "DELETE FROM shuffle_record WHERE category = ?1 AND level = ?2 AND date = ?3",
                params![key.cat.to_string(), key.level, date.to_string()],
            )?;
        }
        Change::PutDaypartGrid(g) => {
            let cells: String = g
                .restricted
                .iter()
                .flatten()
                .map(|b| if *b { '1' } else { '0' })
                .collect();
            tx.execute(
                "INSERT OR REPLACE INTO daypart_grid (id, name, restricted) VALUES (?1, ?2, ?3)",
                params![g.id, g.name, cells],
            )?;
        }
        Change::SetDayparts(d) => {
            let cells: String = d
                .cells
                .iter()
                .flatten()
                .map(|n| (b'0' + n) as char)
                .collect();
            let regions: String = d
                .regions
                .iter()
                .flatten()
                .map(|c| region_char(*c))
                .collect();
            let a = d.across;
            let across: String = [
                a.daypart_rotation,
                a.hour_rotation,
                a.play_window,
                a.separation,
            ]
            .iter()
            .map(|b| if *b { '1' } else { '0' })
            .collect();
            tx.execute(
                "INSERT OR REPLACE INTO station_dayparts (id, cells, regions, region_across)
                 VALUES (1, ?1, ?2, ?3)",
                params![cells, regions, across],
            )?;
        }
        Change::SetRuleSettings { policy, rules } => {
            tx.execute(
                "INSERT OR REPLACE INTO rule_settings (policy, body) VALUES (?1, ?2)",
                params![policy, crate::rules_text::encode(rules)],
            )?;
        }
        Change::SetPriority { policy, cat, list } => {
            let c = cat.to_string();
            tx.execute(
                "DELETE FROM priority WHERE policy = ?1 AND category = ?2",
                params![policy, c],
            )?;
            for (unbreakable, rules) in [(true, &list.unbreakable), (false, &list.breakable)] {
                for (i, r) in rules.iter().enumerate() {
                    tx.execute(
                        "INSERT INTO priority (policy, category, unbreakable, ord, rule)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![policy, c, unbreakable, i as u32, r.to_string()],
                    )?;
                }
            }
        }
        Change::PutAudit { slot, audit } => {
            tx.execute(
                "INSERT OR REPLACE INTO audit (date, hour, position, record) VALUES (?1, ?2, ?3, ?4)",
                params![slot.0.date.to_string(), slot.0.hour, slot.1, audit.encode()],
            )?;
        }
        Change::RemoveAudit(slot) => {
            tx.execute(
                "DELETE FROM audit WHERE date = ?1 AND hour = ?2 AND position = ?3",
                params![slot.0.date.to_string(), slot.0.hour, slot.1],
            )?;
        }
        Change::DeleteSong(id) => {
            tx.execute("DELETE FROM song WHERE id = ?1", params![id.as_str()])?;
            tx.execute(
                "DELETE FROM packet_plays WHERE song = ?1",
                params![id.as_str()],
            )?;
        }
        Change::RemoveCategory(c) => {
            let c = c.to_string();
            tx.execute("DELETE FROM category WHERE code = ?1", params![c])?;
            for table in ["depth", "priority", "proportion", "dayparted"] {
                tx.execute(
                    &format!("DELETE FROM {table} WHERE category = ?1"),
                    params![c],
                )?;
            }
        }
        Change::RemoveClock(c) => {
            tx.execute("DELETE FROM clock WHERE code = ?1", params![c.as_str()])?;
        }
        Change::RemoveBreaknote(n) => {
            tx.execute("DELETE FROM breaknote WHERE id = ?1", params![n])?;
        }
        Change::RemoveDaypartGrid(g) => {
            tx.execute("DELETE FROM daypart_grid WHERE id = ?1", params![g])?;
        }
        Change::PutRun(r) => {
            tx.execute(
                "INSERT INTO run (range_from, range_to, kick, shuffle, seed, scheduled, unscheduled, started, ended)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    r.from.to_string(),
                    r.to.to_string(),
                    r.kick,
                    r.shuffle,
                    r.seed.to_string(),
                    r.scheduled,
                    r.unscheduled,
                    r.started,
                    r.ended
                ],
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A version 4 station file opens as version 5 with its depth, rule settings and priority
    /// lists in policy 1 (SPEC section 14, M2a exit).
    #[test]
    fn version_4_migrates_to_the_current_version() {
        let path = std::env::temp_dir().join(format!("juggler-v4-{}.juggler", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let conn = Connection::open(&path).unwrap();
            for (v, sql) in [(1, V1), (2, V2), (3, V3), (4, V4)] {
                conn.execute_batch(&format!(
                    "BEGIN; {sql} PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = {v}; COMMIT;"
                ))
                .unwrap();
            }
            conn.execute_batch(
                "INSERT INTO category VALUES ('A', 'Power', 1, 1);
                 INSERT INTO depth VALUES ('A', 1, 'percent', 25);
                 INSERT INTO rule_settings VALUES (1, '[rules]
min_separation = { A = \"0:01:00\" }');
                 INSERT INTO priority VALUES ('A', 1, 0, 'min_separation');
                 INSERT INTO snapshot VALUES ('2026-10-04', 'A', 1, '');
                 INSERT INTO clock VALUES ('AA', 'Main', 'A1,#1');
                 INSERT INTO assignment VALUES (0, 5, 'AA');
                 INSERT INTO station_dayparts VALUES (1, '111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111');",
            )
            .unwrap();
        }
        let (st, w) = crate::open(&path, |_| {}).unwrap();
        w.close().unwrap();
        let conn = Connection::open(&path).unwrap();
        let v: i32 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, crate::SCHEMA_VERSION);
        let a = CatCode::new('A').unwrap();
        let p1 = st.policy.set(1);
        assert_eq!(p1.depth[&LevelKey::new(a, 1)], Depth::Percent(25));
        assert_eq!(p1.rules.min_separation[&LevelKey::new(a, 1)], 3600);
        assert_eq!(p1.priorities[&a].unbreakable.len(), 1);
        for n in 2..=9 {
            assert_eq!(*st.policy.set(n), Default::default());
        }
        assert_eq!(st.policy.grid, Default::default());
        // Version 7: the old assignment is grid 1; clocks get one rule set per position.
        let aa = ClockCode::parse("AA").unwrap();
        assert_eq!(st.assignment.get(Weekday::from_index(0), 5), Some(aa));
        assert_eq!(st.clocks[&aa].rules.len(), 2);
        // Version 15: the standard report formats.
        assert_eq!(st.report_formats.len(), 16);
        assert_eq!(st.report_formats[&1].name, "Directory by Category");
        // Version 12: clocks start with no floating rules.
        assert!(st.clocks[&aa].floating.is_default());
        assert_eq!(
            st.clock_at(DateHour::new(Date::from_ymd(2026, 10, 5).unwrap(), 5)),
            Some(aa)
        );
        // Version 6: no regions until set, which is every hour in every region.
        assert_eq!(st.dayparts.cells[0][0], 1);
        assert!(
            st.dayparts
                .regions
                .iter()
                .flatten()
                .all(|c| *c == juggler_core::daypart::REGION_ALL)
        );
        let _ = std::fs::remove_file(&path);
    }
}
