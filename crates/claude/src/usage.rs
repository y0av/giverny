//! Per-account rate-limit meters from Claude Code's own on-disk cache
//! (`.claude.json → cachedUsageUtilization`). Zero network, zero credential
//! reads: this file is written by Claude Code itself after its own API calls.
//!
//! Bind only to `limits[]` (the canonical bucket list) — the legacy scalar
//! keys beside it are placeholder-ridden and churn.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::profiles;

#[derive(Debug, Clone, Deserialize)]
pub struct AccountUsage {
    #[serde(rename = "fetchedAtMs", default)]
    pub fetched_at_ms: u64,
    #[serde(default)]
    pub limits: Vec<LimitEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LimitEntry {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub percent: f64,
    #[serde(default)]
    pub severity: Option<String>,
    #[serde(default)]
    pub resets_at: Option<String>,
    #[serde(default)]
    pub scope: Option<Scope>,
    #[serde(default)]
    pub is_active: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Scope {
    #[serde(default)]
    pub model: Option<ScopeModel>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScopeModel {
    #[serde(default)]
    pub display_name: Option<String>,
}

impl LimitEntry {
    /// Short label for a bar: `5h`, `week`, or the scoped model name.
    pub fn label(&self) -> String {
        match self.kind.as_str() {
            "session" => "5h".into(),
            "weekly_all" => "week".into(),
            "weekly_scoped" => self
                .scope
                .as_ref()
                .and_then(|s| s.model.as_ref())
                .and_then(|m| m.display_name.clone())
                .unwrap_or_else(|| "model".into()),
            other => other.into(),
        }
    }

    /// When this window renews, as the cache last understood it. In the past
    /// for a window that lapsed while the cache was not being refreshed.
    pub fn resets_at_ts(&self) -> Option<jiff::Timestamp> {
        self.resets_at.as_deref()?.parse().ok()
    }

    /// Server quirk (verified live): when a window lapses with no activity,
    /// the cache keeps the *last* window's percent with a past `resets_at`.
    /// Those render as 0%.
    pub fn rolled_over(&self, now: jiff::Timestamp) -> bool {
        self.resets_at_ts().is_some_and(|t| t < now)
    }

    pub fn effective_percent(&self, now: jiff::Timestamp) -> f64 {
        if self.rolled_over(now) {
            0.0
        } else {
            self.percent.clamp(0.0, 100.0)
        }
    }

    pub fn critical(&self) -> bool {
        self.severity.as_deref() == Some("critical")
    }

    /// `"2h14m"`-style countdown to the reset, when in the future.
    pub fn reset_countdown(&self, now: jiff::Timestamp) -> Option<String> {
        let at = self.resets_at_ts()?;
        (at > now).then(|| countdown_to(at, now))
    }
}

#[derive(Deserialize)]
struct CacheFile {
    #[serde(rename = "cachedUsageUtilization")]
    cached: Option<CachedUtilization>,
}

#[derive(Deserialize)]
struct CachedUtilization {
    #[serde(rename = "fetchedAtMs", default)]
    fetched_at_ms: u64,
    utilization: Option<Utilization>,
}

#[derive(Deserialize)]
struct Utilization {
    #[serde(default)]
    limits: Vec<LimitEntry>,
}

/// Read one profile's usage cache.
pub fn read(config_dir: &Path) -> Option<AccountUsage> {
    let path = profiles::identity_path(config_dir);
    let bytes = std::fs::read(path).ok()?;
    let parsed: CacheFile = serde_json::from_slice(&bytes).ok()?;
    let cached = parsed.cached?;
    let limits = cached.utilization.map(|u| u.limits).unwrap_or_default();
    Some(AccountUsage {
        fetched_at_ms: cached.fetched_at_ms,
        limits,
    })
}

/// Where `claude` might be, beyond `$PATH`.
///
/// A program started from a desktop entry does not have a login shell's
/// environment: `~/.local/bin` — where Claude Code's own installer puts
/// itself — is on the `$PATH` of every terminal and on the `$PATH` of no
/// launcher. Giverny launched from a dock therefore could not run `claude` at
/// all, and said so once a minute into a log nobody reads while the meters sat
/// on numbers from last week.
#[cfg(not(windows))]
fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default();
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join(".claude/local"));
        dirs.push(home.join(".npm-global/bin"));
        dirs.push(home.join(".bun/bin"));
        // nvm keeps one bin directory per node version, and an npm install of
        // Claude Code lands in whichever was current that day.
        if let Ok(versions) = std::fs::read_dir(home.join(".nvm/versions/node")) {
            dirs.extend(versions.flatten().map(|v| v.path().join("bin")));
        }
    }
    dirs.push(PathBuf::from("/usr/local/bin"));
    dirs.push(PathBuf::from("/opt/homebrew/bin"));
    dirs
}

