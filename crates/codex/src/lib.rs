//! Codex integration through documented hooks and app-server RPCs.
//! Never opens credential files or makes HTTP requests itself.
pub mod hooks;
pub mod rpc;
pub mod transcript;
pub mod usage;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Target {
    pub executable: String,
    pub home: PathBuf,
    pub wsl_distro: Option<String>,
}

impl Target {
    pub fn native(executable: &str, configured_home: &str) -> Self {
        let home = if configured_home.is_empty() {
            std::env::var_os("CODEX_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".codex"))
        } else {
            match configured_home.strip_prefix("~/") {
                Some(rest) => dirs::home_dir().unwrap_or_default().join(rest),
                None => PathBuf::from(configured_home),
            }
        };
        Self {
            executable: executable.into(),
            home,
            wsl_distro: None,
        }
    }

    /// Discover installations and existing profiles without spawning Codex
    /// or opening credential files. WSL targets are discovered in their distro.
    pub fn is_detected(&self) -> bool {
        if self.wsl_distro.is_some() {
            return true;
        }
        if self.home.join("config.toml").is_file()
            || self.home.join("history.jsonl").is_file()
            || self.home.join("sessions").is_dir()
        {
            return true;
        }
        self.program().is_some()
    }

    /// The Codex program Giverny itself would start for a native target.
    ///
    /// A desktop launcher's PATH rarely holds a version manager's bin
    /// directory, and an explicit path into one goes stale when the manager
    /// removes that version: nvm deletes `versions/node/v24…` on upgrade and
    /// every later refresh failed while the meters kept last week's numbers.
    /// An explicit path that still exists is honoured as given. Otherwise its
    /// file name is searched for on PATH and then where installers put it.
    pub fn program(&self) -> Option<PathBuf> {
        if self.wsl_distro.is_some() {
            return None;
        }
        find_program(&self.executable, &search_dirs())
    }

    /// What to type into a terminal tab to run Codex. The tab's shell has the
    /// user's PATH, so a bare name stays as written; only a configured path
    /// that no longer exists is replaced by the one Giverny found.
    pub fn shell_executable(&self) -> String {
        if self.wsl_distro.is_none() && is_explicit_path(&self.executable) {
            let configured = PathBuf::from(resolve_executable(&self.executable));
            if !is_executable_file(&configured)
                && let Some(found) = self.program()
            {
                return found.to_string_lossy().into_owned();
            }
        }
        self.executable.clone()
    }

    /// The shell line run inside a WSL distribution, where Giverny cannot
    /// look for files itself. The login PATH is tried first. nvm adds itself
    /// to `~/.bashrc`, which only an interactive bash reads, so that is asked
    /// next, as for Claude. Node sits beside an npm shim and joins PATH for it.
    fn wsl_line(&self, args: &[&str]) -> String {
        let home = quote(&self.home.to_string_lossy());
        let exe = quote(&self.executable);
        let name = std::path::Path::new(&self.executable)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.executable.clone());
        format!(
            "export CODEX_HOME={home}; cd {home} || exit 1; \
             GIVERNY_CODEX={name}; export GIVERNY_CODEX; \
             p=$(command -v {exe}) || p=$(command -v \"$GIVERNY_CODEX\") || \
             p=$(bash -lic 'command -v \"$GIVERNY_CODEX\"' </dev/null 2>/dev/null | tail -n 1); \
             case \"$p\" in /*) PATH=\"${{p%/*}}:$PATH\" ;; *) p={exe} ;; esac; \
             exec \"$p\" {args}",
            name = quote(&name),
            args = args.iter().map(|s| quote(s)).collect::<Vec<_>>().join(" ")
        )
    }

    /// Arguments are passed directly on native platforms, shell-quoted only
    /// at the WSL boundary. Login PATH belongs to that distribution.
    pub fn command(&self, args: &[&str]) -> Command {
        if let Some(distro) = &self.wsl_distro {
            let mut cmd = Command::new("wsl.exe");
            cmd.args(["-d", distro, "--", "sh", "-lc", &self.wsl_line(args)]);
            cmd
        } else {
            let program = self
                .program()
                .unwrap_or_else(|| resolve_executable(&self.executable).into());
            let mut cmd = Command::new(&program);
            cmd.args(args).env("CODEX_HOME", &self.home);
            // npm shims run `env node`, and a desktop launcher's PATH lacks a
            // version manager's node. Node lives beside the shim in standard
            // Node installations.
            if let Some(parent) = program.parent().filter(|p| p.is_absolute()) {
                let node = if cfg!(windows) { "node.exe" } else { "node" };
                if parent.join(node).is_file() {
                    let mut paths = vec![parent.to_path_buf()];
                    paths.extend(std::env::split_paths(
                        &std::env::var_os("PATH").unwrap_or_default(),
                    ));
                    if let Ok(path) = std::env::join_paths(paths) {
                        cmd.env("PATH", path);
                    }
                }
            }
            if self.home.is_dir() {
                cmd.current_dir(&self.home);
            } else if let Some(home) = dirs::home_dir() {
                cmd.current_dir(home);
            }
            cmd
        }
    }
}

