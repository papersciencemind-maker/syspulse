//! systemd service listing, control (pkexec for system units), and journalctl logs.

use std::process::Command;

use crate::models::ServiceInfo;

pub fn list_services(scope: &str) -> Result<Vec<ServiceInfo>, String> {
    let mut cmd = Command::new("systemctl");
    if scope == "user" {
        cmd.arg("--user");
    }
    cmd.args(["list-units", "--type=service", "--all", "--no-pager", "--no-legend", "--plain"]);
    let out = cmd.output().map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() && stdout.trim().is_empty() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let mut list = Vec::new();
    for line in stdout.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        let mut parts = t.splitn(5, |c: char| c.is_whitespace());
        let (Some(unit), Some(load), Some(active), Some(sub)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let description = parts.next().unwrap_or("").trim().to_string();
        list.push(ServiceInfo {
            unit: unit.to_string(),
            load: load.to_string(),
            active: active.to_string(),
            sub: sub.to_string(),
            description,
            scope: scope.to_string(),
        });
    }
    Ok(list)
}

pub fn control_service(unit: &str, action: &str, scope: &str) -> Result<(), String> {
    if !["start", "stop", "restart"].contains(&action) {
        return Err(format!("Unsupported action: {action}"));
    }
    let out = if scope == "user" {
        Command::new("systemctl")
            .args(["--user", action, unit])
            .output()
            .map_err(|e| e.to_string())?
    } else {
        Command::new("pkexec")
            .args(["systemctl", action, unit])
            .output()
            .map_err(|e| e.to_string())?
    };
    if out.status.success() {
        Ok(())
    } else {
        let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if msg.is_empty() {
            format!("{action} failed.")
        } else {
            msg
        })
    }
}

pub fn service_logs(unit: &str, scope: &str, lines: usize) -> String {
    let mut cmd = Command::new("journalctl");
    if scope == "user" {
        cmd.arg("--user");
    }
    cmd.args(["-u", unit, "-n", &lines.to_string(), "--no-pager"]);
    match cmd.output() {
        Ok(out) => {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                s
            } else {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                if err.is_empty() {
                    "(no log entries)".into()
                } else {
                    err
                }
            }
        }
        Err(e) => e.to_string(),
    }
}