/// Executable names to try, in the order Windows itself would prefer them.
/// `.ps1` is deliberately absent: the npm shim by that name needs PowerShell
/// to run, and the `.cmd` beside it does the same job through `cmd`.
#[cfg(any(windows, test))]
const CLAUDE_EXE_NAMES: &[&str] = &["claude.exe", "claude.com", "claude.cmd", "claude.bat"];

/// First of `names` that exists in `dirs`, directories in order and names in
/// order within each. Kept off `#[cfg(windows)]` so it stays testable here.
fn first_program_in(dirs: &[std::path::PathBuf], names: &[&str]) -> Option<std::path::PathBuf> {
    dirs.iter().find_map(|dir| {
        names
            .iter()
            .map(|name| dir.join(name))
            .find(|path| path.is_file())
    })
}

/// Name the account for the refresh, unless naming it would send the answer
/// somewhere we will not read it.
///
/// `CLAUDE_CONFIG_DIR` moves the file Claude Code keeps its state in — and the
/// usage cache is in that file. Point it at a default account and the refresh
/// works, writes `cachedUsageUtilization` *inside* `~/.claude`, and the bars
/// keep showing whatever is in `~/.claude.json`, which is where a default
/// account's cache lives and what `read` above looks at. Nothing reports an
/// error; the numbers simply never move.
fn name_account(cmd: &mut std::process::Command, config_dir: &Path) {
    if crate::profiles::must_be_named(config_dir) {
        cmd.env("CLAUDE_CONFIG_DIR", config_dir);
    }
}

/// The command that asks Claude Code to refresh one account's cache, with
/// the account already named.
///
/// Unix needs nothing else: `execvp` searches `$PATH` and the environment
/// carries the config dir. Windows needs both halves spelled out — see the
/// Windows implementation below.
#[cfg(not(windows))]
fn refresh_command(config_dir: &Path) -> anyhow::Result<std::process::Command> {
    // By path, not by name: `execvp` searches the `$PATH` this process has,
    // which is the launcher's, not the one that has claude in it.
    let program = first_program_in(&search_dirs(), &["claude"]).ok_or_else(|| {
        anyhow::anyhow!("claude is not on $PATH or in any known install location")
    })?;
    let mut cmd = std::process::Command::new(program);
    name_account(&mut cmd, config_dir);
    Ok(cmd)
}

/// `claude`, ready to run under the account at `config_dir`, on either side
/// of the WSL boundary: the refresh's command, for anything else Giverny
/// asks Claude Code to do for an account (`jobs::end`).
pub(crate) fn claude_command(config_dir: &Path) -> anyhow::Result<std::process::Command> {
    refresh_command(config_dir)
}

/// Where Windows would find `claude`: `%PATH%`, then the directories Claude
/// Code's own installers write to — for the window between installing it and
/// whatever started Giverny picking up the new `%PATH%`.
#[cfg(windows)]
fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default();
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join(".local").join("bin"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        dirs.push(PathBuf::from(appdata).join("npm"));
    }
    dirs
}

/// The `claude` Giverny would run, for `giverny doctor` to name. On unix the
/// spawn leaves the search to `execvp`, so this walks `$PATH` itself purely
/// to have something to print.
pub fn cli_path() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        first_program_in(&search_dirs(), CLAUDE_EXE_NAMES)
    }
    #[cfg(not(windows))]
    {
        first_program_in(&search_dirs(), &["claude"])
    }
}