/// Resolve Windows npm shims as well as binaries; never assume a package
/// manager or installation directory.
fn resolve_executable(executable: &str) -> std::ffi::OsString {
    #[cfg(windows)]
    if PathBuf::from(executable).extension().is_none() {
        let paths: Vec<_> = if executable.contains(['/', '\\']) {
            vec![PathBuf::from("")]
        } else {
            std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect()
        };
        for dir in paths {
            for extension in ["exe", "cmd", "bat"] {
                let candidate = dir.join(executable).with_extension(extension);
                if candidate.is_file() {
                    return candidate.into_os_string();
                }
            }
        }
    }
    executable.into()
}

fn is_explicit_path(executable: &str) -> bool {
    let path = std::path::Path::new(executable);
    path.is_absolute() || path.components().count() > 1
}

fn is_executable_file(path: &std::path::Path) -> bool {
    let Ok(metadata) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}

/// The configured path when it exists; otherwise the first directory in
/// `dirs` holding a program by the configured file name.
fn find_program(executable: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let configured = PathBuf::from(resolve_executable(executable));
    if is_explicit_path(executable) && is_executable_file(&configured) {
        return Some(configured);
    }
    let name = std::path::Path::new(executable).file_name()?;
    let names: Vec<PathBuf> = if cfg!(windows) && std::path::Path::new(name).extension().is_none() {
        ["exe", "cmd", "bat"]
            .iter()
            .map(|ext| PathBuf::from(name).with_extension(ext))
            .collect()
    } else {
        vec![PathBuf::from(name)]
    };
    dirs.iter().find_map(|dir| {
        names
            .iter()
            .map(|name| dir.join(name))
            .find(|path| is_executable_file(path))
    })
}

/// PATH first, then the directories Codex installers commonly use. These are
/// only searched, never assumed: whichever holds a `codex` is the answer.
fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default();
    #[cfg(not(windows))]
    {
        if let Some(home) = dirs::home_dir() {
            for dir in [".local/bin", ".npm-global/bin", ".bun/bin", ".volta/bin"] {
                dirs.push(home.join(dir));
            }
            let nvm = std::env::var_os("NVM_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".nvm"));
            dirs.extend(nvm_bins(&nvm.join("versions/node")));
        }
        dirs.push(PathBuf::from("/usr/local/bin"));
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
    }
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(appdata).join("npm"));
        }
    }
    dirs
}

/// nvm keeps one bin directory per Node version and a global npm install
/// lands in whichever was current that day. Newest first, so an upgrade that
/// reinstalled Codex wins over an older copy left behind.
#[cfg(not(windows))]
fn nvm_bins(versions: &std::path::Path) -> Vec<PathBuf> {
    let parse = |name: &str| -> Option<Vec<u64>> {
        name.strip_prefix('v')?
            .split('.')
            .map(|part| part.parse().ok())
            .collect()
    };
    let mut found: Vec<(Option<Vec<u64>>, PathBuf)> = std::fs::read_dir(versions)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| {
                    (
                        parse(&e.file_name().to_string_lossy()),
                        e.path().join("bin"),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, bin)| bin).collect()
}

/// A bounded diagnostic probe; does not authenticate or start a model turn.
pub fn version(target: &Target) -> anyhow::Result<String> {
    use std::{
        io::Read,
        process::Stdio,
        time::{Duration, Instant},
    };
    let mut cmd = target.command(&["--version"]);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd.spawn()?;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                let mut out = String::new();
                if let Some(stdout) = child.stdout.take() {
                    stdout.take(4096).read_to_string(&mut out)?;
                }
                return Ok(out.trim().to_owned());
            }
            Ok(Some(_)) => anyhow::bail!("Codex version probe failed"),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(anyhow::anyhow!(
                    "Codex version probe timed out or failed: {result:?}"
                ));
            }
        }
    }
}

pub fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

