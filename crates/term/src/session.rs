//! `TermSession`: one tab's live terminal bundle — Term + io loop + channels.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;

use alacritty_terminal::event::Notify;
use alacritty_terminal::grid::Scroll;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Osc52, Term, TermMode, test::TermSize};
use alacritty_terminal::tty::Pty;
use crossbeam_channel::Receiver;
use parking_lot::RwLock;

use crate::io_loop::{IoLoop, LoopSender, Msg, Notifier, State, WriteBack};
use crate::proxy::{EventProxy, SharedTermState, TabEvent};
use crate::pty::{self, GridSize, SpawnCfg};
use crate::render::theme::Theme;
use crate::tee::Tee;

pub struct TermSession {
    pub term: Arc<FairMutex<Term<EventProxy>>>,
    pub events: Receiver<TabEvent>,
    pub shared: Arc<SharedTermState>,
    /// Shell process id (unix), for `/proc/<pid>/cwd` fallback tracking.
    pub child_pid: Option<u32>,
    /// Set once the user has interacted with this session (typing, clicks) —
    /// automated injections must stand down after that.
    user_input: Arc<AtomicBool>,
    /// Counts user interactions so the app can detect "typed since last frame".
    input_seq: Arc<std::sync::atomic::AtomicU64>,
    sender: LoopSender,
    notifier: Notifier,
    dirty: Arc<AtomicBool>,
    /// Bumped each time `dirty` is taken: [`Self::content_seq`].
    content_seq: AtomicU64,
    size: GridSize,
    handle: Option<JoinHandle<(IoLoop<Pty, EventProxy>, State)>>,
}

/// A session as another thread may use it: read the screen, write input.
/// Outlives the session harmlessly; writes then go nowhere.
#[derive(Clone)]
pub struct SessionHandle {
    term: Arc<FairMutex<Term<EventProxy>>>,
    shared: Arc<SharedTermState>,
    user_input: Arc<AtomicBool>,
    input_seq: Arc<AtomicU64>,
    sender: LoopSender,
}

impl SessionHandle {
    /// Changes whenever the screen may have ([`TermSession::snapshot_revision`]).
    pub fn revision(&self) -> u64 {
        self.shared.snapshot_revision.load(Ordering::Acquire)
    }

    pub fn mode(&self) -> TermMode {
        *self.term.lock().mode()
    }

    /// Write what a person typed: it counts as their input, so automated
    /// typing stands down, as for a key pressed in the window.
    pub fn type_bytes(&self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        self.user_input.store(true, Ordering::Release);
        self.input_seq.fetch_add(1, Ordering::Release);
        self.term.lock().scroll_display(Scroll::Bottom);
        let _ = self.sender.send(Msg::Input(bytes.into()));
    }

    /// The live screen, with up to `history` rows above it.
    pub fn screen(&self, history: usize) -> ScreenView {
        let term = self.term.lock();
        screen_view(&term, history)
    }
}

/// A screen as data: one string per row, styles as SGR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenView {
    pub cols: usize,
    pub rows: usize,
    /// How many of `lines` are scrollback above the screen.
    pub history: usize,
    /// A fullscreen program is drawing: there is no scrollback.
    pub alt_screen: bool,
    /// The cursor's index in `lines` and its column, unless hidden.
    pub cursor: Option<(usize, usize)>,
    /// Trailing blanks and blank rows at the bottom are dropped.
    pub lines: Vec<String>,
}

impl TermSession {
    /// This session for another thread.
    pub fn handle(&self) -> SessionHandle {
        SessionHandle {
            term: self.term.clone(),
            shared: self.shared.clone(),
            user_input: self.user_input.clone(),
            input_seq: self.input_seq.clone(),
            sender: self.sender.clone(),
        }
    }

    /// Spawn a tab. `preseed` is ANSI advanced into the terminal *before* the
    /// shell starts, verbatim: restored scrollback (from
    /// [`Self::snapshot_ansi`]) appears above the fresh prompt, colors intact,
    /// and re-wraps naturally at the current width; a welcome screen arrives
    /// the same way. What it says is the caller's business.
    pub fn spawn(
        cfg: &SpawnCfg,
        egui_ctx: egui::Context,
        theme: Theme,
        preseed: Option<&str>,
    ) -> anyhow::Result<Self> {
        let pty = pty::spawn(cfg, 0)?;
        #[cfg(unix)]
        let child_pid = Some(pty.child().id());
        #[cfg(not(unix))]
        let child_pid = None;

        let (tx, events) = crossbeam_channel::unbounded();
        let dirty = Arc::new(AtomicBool::new(true));
        let write_back = Arc::new(WriteBack::default());
        let shared = Arc::new(SharedTermState {
            snapshot_revision: AtomicU64::new(0),
            graphics: parking_lot::Mutex::new(crate::graphics::Graphics::default()),
            theme: RwLock::new(theme),
            size: RwLock::new(cfg.size),
        });
        let proxy = EventProxy::new(
            tx,
            egui_ctx,
            dirty.clone(),
            write_back.clone(),
            shared.clone(),
        );

        let term_config = Config {
            scrolling_history: 10_000,
            kitty_keyboard: true,
            osc52: Osc52::OnlyCopy,
            ..Config::default()
        };
        let term = Arc::new(FairMutex::new(Term::new(
            term_config,
            &TermSize::new(cfg.size.cols as usize, cfg.size.rows as usize),
            proxy.clone(),
        )));

        if let Some(dump) = preseed
            && !dump.is_empty()
        {
            use alacritty_terminal::vte::ansi::Processor;
            let mut parser: Processor = Processor::new();
            let mut guard = term.lock();
            parser.advance(&mut *guard, dump.as_bytes());
        }

        let tee = Tee::new(cfg.nonce.clone(), local_hostname());
        let io = IoLoop::new(term.clone(), proxy, pty, tee, write_back.clone(), true)?;
        let sender = io.channel();
        let notifier = Notifier(sender.clone());
        let handle = io.spawn();

        Ok(TermSession {
            term,
            events,
            shared,
            child_pid,
            user_input: Arc::new(AtomicBool::new(false)),
            input_seq: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            sender,
            notifier,
            dirty,
            content_seq: AtomicU64::new(0),
            size: cfg.size,
            handle: Some(handle),
        })
    }

