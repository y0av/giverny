# Changelog

## v1.9.0 — 2026-12-08

- **Parked tabs: idle conversations stop holding memory.** An idle Claude
  Code or Codex holds a few hundred MB for as long as its tab is open. A
  parked tab closes its agent, keeps the conversation, and shows the last
  screen it drew, grayed, with a "resume session" button under it (Enter
  works too). Right-click a tab to park it, or "park all idle" for every
  tab at rest and out of sight. Every agent tab now starts parked after a
  restart, so nothing runs until you open it. Parked tabs, and restored
  shells not started yet, are gray in the rail.
- **New settings: `behavior.resume` and `behavior.park_after_minutes`.**
  `resume = "focus"` resumes a parked tab as soon as you open it, as
  restored tabs did before; `"off"` never resumes and starts a plain shell.
  `park_after_minutes` parks a tab idle that long out of sight, and is off
  (0) by default. A tab is never parked by itself while its agent works,
  waits on you, runs something in the background, has text typed since its
  last turn, or was started with flags a resume would drop. They replace
  `behavior.restore_claude`, which Giverny never read for Claude.
- **New setting: `window.blur`, frosted glass behind a see-through
  window.** With `window.opacity` below 1.0, the desktop blurs what shows
  through instead of showing it sharp, which keeps text readable at lower
  opacity. The blur is the desktop's: KDE Plasma (Wayland and X11), macOS,
  and Wayland desktops with the standard background-effect protocol do it;
  GNOME and Windows ignore the setting. It changes live, in every window.
- **A usage refresh no longer leaves an empty Claude session behind.**
  Giverny asked Claude Code for each account's numbers with
  `claude -p /usage`, and each run was saved as a session of its own: with
  the default 10 minutes, over a hundred a day per account, all of them in
  `claude --resume`. Runs are now not saved, where Claude Code supports it.
  And Claude Code 2.1 no longer fetches the numbers for `-p /usage` at all,
  so an account whose numbers a run does not move is no longer asked again
  every few minutes; the refresh button in the rail still asks.
- **Copy a prompt you sent.** Each prompt in a Claude Code or Codex
  conversation on screen gets a small copy button at the right end of its
  first row. It copies the prompt as you sent it, with a paste the agent
  shows as `[Pasted text #1 +40 lines]` in full and your own line breaks,
  not the screen's wrapping. When Giverny cannot tell which prompt a row
  is, the button copies what the screen shows, and says so. The pinned
  prompt bar at the top of a Claude tab has one too.
- **Settings has its own row at the foot of the rail.** The way in was a
  small gear in the accounts heading, easy to miss and easy to read as the
  accounts' own settings. `Ctrl+,` still opens it.
- **egui 0.38.** The UI toolkit moves up three releases. Buttons and
  selections are a little rounder and lists a little roomier; scroll areas
  rubber-band at their ends. The busy-loop fix Giverny carried for a
  minimized window is now upstream, and so is the end of the input-method
  echo. Building from source needs Rust 1.95 or later.
- **Idle means idle again on KDE Plasma.** With an input method running, such
  as Plasma's on-screen keyboard, a focused Giverny window drew 60 frames a
  second and kept a CPU core busy while nothing on screen changed. Each
  cursor position Giverny gave the input method came back as an empty
  composition event, and that event asked for the next frame. Giverny now
  ignores the echo.
- **A minimized window no longer keeps a core busy.** On Wayland, Giverny
  waited for a frame the compositor never sends to a minimized window by
  polling, flat out, until the window came back. It now sleeps until then,
  with a fix backported from eframe 0.38.
- **Starts on stock Fedora and KDE.** With none of the monospace fonts it
  looked for, Giverny panicked at launch. It now also tries Hack, Noto Sans
  Mono, Liberation Mono, Adwaita Mono and the FiraCode Nerd Font names, and
  failing all of them uses any monospaced font installed.
- **Claude Code's spinner draws on Fedora.** Without DejaVu, no fallback
  font had braille, so the spinner had no glyph. Adwaita Mono and Noto Sans
  Symbols 2 are now tried as fallbacks.
- **Codex usage keeps updating after a Node upgrade.** Launched from the
  desktop, Giverny could not find a Codex installed through nvm, and a path
  set in Settings broke when nvm removed that Node version: the meters froze
  on the last reading. Giverny now looks on PATH and then in the usual
  install folders, newest nvm version first, and uses that when the
  configured path no longer exists. Inside WSL it also asks an interactive
  bash, where nvm adds itself.

## v1.8.0 — 2026-11-17

- **Splits.** `Ctrl+Shift+D` and `Ctrl+Shift+S` split the terminal right or
  down, inside the same rail row. The row wears the most pressing state among
  its terminals, and each terminal has a header with its own. Move between
  them with `Ctrl+Shift+arrows`, resize with `Alt` added or by dragging the
  divider, and zoom one with `Ctrl+Shift+Z`.
- **Arrange splits with the mouse.** Drop a rail row onto the middle of
  another to split them together, or onto a terminal's edge to place it
  there. Drag a terminal's header to another edge to change the tiling, or
  onto another terminal to swap them. Unfold a split row in the rail and drag
  a terminal out to give it its own row again.
- **More windows.** `Ctrl+Shift+N` opens another window, for another monitor,
  and so does launching Giverny again while it runs, as a browser does.
  Every window's rail lists every row; a row shown in another window carries
  its number, and clicking it brings it over. A row's menu moves it to a new
  or existing window. `Ctrl+Shift+B` hides the rail in a window. Windows and
  what they show come back after a restart; where they sit on screen is left
  to the compositor, as Wayland requires.
- **Lower CPU use with many terminals.** Foreground commands are found with
  one process-table scan per refresh. Unchanged scrollback skips serialization
  as well as disk writes, including in background tabs. Hidden and scrolled-away
  cursors no longer schedule blink repaints.

## v1.7.3 — 2026-11-05

- New theme **red-rock**, from Mark Badolato's iTerm2-Color-Schemes
  collection: pastels on terracotta, a dark theme whose background is a colour
  rather than a tint of black.
- Fix the sidebar on macOS in light mode: it turned white under a dark
  theme's light text, so nothing in it could be read. The sidebar now follows
  Giverny's theme whatever the system's appearance.

## v1.7.2 — 2026-10-18

- Clearer rail status marks: idle agents use a filled dot, and the calm busy
  mark morphs from that dot to an open ring. Shells use matching filled and
  hollow squares to distinguish the prompt, running commands and exited tabs.