pub fn valid_session_id(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

/// Recognize native binaries and the official npm launchers without matching
/// arbitrary commands which merely contain the word "codex".
pub fn is_codex_command(command: &str) -> bool {
    let words: Vec<_> = command.split_whitespace().collect();
    let name = |s: &str| {
        s.rsplit(['/', '\\'])
            .next()
            .unwrap_or(s)
            .to_ascii_lowercase()
    };
    let Some(first) = words.first() else {
        return false;
    };
    match name(first).as_str() {
        "codex" | "codex.exe" | "codex.cmd" => true,
        "node" | "node.exe" => words.get(1).is_some_and(|s| {
            matches!(name(s).as_str(), "codex" | "codex.cmd")
                || s.replace('\\', "/").ends_with("/codex/bin/codex.js")
        }),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_ids_cannot_inject_commands() {
        assert!(valid_session_id("01a144ed-3193-79d3-9569-4b9e28f3d9e4"));
        for id in [
            "../session",
            "$(touch x)",
            "00000000-0000-0000-0000-00000000000;",
            "------------------------------------",
        ] {
            assert!(!valid_session_id(id));
        }
        assert_eq!(quote("a'b $c"), "'a'\\''b $c'");
    }
    #[test]
    fn discovery_requires_a_profile_or_executable() {
        let home = std::env::temp_dir().join(format!("giverny-discovery-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let target = Target {
            executable: home.join("missing-codex").to_string_lossy().into_owned(),
            home: home.clone(),
            wsl_distro: None,
        };
        assert!(!target.is_detected());
        std::fs::write(home.join("config.toml"), "").unwrap();
        assert!(target.is_detected());
        std::fs::remove_file(home.join("config.toml")).unwrap();
        std::fs::create_dir(home.join("sessions")).unwrap();
        assert!(target.is_detected());
        std::fs::remove_dir(home.join("sessions")).unwrap();
        std::fs::write(&target.executable, "fixture").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert!(!target.is_detected());
            std::fs::set_permissions(&target.executable, std::fs::Permissions::from_mode(0o700))
                .unwrap();
        }
        assert!(target.is_detected());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn stale_nvm_path_falls_back_to_the_newest_installed_codex() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("giverny-nvm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let versions = root.join("versions/node");
        for v in ["v9.0.0", "v26.2.0", "v26.13.1", "v24.14.0", "system"] {
            std::fs::create_dir_all(versions.join(v).join("bin")).unwrap();
        }
        let bins = nvm_bins(&versions);
        let names: Vec<_> = bins
            .iter()
            .map(|b| b.parent().unwrap().file_name().unwrap().to_owned())
            .collect();
        assert_eq!(
            names,
            ["v26.13.1", "v26.2.0", "v24.14.0", "v9.0.0", "system"]
        );
        let write = |dir: &str| {
            let path = versions.join(dir).join("bin/codex");
            std::fs::write(&path, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        write("v9.0.0");
        let current = write("v26.2.0");
        // The configured path points into a version nvm already removed.
        let stale = root.join("versions/node/v24.13.0/bin/codex");
        let stale = stale.to_str().unwrap();
        assert_eq!(find_program(stale, &bins), Some(current.clone()));
        assert_eq!(find_program("codex", &bins), Some(current));
        // A path that still exists is used as given, even if older.
        let old = versions.join("v9.0.0/bin/codex");
        assert_eq!(find_program(old.to_str().unwrap(), &bins), Some(old));
        // Nothing to find is reported as such, not guessed.
        assert_eq!(find_program("codex", &bins[..1]), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// The WSL line is plain POSIX sh, so it runs here as it would in a
    /// distribution: Codex reachable only through an nvm line in `.bashrc`.
    #[cfg(unix)]
    #[test]
    fn wsl_line_finds_codex_that_only_an_interactive_bash_knows() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("giverny-wsl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bin = root.join(".nvm/versions/node/v26.13.1/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(root.join(".codex")).unwrap();
        for (name, body) in [
            (
                "codex",
                "#!/bin/sh\necho \"ran $* home=$CODEX_HOME node=$(command -v node)\"\n",
            ),
            ("node", "#!/bin/sh\n"),
        ] {
            std::fs::write(bin.join(name), body).unwrap();
            std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755))
                .unwrap();
        }
        // Ubuntu's defaults: .profile pulls in .bashrc only under bash, and
        // .bashrc returns early unless interactive. nvm appends below that.
        std::fs::write(
            root.join(".profile"),
            "if [ -n \"$BASH_VERSION\" ] && [ -f \"$HOME/.bashrc\" ]; then . \"$HOME/.bashrc\"; fi\n",
        )
        .unwrap();
        std::fs::write(
            root.join(".bashrc"),
            format!(
                "case $- in *i*) ;; *) return;; esac\nexport PATH=\"{}:$PATH\"\n",
                bin.display()
            ),
        )
        .unwrap();
        let run = |executable: &str| {
            let target = Target {
                executable: executable.into(),
                home: root.join(".codex"),
                wsl_distro: Some("Ubuntu".into()),
            };
            let out = Command::new("/bin/sh")
                .args(["-lc", &target.wsl_line(&["--version", "a b"])])
                .env_clear()
                .env("HOME", &root)
                .env("PATH", "/usr/bin:/bin")
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            (
                out.status.code(),
                String::from_utf8_lossy(&out.stdout).trim().to_owned(),
            )
        };
        let expected = format!(
            "ran --version a b home={} node={}",
            root.join(".codex").display(),
            bin.join("node").display()
        );
        assert_eq!(run("codex"), (Some(0), expected.clone()));
        // A configured path into a removed Node version falls back by name.
        assert_eq!(
            run("/home/u/.nvm/versions/node/v24.14.0/bin/codex"),
            (Some(0), expected)
        );
        // Nothing anywhere: the configured name is run and fails as before.
        assert_eq!(run("codex-missing").0, Some(127));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recognizes_cli_without_matching_prompts() {
        assert!(is_codex_command("/usr/local/bin/codex resume uuid"));
        assert!(is_codex_command(
            "node /usr/lib/node_modules/@openai/codex/bin/codex.js"
        ));
        assert!(is_codex_command("node /portable/node/bin/codex"));
        assert!(is_codex_command("node.exe C:\\node\\codex.cmd"));
        assert!(!is_codex_command("node /project/codex-helper.js"));
        assert!(!is_codex_command("echo codex"));
    }
}