/// Windows resolves far less than it looks like it does: `Command` appends
/// `.exe` and consults no `%PATHEXT%`, so an npm-installed `claude.cmd` fails
/// with a bare "program not found", and `CreateProcess` will not execute a
/// batch file even when handed its full path. And on most Windows machines
/// the account being refreshed is not a Windows account at all — it lives in
/// a WSL distribution, where the program to run, the path to the config dir
/// and the environment that names it are all on the other side of a boundary
/// that nothing crosses by itself.
#[cfg(windows)]
fn refresh_command(config_dir: &Path) -> anyhow::Result<std::process::Command> {
    use std::process::Command;

    if let Some((distro, unix_dir)) = crate::wsl::split_unc(config_dir) {
        let Some(bin) = crate::wsl::claude_bin(&distro) else {
            anyhow::bail!("claude is not installed in WSL ({distro})");
        };
        let mut cmd = crate::wsl::command(&distro);
        cmd.arg("--");
        // `env` rather than `Command::env`: a Windows environment does not
        // reach a process inside the distribution. And only for an account
        // that must be named — see `name_account` above for what naming the
        // default one costs.
        if crate::profiles::must_be_named(config_dir) {
            cmd.arg("env").arg(format!("CLAUDE_CONFIG_DIR={unix_dir}"));
        }
        cmd.arg(bin);
        return Ok(cmd);
    }

    let Some(exe) = first_program_in(&search_dirs(), CLAUDE_EXE_NAMES) else {
        anyhow::bail!(
            "claude is not on %PATH% (looked for {})",
            CLAUDE_EXE_NAMES.join(", ")
        );
    };
    let batch = exe
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    let mut cmd = if batch {
        // A batch file is not an executable; its interpreter has to run it.
        let mut cmd = Command::new("cmd.exe");
        cmd.arg("/c").arg(exe);
        cmd
    } else {
        Command::new(exe)
    };
    name_account(&mut cmd, config_dir);
    Ok(cmd)
}

/// The refresh command as a line someone can run themselves, for `giverny
/// doctor`. Everything about this command is inferred — where `claude` is,
/// whether the account is named, which side of the WSL boundary it is on —
/// and when the numbers do not move, the first question is what was run.
pub fn refresh_describe(config_dir: &Path) -> anyhow::Result<String> {
    let cmd = refresh_command(config_dir)?;
    let mut line = cmd.get_program().to_string_lossy().into_owned();
    for arg in cmd.get_args() {
        line.push(' ');
        line.push_str(&arg.to_string_lossy());
    }
    for (key, value) in cmd.get_envs() {
        if let Some(value) = value {
            line = format!(
                "{}={} {line}",
                key.to_string_lossy(),
                value.to_string_lossy()
            );
        }
    }
    let quiet = if keeps_no_session(config_dir) {
        " --no-session-persistence"
    } else {
        ""
    };
    Ok(format!("{line} -p /usage{quiet}"))
}

/// What a run of `claude -p /usage` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refreshed {
    /// The account's numbers were fetched again.
    Yes,
    /// It ran and exited cleanly, and the numbers did not move: the account
    /// is signed out, or this Claude Code no longer fetches them for
    /// `-p /usage` (2.1 prints only the session's cost). Asking again soon
    /// will not change that.
    NoChange,
}

/// Can the `claude` that refreshes this account be told not to save the
/// run as a session? Every refresh is a session of its own to Claude Code,
/// and without `--no-session-persistence` each one left a transcript and a
/// `session-env` folder behind: one a minute per account, for as long as
/// Giverny was open, every one of them in `claude --resume`.
///
/// Asked of its `--help` once per program: an older Claude Code that does
/// not know the flag would refuse to run at all.
fn keeps_no_session(config_dir: &Path) -> bool {
    use std::collections::HashMap;
    use std::process::Stdio;
    use std::sync::{Mutex, OnceLock};
    static KNOWN: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
    let Ok(mut probe) = refresh_command(config_dir) else {
        return false;
    };
    let mut key = probe.get_program().to_string_lossy().into_owned();
    for arg in probe.get_args() {
        key.push(' ');
        key.push_str(&arg.to_string_lossy());
    }
    let known = KNOWN.get_or_init(Default::default);
    if let Some(&yes) = known.lock().unwrap().get(&key) {
        return yes;
    }
    let yes = probe
        .arg("--help")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains("--no-session-persistence"));
    known.lock().unwrap().insert(key, yes);
    yes
}