- Category working badges now include running shell commands and animate
  even when the group is collapsed. Disabling rail animation keeps the marks
  still. Thanks to [@theitush](https://github.com/theitush). (#24)

## v1.7.1 — 2026-10-18

- Fix a dead Claude conversation being adopted by a shell tab after a Linux
  or WSL reboot reuses its process ID. Registry checks now compare the
  process start time as well as its PID when Claude supplies `procStart`.
  Older Claude registry entries remain compatible. Thanks to
  [@theitush](https://github.com/theitush). (#22)

## v1.7.0 — 2026-10-17

- Codex CLI support alongside Claude Code: automatic installation/profile
  detection, tab state and attention notifications, saved conversation restore,
  and account usage meters. Compact meters show account names and the allowance
  windows each provider reports, with vertical provider labels shown only for
  detected accounts. Authentication stays in Codex; hook installation preserves
  existing configuration and requires review in Codex. See [setup](docs/codex-integration.md).
- Saved Codex tabs reconnect automatically when opened, including conversations
  retained by the shared daemon. Restore waits for shell startup and stops when
  you type; prompt and off modes remain available. (#18, #20)
- A calmer rail: category-coloured marks, squares for shells, slow breathing
  for working agents, clearer background activity and persistent unseen-finish
  ticks. Rail animation can be disabled, and Claude's title spinner glyphs are
  stripped by default. Compaction and stale registry updates no longer leave
  misleading activity indicators. (#16)
- Paste screenshots with Ctrl+V / Cmd+V. Images are saved as PNGs in private
  temporary directories and their paths are pasted into the terminal; copied
  text and files retain precedence. WSL can read images from the Windows
  clipboard, and stalled clipboard reads time out. (#17, #18)
- Ctrl+click opens the complete URL across terminal soft wraps, including when
  part of the link is in scrollback. Unicode and terminal resize preserve link
  hit positions; real newlines keep separate links apart. (#19)
- The WSLg slow-mode notice offers `wsl --shutdown` without administrator
  privileges first, followed by the service restart if needed, with separate
  copy buttons. (#15)
- Updates restart Giverny after installation finishes, and the welcome screen
  shows the complete wrapped changelog. (#18)

The rail, screenshot-paste and WSLg notice improvements were contributed by
[@theitush](https://github.com/theitush) in #15, #16 and #17.

## v1.6.0 — 2026-10-14

The second-launch raise, the tab walk and every fix below but the last are
[@theitush](https://github.com/theitush)'s, merged from #13 and #14.

- Launching Giverny while it is already running brings the open window to the
  front. Before, it opened a second window that never got hook events, so it
  showed no live Claude states. `GIVERNY_SECOND_WINDOW=1` still opens one, and
  a build started with `GIVERNY_NO_ACCOUNT_SETUP=1` opens alongside. Linux and
  macOS; Windows is unchanged.

- Ctrl+Tab and Ctrl+PageUp/PageDown start only the tab you stop on. A restored
  tab you pass over shows its saved output, dimmed, instead of starting a
  shell and a `claude --resume` just for being looked at.

- A Claude tab whose subagents are still running after its turn ends shows the
  background dots, not the idle ring, until they finish.

- After an early usage reset the meter stays at the new number. Sessions that
  had not asked since used to push it back to the old one.

- Right after `/compact` the status line estimates the new context. `session:`
  shows it as `~<n>` until the next reply, where it used to keep the figure
  from before the compaction, and the cold-cache warning counts what the
  compacted context will cache again.

- WSLg: when a resume from sleep leaves the window missing, Giverny maps it
  again, and if Windows still does not show it, restarts WSLg's own display
  client. It does this at most twice before waiting for the window to come
  back, logs each step to `giverny doctor`, and `GIVERNY_WSLG_WATCHDOG=0`
  turns it off. When WSLg starts without its shared memory, which makes typing
  lag, the rail says so and gives the fix. A Giverny started from inside
  Giverny stays on OpenGL, where it used to crash on an inherited d3d12
  driver.

- Run from inside a Claude session, `giverny --version` and the commands
  Claude Code runs for hooks and the status line no longer print "cleared N
  inherited Claude session marker(s)".

## v1.5.0 — 2026-10-12

Tab closing, the status line refresh and the prompt bar fixes are
[@theitush](https://github.com/theitush)'s, merged from #6 to #9. The two
macOS fixes are [@nirshabi10](https://github.com/nirshabi10)'s, merged from
#10 and #11.

- Hebrew reads right to left. A row runs in the direction of its first
  letter, so a Hebrew answer sits against the right edge with its English
  terms, paths and numbers in reading order, and a sentence Claude wrapped
  keeps its direction on the next row. Clicks, selection and links land on
  the letter under the pointer. Hebrew is drawn in Cascadia Mono's Hebrew,
  which ships with Giverny, unless your font has its own.

- The prompt bar shows only what you typed. A message from another Claude
  session, a coordinator or a channel no longer shows as your prompt, and
  something you pasted that opens the way those do stays in the history read
  back from the transcript. `claude -c "go on"` now reads the earlier turns
  back, a tab with two sessions under its shell holds the newer one instead
  of switching every second, and a prompt that arrives while the transcript
  is being read is neither lost nor counted twice.

- Closing the active tab goes back to the tab you were on before, the one
  Ctrl+Tab would switch to, rather than its neighbour in the rail. The tab it
  lands on counts as seen, and closing the tab a Ctrl+Tab switch is
  previewing goes back to where the switch started.

- The status line's cold-cache warning now shows on an idle session. Giverny's
  status line asks Claude Code to re-run it every 30 s. A `refreshInterval`
  you set on it yourself is kept, and existing installs get it on first
  launch.

- On a Mac without the Linux fonts Giverny looks for, Claude's select prompts
  draw their pointer, checkboxes and ticks. They drew as blank cells. Windows
  falls back to Segoe UI Symbol for the same glyphs.

- On macOS, pasting files copied in Finder types their paths, as dropping
  them does, so Claude can attach a copied screenshot. Before, it typed the
  file's name with no folder or extension.

- A status line of yours whose command mentions giverny, like a script under
  `~/giverny-tools/`, is no longer replaced with Giverny's at startup.

## v1.4.0 — 2026-10-10

The prompt bar is [@theitush](https://github.com/theitush)'s, merged from #5.

- A Claude tab keeps the prompt of the turn you are reading in view. Once a
  long answer scrolls it off the top, a one-line bar over the top row shows
  it, and goes when the prompt is back on screen. Click the bar to read the
  whole prompt. It follows Claude Code's fullscreen view and the terminal's
  own scrollback, and a session resumed or adopted after a restart has its
  prompts read back from the transcript. Only what you typed shows:
  interrupted turns, background-task notifications and subagent hand-backs
  do not.

- A click on something drawn over the terminal no longer reaches the program
  under it. With mouse reporting on, as in Claude Code's fullscreen view, a
  click on an overlay also moved Claude's view.

- Updating from the rail shows the install while it runs, and leads to its
  tab. If the install ends without replacing the binary, the update button
  comes back, and the restart button pulses once there is a new version to
  restart into. Before, the rail went blank between the click and the new
  binary landing. Run in a terminal, the installers draw Giverny's wordmark
  and one line per step. Piped, logged or under `NO_COLOR`, they print the
  same plain lines as before.

## v1.3.0 — 2026-10-09

All of this is [@theitush](https://github.com/theitush)'s, merged from #3.

- Claude's hooks and status line no longer go stale when Giverny moves. Each
  account's `settings.json` used to name the running Giverny's own path, so a
  rebuild, a second build or a reinstall rewrote it, and sessions already
  running kept calling the old binary. They now name one link,
  `<giverny config dir>/bin/giverny`, that each Giverny points at itself when
  it starts. Existing installs move to the link once, on first launch. The
  "restart claude for live states" line now appears only after hooks are
  installed for the first time, and goes once the sessions that predate them
  have ended. A test build started with `GIVERNY_NO_ACCOUNT_SETUP=1` leaves the
  link and every account alone, and a link left pointing at a deleted build is
  taken back within seconds.

- On Windows, hook and status-line commands are written with forward slashes.
  Claude Code runs them through Git Bash, which read `C:\Users\…` as
  `C:Users…`, so they never ran.

- Each tab can keep its own shell history, restored with the tab:
  `behavior.history_per_tab`, off by default, under Settings → Terminal. Works
  with bash, zsh and fish, without touching your rc files, and nothing leaks
  into shells started from the tab. `behavior.history_also_shared` also
  appends each command to `~/.bash_history` (bash only).

- One bad line in `config.toml` costs that line, not the file. An unknown key
  (a typo, or a setting from a newer version) is logged and skipped, and a
  wrong-typed value keeps its previous value. Before, either one put every
  setting back to its default. A hot reload of a file that doesn't parse keeps
  the running settings, and a file that exists but can't be read is no longer
  overwritten with the template.

- `giverny <word>` with a word it doesn't know prints usage and exits, instead
  of opening a window. Flags and paths still open one.

- The status line's `session:` count keeps what was spent before each
  `/compact`, as `session: 41.2k (+310.5k)`, and `total:` includes it.

- The status line can also warn in red when the prompt cache has gone cold,
  with how many tokens the next message will cache again. It only shows if
  Claude Code redraws the status line while the session is idle, which
  Giverny does not set up yet.

- Smaller fixes. Ctrl+click opens links and files under WSL. The terminal
  takes the keyboard back after a click on the rail, the taskbar or a header
  button. Settings reopens on the section you last viewed. A restored tab's
  dot stays dim until its shell has started.

## v1.2.1 — 2026-10-07

Both fixes are [@theitush](https://github.com/theitush)'s, from running the
native Windows build.

- On Windows, Giverny draws through DirectX 12 rather than Vulkan. wgpu offers
  Vulkan first, and Intel's Vulkan driver made the window flicker as the mouse
  moved over it. Where DirectX 12 has no GPU adapter, the old choice stands,
  and `WGPU_BACKEND` still decides when it is set.

- A Claude config directory that was opened but never logged in is no longer
  an account. A Windows Claude Code closed at the login prompt leaves
  `C:\Users\<you>\.claude` behind, and the rail showed it as `@.claude` with no
  usage, above the real accounts in WSL. A directory now counts when it has a
  login or a transcript. Directories you name yourself (`CLAUDE_CONFIG_DIR`,
  `behavior.extra_profile_dirs`) are still shown either way.

## v1.2.0 — 2026-10-02

- A new theme, `catppuccin-mauve`: Catppuccin Mocha as the Colloid GTK theme
  wears it on GNOME, with mauve as the accent and Latte's near-white for text.

- `window.opacity` (0.5-1.0, default 1.0) lets the desktop show through the
  terminal and the rail. Only backgrounds go see-through: text, the cursor,
  selections, search matches, images and cells a program colours stay solid,
  and so do menus, popups, the palette and the settings screen. At 1.0 nothing
  changes, and no transparent window is asked for. Going between 1.0 and a
  lower value needs a restart; below 1.0 it changes live. The window stays
  solid, with a line in the log saying why, on WSLg, on X11 without a
  compositing manager, on an OpenGL framebuffer without alpha, and where wgpu
  cannot composite premultiplied alpha. On GNOME, which does not blur behind
  windows, 0.90-0.95 keeps text readable over a busy wallpaper.

## v1.1.0 — 2026-09-28

Most of this release is [@theitush](https://github.com/theitush)'s, from running
Giverny all day under WSLg.

- Giverny asks for far fewer frames. A focused terminal repainted the whole
  window five times a second forever just to blink the cursor, and any working
  Claude tab repainted it eight times a second whether or not that tab was on
  screen. Now the cursor wakes only at the blink's edges and stops blinking
  after 15 seconds, each animation asks for its own frames and only while it is
  on screen, and terminal output is drawn at once for a second and a half after
  you type and paced after that. An idle window stops repainting altogether. On
  a software renderer a busy tab in the background went from 80% of a core to
  35%.

- Under WSLg, Giverny draws on the GPU. WSL's GPU has no DRM render node, so
  Mesa falls back to drawing every frame on the CPU. Mesa's `d3d12` driver
  reaches the Windows GPU through `/dev/dxg`, but only when named, and naming a
  driver that cannot start takes EGL down with it. So a child process tries it
  first on a windowless context, clears a framebuffer to a known colour and
  reads every pixel back — some Windows GPU drivers start fine and then return
  black. Only then does the window open on it. `GIVERNY_GPU=software` keeps
  Mesa's own choice.

- Under WSLg, Giverny no longer takes the session down with it. WSLg's
  compositor segfaults when a Wayland client grows a buffer pool while its
  buffers are on screen, which is what window decorations do on a resize. The
  window opens on XWayland there instead, and draws its own Windows 11 style
  caption, since Weston frames X11 windows with a caption at the wrong scale.
  Maximise lays the window over the monitor's real work area.

- The interface zoom (Ctrl +/-) is remembered between runs. Only the terminal
  font size ever was, so every restart put the rail back to 1.0.

- The usage bar stops cycling. v1.0.4 was meant to fix this and did not: it
  decided two readings were the same window by comparing reset times exactly,
  when the status line writes whole seconds and the cache writes microseconds.
  A window is now recognised across both spellings, and a reading from a
  session that has been idle — every `claude` pushes the percentage its own
  last request was answered with — no longer reads as a new window.

- Claude Code's status line shows what the session has spent: `session`, and
  `subagents` and `total` when there are subagents.

## v1.0.4 — 2026-09-17

- A usage bar stops jumping backwards. The percentage has two sources: the
  status line, which reports the turn Claude is in, and the `/usage` cache,
  which holds whatever was last fetched — possibly minutes earlier, and then
  written with a fresh timestamp. Taking whichever was sampled most recently
  meant the bar swapped between two numbers, 90 and 99 and back. Within a
  window usage only ever climbs, so the bar does too, and it starts again when
  the window does.

## v1.0.3 — 2026-09-17

- The background list holds agents that are actually running. A `state.json`
  outlives the process that wrote it, so the list filled up with agents that
  had finished, crashed, or were last seen days ago, each row still claiming to
  be working. Only an agent the daemon is running a live worker for is listed
  now.

- An attached agent opens in a category that has something to do with it: one
  already working in the agent's directory, else one named after that
  directory, instead of wherever you happened to be looking.

- Clicking an agent whose conversation is no longer on disk says so in the tab,
  instead of opening a terminal with nothing in it.

## v1.0.2 — 2026-09-17

- A background agent that has finished drops out of the rail. Claude Code keeps
  its state file for as long as it likes, so the list grew by one every time an
  agent completed, until the ones still running sat below the ones that stopped
  days ago. The list is what still wants watching.

## v1.0.1 — 2026-09-17

- The update button works on Windows. It ran the installer for the platform
  Giverny was *built* for, in whatever shell the tab happened to open, and on
  Windows a tab opens a WSL shell by default: bash was handed a PowerShell
  one-liner and said "command not found". Running the unix installer there
  would have been worse, fetching a Linux build into the WSL home and leaving
  the Windows Giverny it meant to update untouched. A Windows build now crosses
  back to Windows to update itself, from a WSL shell, cmd or PowerShell alike.

## v1.0.0 — 2026-09-17

- A welcome screen, in a tab of its own: the mark, the name, and where to find
  people. It is printed into the terminal rather than typed at the shell, so it
  leaves nothing in your history, and the links are real hyperlinks you can
  click.

- After an update, the same screen says which version you came from and lists
  what changed in between, read from the changelog compiled into the binary.

- Two places to find other people, in the welcome screen and in settings →
  about: the support group at https://t.me/givernysupport and the announcement
  channel at https://t.me/givernyapp.

## v0.8.3 — 2026-09-16

- Giverny notices a new release while it is open. The check ran once, at
  startup, and no more than once a day, so a release published this morning
  went unmentioned until some restart days later. It now asks once an hour for
  as long as the window is open.

- The offer is a button across the rail, not a line of 10px text in a rail
  already full of small text.

- Once the installer has replaced the binary, the banner turns into "restart to
  finish". One click hands over to the new version: tabs come back where they
  were, and the Claude sessions in them resume.

## v0.8.2 — 2026-09-16

- The settings screen wraps a list of choices onto as many lines as it needs.
  Thirteen themes did not fit on one, and the ones past the window edge could
  not be seen or clicked.

## v0.8.1 — 2026-09-16

- A session stopped by the usage limit starts again when the window actually
  reopens. Giverny read that moment from Claude Code's on-disk cache alone,
  which is the one source that cannot be trusted here: refreshing it means
  running `claude` against the very account that is out of limit. The status
  line carries the same moment and keeps arriving, so it is read first now, the
  cache behind it.

- A tab whose account Giverny could not name waited forever. It now wakes on
  the first window any account has coming, which beats waiting for a time that
  will never arrive.

- A session stopped by the *weekly* limit no longer wakes every five hours to
  hit the same wall. Whichever window is actually out is the one waited on.

## v0.8.0 — 2026-09-16

- Six new dark themes: **rouen**, **phosphor**, **abyss**, **synthwave**,
  **workbench** and **riso**. Pick one in settings (Ctrl+,); they apply to open
  tabs straight away.

- Rouen follows the clock. It is Monet's Rouen Cathedral series as a theme, one
  façade in more than thirty lights: cool fog in the morning, gold at noon, rose
  in the evening, deep blue at night, each blending into the next so the screen
  never jumps. It checks the hour once a minute, idle or not.

- Phosphor puts everything on one amber ramp. A theme's sixteen colours are its
  own, but 24-bit colour goes straight past them, which is how Claude Code draws
  its diffs. So a theme can now say that colour from outside the palette keeps
  its brightness and loses its hue: a red diff and a green one stay two bands,
  in amber.

- Category colours come from the theme. They were a fixed set of Monet garden
  hues, so Gruvbox, Nord, Tokyo Night and Catppuccin all had a rail painted in
  another theme's pastels. The plain-shell dot was hardcoded Monet green too.
  Monet-dark is unchanged apart from its rose category, which no colour slot
  holds exactly and which is now a shade cooler.

- A theme can name its own accent, instead of the chrome always taking the
  bright cyan. Workbench's accent is Amiga orange.

- Hint text stays readable on every rail. Paths and keys sit 45% of the way from
  the text colour to the background, which on a light background, or a rail that
  is itself a colour, was too faint to read. It now stops stepping back when it
  reaches the point of being hard to read. Only monet-light changes.

## v0.7.8 — 2026-09-14

- The usage cache refreshes again, on every platform. Giverny asks Claude Code
  to refresh by running `claude -p /usage` with `CLAUDE_CONFIG_DIR` naming the
  account — and that variable also moves the file Claude Code keeps its state
  in, which is the file the usage cache lives in. For a default account that
  sent the fresh numbers *inside* `~/.claude`, while the bars kept reading
  `~/.claude.json` beside it, where a default account's cache actually lives.
  The refresh worked, reported success, and changed nothing anyone could see;
  the numbers only moved when Claude Code was run some other way. A default
  account is no longer named — not for the refresh, and not for a tab.

- `giverny doctor` prints the refresh command it would run for each account,
  and the file that command writes to.

## v0.7.7 — 2026-09-14

- A usage bar is red when the limit is nearly out, not when the cache last
  saw it nearly out. The percentage on screen comes from the status line push
  whenever the on-disk cache has fallen behind, but the colour was still the
  cache's severity, so a week 21% used came up red because the cache was
  holding the last thing it managed to fetch. A window is read from one source
  or the other, never half from each — and a cache still describing the window
  it is in keeps its say.

## v0.7.6 — 2026-09-11

- Claude resumes the conversation instead of opening at the first-run prompt.
  A command that opens an account names it in `CLAUDE_CONFIG_DIR`, and that
  variable also moves where Claude Code keeps its login — inside the directory
  instead of beside it. Naming a *default* account therefore hands Claude Code
  a path with no identity file in it, and it comes up as a fresh install that
  has never heard of the session it was told to resume. Giverny knew not to do
  that, but it asked the distribution where its home was to find out, and a
  distribution that is still starting does not answer in time. The answer now
  comes from the account directory itself, which needs nothing running.

- A distribution that was still starting when Giverny opened is asked again.
  Every answer it failed to give — its home, where `claude` is, which one is
  the default — was remembered as a fact for the rest of the run, so one slow
  morning meant no usage, no account, and tabs opening in PowerShell until
  Giverny was restarted. Only answers are kept now; silence is retried.

## v0.7.5 — 2026-09-10

- Usage bars say when the limit renews again. The countdown came from the
  cached `/usage` numbers, so on a machine where that refresh is failing — a
  Claude installed inside WSL, most of the time — the cache eventually claims
  the window already reset and the countdown disappears, while the percentages
  carry on updating from the status line. The status line carries the reset
  time too; Giverny now reads it, and prefers it over the cache, which is the
  fresher of the two anyway.

- A plain shell is a green dot again. Greying it out made the rail calmer and
  also made a live shell look like nothing at all.

## v0.7.4 — 2026-09-10

- A tab inside WSL shows what Claude is doing, instead of reverting to "no
  Claude" five seconds after every turn. Registry entries were matched to tabs
  by process ancestry alone, and for a session inside a distribution that can
  never match: the entry carries a Linux pid, the tab's shell is a `wsl.exe` on
  the Windows side. So no tab there was ever "seen in the scan", and the rule
  that clears state for a session that has genuinely gone took every tab with
  it between turns. Entries are matched by conversation as well now — the hooks
  say which tab holds which session, and the registry says which session an
  entry is.

## v0.7.3 — 2026-09-10

- A tab shows a tick while it is working, no longer. Giverny listens for tool
  calls now, which is the only thing that says "still working" during a turn
  nobody prompted — a session carrying on after a permission was granted, or an
  agent running itself. Before that, a tab kept whatever the last turn's `Stop`
  left on it until someone looked at it. Existing installs are updated in
  place: the consent was given, the list of events has changed.

- A plain shell is a quiet grey dot, not a bright green one. Most tabs are
  plain shells most of the time, and a rail full of green says nothing while
  drowning the three marks that mean something.

- Tabs sit to the right of the category they are under. They started to the
  left of it, which reads as a list that has lost its heading.

- Categories can be dragged into any order, the way tabs already could.

## v0.7.2 — 2026-09-09

- A session stopped by a usage limit can pick itself up when the window
  reopens. Nothing reports that reason — the `Stop` hook is the one a finished
  turn sends, and the usage cache is a percentage with no opinion about why
  anything ended — so Giverny reads the message the tab has on screen at the
  moment it stops working, and takes the reset time from the account's own
  numbers rather than from the words in the message. The tab then says what it
  is waiting for and until when: `out of limit · resumes 20:15`.

  Carrying on is off by default (`claude.resume_after_limit`, settings →
  claude): it spends the new window without being asked. With it on, a session
  still sitting at its prompt is asked to continue; one that exited is resumed
  first. Either way a tab that has been typed in since it stopped is left
  alone — that one has an owner.

## v0.7.1 — 2026-09-09

- v0.7.0 shipped without a Windows binary: its taskbar code had never
  compiled, and the release went out on a CI result read off the previous
  commit. v0.7.0 is marked as a pre-release so nothing updates into it; this is
  the same release with the Windows build fixed, plus the macOS dock badge.

## v0.7.0 — 2026-09-09

- A tab that wants you says so outside the window. The window title carries the
  count — what a hover over the taskbar button shows, and what Alt-Tab shows —
  and the first tab to want anything asks the desktop for attention: a
  highlighted taskbar button on Windows, a bouncing dock icon on macOS, an
  urgency hint on Linux. On Windows it also wears a mark: an amber dot in the
  corner of the taskbar button, which stays until nothing is waiting, rather
  than ending at the next click.

## v0.6.18 — 2026-09-08

- Closing waits for a tab, but not forever. Each tab's io thread was joined
  with no timeout on the way out; one blocked writing to a pty whose child has
  stopped reading never returns, so the window stayed open until someone
  force-killed it — which is where the "last run did not shut down cleanly"
  on the next launch comes from. Half a second each, then the process leaves
  without it.

## v0.6.17 — 2026-09-08

- The Windows executable carries its icon. The window icon was set at runtime,
  but Explorer, the taskbar and a Start-menu shortcut read a resource inside
  the `.exe` and nothing else — so before opening the app, every Windows user
  saw the generic "unknown program" square.

- The session registry is read on a worker. Two full scans a second happened on
  the UI thread — one for tab state, one to ask whether any session predates
  its settings file — and for an account inside WSL each of those is a file
  read across a share. With several agents running it was the difference
  between a window that paints and one that stutters.

## v0.6.16 — 2026-09-06

- A tab whose title is nothing but a path to a program is named after the
  program. Windows names a console after the command line that opened it and
  ConPTY forwards that, so every PowerShell tab called itself
  `C:\WINDOWS\System32\WindowsPowerShell\v1.0\powershell.exe` — a rail's
  width of path saying one word. Now `powershell`. A title with anything else
  in it is left alone.

- Restoring a program a tab was running works on Windows. The check that
  matches a remembered command against the restore list split paths on `/`
  only, so a `\`-separated Windows command never matched anything on it.

## v0.6.15 — 2026-09-06

- Opening Giverny from the Start menu no longer leaves a console window beside
  it. The binary is console-subsystem — `giverny doctor` and the hook
  entrypoints have to be able to print — so Windows made a console for it,
  filled it with log lines, and closing it killed the app. It now lets go of a
  console that exists only because Windows made one, and keeps the one it was
  launched from: the two differ by how many processes are attached.

## v0.6.14 — 2026-09-06

- Shift+Enter is a newline on Windows again. It only ever was one through the
  kitty keyboard protocol, and on Windows the child sits behind ConPTY, which
  re-renders its output instead of forwarding it — the sequence that turns that
  protocol on never reaches us, so no tab there is ever in kitty mode and
  Shift+Enter arrived as an ordinary submit. Without kitty it now sends `ESC
  CR`, which is what Claude Code's own terminal setup teaches other terminals
  to send, and what it reads as a newline.

## v0.6.13 — 2026-09-06

- Tab status marks are drawn rather than typed. The spinner and the
  background-shell mark were braille characters, and no font shipped with
  Windows has the braille block: every one of them rendered as an empty box.
  They are shapes now — a turning ring, a pennant, a tick, a hollow ring, three
  dots — which look the same on every machine because nothing looks them up.

## v0.6.12 — 2026-09-01

- The OpenGL fallback actually fires. v0.6.11 wrapped the event loop in
  `catch_unwind`, and there was nothing to catch: wgpu's surface failure panics
  and then panics again unwinding, and a panic while panicking aborts the
  process where it stands. The retry is decided in a panic hook now, which runs
  first, on the panicking thread, while the process can still do something.

## v0.6.11 — 2026-09-01

- Giverny opens on machines without a modern GPU. wgpu needs Vulkan, Metal or
  DX12; a machine with none of them — an Intel GPU from before 2013, a driver
  nobody has updated in a decade — got no window at all, just a panic about a
  surface validation error, which tells whoever is reading it nothing. Both
  renderers are compiled in now: wgpu as before, and when it fails to put a
  window on screen, Giverny relaunches itself on OpenGL, which those drivers do
  have. Nothing in the app knows the difference — every pixel is an egui mesh
  or texture either way. `GIVERNY_RENDERER=glow` picks it deliberately.

- `giverny doctor` describes the machine before the accounts on it. Run where
  Claude Code is installed but never signed in, it said "NO CLAUDE PROFILES
  FOUND — is Claude Code installed?" and stopped, having already found
  `claude.exe` and asked WSL what distributions exist.

## v0.6.10 — 2026-09-01

- Usage refreshes work when Giverny is started from a launcher, which is how
  it is started. `claude -p /usage` was run by name, so it was looked for on
  the `$PATH` of the process — and a desktop entry's environment is not a login
  shell's: `~/.local/bin`, where Claude Code's installer puts itself, is on
  every terminal's `$PATH` and no launcher's. The refresh failed once a minute
  with "No such file or directory" into a log nobody reads, and the meters sat
  on whatever Claude Code last wrote by itself, which on this machine was six
  days earlier. `claude` is now resolved by path — `$PATH` first, then the
  places its installers use, including nvm's per-version directories.

- A refresh that changes nothing is no longer reported as a success. A
  signed-out account prints its header, says nothing about limits, leaves the
  cache untouched and exits 0; that read as "usage refreshed" once a minute
  while a sixteen-day-old number sat on screen. The log now says the cache was
  untouched, and asks whether the account is signed in.

## v0.6.9 — 2026-09-01

- The hook installed for an account inside WSL is a command that distribution
  can run. It is this binary, named as WSL sees it, and the conversion asks
  `wslpath` — through a command line carrying a Windows path, backslashes,
  colon and all, which is the same rebuild that silently ate the directory
  sweep's script. When it failed, the code fell back to writing `C:\Users\…\
  giverny.exe relay` into a file only Linux reads: a hook that is installed,
  looks right, and can never run. Claude Code fired it on every session start
  and nothing ever reached Giverny — no session ids, no live states, nothing to
  resume. The path now travels in a file like the sweep script does, and falls
  back to the default mount point rather than to a drive letter. A stale
  command is already rewritten at startup, so this repairs itself.

- `giverny doctor` prints the command each account's hooks actually run, and
  says plainly when an account inside WSL has been given a Windows path.

## v0.6.8 — 2026-09-01

- `giverny doctor` prints its version, and whether a Giverny is running. Half
  of what it reports means the opposite depending on that: "0 tabs reported by
  the distribution" is the plainest fact in the world with the app closed, and
  the sweep failing with it open. It now says which, and says so loudly in the
  case that is a fault.

## v0.6.7 — 2026-09-01

- `giverny doctor` says what each saved tab would do when it is next opened:
  the conversation it has recorded, the account and directory it would resume
  in, and the command it would type — or which guard stops it. It runs the same
  plan the app follows rather than a second opinion about it, so "why did this
  tab not come back" is answerable without the app running, and answerable by
  the person it happened to.

## v0.6.6 — 2026-09-01

- A tab's conversation survives the app closing. Claude Code runs its
  `SessionEnd` hook on the way down, and when Giverny is the thing going down
  there is nothing listening: the relay spools the message instead. At the next
  launch the spool is drained and replayed — and the replay cleared
  `claude_session` on every tab that had one, seconds before those tabs were
  restored and asked what to resume. Nothing resumed, and nothing was logged,
  because a tab with no conversation is not an error. Spooled `SessionEnd`
  messages are ignored now: what ended those sessions was the app closing. A
  live one still clears, because that one means the user left.

- Queuing a resume says so in the log, so "it did not resume" is one line to
  read rather than four branches to reason about.

## v0.6.5 — 2026-09-01

- A tab inside WSL resumes its conversation again. Before restoring one,
  Giverny checks that the session is not already open somewhere else, and for
  an account inside a distribution that check had nothing real to go on: it
  used the registry file's freshness, and a file written seconds before the app
  closed reads as freshly written for two minutes afterwards — which is exactly
  when someone restarts. Every tab was told its conversation was live
  elsewhere, and none of them came back. The distribution is asked now instead:
  the sweep that already walks its `/proc` reports which pids exist, and the
  check reads that. Not knowing means "not running", because the alternative
  refuses to restore a conversation on the launch that wants it most.

## v0.6.4 — 2026-08-31

- Giverny starts on a machine with Docker Desktop installed. Account discovery
  asks each WSL distribution where its home is, during startup, and Docker
  Desktop installs two distributions of its own — asking one of those about
  itself while Docker is not running never returns. The window never opened,
  nothing was printed, and there was nothing to see: the hang was before the
  first log line. Docker's distributions are skipped now (they hold no home and
  no account), and every `wsl.exe` call has a six-second deadline and a kill
  behind it, so no distribution can hold the app hostage again.

## v0.6.3 — 2026-08-31

- Installing hooks no longer conjures a second, empty account. `~/.claude` was
  taken as an account for existing at all, and writing `settings.json` into it
  is what makes it exist — so on a machine whose Claude Code lives in WSL,
  setting the WSL account up created a Windows-side twin with no identity, no
  usage and nothing in it but our own file, sitting in the rail forever. The
  default directory now needs the same evidence as every other candidate,
  except when it is the only thing there is.

- Two sweeps moved off the UI thread: the one that finds each tab's repository
  and branch, and the one that watches the usage caches for being rewritten.
  Both walk directories that, for an account inside WSL, are on the far side of
  the distribution's share — where a stopped distribution turns a `stat` into
  a wait of seconds, twice a second, between two frames.

## v0.6.2 — 2026-08-31

- Usage numbers follow the cache instead of a timer. Claude Code rewrites the
  cache every time a session fetches usage; Giverny re-read it once a minute,
  so a number could sit a minute behind a file that already had the new one.
  The files are now checked for having been rewritten every couple of seconds —
  one `stat` per account — and re-read the moment they are.

- The panel always says how old the numbers are. It only said so past half an
  hour, which left the first half hour — the part anyone actually watches —
  with nothing to read. Amber once they are properly old.

- A finished tab is green, not cyan. Done and needs-you were a tick and a flag
  in two colours from the same family; they are now told apart by colour and
  by movement as well as by shape.

## v0.6.1 — 2026-08-31

- A tab inside WSL reopens where it was — actually, this time. The sweep that
  asks a distribution where its tabs are passed its script as an argument to
  `wsl.exe`, and a command line crossing that boundary is rebuilt on the way
  through: this one is quotes, newlines and `$` from end to end, and it came
  back empty every time on a machine where running the same script by hand
  worked. The script now travels as a file over the same share the account is
  read through, and is run by path. Nothing on the Windows side had ever
  learned a WSL tab's directory, so every tab reopened at `~`.

- A sweep whose thread died no longer stops every later one. It held the
  receiver until an answer came, and a thread that never answered left it held
  forever.

- `giverny doctor` prints what the sweep sees per distribution: the tabs it
  reports and where they are. Zero while Giverny is open, with tabs in that
  distribution, is the sweep failing.

## v0.6.0 — 2026-08-31

- The rail groups tabs by repository, as well as by category. Two segments at
  the top switch between them, and which one you left it in is remembered with
  the window size and the rail width. Repository groups are built from where
  the tabs are: named after the checkout, sorted by name, each keeping the same
  colour every launch, with tabs in no repository gathered at the end. Under a
  repository, a tab's path says where *in* the repository it is rather than
  repeating the name already on the header, and the full path is on the header's
  hover. Dragging tabs and adding categories stay in the categories view, where
  they mean something — a repository is a place tabs are, not one they can be
  put in. A "new tab" from a repository header opens in that repository.

- Every tab shows its git branch, not only the one you last looked at. The
  branch came from the same refresh that reads the active tab's directory out
  of `/proc`, so a tab that had never been focused had none. It is now read
  once per repository on the same sweep, which also gives a tab inside WSL a
  branch for the first time: its directory is a unix path, which Windows can
  only reach through the distribution's share.

## v0.5.7 — 2026-08-31

- Logging in inside a WSL tab works again. Giverny listed `CLAUDE_CONFIG_DIR`
  in `%WSLENV%` whether or not it was setting one, and a name listed there
  with nothing behind it does not arrive absent — it arrives empty. Claude
  Code saw `CLAUDE_CONFIG_DIR=` and took it at its word, so `/login` said
  "Login successful", wrote the credentials, and the next thing to look for
  them looked somewhere else: "Not logged in · Please run /login", forever.
  Only variables actually being set are listed now.

- An empty entry in an inherited `%WSLENV%` no longer becomes a variable.
  Windows Terminal exports a trailing colon, which the merge turned into a
  nameless entry.

## v0.5.6 — 2026-08-30

- A tab inside WSL now has a directory to remember. v0.5.5 taught tabs to
  reopen where they were, which did nothing, because nothing on the Windows
  side ever learned where that was: `/proc` is on the other side of the
  boundary, `wsl.exe`'s own working directory is not the shell's, and a WSL
  bash emits no OSC 7 unless something configured it to. The distribution is
  asked instead — every process Giverny starts carries `GIVERNY_TAB_ID` in its
  environment, so one `sh` per distribution reports where each tab's shell is.
  It runs every five seconds, off the UI thread, and costs nothing on a
  machine with no distributions.

## v0.5.5 — 2026-08-30

- A tab inside WSL reopens where it was, instead of going home every time. A
  WSL shell reports its directory over OSC 7 as the unix path it is, and every
  spawn threw that away: Windows cannot open `/home/x/proj`, so the tab fell
  back to the Windows home and the `~` on the command line sent it to the
  Linux home anyway. The remembered directory is now checked over the share
  and passed as `--cd` — checked because `--cd` on a directory that has since
  been deleted is a tab that does not open at all. A new tab opened from a WSL
  tab lands in the same directory, which is what it does everywhere else.

- The startup directory check no longer runs for a tab inside a distribution.
  It compared the shell's directory against the one it was spawned with, and
  across the boundary those are two different machines' answers: all it could
  ever do is type a Windows path at a bash prompt.

## v0.5.4 — 2026-08-30

- Windows tabs open again. v0.5.3 opened them with `wsl.exe -d <distro> ~`,
  and `~` is a shorthand rather than an argument: alone it means "start in the
  Linux home", but with `-d` in front of it wsl.exe reads it as the command to
  run, which bash expands and tries to execute — `/home/…: Is a directory`,
  then a dead tab. The distribution is only named when it is not the default
  one, and naming it now uses `--cd`, which is the documented flag for the
  same thing. A distribution whose name has a space is quoted, since arguments
  reach `CreateProcess` joined and unescaped.

- A session is no longer told the path of its own default account. Setting
  `CLAUDE_CONFIG_DIR` does more than point at a directory: it also moves where
  Claude Code keeps its identity, from beside the directory to inside it. A
  session handed the path of the account it would have picked anyway would
  have come up logged out, staring at a fresh login. Giverny says nothing and
  lets it find that account by itself; which account a tab is on now travels
  as `GIVERNY_PROFILE_DIR`, which changes nothing for Claude Code and is what
  hooks carry back out.

## v0.5.3 — 2026-08-30

- A Claude Code that lives inside WSL is a Claude Code Giverny can see. On
  Windows it is the normal setup — Giverny opens tabs in a WSL login shell,
  and everything the agent writes lands in that distribution's `~/.claude`,
  which is a different directory from the `~/.claude` on the Windows side that
  Giverny was reading. The account looked empty, the meters had nothing to
  show, and `claude -p /usage` had no program to run: "usage refresh skipped:
  claude is not on %PATH%".

  Accounts inside distributions are now found by asking `wsl.exe` what it has
  and each distribution where its home is, and read straight off
  `\\wsl.localhost\<distro>\home\<user>\.claude`. Refreshing runs `claude`
  inside the distribution. Hooks and the statusline install a command the
  distribution can execute — this binary, through `/mnt/c/…`, asked of
  `wslpath` rather than assumed — and the tab identity crosses both ways
  through `%WSLENV%`, so a hook fired in WSL reaches the Windows app and lands
  on the right tab. A tab whose category names such an account opens in that
  account's distribution, and sessions are named the unix path they can open
  while Giverny keeps storing the Windows one. Nothing to configure: update
  and the account appears.

  Still not the API. Usage comes from Claude Code's own cache, refreshed by
  asking Claude Code — no credential is read and no request is made, which
  stays true whichever side of the boundary the account is on.

- The identity file is found by layout rather than by whose home it is. A
  directory named `.claude` keeps it beside itself (`~/.claude.json`); a named
  `CLAUDE_CONFIG_DIR` keeps it inside. The rule was "is this exactly my own
  `~/.claude`", which no account inside WSL can ever be. The order is deliberate
  where both files exist: a home that once ran with `CLAUDE_CONFIG_DIR` pointed
  at its own `~/.claude` has an inner file left over and months stale.

- Session liveness for an account inside WSL is the registry file's own
  freshness, not its pid. The pids in it are another machine's, and a
  collision with a Windows pid is enough to refuse to restore a tab.

- Picking a tab leaves the settings screen and the key list. They take the
  terminal's place, so clicking a tab in the rail with either open looked like
  a click that did nothing, and the only way out was the button that opened it.

- `giverny doctor` reports the WSL side: every distribution, the `claude` it
  found there, and the account directory.

## v0.5.2 — 2026-08-30

- The shell a tab opens on Windows is a setting, `behavior.windows_shell`:
  `auto`, `wsl`, `powershell` or `cmd`. `auto` still prefers a WSL login
  shell, which is where Claude Code and unix tooling usually live — but only
  when a distribution is actually installed. `wsl.exe` ships with Windows
  whether or not there is anything behind it, so the old check ("is wsl.exe on
  %PATH%?") was true on machines with no distribution at all, and those tabs
  opened onto "no installed distributions" instead of a shell. It now asks WSL
  what it has, once per run, and falls back to PowerShell when the answer is
  nothing. A machine with both can be told which one it wants.

- `Ctrl+Tab` switches between tabs by when you last used them, not where they
  sit in the rail: one press is "back to the tab I came from", and holding
  `Ctrl` down while pressing it again keeps walking back through the ones
  before that, `Ctrl+Shift+Tab` forward again. The walk commits when `Ctrl`
  comes up, and only the tab it lands on moves to the front of the order —
  stepping past a tab is not using it, so pressing twice always means two
  back. The order is kept with the tabs, so it survives a restart, and every
  way of changing tabs feeds it. `Ctrl+PageUp`/`PageDown` still walk the rail
  in order.

- Usage numbers refresh on Windows. Giverny asks Claude Code to update them by
  running `claude -p /usage`, and Rust resolves a bare program name on Windows
  by appending `.exe` and nothing else — no `%PATHEXT%` — so an npm-installed
  `claude.cmd` was never found and every refresh ended in "usage refresh
  skipped: program not found", leaving the meters on whatever the cache last
  held. The executable is now resolved here: `%PATH%` first, then `~\.local\bin`
  and `%APPDATA%\npm` for the window after an install, and a `.cmd` or `.bat`
  shim is run through `cmd /c`, which is the only way `CreateProcess` will run
  one. When there is genuinely no `claude` to run, the log now says so instead
  of naming a program it never names.

## v0.5.1 — 2026-08-18

- An out-of-memory kill in one tab no longer closes the whole terminal.
  Everything a tab starts — a shell, an agent, a dev server, a headless
  browser — runs inside the systemd scope the launcher created for Giverny,
  and an app scope defaults to `OOMPolicy=stop`: when the kernel's OOM killer
  takes any process in it, systemd stops the entire unit, so Giverny is handed
  a `SIGTERM` and every other tab dies for the sake of the one process that
  was picked. `install-desktop` now writes a drop-in that sets
  `OOMPolicy=continue`, which leaves the rest of the scope alone. The one-line
  installer already runs that command, so updating is enough; from a source
  build, run `giverny install-desktop` once. `giverny doctor` prints the
  policy actually in force, and a scope still set to `stop` says so in the log
  at startup. Linux only: there is no scope to stop on macOS or Windows.

## v0.5.0 — 2026-08-12

- Scrollback is saved while the app is running, not only as it closes. It was
  written in one place, on the way out, so the exits that skip that code —
  a kill, an out-of-memory, a compositor that takes the session with it — came
  back showing whatever the tab held at the last clean quit. One tab is now
  snapshotted every couple of seconds, the one longest without, skipping any
  whose screen has not changed. A kill costs a tab a minute of output.
- `SIGTERM`, `SIGINT` and `SIGHUP` shut down the way closing the window does.
  Nothing was listening for them, and systemd stops the app's scope with
  `SIGTERM` at logout, so an ordinary end of session skipped every write the
  shutdown path makes.
- The clean-shutdown marker is true. It was set unconditionally by a path that
  also runs when the event loop errors out, so losing the compositor recorded
  itself as an ordinary quit; a start that finds the previous run unclean now
  says so.

- A tab whose conversation was never recorded recovers it from the command it
  remembers. `claude --resume <id>` names its own conversation, and that was
  the one place a crash left the id written down — sitting in the tab's saved
  foreground command, ignored. It is adopted onto the tab, so the next save
  has it whether or not the resume runs.

- Typing through an input method works. Hebrew, Arabic, CJK — anything the
  platform IME composes — arrives as an IME commit rather than a text event,
  and the terminal matched only text: every composed character was dropped on
  the floor. Pre-edit is still not forwarded, since the composition is not
  final and the program on the other end of the pty owns the line.
- Hebrew and Arabic are legible. DejaVu Sans *Mono* covers neither, so both
  fell through to the proportional DejaVu Sans and were drawn into monospace
  cells. Script-specific faces (Miriam Mono CLM, Noto Sans Hebrew, Noto Naskh
  / Sans Arabic) are now tried first; they can only serve the scripts they
  cover, so nothing else changes.

- Ctrl+click opens a link once. Giverny opened what was under the pointer and
  then forwarded the same click to the program, and Claude Code opens
  hyperlinks itself (`onHyperlinkClick` → `xdg-open`) — so two browser tabs.
  Ctrl over a path or URL now claims the pointer: the click is ours, and no
  longer reported to the application.

- Tabs remember the conversation they are holding even when it started before
  hooks were installed. `tab.claude_session` — the thing restore resumes — was
  written only by the `SessionStart` hook, so a session already running when
  hooks landed was never recorded, and came back after a restart as a plain
  shell. The registry names that session every second and the rail was showing
  it the whole time; now it is saved too.

- A new tab opens the category it lands in. Creating one in a collapsed
  category left the rail with no selection anywhere while you typed into it,
  since the new tab is the active one. Applies to `+` on a collapsed header,
  `Ctrl+Shift+T` into a collapsed active category, and attaching to a
  background agent.

- Two Claude settings (settings → Claude):
  - **start Claude in auto mode** writes `permissions.defaultMode = "auto"`
    into each account's `settings.json`. Claude Code's own setting, so it
    applies however you start a session — typed, resumed, or attached — not
    only to ones Giverny launches. Turning it off removes the key again, and
    refuses to touch a mode you set by hand.
  - **resume conversations whole** answers Claude Code's "Resume from summary
    (recommended)" / "Resume full session as-is" prompt with as-is, every
    time. It appears for a session over 70 minutes old and 100k tokens, and
    both thresholds come from the environment, so tabs are spawned with them
    out of reach rather than the prompt being answered for you.

- A background shell no longer reads as Claude working. Claude Code publishes
  four session statuses — `busy`, `shell`, `idle`, `waiting` — and its own
  session list counts `shell` as working. Measured against a live session,
  `busy` holds through minutes of back-to-back tool calls, so `shell` does not
  mean "running a command": it means a shell is still alive while the agent
  waits at its prompt, usually with a question for you. A tab in that state now
  shows a static ⠿ beside an idle marker instead of a spinner — animating it
  said "come back later" about the tab most likely to want you.
- A session blocked on the user (`waiting`) raises the attention flag. With no
  hook to report it — every session started before hooks were installed — it
  used to read as idle.
- A subagent finishing no longer ends the turn. `agent_completed` and
  `task_completed` fire mid-turn, while the main agent carries on with the
  result; they were treated as "the session finished" and stopped the spinner
  half way through the work. Only `idle_prompt` — or `Stop` — means the prompt
  is back.

## v0.4.0 — 2026-08-02

### Terminal
- Images. The kitty graphics protocol is implemented: transmit (inline base64
  or from a file), display, delete, and the support query programs use to
  decide whether to bother — PNG and raw RGB/RGBA, reassembled from the 4 KiB
  chunks real senders use. Not implemented: animation, shared memory, z-index,
  Unicode placeholders.
  Images are applied *mid-stream*, with the terminal advanced exactly as far as
  the escape and no further, so an image lands on the cursor the program left
  it on rather than wherever the following output ended up. They scroll with
  their text and are dropped once it leaves the scrollback.

- Hebrew and Arabic render the right way round. The grid keeps text in logical
  order — that is what programs read back — and rows containing RTL script are
  reordered for display with the Unicode Bidi Algorithm, the way VTE does it.
  Mixed lines only reorder the RTL run, and digits inside it stay readable. A
  row with no RTL character never reaches the algorithm, so Latin output costs
  one character test per cell. The cursor follows the reordering.
  Not yet: clicking or drag-selecting inside an RTL run maps to the wrong cell,
  because selection still works in logical columns.

- Dropping files into a tab types their paths, quoted for the shell and routed
  through the same sanitized, bracketed paste as Ctrl+V — a filename is
  untrusted input. It is how you hand Claude an image.
  It works on Wayland now, where it never did: winit 0.30 — the version egui
  pins — creates no `wl_data_device` at all, so a drag over the window was
  never offered to us. Binding a second data device is the obvious fix and is
  a trap: Mutter keeps one per client and evicts the old one, so ours would
  have taken the clipboard's selection events with it and paste would have
  stopped working — visible in `meta-wayland-data-device.c`, and on the wire
  under `WAYLAND_DEBUG=1`. The one device this process has belongs to the
  clipboard, so drags come from there: `vendor/smithay-clipboard` is upstream
  0.7.3 with the four drag handlers it leaves empty filled in.
  Because the drag is tracked here, we know where the pointer is: the tab
  under it highlights, and that is the tab the paths are typed into. X11 drops
  into the active tab, since winit reports no position there.

- `Ctrl+Shift+E` labels every path and URL on screen. A letter opens it;
  Shift+letter types it at the cursor. It reads the rendered screen, so it
  works inside a full-screen program like Claude — where the shell's own
  completion does not exist, because the shell is not running. Same detector as
  Ctrl+click. If there are more targets than labels it says how many were left
  out rather than quietly dropping them.

- OSC 8 hyperlinks are clickable. Ctrl+click already handled bare URLs and
  file paths in the visible text, but a link emitted as OSC 8 keeps its URL in
  the escape sequence and shows only a label, so there was nothing in the text
  to match — which is how Claude, `gh` and `ls --hyperlink` print links. The
  cell's link metadata is now consulted first, and hovering underlines the
  whole label rather than one word.

### Claude Code
- Background agents appear in the rail. Claude Code runs work with no tab —
  `/fork` into a background session, `run_in_background` commands, agents that
  outlive the session that started them — and until now the one Claude you are
  most likely to forget was the only one Giverny could not see. A BACKGROUND
  section lists them with the same grammar as tabs: spinner while working, ⚑
  when blocked, ✓ when done. Clicking one opens a tab attached to it, in the
  agent's own directory and account.
  A job whose state file says "working" but whose worker process is gone reads
  as *stale* rather than spinning forever.

### Fixes
- `Ctrl+C` interrupts again. egui-winit converts the platform clipboard chords
  into `Copy`/`Cut` events and returns without emitting the key, so on Linux and
  Windows — where that chord is `Ctrl+C` — nothing reached the child: no
  interrupt, and no copy either, since `Ctrl+Shift+C` was equally swallowed
  (auto-copy-on-selection hid that). Shift now separates them: `Ctrl+Shift+C`
  copies, `Ctrl+C` sends ETX, `Ctrl+X` sends CAN, and on macOS `Cmd+C` still
  copies.
- The rail's `+` and close buttons no longer sit under the scrollbar once
  there are enough tabs to scroll. egui's floating scrollbars are drawn over
  the last 10px of content; that width is now reserved when a bar is shown.
- `behavior.prefer_x11` runs Giverny under X11/XWayland on Linux. It was how
  drops used to arrive and is now rarely needed; if X11 turns out to be
  unavailable, Giverny restarts itself on Wayland rather than refusing to
  start.

## v0.3.0 — 2026-07-29

### Settings
- A settings screen (`Ctrl+,`), drawn over the terminal with the rail still
  visible. Search across every option, per-row reset, and each row labelled
  with its TOML key.
- Options are declared once and generate the screen, the commented
  `config.toml` written on first run, and [docs/options.md](docs/options.md).
  Tests fail if the three disagree.
- Edits are written back with `toml_edit`: your comments and layout survive.
- `F1` lists every key binding, from the same table the settings screen uses.
- Titles: `titles.strip_host_prefix` (on by default) drops the `user@host:`
  your shell puts in front of every title; `titles.shorten_paths` abbreviates
  all but the last directory. Both apply at display time, so toggling either
  updates existing tabs at once.
- Four more themes: Tokyo Night, Gruvbox, Nord, Catppuccin.
- The theme now colours Giverny's own chrome too — rail, settings, overlays —
  taking its accents from the theme's own ANSI palette. Picking Gruvbox used
  to recolour the grid and leave a Monet-blue rail around it.
- Settings → about links to the repo, and a ⚙ next to the accounts refresh
  opens settings without knowing the chord.
- Options that only load at startup (font family, extra account directories)
  say so once you change them, instead of looking like a row that does
  nothing.

### Not yet
Live theme preview on hover, chord hints in the command palette, key
rebinding, and theme files loaded from `~/.config/giverny/themes/`.
- Font size now lives only in `config.toml`. `Ctrl` `+`/`−`/`0` writes it
  there; a size saved by an older build is migrated on first run.

## v0.2.0 — 2026-07-29

Everything since the first release: installers, an update check, and the fixes
found by actually living in it.

### Install & update
- One-line installers for Linux, macOS and Windows. Prebuilt binaries for
  x86_64 Linux, both Macs, and Windows; arm64 Linux builds from source until
  the next release adds it.
- Giverny checks GitHub once a day for a newer version and offers a one-click
  update; `giverny update` does it from the shell. Opt out with
  `[update] check = false` or `GIVERNY_NO_UPDATE=1`.
- `giverny install-desktop` installs the icon and `.desktop` entry (needed for
  a proper taskbar icon on Wayland).

### Restore
- Tabs restart the full-screen program they were running (btop, k9s, lazygit…).
  Anything outside `behavior.restore_apps` is remembered but never re-run —
  replaying an arbitrary last command could deploy or delete something.
- Window size, maximized state and rail width reopen where you left them.

### Claude integration
- Usage refreshes on its own by asking Claude Code to update its own cache, so
  the meters no longer need you to run `/usage` by hand.
- Usage caches are read once a minute (immediately after a refresh), and each
  account has a backoff — an account with no readable cache used to retry
  forever.
- Claude session markers inherited from a parent Claude are scrubbed from tab
  environments; without this, tabs launched from inside a Claude session
  reported "Transcript saving is off" and silently could not resume.
- Resume runs in the directory the transcript recorded, not the tab's current
  one, which is why some resumes reported "No conversation found".
- A declined permission prompt no longer leaves the attention flag stuck.
- Hook and statusline paths self-heal after `cargo install` or a moved binary,
  and a second instance never steals a live instance's hook socket.

### Fixes
- Rail glyphs (spinner, flag, ✓) rendered as tofu boxes — egui's built-in
  fonts have no braille or symbol coverage; the terminal faces are now
  installed for UI text too.
- `doctor` and the statusline no longer assume Unix, so Windows builds.
- Release workflow creates the GitHub release before uploading to it.

### Not yet
Split panes, SSH/remote tabs, a plugin system, a settings screen, and hardware
passes on macOS and Windows.

## v0.1.0 — 2026-07-29

First public release. Built and daily-driven against Claude Code 2.1.220 on Linux.

### Terminal
- GPU-rendered grid on `alacritty_terminal` with a glyph atlas and integer-pixel cell metrics.
- Kitty keyboard protocol (Shift+Enter works in Claude with no `/terminal-setup`), synchronized output, bracketed paste with escape sanitizing, SGR/legacy mouse reporting, focus reporting, OSC 52 (store capped, reads denied).
- Selection with auto-copy (drag, double-click word, triple-click line), wheel scrollback, cursor blink, font zoom.
- Scrollback search (`Ctrl+Shift+F`) and Ctrl+click on URLs and file paths, including `file.rs:42`.

### Workspace
- Vertical rail of categorized tabs: colors, collapse, inline rename, drag-to-reorder across categories, context menus.
- Per-tab working directory, git branch, and Claude account.
- Everything persists across restarts and reboots, including scrollback (colors intact); shells respawn lazily on first focus.
- Fuzzy tab palette (`Ctrl+Shift+P`).

### Claude Code integration
- Live per-tab state: working spinner, needs-you flag with desktop notification, done marker; `Ctrl+Shift+A` jumps to the next tab that wants you.
- Hook relay (`giverny relay`) installed non-destructively into each profile's `settings.json`, with a registry-based fallback that needs no setup.
- Conversations resume on restore (`claude --resume`, correct directory and account, guarded against double-resume); past sessions browsable per tab.
- Multi-account usage meters read from Claude Code's own local files, refreshed live by an optional statusline. No API calls, no credential access.
- `giverny doctor` diagnoses the whole integration.

### Known gaps
- macOS and Windows compile in CI but have not had a real platform pass.
- No split panes, SSH/remote tabs, or plugin system.
