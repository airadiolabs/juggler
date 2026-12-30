//! Data written before the rename (Q-163): the data folder was `splus` and station files ended in
//! `.splus`. The first start after the rename moves the folder to `juggler`, gives its station
//! files the new extension and points the station list at the new paths.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::lock_path;
use crate::stations::{Registry, registry_path};

const EARLIER_DIR: &str = "splus";
const EARLIER_EXT: &str = "splus";
const DIR: &str = "juggler";
const EXT: &str = "juggler";

/// Move `<home>/splus` to `<home>/juggler`. Returns the new folder when it moved anything; does
/// nothing when the new folder already exists or there is no earlier one. Refuses while a station
/// in the earlier folder is open, so nothing is moved from under a running JUGGLER.
pub fn adopt(home: &Path) -> Result<Option<PathBuf>, String> {
    let (old, new) = (home.join(EARLIER_DIR), home.join(DIR));
    if new.exists() || !old.is_dir() {
        return Ok(None);
    }
    let fail =
        |e: &dyn std::fmt::Display| format!("moving {} to {}: {e}", old.display(), new.display());
    let mut list = Registry::load(&registry_path(&old))?;
    let mut stations: Vec<PathBuf> = list
        .entries
        .iter()
        .map(|e| e.path.clone())
        .filter(|p| p.starts_with(&old))
        .collect();
    stations.push(old.join(format!("station.{EARLIER_EXT}")));
    stations.retain(|p| p.is_file() && p.extension().is_some_and(|e| e == EARLIER_EXT));
    stations.sort();
    stations.dedup();

    // Hold every lock while each station's journal is folded into its file, so the move carries
    // whole files only (rule 10) and no JUGGLER opens one meanwhile.
    let mut locks = Vec::new();
    for s in &stations {
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock_path(s))
            .map_err(|e| fail(&e))?;
        match lock.try_lock() {
            Ok(()) => locks.push(lock),
            Err(TryLockError::WouldBlock) => {
                return Err(format!(
                    "{} is open in another JUGGLER; close it, then start JUGGLER again",
                    s.display()
                ));
            }
            Err(TryLockError::Error(e)) => return Err(fail(&e)),
        }
        let conn = Connection::open(s).map_err(|e| fail(&e))?;
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .map_err(|e| fail(&e))?;
        conn.close().map_err(|(_, e)| fail(&e))?;
    }
    std::fs::rename(&old, &new).map_err(|e| fail(&e))?;
    drop(locks);

    let moved = |p: &Path| new.join(p.strip_prefix(&old).unwrap_or(p));
    for s in &stations {
        let (from, to) = (moved(s), moved(s).with_extension(EXT));
        // Side files first: the station file is the last to move, so a stop part-way leaves it
        // where the list still finds it.
        for side in ["-wal", "-shm", "-lock", "-share"] {
            let mut a = from.clone().into_os_string();
            a.push(side);
            let mut b = to.clone().into_os_string();
            b.push(side);
            if Path::new(&a).exists() {
                std::fs::rename(&a, &b).map_err(|e| fail(&e))?;
            }
        }
        std::fs::rename(&from, &to).map_err(|e| fail(&e))?;
    }
    for e in &mut list.entries {
        if e.path.starts_with(&old) {
            let p = moved(&e.path);
            e.path = if stations.iter().any(|s| moved(s) == p) {
                p.with_extension(EXT)
            } else {
                p
            };
        }
    }
    if registry_path(&new).exists() {
        list.save(&registry_path(&new))?;
    }
    Ok(Some(new))
}
