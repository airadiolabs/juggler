//! `juggler install-desktop`: the desktop entry and icon, so the dock, the app grid and Alt-Tab show
//! JUGGLER with its own icon. The window's Wayland app ID names the entry.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const APP_ID: &str = "com.airadiolabs.juggler";
const ENTRY: &str = include_str!("../../../packaging/desktop/com.airadiolabs.juggler.desktop");
const ICON: &str = include_str!("../../../packaging/desktop/com.airadiolabs.juggler.svg");

/// Write the entry and icon under `$XDG_DATA_HOME`, with `Exec` naming this binary.
pub fn install() -> Result<ExitCode, String> {
    if !cfg!(target_os = "linux") {
        return Err(
            "install-desktop is for Linux desktops; on this system open JUGGLER directly".into(),
        );
    }
    let exe = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .map_err(|e| format!("cannot find this program's path: {e}"))?;
    let share = crate::data_home();
    let entry_path = share.join(format!("applications/{APP_ID}.desktop"));
    let icon_path = share.join(format!("icons/hicolor/scalable/apps/{APP_ID}.svg"));
    write(&entry_path, &entry(&exe))?;
    write(&icon_path, ICON)?;
    println!("installed {}", entry_path.display());
    println!("installed {}", icon_path.display());
    println!("JUGGLER is in the app grid; it can be pinned to the dock from there");
    Ok(ExitCode::SUCCESS)
}

/// The packaged entry with `Exec` set to `exe`, quoted as the desktop entry format asks.
fn entry(exe: &Path) -> String {
    let path = exe.display().to_string();
    let exec = if path
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c))
    {
        path
    } else {
        let mut q = String::from("\"");
        for c in path.chars() {
            if "\"`$\\".contains(c) {
                q.push('\\');
            }
            q.push(c);
        }
        q.push('"');
        // A string value escapes its own backslashes once more.
        q.replace('\\', "\\\\")
    };
    ENTRY
        .lines()
        .map(|l| {
            if l.starts_with("Exec=") {
                format!("Exec={exec}\n")
            } else {
                format!("{l}\n")
            }
        })
        .collect()
}

fn write(to: &Path, text: &str) -> Result<(), String> {
    let err = |e: std::io::Error| format!("{}: {e}", to.display());
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(err)?;
    }
    let tmp: PathBuf = to.with_extension("partial");
    let mut f = std::fs::File::create(&tmp).map_err(err)?;
    f.write_all(text.as_bytes()).map_err(err)?;
    f.sync_all().map_err(err)?;
    std::fs::rename(&tmp, to).map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_with_spaces_is_quoted() {
        let e = entry(Path::new("/home/a b/bin/juggler"));
        assert!(e.contains("Exec=\"/home/a b/bin/juggler\"\n"), "{e}");
        let e = entry(Path::new("/opt/$x/juggler"));
        assert!(e.contains("Exec=\"/opt/\\\\$x/juggler\"\n"), "{e}");
    }
}
