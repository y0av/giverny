//! What is running in a tab right now.
//!
//! A restored tab gets a fresh shell, so a full-screen app that was running
//! (btop, lazygit, k9s) is simply gone. Recording the foreground command lets
//! Giverny start it again — the same trick as `claude --resume`, and with the
//! same limits: the program restarts, its internal state does not.

use std::collections::HashMap;
use std::path::PathBuf;

/// Programs Giverny will restart on its own. Deliberately conservative:
/// monitors and browsers that are safe to re-run and pointless to restore
/// half-way. Anything else is recorded but never replayed, because
/// re-executing an arbitrary last command could redeploy, delete or push.
/// Ordered most-recognisable first: the head of the list is what the config
/// template shows as an example.
pub const DEFAULT_RESTORE_APPS: &[&str] = &[
    "btop",
    "htop",
    "k9s",
    "lazygit",
    "top",
    "atop",
    "bpytop",
    "btop4win",
    "glances",
    "gotop",
    "s-tui",
    "nvtop",
    "lazydocker",
    "gitui",
    "tig",
    "ranger",
    "yazi",
    "nnn",
    "mc",
    "ncdu",
    "dust",
    "duf",
    "iotop",
    "iftop",
    "bmon",
    "zenith",
];

/// The command running in the foreground of `shell_pid`'s tab, as an argv
/// string. `None` when the shell is just sitting at its prompt.
pub fn foreground_command(shell_pid: u32) -> Option<String> {
    foreground_commands(&[shell_pid]).remove(&shell_pid)
}

/// Read the process table once for all requested shells. Missing entries
/// mean no child command was found, just as with `foreground_command`.
#[cfg(target_os = "linux")]
pub fn foreground_commands(shell_pids: &[u32]) -> HashMap<u32, String> {
    let mut best: HashMap<u32, Option<(u64, String)>> =
        shell_pids.iter().map(|&pid| (pid, None)).collect();
    if best.is_empty() {
        return HashMap::new();
    }
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return HashMap::new();
    };
    for entry in entries.flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            continue;
        };
        let Some((parent, start)) = parent_and_start(&stat) else {
            continue;
        };
        let Some(candidate) = best.get_mut(&parent) else {
            continue;
        };
        let Ok(raw) = std::fs::read(format!("/proc/{pid}/cmdline")) else {
            continue;
        };
        let argv: Vec<String> = raw
            .split(|b| *b == 0)
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect();
        if !argv.is_empty() {
            keep_newest(candidate, start, argv.join(" "));
        }
    }
    best.into_iter()
        .filter_map(|(pid, value)| value.map(|(_, cmd)| (pid, cmd)))
        .collect()
}

#[cfg(target_os = "linux")]
fn parent_and_start(stat: &str) -> Option<(u32, u64)> {
    // comm may itself contain spaces and parentheses. After its final ')':
    // state (3), ppid (4), ... starttime (22).
    let (_, rest) = stat.rsplit_once(')')?;
    let mut fields = rest.split_whitespace();
    let parent = fields.nth(1)?.parse().ok()?;
    let start = fields.nth(17).and_then(|s| s.parse().ok()).unwrap_or(0);
    Some((parent, start))
}

fn keep_newest(best: &mut Option<(u64, String)>, start: u64, command: String) {
    if best.as_ref().is_none_or(|(previous, _)| start >= *previous) {
        *best = Some((start, command));
    }
}

#[cfg(not(target_os = "linux"))]
pub fn foreground_commands(shell_pids: &[u32]) -> HashMap<u32, String> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    let mut best: HashMap<u32, Option<(u64, String)>> =
        shell_pids.iter().map(|&pid| (pid, None)).collect();
    if best.is_empty() {
        return HashMap::new();
    }
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_cmd(sysinfo::UpdateKind::Always),
    );
    for p in sys.processes().values() {
        let Some(candidate) = p.parent().and_then(|pid| best.get_mut(&pid.as_u32())) else {
            continue;
        };
        let cmd: Vec<String> = p
            .cmd()
            .iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        let command = if cmd.is_empty() {
            p.name().to_string_lossy().into_owned()
        } else {
            cmd.join(" ")
        };
        keep_newest(candidate, p.start_time(), command);
    }
    best.into_iter()
        .filter_map(|(pid, value)| value.map(|(_, cmd)| (pid, cmd)))
        .collect()
}

/// The program a command line actually runs: no directory, and seen through a
/// leading `sudo`/`doas`/`env` wrapper. `""` when there is nothing to name.
pub fn program_name(command: &str) -> &str {
    let mut words = command.split_whitespace();
    let Some(first) = words.next() else {
        return "";
    };
    // Both separators: a command on Windows arrives as a `\`-separated path,
    // and one that keeps its directories never matches the restore list.
    match first.rsplit(['/', '\\']).next().unwrap_or(first) {
        "sudo" | "doas" | "env" => words
            .find(|w| !w.contains('='))
            .map(|w| w.rsplit(['/', '\\']).next().unwrap_or(w))
            .unwrap_or(""),
        other => other,
    }
}

/// Should `command` be restarted automatically? Matches on the program name
/// only — `sudo btop` and `/usr/bin/btop --utf-force` both count, but the
/// arguments are preserved when it is actually run.
pub fn is_restorable(command: &str, allow: &[String]) -> bool {
    let program = program_name(command);
    !program.is_empty() && allow.iter().any(|a| a == program)
}

