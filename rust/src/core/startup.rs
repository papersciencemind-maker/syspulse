//! XDG Autostart (.desktop) reader and safe user-override toggle.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::models::StartupEntry;

pub fn user_autostart_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home).join(".config/autostart")
}

/// Whether an entry with these OnlyShowIn / NotShowIn lists starts on `desktop`
/// (XDG_CURRENT_DESKTOP, colon separated). An unknown desktop hides nothing.
pub fn shown_in(only: &str, not: &str, desktop: &str) -> bool {
    let plain = |s: &str| s.trim().trim_start_matches("X-").to_lowercase();
    let here: Vec<String> = desktop.split(':').map(plain).filter(|s| !s.is_empty()).collect();
    if here.is_empty() {
        return true;
    }
    let lists = |list: &str| list.split(';').map(plain).any(|d| here.contains(&d));
    (only.trim().is_empty() || lists(only)) && !lists(not)
}

/// Parts of the desktop session that are easy to switch off by mistake and hard to miss afterwards.
pub fn is_session_part(id: &str, command: &str) -> bool {
    let program = command.split_whitespace().next().unwrap_or("");
    let program = program.rsplit('/').next().unwrap_or("");
    program.starts_with("csd-")
        || ["cinnamon", "polkit", "at-spi", "gnome-keyring"]
            .iter()
            .any(|k| id.to_lowercase().contains(k))
}

pub fn parse_autostart_file(path: &Path, scope: &str) -> Option<StartupEntry> {
    let text = fs::read_to_string(path).ok()?;
    let mut in_main = false;
    let mut hidden = false;
    let mut gnome_enabled = true;
    let mut name = String::new();
    let mut command = String::new();
    let mut comment = String::new();
    let mut found_section = false;
    let mut only_show_in = String::new();
    let mut not_show_in = String::new();

    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_main = t == "[Desktop Entry]";
            if in_main {
                found_section = true;
            }
            continue;
        }
        if !in_main {
            continue;
        }
        let Some((k, v)) = t.split_once('=') else { continue };
        match k.trim() {
            "OnlyShowIn" => only_show_in = v.trim().to_string(),
            "NotShowIn" => not_show_in = v.trim().to_string(),
            "Hidden" => hidden = v.trim().eq_ignore_ascii_case("true"),
            "X-GNOME-Autostart-enabled" => gnome_enabled = !v.trim().eq_ignore_ascii_case("false"),
            "Name" if name.is_empty() => name = v.trim().to_string(),
            "Exec" if command.is_empty() => command = v.trim().to_string(),
            "Comment" if comment.is_empty() => comment = v.trim().to_string(),
            _ => {}
        }
    }
    if !found_section {
        return None;
    }
    if name.is_empty() {
        name = path.file_stem()?.to_string_lossy().to_string();
    }
    Some(StartupEntry {
        id: path.file_name()?.to_string_lossy().to_string(),
        name,
        command,
        comment,
        enabled: !hidden && gnome_enabled,
        scope: scope.to_string(),
        path: path.to_string_lossy().to_string(),
        runs_here: shown_in(
            &only_show_in,
            &not_show_in,
            &std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
        ),
    })
}

pub fn list_startup_entries() -> Vec<StartupEntry> {
    let mut by_id = BTreeMap::new();
    let sys_dir = Path::new("/etc/xdg/autostart");
    if let Ok(entries) = fs::read_dir(sys_dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("desktop") {
                if let Some(item) = parse_autostart_file(&p, "system") {
                    by_id.insert(item.id.clone(), item);
                }
            }
        }
    }
    let usr_dir = user_autostart_dir();
    if let Ok(entries) = fs::read_dir(&usr_dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("desktop") {
                if let Some(item) = parse_autostart_file(&p, "user") {
                    by_id.insert(item.id.clone(), item);
                }
            }
        }
    }
    let mut out: Vec<StartupEntry> = by_id.into_values().collect();
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

pub fn set_startup_enabled(entry: &StartupEntry, enabled: bool) -> Result<(), String> {
    let usr_dir = user_autostart_dir();
    fs::create_dir_all(&usr_dir).map_err(|e| e.to_string())?;
    let dst = usr_dir.join(&entry.id);
    let src = if dst.is_file() {
        dst.clone()
    } else {
        PathBuf::from(&entry.path)
    };
    let original = fs::read_to_string(&src).unwrap_or_else(|_| "[Desktop Entry]\n".to_string());
    let mut lines: Vec<String> = Vec::new();
    let mut in_main = false;
    let mut has_hidden = false;
    let mut has_gnome = false;

    for line in original.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            if in_main {
                if !has_hidden {
                    lines.push(format!("Hidden={}", if enabled { "false" } else { "true" }));
                    has_hidden = true;
                }
                if !has_gnome {
                    lines.push(format!("X-GNOME-Autostart-enabled={enabled}"));
                    has_gnome = true;
                }
            }
            in_main = t == "[Desktop Entry]";
            lines.push(line.to_string());
            continue;
        }
        if in_main {
            if t.starts_with("Hidden=") {
                lines.push(format!("Hidden={}", if enabled { "false" } else { "true" }));
                has_hidden = true;
                continue;
            }
            if t.starts_with("X-GNOME-Autostart-enabled=") {
                lines.push(format!("X-GNOME-Autostart-enabled={enabled}"));
                has_gnome = true;
                continue;
            }
        }
        lines.push(line.to_string());
    }
    if !has_hidden {
        lines.push(format!("Hidden={}", if enabled { "false" } else { "true" }));
    }
    if !has_gnome {
        lines.push(format!("X-GNOME-Autostart-enabled={enabled}"));
    }
    fs::write(&dst, format!("{}\n", lines.join("\n"))).map_err(|e| e.to_string())
}