    /// Write user input to the PTY.
    /// The user interacted with this session (typed, clicked) — automated
    /// injections (cwd fix, auto-resume) must stand down.
    pub fn note_user_input(&self) {
        self.user_input.store(true, Ordering::Release);
        self.input_seq.fetch_add(1, Ordering::Release);
    }

    pub fn had_user_input(&self) -> bool {
        self.user_input.load(Ordering::Acquire)
    }

    /// Monotonic count of user interactions; a change since the last frame
    /// means the user just typed here (used to clear attention markers).
    pub fn input_seq(&self) -> u64 {
        self.input_seq.load(Ordering::Acquire)
    }

    /// The shell's live working directory: `/proc` on Linux (cheap), and
    /// `sysinfo` elsewhere — this is what keeps tab paths and Claude resume
    /// targets correct as the user `cd`s around.
    pub fn proc_cwd(&self) -> Option<std::path::PathBuf> {
        let pid = self.child_pid?;
        #[cfg(target_os = "linux")]
        {
            std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
        }
        #[cfg(not(target_os = "linux"))]
        {
            use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
            let mut sys = System::new();
            sys.refresh_processes_specifics(
                ProcessesToUpdate::Some(&[Pid::from_u32(pid)]),
                true,
                ProcessRefreshKind::nothing().with_cwd(sysinfo::UpdateKind::Always),
            );
            sys.process(Pid::from_u32(pid))
                .and_then(|p| p.cwd().map(|c| c.to_path_buf()))
        }
    }

    pub fn write(&self, bytes: impl Into<std::borrow::Cow<'static, [u8]>>) {
        self.notifier.notify(bytes.into());
    }

    /// Whether a fullscreen program has the alt screen up.
    pub fn alt_screen(&self) -> bool {
        self.mode().contains(TermMode::ALT_SCREEN)
    }

    /// Current terminal mode (brief lock).
    pub fn mode(&self) -> TermMode {
        *self.term.lock().mode()
    }

    /// Resize grid + PTY when the geometry changed.
    pub fn resize(&mut self, size: GridSize) {
        if size == self.size || size.cols < 2 || size.rows < 2 {
            return;
        }
        self.size = size;
        *self.shared.size.write() = size;
        {
            let mut term = self.term.lock();
            term.resize(TermSize::new(size.cols as usize, size.rows as usize));
            self.shared.note_snapshot_change();
        }
        let _ = self.sender.send(Msg::Resize(size.into()));
        self.dirty.store(true, Ordering::Release);
    }

    pub fn size(&self) -> GridSize {
        self.size
    }

    /// Revision for persistence, including output in tabs never drawn.
    /// Read BEFORE `snapshot_ansi`: output arriving between the two may
    /// cause a redundant capture next time, but can never be marked saved
    /// without being included in the dump. Failed saves must not commit it.
    pub fn snapshot_revision(&self) -> u64 {
        self.shared.snapshot_revision.load(Ordering::Acquire)
    }

    /// Whether there is a cursor on screen for a blink timer to animate.
    pub fn cursor_on_screen(&self) -> bool {
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::vte::ansi::CursorShape;
        let term = self.term.lock();
        let content = term.renderable_content();
        let row = content.cursor.point.line.0 + content.display_offset as i32;
        content.mode.contains(TermMode::SHOW_CURSOR)
            && content.cursor.shape != CursorShape::Hidden
            && row >= 0
            && row < term.screen_lines() as i32
    }

    /// Serialize scrollback + screen to an ANSI dump for restore-time
    /// pre-seeding: logical lines (wrapped rows joined so they re-wrap at any
    /// width), styles re-emitted as SGR. `None` while on the alt screen
    /// (vim/fullscreen apps shouldn't persist).
    pub fn snapshot_ansi(&self, max_rows: usize) -> Option<String> {
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::index::{Column, Line, Point};
        use alacritty_terminal::term::cell::Flags;

        let term = self.term.lock();
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return None;
        }
        let grid = term.grid();
        let cols = grid.columns();
        let screen = grid.screen_lines() as i32;
        let history = (grid.total_lines() - grid.screen_lines()) as i32;

        // Last row worth saving: bottom-most screen row with content.
        let mut last = -1;
        for l in (0..screen).rev() {
            let has_content = (0..cols).any(|c| {
                let cell = &grid[Point::new(Line(l), Column(c))];
                cell.c != ' '
                    || cell.bg
                        != alacritty_terminal::vte::ansi::Color::Named(
                            alacritty_terminal::vte::ansi::NamedColor::Background,
                        )
            });
            if has_content {
                last = l;
                break;
            }
        }
        if last < 0 && history == 0 {
            return None;
        }

        let first = (-history).max(last - max_rows as i32 + 1).min(0);
        let mut out = String::with_capacity(64 * 1024);
        let mut style = SgrTracker::default();

