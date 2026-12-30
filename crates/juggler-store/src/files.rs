//! Station files as files (SPEC section 24): reading what one is without opening it for work,
//! copying, archiving, deleting, and the backup files the writer makes.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::{APPLICATION_ID, EARLIER_APPLICATION_ID, SCHEMA_VERSION, lock_path, share_path};

/// What a station file says about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peek {
    pub calls: String,
    pub slogan: String,
    pub schema: i32,
}

fn read_only(path: &Path) -> Result<Connection, String> {
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("{}: {e}", path.display()))
}

/// Call letters, slogan and schema version, read without taking the station.
pub fn peek(path: &Path) -> Result<Peek, String> {
    if !path.exists() {
        return Err(format!("{} does not exist", path.display()));
    }
    let conn = read_only(path)?;
    let bad = || format!("{} is not a JUGGLER station file", path.display());
    let app: i32 = conn
        .query_row("PRAGMA application_id", [], |r| r.get(0))
        .map_err(|_| bad())?;
    if app != APPLICATION_ID && app != EARLIER_APPLICATION_ID {
        return Err(bad());
    }
    let schema: i32 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|_| bad())?;
    let (calls, slogan) = conn
        .query_row(
            "SELECT call_letters, slogan FROM station LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or_default();
    Ok(Peek {
        calls,
        slogan,
        schema,
    })
}

/// Is another program holding the station?
pub fn in_use(path: &Path) -> bool {
    let Ok(f) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(lock_path(path))
    else {
        return false;
    };
    matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock))
}

/// How to join a station another program shares, from the note beside its lock (Q-111).
pub fn shared(path: &Path) -> Option<crate::Shared> {
    if !in_use(path) {
        return None;
    }
    let text = std::fs::read_to_string(share_path(path)).ok()?;
    crate::Shared::parse(&text)
}

/// A compacted copy of a station file; safe while another program has it open.
pub fn copy(from: &Path, to: &Path) -> Result<(), String> {
    if to.exists() {
        return Err(format!("{} exists", to.display()));
    }
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let conn = read_only(from)?;
    conn.execute("VACUUM INTO ?1", [to.to_string_lossy()])
        .map_err(|e| format!("copying {}: {e}", from.display()))?;
    Ok(())
}

fn side_files(path: &Path) -> Vec<PathBuf> {
    ["-wal", "-shm", "-lock", "-share"]
        .iter()
        .map(|s| {
            let mut p = path.as_os_str().to_owned();
            p.push(s);
            PathBuf::from(p)
        })
        .collect()
}

/// Remove a station file and the files beside it, unless someone has it open.
pub fn delete(path: &Path) -> Result<(), String> {
    if in_use(path) {
        return Err("the station is open in another JUGGLER".into());
    }
    if path.exists() {
        std::fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    for p in side_files(path) {
        let _ = std::fs::remove_file(p);
    }
    Ok(())
}

pub fn compress(from: &Path, to: &Path) -> Result<(), String> {
    let mut input = std::fs::File::open(from).map_err(|e| e.to_string())?;
    let tmp = to.with_extension("partial");
    let out = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    let mut gz = flate2::write::GzEncoder::new(out, flate2::Compression::default());
    std::io::copy(&mut input, &mut gz).map_err(|e| e.to_string())?;
    let f = gz.finish().map_err(|e| e.to_string())?;
    f.sync_all().map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, to).map_err(|e| e.to_string())
}

pub fn decompress(from: &Path, to: &Path) -> Result<(), String> {
    let input = std::fs::File::open(from).map_err(|e| format!("{}: {e}", from.display()))?;
    let mut gz = flate2::read::GzDecoder::new(input);
    let tmp = to.with_extension("partial");
    let mut out = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = gz
            .read(&mut buf)
            .map_err(|e| format!("{}: {e}", from.display()))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
    }
    out.sync_all().map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, to).map_err(|e| e.to_string())
}

/// Where an archived station is kept.
pub fn archive_path(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".gz");
    PathBuf::from(p)
}

