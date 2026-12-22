//! `syspulse --install-shortcut` / `--remove-shortcut`: bind Ctrl+Shift+Esc on Cinnamon.
//! Only the current user's settings are touched, and only when the user asks.

use std::process::Command;

const ID: &str = "syspulse";
const LIST_SCHEMA: &str = "org.cinnamon.desktop.keybindings";
const ITEM_SCHEMA: &str = "org.cinnamon.desktop.keybindings.custom-keybinding";
const ITEM_PATH: &str = "/org/cinnamon/desktop/keybindings/custom-keybindings/syspulse/";

/// Pull the quoted names out of a GVariant string list such as `['custom0', 'syspulse']`.
pub fn parse_list(s: &str) -> Vec<String> {
    s.split('\'')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

pub fn format_list(items: &[String]) -> String {
    let inner: Vec<String> = items.iter().map(|i| format!("'{i}'")).collect();
    format!("[{}]", inner.join(", "))
}

pub fn with_entry(items: &[String]) -> Vec<String> {
    let mut v: Vec<String> = items.to_vec();
    if !v.iter().any(|i| i == ID) {
        v.push(ID.to_string());
    }
    v
}

pub fn without_entry(items: &[String]) -> Vec<String> {
    items.iter().filter(|i| *i != ID).cloned().collect()
}

fn gsettings(args: &[&str]) -> Result<String, String> {
    let out = Command::new("gsettings")
        .args(args)
        .output()
        .map_err(|e| format!("gsettings is not available: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn install() -> Result<(), String> {
    let current = parse_list(&gsettings(&["get", LIST_SCHEMA, "custom-list"])?);
    let item = format!("{ITEM_SCHEMA}:{ITEM_PATH}");
    gsettings(&["set", &item, "name", "SysPulse"])?;
    gsettings(&["set", &item, "command", "syspulse"])?;
    gsettings(&["set", &item, "binding", "['<Primary><Shift>Escape']"])?;
    gsettings(&["set", LIST_SCHEMA, "custom-list", &format_list(&with_entry(&current))])?;
    Ok(())
}

pub fn remove() -> Result<(), String> {
    let current = parse_list(&gsettings(&["get", LIST_SCHEMA, "custom-list"])?);
    gsettings(&["set", LIST_SCHEMA, "custom-list", &format_list(&without_entry(&current))])?;
    let item = format!("{ITEM_SCHEMA}:{ITEM_PATH}");
    let _ = gsettings(&["reset-recursively", &item]);
    Ok(())
}