        for l in first..=last {
            let line = Line(l);
            // Trim trailing cells that are blank in every respect.
            let mut end = 0;
            for c in (0..cols).rev() {
                let cell = &grid[Point::new(line, Column(c))];
                let blank = cell.c == ' '
                    && cell.bg
                        == alacritty_terminal::vte::ansi::Color::Named(
                            alacritty_terminal::vte::ansi::NamedColor::Background,
                        )
                    && !cell
                        .flags
                        .intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT | Flags::INVERSE);
                if !blank {
                    end = c + 1;
                    break;
                }
            }
            for c in 0..end {
                let cell = &grid[Point::new(line, Column(c))];
                if cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }
                style.emit_diff(&mut out, cell.fg, cell.bg, cell.flags);
                out.push(cell.c);
                if let Some(extra) = cell.zerowidth() {
                    out.extend(extra.iter());
                }
            }
            let wrapped = cols > 0
                && grid[Point::new(line, Column(cols - 1))]
                    .flags
                    .contains(Flags::WRAPLINE);
            if !wrapped {
                out.push_str("\x1b[0m\r\n");
                style = SgrTracker::default();
            }
        }
        out.push_str("\x1b[0m");
        Some(out)
    }

    /// The screen as the program drew it, for a parked tab's preview: the
    /// live screen whichever buffer is up, alt screen included (a fullscreen
    /// Claude or Codex draws there, and that is exactly what the preview has
    /// to show), the scroll position ignored. One row per line, styles as
    /// SGR, trailing blanks and blank rows at the bottom dropped. Rows are not
    /// joined across soft wraps: the preview replays them without autowrap
    /// (see [`crate::frozen`]), cut at its own width. `None` when the screen
    /// is empty.
    pub fn screen_ansi(&self) -> Option<String> {
        let term = self.term.lock();
        screen_ansi(term.grid())
    }

    /// One visible row as text (0 = top of the viewport).
    pub fn row_text(&self, row: u16) -> String {
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::index::{Column, Line, Point};
        let term = self.term.lock();
        let grid = term.grid();
        if row as usize >= grid.screen_lines() {
            return String::new();
        }
        (0..grid.columns())
            .map(|c| grid[Point::new(Line(row as i32 - grid.display_offset() as i32), Column(c))].c)
            .collect()
    }

    /// Resolve printed URLs and paths across soft-wrapped terminal rows.
    /// The span is the part on the hovered viewport row.
    pub fn click_target_at(
        &self,
        row: u16,
        col: u16,
        cwd: &std::path::Path,
    ) -> Option<(crate::search::ClickTarget, u16, u16)> {
        printed_target_at(self.term.lock().grid(), row, col, cwd)
    }

    /// The OSC 8 hyperlink at a screen cell, and the run of cells sharing it.
    ///
    /// A program that emits OSC 8 puts the URL in the escape sequence and only
    /// the label on screen — `click here`, or a shortened title. No amount of
    /// looking at the visible text finds it, so the cell metadata is the only
    /// place the link exists.
    pub fn hyperlink_at(&self, row: u16, col: u16) -> Option<(String, u16, u16)> {
        hyperlink_at(self.term.lock().grid(), row, col)
    }

    /// Visible screen contents as text (row-major, newline-separated).
    /// Diagnostics/tests; trims trailing spaces per row.
    pub fn screen_text(&self) -> String {
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::index::{Column, Line, Point};
        let term = self.term.lock();
        let grid = term.grid();
        let mut out = String::new();
        for line in 0..grid.screen_lines() {
            let mut row = String::new();
            for col in 0..grid.columns() {
                let point = Point::new(Line(line as i32), Column(col));
                row.push(grid[point].c);
            }
            out.push_str(row.trim_end());
            out.push('\n');
        }
        out
    }

    /// The rows on screen right now, top to bottom, scrollback position
    /// included: each row's text, and whether its first cell has a background
    /// of its own (Claude Code shades a sent prompt; its input box it does
    /// not).
    pub fn viewport_rows(&self) -> Vec<(String, bool)> {
        viewport_rows(self.term.lock().grid())
    }

    /// Whether every letter on row `row` of the view, from column `from` on,
    /// is drawn faint: dimmed, or in a mid grey. Programs draw hints and
    /// placeholders that way (Claude's `Try "…"`), and what was typed in
    /// neither. A row with no letters is faint too.
    pub fn faint_from(&self, row: usize, from: usize) -> bool {
        faint_from(self.term.lock().grid(), row, from)
    }

    /// Whether the view is at the live screen, not scrolled back.
    pub fn at_bottom(&self) -> bool {
        self.term.lock().grid().display_offset() == 0
    }

    /// Walk the rows above the top of the view, nearest first, at most `max`
    /// of them, until `found` returns something. Each row comes as its text
    /// and whether its first cell is shaded, as in [`Self::viewport_rows`].
    ///
    /// Only rows whose first character that is not blank is one of `starts`
    /// are read and handed over: the walk holds the terminal's lock, which
    /// the output parser needs, and most rows are told apart by a cell or two.
    pub fn find_above<T>(
        &self,
        max: usize,
        starts: &[char],
        found: impl FnMut(&str, bool) -> Option<T>,
    ) -> Option<T> {
        find_above(self.term.lock().grid(), max, starts, found)
    }

    /// Counts the changes to what the terminal shows, as the widget takes
    /// them to draw: output, a scroll, a resize. While it stands still, so
    /// does every row on screen and in the scrollback.
    pub fn content_seq(&self) -> u64 {
        self.content_seq.load(Ordering::Acquire)
    }

    /// Snap the viewport back to the live (bottom) position.
    pub fn scroll_to_bottom(&self) {
        self.term.lock().scroll_display(Scroll::Bottom);
        self.dirty.store(true, Ordering::Release);
    }

    /// Scroll the viewport by whole lines (positive = towards history).
    pub fn scroll_lines(&self, lines: i32) {
        if lines != 0 {
            self.term.lock().scroll_display(Scroll::Delta(lines));
            self.dirty.store(true, Ordering::Release);
        }
    }

    /// True when terminal content changed since the last call (consumes flag).
    pub fn take_dirty(&self) -> bool {
        let dirty = self.dirty.swap(false, Ordering::AcqRel);
        if dirty {
            self.content_seq.fetch_add(1, Ordering::AcqRel);
        }
        dirty
    }

    pub fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Release);
    }

    /// Ask the io loop to stop and join it.
    pub fn shutdown(self) {
        self.shutdown_within(std::time::Duration::from_millis(500));
    }

    /// [`Session::shutdown`], waiting up to `wait` for the io thread, which
    /// drops the pty and with it waits for the shell to exit. True when it
    /// did: the shell is gone, and has written whatever it writes on SIGHUP.
    pub fn shutdown_within(mut self, wait: std::time::Duration) -> bool {
        let _ = self.sender.send(Msg::Shutdown);
        let Some(handle) = self.handle.take() else {
            return true;
        };
        // Waited for, but not indefinitely. The io thread almost always
        // returns at once; an io thread blocked writing to a pty whose child
        // has stopped reading never does, and `join` has no timeout — so one
        // wedged tab held the whole window open until someone force-killed
        // it, which is precisely the unclean shutdown the next launch
        // complains about. The process is on its way out; a thread that will
        // not come is left behind rather than waited on.
        let (done, waited) = std::sync::mpsc::channel();
        let watcher = std::thread::Builder::new()
            .name("giverny pty join".into())
            .spawn(move || {
                let _ = handle.join();
                let _ = done.send(());
            });
        watcher.is_ok() && waited.recv_timeout(wait).is_ok()
    }
}