/// Ask Claude Code to refresh its own usage cache for one account.
///
/// `claude -p /usage` performed the fetch Claude would do interactively and
/// rewrote `cachedUsageUtilization`, which we then read as usual. This is
/// why Giverny needs no credentials and makes no Anthropic request of its
/// own: the first-party client does it, we just ask. Claude Code 2.1 no
/// longer fetches anything for it, and says so only by leaving the numbers
/// where they were: [`Refreshed::NoChange`].
///
/// Blocking (seconds); call from a background thread. Failure is normal —
/// a logged-out account, no `claude` installed — and is not worth surfacing.
/// An account inside WSL is refreshed inside WSL; see `refresh_command`.
pub fn refresh_via_cli(config_dir: &Path) -> anyhow::Result<Refreshed> {
    use std::process::Stdio;
    let before = read(config_dir).map(|u| u.fetched_at_ms).unwrap_or(0);
    let mut cmd = refresh_command(config_dir)?;
    cmd.arg("-p").arg("/usage");
    if keeps_no_session(config_dir) {
        cmd.arg("--no-session-persistence");
    }
    let mut child = cmd
        // Never let it inherit a tab's identity: this is not a tab session.
        .env_remove("GIVERNY_TAB_ID")
        .env_remove("GIVERNY_NONCE")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| anyhow::anyhow!("cannot run claude: {e}"))?;

    // Bounded wait: a hung refresh must not leak a process forever.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        match child.try_wait()? {
            Some(status) => {
                if !status.success() {
                    anyhow::bail!("claude -p /usage exited with {status}");
                }
                // Exiting cleanly is not the same as having refreshed
                // anything. A logged-out account prints its header, says
                // nothing about limits, leaves the cache untouched and exits
                // 0 — which read as success, once a minute, for as long as
                // the account stayed logged out.
                let after = read(config_dir).map(|u| u.fetched_at_ms).unwrap_or(0);
                return Ok(if after > before {
                    Refreshed::Yes
                } else {
                    Refreshed::NoChange
                });
            }
            None if std::time::Instant::now() > deadline => {
                let _ = child.kill();
                anyhow::bail!("usage refresh timed out");
            }
            None => std::thread::sleep(std::time::Duration::from_millis(200)),
        }
    }
}

/// `"2h14m"`, `"1d3h"`, `"9m"` — how long until `at`.
pub fn countdown_to(at: jiff::Timestamp, now: jiff::Timestamp) -> String {
    let secs = (at.as_second() - now.as_second()).max(0);
    let (d, h, m) = (secs / 86_400, (secs % 86_400) / 3600, (secs % 3600) / 60);
    if d > 0 {
        format!("{d}d{h}h")
    } else if h > 0 {
        format!("{h}h{m:02}m")
    } else {
        format!("{m}m")
    }
}

/// Does this look like Claude Code saying it has run out of limit?
///
/// Matched against what the tab has on screen, because nothing else says so:
/// a session that stops for this reason emits the same `Stop` hook as one that
/// stops because it finished, and the on-disk usage cache is a percentage, not
/// a reason. The wording has changed more than once — "Claude usage limit
/// reached", "5-hour limit reached", "approaching your usage limit" — so this
/// matches the part that has not: a limit, and having reached it.
pub fn looks_rate_limited(screen: &str) -> bool {
    let text = screen.to_ascii_lowercase();
    // The last lines only: an agent that discussed rate limits an hour ago is
    // not rate limited, and the message is the last thing on the screen.
    let tail: String = text.lines().rev().take(12).collect::<Vec<_>>().join("\n");
    (tail.contains("limit reached") || tail.contains("limit exceeded"))
        && !tail.contains("approaching")
}