/// The conversation a remembered command would resume, if it is a
/// `claude --resume`.
///
/// A tab records the command it was last running. When that command carries a
/// session id, it is a second place the tab's conversation is written down —
/// worth reading when the id was never captured any other way, which is what
/// a crash before the session registry was consulted leaves behind.
pub fn resume_session_of(command: &str) -> Option<&str> {
    if program_name(command) != "claude" {
        return None;
    }
    let mut words = command.split_whitespace();
    while let Some(word) = words.next() {
        let candidate = match word {
            "--resume" | "-r" => words.next()?,
            _ => match word.strip_prefix("--resume=") {
                Some(rest) => rest,
                None => continue,
            },
        };
        if is_session_id(candidate) {
            return Some(candidate);
        }
        return None;
    }
    None
}

/// A Claude Code session id: a canonical UUID, which is what `--resume` takes.
fn is_session_id(s: &str) -> bool {
    s.len() == 36
        && s.as_bytes().iter().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => *b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// Where a shell is currently sitting, for tabs whose cwd we track.
pub fn shell_cwd(shell_pid: u32) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_link(format!("/proc/{shell_pid}/cwd")).ok()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = shell_pid;
        None
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn newest_child_wins_including_equal_start_times() {
        let mut best = None;
        keep_newest(&mut best, 20, "newer".into());
        keep_newest(&mut best, 10, "older".into());
        assert_eq!(best.as_ref().unwrap().1, "newer");
        keep_newest(&mut best, 20, "same tick".into());
        assert_eq!(best.unwrap().1, "same tick");
        assert!(foreground_commands(&[]).is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn proc_stat_handles_parentheses_inside_command_names() {
        let stat = "123 (shell (worker)) S 42 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 98765 0";
        assert_eq!(parent_and_start(stat), Some((42, 98765)));
        assert_eq!(parent_and_start("bad stat"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn batch_keeps_shell_commands_separate() {
        use std::process::{Command, Stdio};
        // Short-lived children finish even if an assertion fails.
        let mut shells: Vec<_> = ["1", "2"]
            .into_iter()
            .map(|seconds| {
                Command::new("/bin/sh")
                    .args(["-c", &format!("sleep {seconds} & wait")])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .spawn()
                    .unwrap()
            })
            .collect();
        let pids: Vec<_> = shells.iter().map(|s| s.id()).collect();
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(800);
        let found = loop {
            let found = foreground_commands(&pids);
            if found.len() == 2 || std::time::Instant::now() >= deadline {
                break found;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        for shell in &mut shells {
            let _ = shell.wait();
        }
        assert_eq!(found.get(&pids[0]).map(String::as_str), Some("sleep 1"));
        assert_eq!(found.get(&pids[1]).map(String::as_str), Some("sleep 2"));
    }

    #[test]
    fn a_remembered_resume_command_names_its_conversation() {
        let sid = "4ed93c6b-fc1e-4f2d-8de9-25d80eb9bf27";
        // The three shapes the flag takes, and the wrapper form a tab records.
        assert_eq!(
            resume_session_of(&format!("claude --resume {sid}")),
            Some(sid)
        );
        assert_eq!(resume_session_of(&format!("claude -r {sid}")), Some(sid));
        assert_eq!(
            resume_session_of(&format!("claude --resume={sid}")),
            Some(sid)
        );
        assert_eq!(
            resume_session_of(&format!("claude --model opus --resume {sid}")),
            Some(sid)
        );
    }

    #[test]
    fn only_a_claude_resume_with_a_real_id_counts() {
        let sid = "4ed93c6b-fc1e-4f2d-8de9-25d80eb9bf27";
        // No id: `--resume` alone opens Claude's own picker.
        assert_eq!(resume_session_of("claude --resume"), None);
        assert_eq!(resume_session_of("claude"), None);
        // Something else entirely, which happens to take the same flag.
        assert_eq!(resume_session_of(&format!("rsync --resume {sid}")), None);
        // Not a session id.
        assert_eq!(resume_session_of("claude --resume yesterday"), None);
        assert_eq!(
            resume_session_of("claude --resume 4ed93c6b-fc1e-4f2d-8de9-25d80eb9bf2"),
            None
        );
    }
    use super::*;

    fn allow() -> Vec<String> {
        DEFAULT_RESTORE_APPS.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn restorable_matches_program_not_path_or_args() {
        let a = allow();
        assert!(is_restorable("btop", &a));
        assert!(is_restorable("/usr/bin/btop --utf-force", &a));
        assert!(is_restorable("sudo htop", &a));
        assert!(is_restorable("env TERM=xterm k9s", &a));
        assert!(!is_restorable("", &a));
    }

    #[test]
    fn arbitrary_commands_are_never_replayed() {
        let a = allow();
        // The whole point: a tab's last command is usually not safe to re-run.
        for cmd in [
            "rm -rf build",
            "git push --force",
            "./deploy.sh prod",
            "cargo test",
            "vim src/main.rs",
            "claude --resume abc",
        ] {
            assert!(!is_restorable(cmd, &a), "{cmd} must not auto-run");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn finds_the_command_a_shell_is_running() {
        use std::process::{Command, Stdio};
        // A shell whose child is a long sleep: the child is the foreground.
        // The trailing `:` keeps the shell alive as the parent; bash (which is
        // /bin/sh on Fedora) would otherwise exec a lone command in its place.
        let mut shell = Command::new("/bin/sh")
            .args(["-c", "sleep 5; :"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .expect("spawn shell");
        std::thread::sleep(std::time::Duration::from_millis(400));
        let found = foreground_command(shell.id());
        let _ = shell.kill();
        let _ = shell.wait();
        let found = found.expect("a child command was found");
        assert!(found.starts_with("sleep"), "got {found:?}");
    }
}