type Grid = alacritty_terminal::grid::Grid<alacritty_terminal::term::cell::Cell>;

/// The cell at `col` of `line`, unless it is the spacer a double-width
/// character leaves after it (or before it, wrapped to the next row): that
/// is no character of its own, and read as one, `❯ 日本語` came out as
/// `❯ 日 本 語`.
fn char_at(grid: &Grid, line: alacritty_terminal::index::Line, col: usize) -> Option<char> {
    use alacritty_terminal::index::{Column, Point};
    use alacritty_terminal::term::cell::Flags;
    let cell = &grid[Point::new(line, Column(col))];
    (!cell
        .flags
        .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER))
    .then_some(cell.c)
}

/// A cell that shows nothing: a space on the default background with no
/// line drawn through or under it.
fn blank_cell(cell: &alacritty_terminal::term::cell::Cell) -> bool {
    use alacritty_terminal::term::cell::Flags;
    use alacritty_terminal::vte::ansi::{Color, NamedColor};
    cell.c == ' '
        && cell.bg == Color::Named(NamedColor::Background)
        && !cell
            .flags
            .intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT | Flags::INVERSE)
}

/// One past the last cell of `line` that shows anything.
fn row_end(grid: &Grid, line: alacritty_terminal::index::Line) -> usize {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Point};
    (0..grid.columns())
        .rev()
        .find(|&c| !blank_cell(&grid[Point::new(line, Column(c))]))
        .map_or(0, |c| c + 1)
}

/// `line` with its styles as SGR, trailing blanks dropped, into `out`.
fn push_row_ansi(grid: &Grid, line: alacritty_terminal::index::Line, out: &mut String) {
    use alacritty_terminal::index::{Column, Point};
    use alacritty_terminal::term::cell::Flags;
    let mut style = SgrTracker::default();
    for c in 0..row_end(grid, line) {
        let cell = &grid[Point::new(line, Column(c))];
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        style.emit_diff(out, cell.fg, cell.bg, cell.flags);
        out.push(cell.c);
        if let Some(extra) = cell.zerowidth() {
            out.extend(extra.iter());
        }
    }
    out.push_str("\x1b[0m");
}

/// [`TermSession::screen_ansi`] over a grid: the live screen, with the size
/// it was drawn at as a header line (see [`crate::frozen::Saved::parse`]).
fn screen_ansi(grid: &Grid) -> Option<String> {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::Line;

    let cols = grid.columns();
    let rows = grid.screen_lines();
    let last = (0..rows as i32)
        .rev()
        .find(|&l| row_end(grid, Line(l)) > 0)?;
    let mut out = String::with_capacity(cols * rows * 2);
    out.push_str(&crate::frozen::header(cols as u16, rows as u16));
    for l in 0..=last {
        push_row_ansi(grid, Line(l), &mut out);
        if l < last {
            out.push_str("\r\n");
        }
    }
    Some(out)
}

/// [`SessionHandle::screen`] over a terminal.
fn screen_view<T>(term: &Term<T>, history: usize) -> ScreenView {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::Line;

    let grid = term.grid();
    let rows = grid.screen_lines();
    let above = history.min(grid.history_size());
    let cursor = term
        .mode()
        .contains(TermMode::SHOW_CURSOR)
        .then_some(grid.cursor.point);
    // Down to the last row with anything on it, the cursor included.
    let last = (0..rows as i32)
        .rev()
        .find(|&l| row_end(grid, Line(l)) > 0)
        .unwrap_or(-1)
        .max(cursor.map_or(-1, |p| p.line.0));
    let lines = (-(above as i32)..=last)
        .map(|l| {
            let mut row = String::new();
            push_row_ansi(grid, Line(l), &mut row);
            row
        })
        .collect();
    ScreenView {
        cols: grid.columns(),
        rows,
        history: above,
        alt_screen: term.mode().contains(TermMode::ALT_SCREEN),
        cursor: cursor.map(|p| ((p.line.0 + above as i32) as usize, p.column.0)),
        lines,
    }
}

/// A row's text as it reads, into `out`.
fn row_text(grid: &Grid, line: alacritty_terminal::index::Line, out: &mut String) {
    use alacritty_terminal::grid::Dimensions;
    out.clear();
    out.extend((0..grid.columns()).filter_map(|c| char_at(grid, line, c)));
}

/// OSC 8 metadata at viewport coordinates, including scrolled history.
fn hyperlink_at(grid: &Grid, row: u16, col: u16) -> Option<(String, u16, u16)> {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Line, Point};
    if row as usize >= grid.screen_lines() || col as usize >= grid.columns() {
        return None;
    }
    let at = |c: usize| {
        grid[Point::new(Line(row as i32 - grid.display_offset() as i32), Column(c))].hyperlink()
    };
    let here = at(col as usize)?;
    let uri = here.uri().to_string();
    // Underline the whole link, not the character under the pointer. Cells
    // are one link when they carry the same id — two adjacent links with
    // the same target stay separate, which is what the id is for.
    let same = |c: usize| at(c).is_some_and(|h| h.id() == here.id());
    let mut start = col as usize;
    while start > 0 && same(start - 1) {
        start -= 1;
    }
    let mut end = col as usize;
    while end + 1 < grid.columns() && same(end + 1) {
        end += 1;
    }
    Some((uri, start as u16, (end - start + 1) as u16))
}

