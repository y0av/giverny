# Options

<!-- Generated from crates/core/src/settings.rs.
     Regenerate: cargo run -p giverny-core --example options -->

Everything in `~/.config/giverny/config.toml`, and everything in the settings screen (`Ctrl+,`) — they are the same list.

| Key | Default | What it does |
|---|---|---|
| `font.family` | `""` | Preferred monospace family; empty auto-detects. Hebrew comes from the bundled Cascadia Mono unless this family has Hebrew of its own. Takes effect on restart. |
| `font.size` | `13.0` | Point size of the terminal grid. |
| `theme.name` | `"monet-dark"` | Colour theme for the grid and the chrome around it. One of: monet-dark, monet-light, ink, tokyo-night, gruvbox, nord, catppuccin, catppuccin-mauve, rouen, phosphor, abyss, synthwave, workbench, riso, red-rock. |
| `window.opacity` | `1.0` | How solid the window's background is; below 1.0 the desktop shows through. Takes effect on restart. |
| `window.blur` | `false` | Frosted glass: the desktop blurs what shows through a see-through window. |
| `titles.strip_host_prefix` | `true` | Drop the `user@host:` your shell puts in front of every title. |
| `titles.shorten_paths` | `false` | Abbreviate every directory but the last: ~/Dev/bobo becomes ~/D/bobo. |
| `titles.strip_claude_glyph` | `true` | Drop the glyph Claude Code puts in front of its title (✳, ◐, a spinner). |
| `rail.animate` | `true` | Spin a working tab's mark and pulse a tab that wants you; off removes the spinners and the pulse. |
| `rail.calm_busy` | `true` | A working tab breathes a slow dot in its colour instead of spinning. |
| `behavior.scrollback_lines` | `10000` | Lines kept above the screen, per tab. |
| `behavior.history_per_tab` | `false` | Each tab's shell keeps its own history, back when the tab is restored. |
| `behavior.history_also_shared` | `false` | With history per terminal, also append each command to the usual history (bash). |
| `behavior.notifications` | `true` | Notify when an agent needs you, or Codex finishes in a background tab. |
| `behavior.prefer_x11` | `false` | Run under X11/XWayland instead of Wayland. Takes effect on restart. |
| `behavior.resume` | `"click"` | When a parked Claude or Codex tab starts its conversation again. One of: click, focus, off. |
| `behavior.park_after_minutes` | `0` | Park a Claude or Codex tab idle this long and out of sight; 0 never does. |
| `behavior.windows_shell` | `"auto"` | Which shell a new tab opens on Windows. One of: auto, wsl, powershell, cmd. |
| `behavior.restore_apps` | 26 programs | Full-screen programs a restored tab may start again by itself. |
| `behavior.extra_profile_dirs` | `[]` | Account directories kept somewhere Giverny would not find on its own. Takes effect on restart. |
| `codex.enabled` | `true` | Show detected Codex accounts and usage automatically. Turn off to disable integration. |
| `codex.executable` | `"codex"` | Executable name or explicit path. Searched on PATH and common install folders; a missing path falls back to that search. |
| `codex.home` | `""` | Empty uses CODEX_HOME, then the default .codex directory. |
| `codex.restore` | `"auto"` | Auto reconnects saved conversations on tab focus; prompt asks first; off skips restore. One of: auto, prompt, off. |
| `codex.usage_refresh_minutes` | `10` | Minutes between Codex usage requests. Zero means manual refresh only. |
| `claude.auto_mode` | `false` | Every new Claude session starts in auto mode instead of asking for each permission. |
| `claude.skip_resume_summary` | `false` | Skip Claude Code's offer to resume from a summary, and resume the full session. |
| `claude.management_panel` | `false` | Show the tab's subagents, running and done, in a table under the terminal. |
| `claude.resume_after_limit` | `false` | Pick a session back up when the usage window that stopped it reopens. |
| `usage.refresh_minutes` | `10` | Ask Claude Code to refresh an account once its numbers are this old. 0 never asks. |
| `management_panel.prompt_box` | `true` | A line typed in a worker page's prompt box goes to the tab's manager, which passes it on. |
| `management_panel.columns.stage` | `true` | STAGE: Running, NextUp or Done. |
| `management_panel.columns.id` | `true` | The feed's task key, else the subagent's name, else its model. |
| `management_panel.columns.title` | `true` | The task's title, else the subagent's description: the column that takes the room left. |
| `management_panel.columns.elapsed` | `true` | How long the row has worked: a stopwatch while it runs. |
| `management_panel.columns.eta` | `true` | A manager's estimate: time left, or how a Done row landed against it. |
| `management_panel.columns.now` | `true` | What the row is doing now: its last tool call, or how it ended. |
| `management_panel.columns.tokens` | `true` | The tokens the row has used. |
| `update.check` | `true` | Ask GitHub whether a newer Giverny exists, hourly while it is open. |
