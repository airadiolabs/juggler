//! Importing song lists in other layouts (SPEC section 28, Q-131): each file column is mapped to
//! a song field or ignored, defaults fill what no column gives, and the rows become an ordinary
//! song import.

use std::collections::{BTreeMap, BTreeSet};

use juggler_core::{CatCode, Date, Runtime, SongId, StationState};

use crate::import::{SONG_COLUMNS, SONG_REQUIRED, SongImport, song_values, songs_csv};

/// Where a mapping is kept: one setting per file header (its lower-case column names).
pub const SETTING_PREFIX: &str = "import_map:";

/// Column names that mean a song field (Q-131).
const ALIASES: &[(&str, &str)] = &[
    ("artist", "artist1"),
    ("artist 1", "artist1"),
    ("artist 2", "artist2"),
    ("song", "title"),
    ("year", "era"),
    ("length", "runtime"),
    ("duration", "runtime"),
    ("time", "runtime"),
    ("composer", "composers"),
    ("publisher", "publishers"),
    ("arranger", "arrangers"),
    ("license", "licence"),
    ("record #", "record"),
    ("record number", "record"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mapping {
    /// For each file column, the song field it fills, or none to ignore it.
    pub columns: Vec<Option<String>>,
    /// For new songs.
    pub category: Option<CatCode>,
    pub level: u8,
    pub runtime: Option<Runtime>,
    /// New songs without an ID are numbered from here.
    pub first_id: Option<u32>,
    /// Split `F/`, `feat.`, `ft.` into artist 2.
    pub featured: bool,
}

/// The file's column names, as written.
pub fn header(text: &str) -> Result<Vec<String>, String> {
    let mut rdr = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .flexible(true)
        .from_reader(text.as_bytes());
    Ok(rdr
        .headers()
        .map_err(|e| format!("header: {e}"))?
        .iter()
        .map(str::to_string)
        .collect())
}

/// The first row's values, for showing beside each column.
pub fn first_row(text: &str) -> Vec<String> {
    let mut rdr = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .flexible(true)
        .from_reader(text.as_bytes());
    rdr.records()
        .next()
        .and_then(Result::ok)
        .map(|r| r.iter().map(str::to_string).collect())
        .unwrap_or_default()
}

/// A plain song file: every column a song column, the required ones present.
pub fn is_plain(header: &[String]) -> bool {
    let lower: Vec<String> = header.iter().map(|h| h.to_ascii_lowercase()).collect();
    lower.iter().all(|h| SONG_COLUMNS.contains(&h.as_str()))
        && SONG_REQUIRED.iter().all(|r| lower.iter().any(|h| h == r))
}

/// The field a column name means: a song column or an alias.
pub fn guess(name: &str) -> Option<String> {
    let l = name.trim().to_ascii_lowercase();
    if SONG_COLUMNS.contains(&l.as_str()) {
        return Some(l);
    }
    ALIASES
        .iter()
        .find(|(a, _)| *a == l)
        .map(|(_, f)| f.to_string())
}

fn setting_key(header: &[String]) -> String {
    let l: Vec<String> = header.iter().map(|h| h.to_ascii_lowercase()).collect();
    format!("{SETTING_PREFIX}{}", l.join(","))
}

impl Mapping {
    /// The mapping kept for this header, else one guessed from the column names.
    pub fn for_header(st: &StationState, header: &[String]) -> Mapping {
        if let Some(m) = st
            .settings
            .get(&setting_key(header))
            .and_then(|v| Mapping::parse(v).ok())
            .filter(|m| m.columns.len() == header.len())
        {
            return m;
        }
        Mapping {
            columns: header.iter().map(|h| guess(h)).collect(),
            category: None,
            level: 1,
            runtime: None,
            first_id: None,
            featured: false,
        }
    }

    /// The setting that keeps this mapping for the header.
    pub fn setting(&self, header: &[String]) -> (String, String) {
        (setting_key(header), self.encode())
    }

    /// `fields=artist1,title,,era;category=B;level=1;runtime=3:30;first_id=1001;featured=1`.
    pub fn encode(&self) -> String {
        let f: Vec<&str> = self
            .columns
            .iter()
            .map(|c| c.as_deref().unwrap_or(""))
            .collect();
        format!(
            "fields={};category={};level={};runtime={};first_id={};featured={}",
            f.join(","),
            self.category.map(|c| c.to_string()).unwrap_or_default(),
            self.level,
            self.runtime.map(|r| r.to_string()).unwrap_or_default(),
            self.first_id.map(|n| n.to_string()).unwrap_or_default(),
            u8::from(self.featured)
        )
    }

    pub fn parse(s: &str) -> Result<Mapping, String> {
        let mut m = Mapping {
            columns: Vec::new(),
            category: None,
            level: 1,
            runtime: None,
            first_id: None,
            featured: false,
        };
        for part in s.split(';') {
            let (k, v) = part.split_once('=').ok_or("bad import mapping")?;
            match k {
                "fields" => {
                    m.columns = v
                        .split(',')
                        .map(|f| (!f.is_empty()).then(|| f.to_string()))
                        .collect()
                }
                "category" if !v.is_empty() => m.category = Some(CatCode::parse(v)?),
                "level" => m.level = v.parse().map_err(|_| "bad level")?,
                "runtime" if !v.is_empty() => {
                    m.runtime = Some(Runtime::parse(v).ok_or("bad runtime")?)
                }
                "first_id" if !v.is_empty() => {
                    m.first_id = Some(v.parse().map_err(|_| "bad first id")?)
                }
                "featured" => m.featured = v == "1",
                _ => {}
            }
        }
        Ok(m)
    }

    /// What is wrong with the mapping before any row is read.
    pub fn check(&self, st: &StationState) -> Result<(), String> {
        let mut used = BTreeSet::new();
        for f in self.columns.iter().flatten() {
            if !SONG_COLUMNS.contains(&f.as_str()) {
                return Err(format!("`{f}` is not a song field"));
            }
            if !used.insert(f.as_str()) {
                return Err(format!("Two columns are used as {f}"));
            }
        }
        for f in ["title", "artist1"] {
            if !used.contains(f) {
                return Err(format!("A column must be used as {f}"));
            }
        }
        if !used.contains("id") && self.first_id.is_none() {
            return Err("Without an id column, give a first ID".into());
        }
        if !used.contains("category") {
            match self.category {
                None => return Err("Without a category column, give a category".into()),
                Some(c) if !st.policy.categories.contains_key(&c) => {
                    return Err(format!("No category {c}"));
                }
                _ => {}
            }
        }
        if !(1..=juggler_core::ids::LEVELS).contains(&self.level) {
            return Err("Level is 1–3".into());
        }
        Ok(())
    }
}

/// `TITLE F/ARTIST` → (`TITLE`, `ARTIST`); also `feat.`, `ft.` and `(feat. …)`.
pub fn split_featured(s: &str) -> (String, Option<String>) {
    let lower = s.to_lowercase();
    for mark in [
        " f/",
        " feat. ",
        " ft. ",
        " featuring ",
        " (feat. ",
        " (ft. ",
    ] {
        if let Some(i) = lower.find(mark) {
            let rest = s[i + mark.len()..].trim();
            let rest = if mark.starts_with(" (") {
                rest.trim_end_matches(')').trim()
            } else {
                rest
            };
            if !rest.is_empty() {
                return (s[..i].trim().to_string(), Some(rest.to_string()));
            }
        }
    }
    (s.to_string(), None)
}

fn key(title: &str, artist: &str) -> (String, String) {
    (title.trim().to_lowercase(), artist.trim().to_lowercase())
}

/// Import songs from a file in its own layout (SPEC section 28).
pub fn songs_mapped(
    st: &StationState,
    text: &str,
    m: &Mapping,
    today: Date,
) -> Result<SongImport, String> {
    m.check(st)?;
    let mut rdr = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .flexible(true)
        .from_reader(text.as_bytes());
    let width = rdr.headers().map_err(|e| format!("header: {e}"))?.len();
    if width != m.columns.len() {
        return Err(format!(
            "the file has {width} columns, the mapping {}",
            m.columns.len()
        ));
    }
    let mut known: BTreeMap<(String, String), SongId> = st
        .library
        .values()
        .map(|s| (key(&s.title, &s.artist1), s.id))
        .collect();
    let mut taken: BTreeSet<SongId> = st.library.keys().copied().collect();
    let mut next = m.first_id.unwrap_or(1);
    // The fields every converted row carries: the mapped ones, the ID and the defaults.
    let mut fields: Vec<&str> = m.columns.iter().flatten().map(String::as_str).collect();
    for f in [
        "id", "title", "artist1", "artist2", "category", "level", "runtime",
    ] {
        if !fields.contains(&f) {
            fields.push(f);
        }
    }
    let mut out = csv::Writer::from_writer(Vec::new());
    out.write_record(&fields).map_err(|e| e.to_string())?;
    let mut lines = Vec::new();
    let mut early = Vec::new();
    for rec in rdr.records() {
        let rec = match rec {
            Ok(r) => r,
            Err(e) => {
                let line = e.position().map(|p| p.line()).unwrap_or(0);
                early.push((line, format!("unreadable row: {e}")));
                continue;
            }
        };
        let line = rec.position().map(|p| p.line()).unwrap_or(0);
        let mut row: BTreeMap<&str, String> = BTreeMap::new();
        for (f, v) in m.columns.iter().zip(rec.iter()) {
            if let Some(f) = f {
                row.insert(f.as_str(), v.to_string());
            }
        }
        if m.featured {
            for f in ["artist1", "title"] {
                let (main, feat) = split_featured(row.get(f).map(String::as_str).unwrap_or(""));
                if let Some(feat) = feat {
                    row.insert(f, main);
                    row.entry("artist2")
                        .and_modify(|a| {
                            if a.is_empty() {
                                *a = feat.clone()
                            }
                        })
                        .or_insert(feat);
                }
            }
        }
        let k = key(
            row.get("title").map(String::as_str).unwrap_or(""),
            row.get("artist1").map(String::as_str).unwrap_or(""),
        );
        let id = match row.get("id").filter(|v| !v.is_empty()) {
            Some(v) => SongId::new(v).ok(),
            None => known.get(&k).copied(),
        };
        let id = match id {
            Some(id) => id,
            None => loop {
                let id = SongId::new(&next.to_string()).map_err(|e| e.to_string())?;
                next += 1;
                if !taken.contains(&id) {
                    break id;
                }
            },
        };
        taken.insert(id);
        known.insert(k, id);
        row.insert("id", id.to_string());
        // A song already here keeps its own values where the file gives none; a new one takes
        // the defaults.
        let base = st.library.get(&id).map(song_values);
        let default = |f: &str| -> String {
            match f {
                "category" => m.category.map(|c| c.to_string()).unwrap_or_default(),
                "level" => m.level.to_string(),
                "runtime" => m.runtime.map(|r| r.to_string()).unwrap_or_default(),
                _ => String::new(),
            }
        };
        let cells: Vec<String> = fields
            .iter()
            .map(|f| match row.get(f) {
                Some(v) => v.clone(),
                None => match &base {
                    Some(b) => b.get(f).cloned().unwrap_or_default(),
                    None => default(f),
                },
            })
            .collect();
        out.write_record(&cells).map_err(|e| e.to_string())?;
        lines.push(line);
    }
    let canon = String::from_utf8(out.into_inner().map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let mut r = songs_csv(st, &canon, today)?;
    // Report rejects by the line of the original file.
    for (line, _) in &mut r.rejects {
        if let Some(l) = (*line as usize).checked_sub(2).and_then(|i| lines.get(i)) {
            *line = *l;
        }
    }
    r.rejects.splice(0..0, early);
    Ok(r)
}