/// Read one logical line, preserving the relationship between characters and
/// terminal cells. Only WRAPLINE joins rows; explicit newlines stay separate.
fn printed_target_at(
    grid: &Grid,
    row: u16,
    col: u16,
    cwd: &std::path::Path,
) -> Option<(crate::search::ClickTarget, u16, u16)> {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Line, Point};
    use alacritty_terminal::term::cell::Flags;
    let cols = grid.columns();
    if row as usize >= grid.screen_lines() || col as usize >= cols {
        return None;
    }
    let line = row as i32 - grid.display_offset() as i32;
    let oldest = -(grid.history_size() as i32);
    let bottom = grid.screen_lines() as i32 - 1;
    let wraps = |line| {
        grid[Point::new(Line(line), Column(cols - 1))]
            .flags
            .contains(Flags::WRAPLINE)
    };
    // Refuse pathological lines rather than opening a truncated URL or
    // scanning the entire scrollback on every pointer movement.
    const MAX_CELLS: usize = 65_536;
    let mut first = line;
    let mut last = line;
    while first > oldest && wraps(first - 1) {
        first -= 1;
        if (last - first + 1) as usize * cols > MAX_CELLS {
            return None;
        }
    }
    while last < bottom && wraps(last) {
        last += 1;
        if (last - first + 1) as usize * cols > MAX_CELLS {
            return None;
        }
    }
    let mut text = String::new();
    let mut cells = Vec::new();
    let mut hovered = None;
    for l in first..=last {
        for c in 0..cols {
            let cell = &grid[Point::new(Line(l), Column(c))];
            if cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                if l == line && c == col as usize {
                    hovered = cells.len().checked_sub(1);
                }
                continue;
            }
            if l == line && c == col as usize {
                hovered = Some(cells.len());
            }
            text.push(cell.c);
            cells.push((l, c));
            if let Some(extra) = cell.zerowidth() {
                for ch in extra {
                    text.push(*ch);
                    cells.push((l, c));
                }
            }
        }
    }
    let hovered = hovered?;
    let target = crate::search::target_at(&text, hovered, cwd)?;
    let range = crate::search::token_range(&text, hovered)?;
    let mut span = cells[range]
        .iter()
        .filter(|(l, _)| *l == line)
        .map(|(_, c)| *c);
    let start = span.next()?;
    let end = span.next_back().unwrap_or(start);
    let width = if grid[Point::new(Line(line), Column(end))]
        .flags
        .contains(Flags::WIDE_CHAR)
    {
        2
    } else {
        1
    };
    Some((target, start as u16, (end + width - start) as u16))
}

/// Does a row's first cell have a background of its own?
fn row_shaded(grid: &Grid, line: alacritty_terminal::index::Line) -> bool {
    use alacritty_terminal::index::{Column, Point};
    use alacritty_terminal::vte::ansi::{Color, NamedColor};
    grid[Point::new(line, Column(0))].bg != Color::Named(NamedColor::Background)
}

/// [`TermSession::faint_from`] in a grid.
fn faint_from(grid: &Grid, row: usize, from: usize) -> bool {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Line, Point};
    use alacritty_terminal::term::cell::Flags;
    let line = Line(row as i32 - grid.display_offset() as i32);
    if row >= grid.screen_lines() {
        return true;
    }
    (from..grid.columns())
        .map(|c| &grid[Point::new(line, Column(c))])
        // A drawn cursor is inverse, in whatever colour the program likes.
        .filter(|cell| {
            !cell.c.is_whitespace() && cell.c != '\0' && !cell.flags.contains(Flags::INVERSE)
        })
        .all(|cell| cell.flags.contains(Flags::DIM) || is_grey(cell.fg))
}

/// A mid grey: neither the text colour of a dark theme nor of a light one.
fn is_grey(color: alacritty_terminal::vte::ansi::Color) -> bool {
    use alacritty_terminal::vte::ansi::{Color, NamedColor};
    match color {
        Color::Spec(c) => {
            let (lo, hi) = (c.r.min(c.g).min(c.b), c.r.max(c.g).max(c.b));
            hi - lo <= 12 && (60..=200).contains(&hi)
        }
        Color::Named(NamedColor::BrightBlack | NamedColor::DimForeground) => true,
        Color::Indexed(i) => i == 8 || (240..=250).contains(&i),
        _ => false,
    }
}

/// [`TermSession::viewport_rows`] of a grid.
fn viewport_rows(grid: &Grid) -> Vec<(String, bool)> {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::Line;
    let offset = grid.display_offset() as i32;
    (0..grid.screen_lines() as i32)
        .map(|row| {
            let line = Line(row - offset);
            let mut text = String::with_capacity(grid.columns());
            row_text(grid, line, &mut text);
            (text, row_shaded(grid, line))
        })
        .collect()
}

/// [`TermSession::find_above`] in a grid.
fn find_above<T>(
    grid: &Grid,
    max: usize,
    starts: &[char],
    mut found: impl FnMut(&str, bool) -> Option<T>,
) -> Option<T> {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::Line;
    let top = -(grid.display_offset() as i32);
    let oldest = -(grid.history_size() as i32);
    let mut text = String::with_capacity(grid.columns());
    for line in (oldest..top).rev().take(max).map(Line) {
        let first = (0..grid.columns())
            .filter_map(|c| char_at(grid, line, c))
            .find(|ch| !ch.is_whitespace() && *ch != '\0');
        if !first.is_some_and(|ch| starts.contains(&ch)) {
            continue;
        }
        row_text(grid, line, &mut text);
        if let Some(hit) = found(&text, row_shaded(grid, line)) {
            return Some(hit);
        }
    }
    None
}