/// Cache age in minutes given the current wall clock.
pub fn age_minutes(usage: &AccountUsage, now: jiff::Timestamp) -> i64 {
    let now_ms = now.as_millisecond();
    ((now_ms - usage.fetched_at_ms as i64) / 60_000).max(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Why every account's numbers could sit six days old with nothing in the
    /// log: the refresh named the account, Claude Code wrote the cache into
    /// the directory it was handed, and `read` above looks beside it.
    #[test]
    fn a_default_account_is_not_named_for_the_refresh() {
        let root = std::env::temp_dir().join(format!("giverny-refresh-{}", std::process::id()));
        let home = root.join("home").join("ita");
        let named = |dir: &Path| {
            let mut cmd = std::process::Command::new("true");
            name_account(&mut cmd, dir);
            cmd.get_envs()
                .find(|(k, _)| *k == std::ffi::OsStr::new("CLAUDE_CONFIG_DIR"))
                .map(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
        };

        let default = home.join(".claude");
        std::fs::create_dir_all(&default).unwrap();
        std::fs::write(default.with_extension("json"), "{}").unwrap();
        assert_eq!(named(&default), None, "a default account names itself");

        let profile = home.join(".claude-work");
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::write(profile.join(".claude.json"), "{}").unwrap();
        assert_eq!(
            named(&profile),
            Some(Some(profile.display().to_string())),
            "a profile is only reachable by name"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    const FIXTURE: &str = r#"{
      "oauthAccount": { "emailAddress": "x@y.z" },
      "cachedUsageUtilization": {
        "fetchedAtMs": 1785155896674,
        "accountUuid": "u-1",
        "utilization": {
          "five_hour": { "utilization": 4.0, "resets_at": "2026-07-28T17:09:59+00:00" },
          "tangelo": null,
          "limits": [
            { "kind": "session", "group": "session", "percent": 4, "severity": "normal",
              "resets_at": "2026-07-28T17:09:59+00:00", "scope": null, "is_active": false },
            { "kind": "weekly_all", "group": "weekly", "percent": 15, "severity": "normal",
              "resets_at": "2026-08-02T11:59:59+00:00", "scope": null, "is_active": false },
            { "kind": "weekly_scoped", "group": "weekly", "percent": 97, "severity": "critical",
              "resets_at": "2026-08-02T11:59:59+00:00",
              "scope": { "model": { "id": null, "display_name": "Fable" }, "surface": null },
              "is_active": true }
          ]
        }
      }
    }"#;

    fn fixture_usage() -> AccountUsage {
        let parsed: CacheFile = serde_json::from_str(FIXTURE).unwrap();
        let cached = parsed.cached.unwrap();
        AccountUsage {
            fetched_at_ms: cached.fetched_at_ms,
            limits: cached.utilization.unwrap().limits,
        }
    }

    #[test]
    fn parses_limits_with_scoped_model() {
        let u = fixture_usage();
        assert_eq!(u.limits.len(), 3);
        assert_eq!(u.limits[0].label(), "5h");
        assert_eq!(u.limits[1].label(), "week");
        assert_eq!(u.limits[2].label(), "Fable");
        assert!(u.limits[2].critical());
        assert!(u.limits[2].is_active);
    }

    #[test]
    fn rolled_over_windows_render_zero() {
        let u = fixture_usage();
        // "now" after the 5h reset but before the weekly reset.
        let now: jiff::Timestamp = "2026-07-28T19:00:00+00:00".parse().unwrap();
        assert_eq!(
            u.limits[0].effective_percent(now),
            0.0,
            "lapsed 5h window → 0%"
        );
        assert_eq!(u.limits[1].effective_percent(now), 15.0);
        let cd = u.limits[1].reset_countdown(now).unwrap();
        assert!(cd.ends_with('h'), "countdown in days+hours: {cd}");
    }

    #[test]
    fn a_limit_message_is_recognised_and_a_conversation_about_one_is_not() {
        assert!(looks_rate_limited(
            "> build the thing\n\nClaude usage limit reached. Your limit will reset at 3pm."
        ));
        assert!(looks_rate_limited("5-hour limit reached ∙ resets 8pm"));
        // A warning is not a stop.
        assert!(!looks_rate_limited(
            "You are approaching your usage limit for this window"
        ));
        // Talking about it is not hitting it.
        assert!(!looks_rate_limited(
            "the docs explain what happens when a limit is reached\n> ok"
        ));
        // And it has to be recent: the same message, long scrolled away.
        let old = format!("Claude usage limit reached{}", "\nwork\n".repeat(40));
        assert!(!looks_rate_limited(&old));
    }

    #[test]
    fn tolerates_missing_cache() {
        let parsed: CacheFile = serde_json::from_str(r#"{"oauthAccount":{}}"#).unwrap();
        assert!(parsed.cached.is_none());
    }

    /// The Windows lookup Rust's own `Command` does not do: an npm shim is
    /// found, and a directory earlier on `%PATH%` wins over a later one.
    #[test]
    fn finds_a_shim_and_respects_path_order() {
        let root = std::env::temp_dir().join(format!("giverny-exe-{}", std::process::id()));
        let (first, second) = (root.join("first"), root.join("second"));
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        let dirs = vec![first.clone(), second.clone()];

        assert!(
            first_program_in(&dirs, CLAUDE_EXE_NAMES).is_none(),
            "nothing installed"
        );

        std::fs::write(second.join("claude.cmd"), "").unwrap();
        assert_eq!(
            first_program_in(&dirs, CLAUDE_EXE_NAMES),
            Some(second.join("claude.cmd")),
            "an npm .cmd shim counts as claude"
        );

        std::fs::write(first.join("claude.exe"), "").unwrap();
        assert_eq!(
            first_program_in(&dirs, CLAUDE_EXE_NAMES),
            Some(first.join("claude.exe")),
            "the earlier directory wins"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
