//! Process actions (kill, pause/resume, renice) with PolicyKit (`pkexec`) fallback.

use std::collections::{HashMap, HashSet};
use std::process::Command;

/// Collect `root_pid` and all descendant PIDs (bottom-up order for clean termination).
pub fn collect_process_tree(root_pid: i32, pairs: &[(i32, i32)]) -> Vec<i32> {
    let mut children: HashMap<i32, Vec<i32>> = HashMap::new();
    for &(pid, ppid) in pairs {
        if ppid != pid {
            children.entry(ppid).or_default().push(pid);
        }
    }
    let mut out = Vec::new();
    let mut visited = HashSet::new();
    let mut stack = vec![(root_pid, false)];
    while let Some((pid, post)) = stack.pop() {
        if post {
            out.push(pid);
            continue;
        }
        if !visited.insert(pid) {
            continue;
        }
        stack.push((pid, true));
        if let Some(ch) = children.get(&pid) {
            for &c in ch {
                stack.push((c, false));
            }
        }
    }
    out
}

/// Start time (clock ticks since boot) of a process, from `/proc/<pid>/stat` field 22.
/// Used to make sure a PID still names the same process after a slow authorization prompt.
pub fn proc_start_time(pid: i32) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    parse_start_time(&stat)
}

pub fn parse_start_time(stat: &str) -> Option<u64> {
    // The command name sits in parentheses and may itself contain spaces or ')'.
    let rest = &stat[stat.rfind(')')? + 1..];
    rest.split_whitespace().nth(19)?.parse().ok()
}

/// Only real, single, foreign processes may be signalled: PID 0 and negatives address whole
/// process groups (or everything for -1), PID 1 is init, and our own PID is never a target.
pub fn check_pid(pid: i32) -> Result<(), String> {
    if pid <= 1 || pid == std::process::id() as i32 {
        Err(format!("Refusing to act on PID {pid}."))
    } else {
        Ok(())
    }
}

/// Run `cmd` (which may use `$pid`) through pkexec, but only if the process still has the start
/// time seen now. The check happens inside the privileged shell, after authorization, so a PID
/// reused while the password dialog was open is left alone.
fn pkexec_guarded(targets: &[(i32, String)], cmd: &str) -> Result<(), String> {
    let script = format!(
        "for a in \"$@\"; do pid=${{a%%:*}}; st=${{a#*:}}; \
         cur=$(sed 's/^.*) //' /proc/$pid/stat 2>/dev/null | cut -d' ' -f20); \
         if [ \"$cur\" = \"$st\" ]; then {cmd}; fi; done"
    );
    let mut c = Command::new("pkexec");
    c.args(["sh", "-c", &script, "sh"]);
    for (pid, st) in targets {
        c.arg(format!("{pid}:{st}"));
    }
    let out = c.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if msg.is_empty() {
            "Authorization cancelled or failed.".into()
        } else {
            msg
        })
    }
}

pub fn send_signal(pids: &[i32], force: bool) -> Result<(), String> {
    if pids.is_empty() {
        return Err("No process selected.".into());
    }
    for &pid in pids {
        check_pid(pid)?;
    }
    let sig = if force { libc::SIGKILL } else { libc::SIGTERM };
    let mut denied = Vec::new();
    for &pid in pids {
        // Take the start time before signalling so it describes the process we meant.
        let stamp = proc_start_time(pid);
        let rc = unsafe { libc::kill(pid, sig) };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            match err.raw_os_error() {
                Some(libc::ESRCH) => {}
                Some(libc::EPERM) => {
                    if let Some(t) = stamp {
                        denied.push((pid, t.to_string()));
                    }
                }
                _ => return Err(format!("PID {pid}: {err}")),
            }
        }
    }
    if !denied.is_empty() {
        pkexec_guarded(&denied, &format!("kill -{sig} \"$pid\""))?;
    }
    Ok(())
}

pub fn pause_resume(pid: i32, pause: bool) -> Result<(), String> {
    check_pid(pid)?;
    let sig = if pause { libc::SIGSTOP } else { libc::SIGCONT };
    let stamp = proc_start_time(pid);
    let rc = unsafe { libc::kill(pid, sig) };
    if rc == 0 {
        return Ok(());
    }
    let err = std::io::Error::last_os_error();
    if err.raw_os_error() == Some(libc::EPERM) {
        let Some(t) = stamp else {
            return Err("The process has already exited.".into());
        };
        return pkexec_guarded(&[(pid, t.to_string())], &format!("kill -{sig} \"$pid\""));
    }
    Err(err.to_string())
}

pub fn set_nice(pid: i32, nice_val: i32) -> Result<(), String> {
    check_pid(pid)?;
    let clamped = nice_val.clamp(-20, 19);
    let stamp = proc_start_time(pid);
    let rc = unsafe { libc::setpriority(libc::PRIO_PROCESS, pid as u32, clamped) };
    if rc == 0 {
        return Ok(());
    }
    let err = std::io::Error::last_os_error();
    if err.raw_os_error() == Some(libc::EPERM) {
        let Some(t) = stamp else {
            return Err("The process has already exited.".into());
        };
        return pkexec_guarded(
            &[(pid, t.to_string())],
            &format!("renice -n {clamped} -p \"$pid\""),
        );
    }
    Err(err.to_string())
}