/// Minimal SGR re-emitter for snapshot serialization: on any style change,
/// resets and re-applies the full attribute set (simple and always correct).
#[derive(Default)]
struct SgrTracker {
    current: Option<(
        alacritty_terminal::vte::ansi::Color,
        alacritty_terminal::vte::ansi::Color,
        alacritty_terminal::term::cell::Flags,
    )>,
}

impl SgrTracker {
    fn emit_diff(
        &mut self,
        out: &mut String,
        fg: alacritty_terminal::vte::ansi::Color,
        bg: alacritty_terminal::vte::ansi::Color,
        flags: alacritty_terminal::term::cell::Flags,
    ) {
        use alacritty_terminal::term::cell::Flags;
        let styled = flags
            & (Flags::BOLD
                | Flags::DIM
                | Flags::ITALIC
                | Flags::ALL_UNDERLINES
                | Flags::INVERSE
                | Flags::HIDDEN
                | Flags::STRIKEOUT);
        if self.current == Some((fg, bg, styled)) {
            return;
        }
        self.current = Some((fg, bg, styled));

        out.push_str("\x1b[0");
        if styled.contains(Flags::BOLD) {
            out.push_str(";1");
        }
        if styled.contains(Flags::DIM) {
            out.push_str(";2");
        }
        if styled.contains(Flags::ITALIC) {
            out.push_str(";3");
        }
        if styled.intersects(Flags::ALL_UNDERLINES) {
            out.push_str(";4");
        }
        if styled.contains(Flags::INVERSE) {
            out.push_str(";7");
        }
        if styled.contains(Flags::HIDDEN) {
            out.push_str(";8");
        }
        if styled.contains(Flags::STRIKEOUT) {
            out.push_str(";9");
        }
        push_color(out, fg, true);
        push_color(out, bg, false);
        out.push('m');
    }
}

fn push_color(out: &mut String, color: alacritty_terminal::vte::ansi::Color, is_fg: bool) {
    use alacritty_terminal::vte::ansi::{Color, NamedColor};
    use std::fmt::Write;
    let named_base = |n: NamedColor| -> Option<u8> {
        use NamedColor::*;
        Some(match n {
            Black | DimBlack => 0,
            Red | DimRed => 1,
            Green | DimGreen => 2,
            Yellow | DimYellow => 3,
            Blue | DimBlue => 4,
            Magenta | DimMagenta => 5,
            Cyan | DimCyan => 6,
            White | DimWhite => 7,
            BrightBlack => 8,
            BrightRed => 9,
            BrightGreen => 10,
            BrightYellow => 11,
            BrightBlue => 12,
            BrightMagenta => 13,
            BrightCyan => 14,
            BrightWhite => 15,
            _ => return None,
        })
    };
    match color {
        Color::Named(n) => match named_base(n) {
            Some(i) if i < 8 => {
                let _ = write!(out, ";{}", if is_fg { 30 + i } else { 40 + i });
            }
            Some(i) => {
                let _ = write!(out, ";{}", if is_fg { 82 + i } else { 92 + i });
            }
            None => {
                let _ = write!(out, ";{}", if is_fg { 39 } else { 49 });
            }
        },
        Color::Indexed(i) => {
            let _ = write!(out, ";{};5;{}", if is_fg { 38 } else { 48 }, i);
        }
        Color::Spec(rgb) => {
            let _ = write!(
                out,
                ";{};2;{};{};{}",
                if is_fg { 38 } else { 48 },
                rgb.r,
                rgb.g,
                rgb.b
            );
        }
    }
}