/// Compact and compress a station into one file beside it, and remove the original (Q-116).
pub fn archive(path: &Path) -> Result<PathBuf, String> {
    if in_use(path) {
        return Err("the station is open in another JUGGLER".into());
    }
    let compact = path.with_extension("compact");
    let _ = std::fs::remove_file(&compact);
    copy(path, &compact)?;
    let to = archive_path(path);
    let r = compress(&compact, &to);
    let _ = std::fs::remove_file(&compact);
    r?;
    delete(path)?;
    Ok(to)
}

/// Bring an archived station back where it was.
pub fn unarchive(path: &Path) -> Result<(), String> {
    let from = archive_path(path);
    if path.exists() {
        return Err(format!("{} exists", path.display()));
    }
    decompress(&from, path)?;
    std::fs::remove_file(&from).map_err(|e| e.to_string())
}

// ------------------------------------------------------------------ backups

/// The file extension of a backup.
pub const BACKUP_EXT: &str = "juggler-backup";
/// The backup extension before the rename (Q-163); such backups are still listed and restored.
pub const EARLIER_BACKUP_EXT: &str = "splus-backup";

/// What the writer is asked to back up to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupPlan {
    pub dir: PathBuf,
    /// Call letters, for the file name.
    pub calls: String,
    /// `YYYY-MM-DD-HHMM`, from the wall clock the program was given.
    pub stamp: String,
    /// How many of this station's backups to keep, newest first.
    pub keep: usize,
}

fn file_calls(calls: &str) -> String {
    let c: String = calls
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    if c.is_empty() { "STATION".into() } else { c }
}

/// Backups of one station in a directory, newest first.
pub fn backups(dir: &Path, calls: Option<&str>) -> Vec<PathBuf> {
    let prefix = calls.map(|c| format!("{}-", file_calls(c)));
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| {
                    p.extension()
                        .is_some_and(|e| e == BACKUP_EXT || e == EARLIER_BACKUP_EXT)
                })
                .filter(|p| {
                    prefix.as_ref().is_none_or(|pre| {
                        p.file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with(pre.as_str()))
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    // The stamp sorts by time within a station; across stations, by modification time.
    v.sort_by_key(|p| {
        std::cmp::Reverse(
            std::fs::metadata(p)
                .and_then(|m| m.modified())
                .ok()
                .map(|t| (t, p.clone())),
        )
    });
    v
}

/// Make the backup from the writer's connection, after every edit before it (rule 10).
pub(crate) fn backup(conn: &Connection, plan: &BackupPlan) -> Result<PathBuf, String> {
    std::fs::create_dir_all(&plan.dir).map_err(|e| format!("{}: {e}", plan.dir.display()))?;
    let base = format!("{}-{}", file_calls(&plan.calls), plan.stamp);
    let mut to = plan.dir.join(format!("{base}.{BACKUP_EXT}"));
    let mut n = 2;
    while to.exists() {
        to = plan.dir.join(format!("{base}-{n}.{BACKUP_EXT}"));
        n += 1;
    }
    let compact = to.with_extension("compact");
    let _ = std::fs::remove_file(&compact);
    conn.execute("VACUUM INTO ?1", [compact.to_string_lossy()])
        .map_err(|e| format!("backup: {e}"))?;
    let r = compress(&compact, &to);
    let _ = std::fs::remove_file(&compact);
    r?;
    for old in backups(&plan.dir, Some(&plan.calls))
        .into_iter()
        .skip(plan.keep.max(1))
    {
        let _ = std::fs::remove_file(old);
    }
    Ok(to)
}

/// A backup unpacked beside the station, ready for the writer to put in its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unpacked {
    pub path: PathBuf,
    pub peek: Peek,
}

/// Unpack a backup next to `station` and check it can be restored.
pub fn unpack(backup: &Path, station: &Path) -> Result<Unpacked, String> {
    let path = station.with_extension("restoring");
    let _ = std::fs::remove_file(&path);
    decompress(backup, &path)?;
    let peek = match peek(&path) {
        Ok(p) => p,
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            return Err(e);
        }
    };
    if peek.schema > SCHEMA_VERSION {
        let _ = std::fs::remove_file(&path);
        return Err(format!(
            "Incompatible data: this backup needs a newer JUGGLER (schema {}, this one {SCHEMA_VERSION})",
            peek.schema
        ));
    }
    Ok(Unpacked { path, peek })
}
