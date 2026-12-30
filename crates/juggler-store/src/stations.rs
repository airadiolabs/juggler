//! The list of station files this computer knows (SPEC section 24, Q-115), kept in
//! `stations.toml` in the order the user set.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub calls: String,
    pub slogan: String,
    /// When it was last opened, `YYYY-MM-DD HH:MM`.
    pub last_used: String,
    pub archived: bool,
}

impl Entry {
    pub fn new(path: &Path) -> Entry {
        Entry {
            path: path.to_path_buf(),
            calls: String::new(),
            slogan: String::new(),
            last_used: String::new(),
            archived: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Registry {
    pub entries: Vec<Entry>,
}

fn same(a: &Path, b: &Path) -> bool {
    a == b
        || match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
            (Ok(x), Ok(y)) => x == y,
            _ => false,
        }
}

impl Registry {
    /// Read the list; a missing file is an empty list.
    pub fn load(file: &Path) -> Result<Registry, String> {
        let text = match std::fs::read_to_string(file) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Registry::default()),
            Err(e) => return Err(format!("{}: {e}", file.display())),
        };
        let doc: toml::Table = text
            .parse()
            .map_err(|e| format!("{}: {e}", file.display()))?;
        let mut out = Registry::default();
        for t in doc
            .get("station")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
        {
            let s = |k: &str| t.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            let path = s("path");
            if path.is_empty() {
                continue;
            }
            out.entries.push(Entry {
                path: PathBuf::from(path),
                calls: s("calls"),
                slogan: s("slogan"),
                last_used: s("last_used"),
                archived: t.get("archived").and_then(|v| v.as_bool()).unwrap_or(false),
            });
        }
        Ok(out)
    }

    /// Write the list, replacing the file whole.
    pub fn save(&self, file: &Path) -> Result<(), String> {
        let mut doc = toml::Table::new();
        let list: Vec<toml::Value> = self
            .entries
            .iter()
            .map(|e| {
                let mut t = toml::Table::new();
                t.insert("path".into(), e.path.to_string_lossy().into_owned().into());
                t.insert("calls".into(), e.calls.clone().into());
                t.insert("slogan".into(), e.slogan.clone().into());
                t.insert("last_used".into(), e.last_used.clone().into());
                t.insert("archived".into(), e.archived.into());
                toml::Value::Table(t)
            })
            .collect();
        doc.insert("station".into(), toml::Value::Array(list));
        if let Some(d) = file.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let tmp = file.with_extension("tmp");
        let text = format!("# JUGGLER stations, in list order.\n{doc}");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, file).map_err(|e| e.to_string())
    }

    pub fn find(&self, path: &Path) -> Option<usize> {
        self.entries.iter().position(|e| same(&e.path, path))
    }

    /// The entry for `path`, added at the end if new.
    pub fn entry(&mut self, path: &Path) -> &mut Entry {
        let i = match self.find(path) {
            Some(i) => i,
            None => {
                self.entries.push(Entry::new(path));
                self.entries.len() - 1
            }
        };
        &mut self.entries[i]
    }

    /// Note that a station was opened now, with what it says about itself.
    pub fn used(&mut self, path: &Path, calls: &str, slogan: &str, now: &str) {
        let e = self.entry(path);
        e.calls = calls.into();
        e.slogan = slogan.into();
        e.last_used = now.into();
        e.archived = false;
    }
}

/// `$XDG_DATA_HOME/juggler/stations.toml` given the data directory.
pub fn registry_path(data: &Path) -> PathBuf {
    data.join("stations.toml")
}

/// Where a new station named `calls` goes: `<data>/stations/<CALLS>.juggler`, numbered if taken.
pub fn new_station_path(data: &Path, calls: &str) -> PathBuf {
    let base: String = calls
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let base = if base.is_empty() {
        "STATION".into()
    } else {
        base
    };
    let dir = data.join("stations");
    let mut p = dir.join(format!("{base}.juggler"));
    let mut n = 2;
    while p.exists() || crate::files::archive_path(&p).exists() {
        p = dir.join(format!("{base}-{n}.juggler"));
        n += 1;
    }
    p
}