pub(crate) fn local_hostname() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        if let Ok(h) = std::fs::read_to_string("/proc/sys/kernel/hostname") {
            let h = h.trim();
            if !h.is_empty() {
                return Some(h.to_string());
            }
        }
    }
    std::env::var("HOSTNAME").ok().filter(|h| !h.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::vte::ansi::Processor;

    fn term(cols: usize, rows: usize, bytes: &[u8]) -> Term<VoidListener> {
        let mut term = Term::new(
            Config {
                scrolling_history: 10_000,
                ..Config::default()
            },
            &TermSize::new(cols, rows),
            VoidListener,
        );
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, bytes);
        term
    }

    #[test]
    fn a_screen_view_has_the_rows_the_cursor_and_the_scrollback_asked_for() {
        let t = term(10, 3, b"one\r\ntwo\r\n\x1b[31mthree\x1b[0m\r\nfour\r\n> ");
        let plain = |s: &str| {
            let mut out = String::new();
            let mut chars = s.chars();
            while let Some(c) = chars.next() {
                if c == '\x1b' {
                    chars.by_ref().find(|c| *c == 'm');
                } else {
                    out.push(c);
                }
            }
            out
        };
        let rows = |v: &ScreenView| v.lines.iter().map(|l| plain(l)).collect::<Vec<_>>();
        let live = screen_view(&t, 0);
        assert_eq!((live.cols, live.rows, live.history), (10, 3, 0));
        assert_eq!(rows(&live), ["three", "four", ">"]);
        assert_eq!(live.cursor, Some((2, 2)));
        assert!(live.lines[0].contains(";31"), "{:?}", live.lines[0]);
        let all = screen_view(&t, 100);
        assert_eq!(rows(&all), ["one", "two", "three", "four", ">"]);
        assert_eq!((all.history, all.cursor), (2, Some((4, 2))));
        let alt = screen_view(&term(10, 3, b"one\r\n\x1b[?1049h\x1b[?25l\x1b[Hfull"), 100);
        assert_eq!(rows(&alt), ["full"]);
        assert!(alt.alt_screen && alt.cursor.is_none() && alt.history == 0);
    }

    #[test]
    fn grey_and_dim_text_is_faint_and_typed_text_is_not() {
        let t = term(
            40,
            5,
            concat!(
                "\u{276f} \x1b[38;2;153;153;153mTry \"fix lint\"\x1b[0m\r\n",
                "\u{276f} \x1b[38;2;255;255;255mfix lint\x1b[0m\r\n",
                "\u{276f} \x1b[2mhint\x1b[0m\r\n",
                "\u{276f} \x1b[7mT\x1b[0;38;2;153;153;153mry\x1b[0m\r\n",
                "\u{276f} ",
            )
            .as_bytes(),
        );
        let faint = |row| faint_from(t.grid(), row, 2);
        assert!(faint(0), "a grey placeholder");
        assert!(!faint(1), "white text typed");
        assert!(faint(2), "dimmed");
        assert!(faint(3), "the cursor over a placeholder");
        assert!(faint(4), "nothing at all");
    }

    #[test]
    fn the_saved_screen_is_the_alt_screen_when_a_program_draws_there() {
        // A shell line, then a fullscreen program on the alt screen: the
        // preview is what the program shows, colors kept, the shell line
        // under it gone.
        let t = term(
            20,
            4,
            b"$ claude\r\n\x1b[?1049h\x1b[H\x1b[31mred\x1b[0m line\r\n\xe2\x9d\xaf draft",
        );
        let text = screen_ansi(t.grid()).unwrap();
        let saved = crate::frozen::Saved::parse(&text).unwrap();
        assert_eq!((saved.cols, saved.rows), (20, 4));
        assert!(saved.body.contains("\x1b[0;31;49mred"), "{:?}", saved.body);
        assert!(!saved.body.contains("claude"));
        let replayed = term(20, 4, saved.body.as_bytes());
        assert_eq!(&texts(&replayed)[..2], ["red line", "\u{276f} draft"]);
    }

    #[test]
    fn a_blank_screen_saves_nothing() {
        assert_eq!(screen_ansi(term(10, 3, b"").grid()), None);
    }

    fn texts(term: &Term<VoidListener>) -> Vec<String> {
        viewport_rows(term.grid())
            .into_iter()
            .map(|(text, _)| text.trim_end().to_string())
            .collect()
    }

    fn printed(
        t: &Term<VoidListener>,
        row: u16,
        col: u16,
    ) -> Option<(crate::search::ClickTarget, u16, u16)> {
        printed_target_at(t.grid(), row, col, std::path::Path::new("/"))
    }

    #[test]
    fn every_part_of_a_wrapped_url_opens_the_whole_url() {
        let url = "https://example.test/a/very/long/path?first=one&second=two#fragment";
        let prefix = "visit ";
        let text = format!("{prefix}{url} done");
        let t = term(13, 10, text.as_bytes());
        for i in prefix.len()..prefix.len() + url.len() {
            let row = (i / 13) as u16;
            let col = (i % 13) as u16;
            let (target, start, len) = printed(&t, row, col).unwrap();
            assert_eq!(
                target,
                crate::search::ClickTarget::Url(url.into()),
                "cell {row}:{col}"
            );
            assert!(start <= col && col < start + len && start + len <= 13);
        }
    }

    #[test]
    fn wrapped_urls_reach_into_history_and_follow_the_scrolled_viewport() {
        use alacritty_terminal::grid::Scroll;
        let url = "https://example.test/very/long/path/with/many/segments/and/a/query?key=value";
        let mut t = term(12, 3, url.as_bytes());
        // The beginning is outside the viewport, but still in scrollback.
        assert_eq!(
            printed(&t, 0, 0).unwrap().0,
            crate::search::ClickTarget::Url(url.into())
        );
        t.scroll_display(Scroll::Delta(2));
        assert_eq!(
            printed(&t, 0, 0).unwrap().0,
            crate::search::ClickTarget::Url(url.into())
        );
    }

    #[test]
    fn wrapped_urls_survive_terminal_resize() {
        let url = "https://example.test/a/long/path?first=one&second=two";
        let mut t = term(20, 12, url.as_bytes());
        t.resize(TermSize::new(11, 12));
        // Reflow can push the start into history while keeping the cursor
        // in place. Test the actual viewport cells, before and after scrolling.
        for _ in 0..2 {
            let rows = texts(&t);
            for (row, text) in rows.iter().enumerate() {
                for col in 0..text.chars().count() {
                    assert_eq!(
                        printed(&t, row as u16, col as u16).unwrap().0,
                        crate::search::ClickTarget::Url(url.into())
                    );
                }
            }
            t.scroll_display(alacritty_terminal::grid::Scroll::Top);
        }
    }

    #[test]
    fn oversized_logical_lines_are_not_opened_as_partial_urls() {
        let url = format!("https://example.test/{}", "a".repeat(70_000));
        let t = term(16, 4, url.as_bytes());
        assert!(printed(&t, 0, 0).is_none());
    }

    #[test]
    fn scrolling_uses_the_visible_link_instead_of_the_live_screen() {
        let a = "https://history.test/link";
        let b = "https://current.test/link";
        let mut t = term(40, 3, format!("{a}\r\nplain\r\nmore\r\n{b}").as_bytes());
        assert!(printed(&t, 0, 0).is_none());
        t.scroll_display(alacritty_terminal::grid::Scroll::Top);
        assert_eq!(
            printed(&t, 0, 0).unwrap().0,
            crate::search::ClickTarget::Url(a.into())
        );
    }

    #[test]
    fn osc8_links_keep_the_full_target_when_wrapped_and_scrolled() {
        use alacritty_terminal::grid::Scroll;
        let url = "https://example.test/the/complete/target";
        let label = "a label spread across several terminal rows";
        let mut t = term(
            10,
            3,
            format!("\x1b]8;;{url}\x1b\\{label}\x1b]8;;\x1b\\").as_bytes(),
        );
        assert_eq!(hyperlink_at(t.grid(), 0, 0).unwrap().0, url);
        let mut parser: Processor = Processor::new();
        parser.advance(&mut t, b"\r\nplain\r\nmore\r\nlast");
        assert!(hyperlink_at(t.grid(), 0, 0).is_none());
        t.scroll_display(Scroll::Top);
        assert_eq!(hyperlink_at(t.grid(), 0, 0).unwrap().0, url);
        assert!(hyperlink_at(t.grid(), u16::MAX, 0).is_none());
    }

    #[test]
    fn actual_newlines_do_not_join_adjacent_urls() {
        let a = "https://one.test/";
        let b = "https://two.test/";
        let t = term(a.len(), 4, format!("{a}\r\n{b}").as_bytes());
        assert_eq!(
            printed(&t, 0, 9).unwrap().0,
            crate::search::ClickTarget::Url(a.into())
        );
        assert_eq!(
            printed(&t, 1, 9).unwrap().0,
            crate::search::ClickTarget::Url(b.into())
        );
    }

    #[test]
    fn wide_and_combining_characters_keep_url_cell_positions() {
        let url = "https://example.test/a/long/path";
        let t = term(14, 8, format!("日e\u{301} {url}").as_bytes());
        // 日 takes two cells, the combining accent none: URL starts at 4.
        for i in 4..4 + url.len() {
            assert_eq!(
                printed(&t, (i / 14) as u16, (i % 14) as u16).unwrap().0,
                crate::search::ClickTarget::Url(url.into())
            );
        }
        assert!(printed(&t, 0, 0).is_none());
    }

    #[test]
    fn a_wide_character_wrapping_early_does_not_split_a_url() {
        let url = "https://a.test/日本語/path";
        let t = term(16, 8, url.as_bytes());
        // 日 begins on the second row: the last cell of the first is a
        // leading wide-character spacer, not a space in the URL.
        assert_eq!(
            printed(&t, 1, 0).unwrap().0,
            crate::search::ClickTarget::Url(url.into())
        );
        assert_eq!(
            printed(&t, 1, 1).unwrap().0,
            crate::search::ClickTarget::Url(url.into())
        );
    }

    #[test]
    fn multiple_links_on_a_wrapped_line_stay_separate() {
        let a = "https://one.test/long/path";
        let b = "https://two.test/another/path";
        let t = term(17, 6, format!("({a}), [{b}]").as_bytes());
        assert_eq!(
            printed(&t, 1, 0).unwrap().0,
            crate::search::ClickTarget::Url(a.into())
        );
        let i = a.len() + 5 + 8;
        assert_eq!(
            printed(&t, (i / 17) as u16, (i % 17) as u16).unwrap().0,
            crate::search::ClickTarget::Url(b.into())
        );
        assert!(printed(&t, 0, 0).is_none());
        assert!(printed(&t, u16::MAX, u16::MAX).is_none());
    }

    #[test]
    fn a_double_width_character_reads_as_one() {
        let t = term(20, 4, "❯ 日本語\r\n❯ 👋 hi 🎉\r\n".as_bytes());
        assert_eq!(texts(&t)[..2], ["❯ 日本語", "❯ 👋 hi 🎉"]);
    }

    #[test]
    fn a_double_width_character_wrapped_early_leaves_no_gap() {
        // Five columns taken, and the sixth too narrow for 日: it goes on
        // the next row, and a spacer holds the sixth.
        let t = term(6, 4, "❯ abc日本\r\n".as_bytes());
        assert_eq!(texts(&t)[..2], ["❯ abc", "日本"]);
    }

    /// `n` numbered rows of answer, as if streamed.
    fn answer(n: usize) -> String {
        (0..n)
            .map(|i| format!("{i} the answer goes on and on, filling the row\r\n"))
            .collect()
    }

    #[test]
    fn the_nearest_prompt_above_is_found_and_only_prompt_rows_are_read() {
        let bytes = format!(
            "❯ 古い質問\r\n{}❯ 日本語で答えて\r\n{}",
            answer(30),
            answer(40)
        );
        let t = term(60, 10, bytes.as_bytes());
        let mut read = Vec::new();
        let hit = find_above(t.grid(), 5000, &['❯', '>'], |row, _| {
            read.push(row.trim_end().to_string());
            row.contains("日本語").then(|| row.trim_end().to_string())
        });
        assert_eq!(hit.as_deref(), Some("❯ 日本語で答えて"));
        assert_eq!(read, ["❯ 日本語で答えて"], "no answer row is read");
        // Past `max` rows up, it is not looked for.
        assert_eq!(
            find_above(t.grid(), 20, &['❯'], |row, _| Some(row.to_string())),
            None
        );
    }

    /// Before and after: the walk up a full scrollback with no prompt in
    /// it, as every frame of a streaming answer paid. Run with
    /// `cargo test -p giverny-term --release -- --ignored --nocapture`.
    #[test]
    #[ignore = "timing, not a check"]
    fn time_the_walk_up_the_scrollback() {
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::index::{Column, Line, Point};
        let t = term(120, 50, answer(10_000).as_bytes());
        let grid = t.grid();
        // What `prompt_bar::prompt_of_row` does first with each row.
        let matcher = |row: &str, _: bool| {
            let row = row.trim();
            row.strip_prefix('❯')
                .or_else(|| row.strip_prefix('>'))
                .map(|_| ())
        };
        let runs = 50;
        let before = std::time::Instant::now();
        for _ in 0..runs {
            // The walk as it was: every cell of every row, into a string.
            let top = -(grid.display_offset() as i32);
            let oldest = -(grid.history_size() as i32);
            let mut text = String::new();
            let mut hit = None;
            for line in (oldest..top).rev().take(5000).map(Line) {
                text.clear();
                text.extend((0..grid.columns()).map(|c| grid[Point::new(line, Column(c))].c));
                if let Some(h) = matcher(&text, false) {
                    hit = Some(h);
                    break;
                }
            }
            assert!(hit.is_none());
        }
        let before = before.elapsed() / runs;
        let after = std::time::Instant::now();
        for _ in 0..runs {
            assert!(find_above(grid, 5000, &['❯', '>'], matcher).is_none());
        }
        let after = after.elapsed() / runs;
        println!("5,000 rows of 120 columns: {before:?} before, {after:?} after");
    }
}
