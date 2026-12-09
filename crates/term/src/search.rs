//! Scrollback search and click targets: paths and bare URLs in the visible
//! text. OSC 8 hyperlinks are resolved from cell metadata instead — see
//! `TermSession::hyperlink_at` — because their URL never appears on screen.

use std::ops::RangeInclusive;
use std::path::PathBuf;

use alacritty_terminal::Term;
use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Boundary, Column, Direction, Line, Point, Side};
use alacritty_terminal::term::search::{Match, RegexSearch};

/// One search session over a terminal's scrollback.
pub struct Search {
    pub query: String,
    pub needs_focus: bool,
    regex: Option<RegexSearch>,
    /// Where the next `find` starts from.
    origin: Option<Point>,
    pub current: Option<Match>,
    pub no_match: bool,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            query: String::new(),
            needs_focus: true,
            regex: None,
            origin: None,
            current: None,
            no_match: false,
        }
    }
}

impl Search {
    /// Rebuild the matcher after the query changed. Literal by default —
    /// terminal output is full of regex metacharacters.
    pub fn set_query(&mut self, query: String) {
        if query == self.query {
            return;
        }
        self.query = query;
        self.origin = None;
        self.current = None;
        self.no_match = false;
        self.regex = if self.query.is_empty() {
            None
        } else {
            RegexSearch::new(&regex_syntax::escape(&self.query)).ok()
        };
    }

    /// Find the next match in `direction`, scroll it into view, and select it.
    /// Wraps around the buffer ends.
    pub fn find<T: EventListener>(&mut self, term: &mut Term<T>, direction: Direction) {
        let Some(regex) = &mut self.regex else { return };
        let display_offset = term.grid().display_offset();
        let last_line = term.grid().screen_lines() as i32 - 1;
        let bottom = Point::new(Line(last_line), Column(term.grid().columns() - 1));

        // Start from the last hit (stepping past it), else the viewport edge.
        let origin = match (self.origin, direction) {
            (Some(p), Direction::Right) => term.grid().iter_from(p).next().map(|c| c.point),
            (Some(p), Direction::Left) => Some(p.sub(term, Boundary::Grid, 1)),
            (None, Direction::Right) => Some(Point::new(Line(-(display_offset as i32)), Column(0))),
            (None, Direction::Left) => Some(bottom),
        }
        .unwrap_or(bottom);

        let hit = term
            .search_next(regex, origin, direction, Side::Left, None)
            .or_else(|| {
                // Wrap: restart from the far end of the buffer.
                let history = term.grid().total_lines() - term.grid().screen_lines();
                let wrap_from = match direction {
                    Direction::Right => Point::new(Line(-(history as i32)), Column(0)),
                    Direction::Left => bottom,
                };
                term.search_next(regex, wrap_from, direction, Side::Left, None)
            });

        match hit {
            Some(m) => {
                let point = *m.start();
                self.origin = Some(point);
                self.current = Some(m);
                self.no_match = false;
                term.scroll_to_point(point);
            }
            None => {
                self.no_match = true;
                self.current = None;
            }
        }
    }

    /// Viewport rows (0-based) covered by the current match, for highlighting.
    pub fn highlight_rows<T: EventListener>(&self, term: &Term<T>) -> Option<RangeInclusive<i32>> {
        let m = self.current.as_ref()?;
        let offset = term.grid().display_offset() as i32;
        Some((m.start().line.0 + offset)..=(m.end().line.0 + offset))
    }

    pub fn clear<T: EventListener>(&self, term: &mut Term<T>) {
        term.scroll_display(Scroll::Bottom);
    }
}

/// Something clickable under the pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClickTarget {
    Url(String),
    /// Local path plus an optional `:line` suffix (Claude prints these).
    File(PathBuf, Option<u32>),
}

impl ClickTarget {
    /// Open with the platform handler; files honor `$EDITOR` when it is a
    /// terminal editor the user can see (else the desktop handler).
    pub fn open(&self) {
        let target: &std::ffi::OsStr = match self {
            ClickTarget::Url(url) => url.as_ref(),
            ClickTarget::File(path, _) => path.as_ref(),
        };
        let wslenv = wslenv_with_target(std::env::var("WSLENV").ok().as_deref());
        let mut launchers = open::commands(target);
        for cmd in &mut launchers {
            // open's WSL launcher hands the target to powershell.exe in
            // OPEN_RS_TARGET, which WSL only forwards when WSLENV names it.
            cmd.env("WSLENV", &wslenv)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
        }
        // Wait on each launcher (reaping it, so no zombie) and fall back to
        // the next when it fails to spawn or exits nonzero.
        std::thread::spawn(move || {
            for mut cmd in launchers {
                if cmd.status().is_ok_and(|s| s.success()) {
                    break;
                }
            }
        });
    }
}

/// `WSLENV` with `OPEN_RS_TARGET` appended so WSL passes it to Windows.
fn wslenv_with_target(existing: Option<&str>) -> String {
    match existing {
        Some(v) if !v.is_empty() => format!("{v}:OPEN_RS_TARGET"),
        _ => "OPEN_RS_TARGET".to_owned(),
    }
}

const URL_SCHEMES: [&str; 4] = ["http://", "https://", "file://", "ftp://"];
/// Characters that terminate a path/URL token in terminal output.
const TOKEN_STOPS: [char; 12] = [' ', '\t', '"', '\'', '`', '(', ')', '[', ']', '{', '}', '<'];

/// Character bounds shared by detection and the terminal-cell underline.
pub(crate) fn token_range(text: &str, col: usize) -> Option<std::ops::Range<usize>> {
    let chars: Vec<char> = text.chars().collect();
    if col >= chars.len() || chars[col].is_whitespace() {
        return None;
    }
    let is_stop = |c: char| TOKEN_STOPS.contains(&c) || c.is_control();
    let start = (0..=col).rev().take_while(|&i| !is_stop(chars[i])).last()?;
    let end = (col..chars.len())
        .take_while(|&i| !is_stop(chars[i]))
        .last()?;
    Some(start..end + 1)
}

/// Extract the click target inside `text` at byte-ish char index `col`.
/// `cwd` resolves relative paths (Claude prints `src/main.rs:42`).
pub fn target_at(text: &str, col: usize, cwd: &std::path::Path) -> Option<ClickTarget> {
    let range = token_range(text, col)?;
    let token: String = text.chars().skip(range.start).take(range.len()).collect();
    // Trailing punctuation is prose, not part of the target.
    let token = token.trim_end_matches([',', '.', ';', ':', '!', '?']);
    if token.is_empty() {
        return None;
    }

    if URL_SCHEMES.iter().any(|s| token.starts_with(s)) {
        return Some(ClickTarget::Url(token.to_string()));
    }
    if token.starts_with("www.") {
        return Some(ClickTarget::Url(format!("https://{token}")));
    }

    let (raw_path, line) = split_line(token);
    let expanded = if let Some(rest) = raw_path.strip_prefix("~/") {
        dirs::home_dir()?.join(rest)
    } else {
        PathBuf::from(raw_path)
    };
    let full = if expanded.is_absolute() {
        expanded
    } else {
        cwd.join(expanded)
    };
    if full.exists() {
        Some(ClickTarget::File(full, line))
    } else {
        None
    }
}

/// `path[:line[:col]]` → the path and the line. A Windows drive (`C:\`,
/// `C:/`) belongs to the path: read as the start of the suffix, it cut
/// `C:\Users\me\shot.png` down to `C`, and no Windows path was ever found.
fn split_line(token: &str) -> (&str, Option<u32>) {
    let b = token.as_bytes();
    let drive =
        b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/');
    let from = if drive { 2 } else { 0 };
    let Some(colon) = token[from..].find(':').map(|i| from + i) else {
        return (token, None);
    };
    let line = token[colon + 1..]
        .split(':')
        .next()
        .and_then(|l| l.parse().ok());
    (&token[..colon], line)
}

/// One actionable thing on a row: where it starts, how wide, and what it is.
#[derive(Debug, Clone)]
pub struct RowTarget {
    pub col: u16,
    pub len: u16,
    pub target: ClickTarget,
    /// The literal text, for inserting at a prompt.
    pub text: String,
}

/// Every URL and existing path on one row, left to right.
///
/// The same detector as Ctrl+click, applied to a whole line: hints are a
/// keyboard front-end over it, not a second idea of what counts as a target.
pub fn targets_in_row(text: &str, cwd: &std::path::Path) -> Vec<RowTarget> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<RowTarget> = Vec::new();
    let mut col = 0usize;
    while col < chars.len() {
        if chars[col].is_whitespace() {
            col += 1;
            continue;
        }
        // Token bounds, the same way `target_at` finds them.
        let is_stop = |c: char| TOKEN_STOPS.contains(&c) || c.is_control();
        let end = (col..chars.len())
            .take_while(|&i| !is_stop(chars[i]))
            .last()
            .unwrap_or(col);
        if let Some(target) = target_at(text, col, cwd) {
            let raw: String = chars[col..=end].iter().collect();
            // `target_at` drops trailing prose punctuation; the label and the
            // underline have to cover the same span it actually uses.
            let text = raw
                .trim_end_matches([',', '.', ';', ':', '!', '?'])
                .to_string();
            out.push(RowTarget {
                col: col as u16,
                len: text.chars().count().max(1) as u16,
                text,
                target,
            });
        }
        col = end + 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wslenv_forwards_the_open_target() {
        assert_eq!(wslenv_with_target(None), "OPEN_RS_TARGET");
        assert_eq!(wslenv_with_target(Some("")), "OPEN_RS_TARGET");
        assert_eq!(
            wslenv_with_target(Some("USERPROFILE/p")),
            "USERPROFILE/p:OPEN_RS_TARGET"
        );
    }

    #[test]
    fn a_row_yields_every_target_left_to_right() {
        let dir = std::env::temp_dir();
        let file = dir.join("giverny-hint-probe.txt");
        std::fs::write(&file, b"x").unwrap();
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let row = format!("see https://example.com and {name}, then https://b.example");

        let found = targets_in_row(&row, &dir);
        assert_eq!(found.len(), 3, "{found:?}");
        assert_eq!(found[0].text, "https://example.com");
        assert_eq!(
            found[1].text, name,
            "trailing comma is not part of the path"
        );
        assert_eq!(found[2].text, "https://b.example");
        // Columns must land on the first character, or labels sit in the wrong place.
        let chars: Vec<char> = row.chars().collect();
        for t in &found {
            let at: String = chars[t.col as usize..][..t.len as usize].iter().collect();
            assert_eq!(at, t.text);
        }
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_row_with_nothing_actionable_yields_nothing() {
        let found = targets_in_row("cargo build --release  # no targets", &std::env::temp_dir());
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn finds_urls() {
        let cwd = std::env::temp_dir();
        let line = "see https://example.com/x?a=1 for details";
        assert_eq!(
            target_at(line, 10, &cwd),
            Some(ClickTarget::Url("https://example.com/x?a=1".into()))
        );
        assert_eq!(
            target_at(line, 0, &cwd),
            None,
            "plain words are not targets"
        );
    }

    #[test]
    fn strips_trailing_prose_punctuation() {
        let cwd = std::env::temp_dir();
        assert_eq!(
            target_at("visit https://example.com.", 12, &cwd),
            Some(ClickTarget::Url("https://example.com".into()))
        );
    }

    #[test]
    fn finds_existing_files_with_line_numbers() {
        let dir = std::env::temp_dir().join(format!("giverny-click-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/main.rs"), b"fn main() {}").unwrap();

        // Relative, with a :line suffix — the shape Claude prints.
        let hit = target_at("edited src/main.rs:42 ok", 8, &dir);
        assert_eq!(
            hit,
            Some(ClickTarget::File(dir.join("src/main.rs"), Some(42)))
        );

        // Absolute path.
        let abs = format!("{}", dir.join("src/main.rs").display());
        let text = format!("see {abs} now");
        assert!(matches!(
            target_at(&text, 6, &dir),
            Some(ClickTarget::File(..))
        ));

        // Paths that do not exist are not click targets.
        assert_eq!(target_at("nope src/ghost.rs here", 8, &dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_line_suffix_is_split_off_but_a_drive_is_not() {
        assert_eq!(split_line("src/main.rs:42"), ("src/main.rs", Some(42)));
        assert_eq!(split_line("src/main.rs:42:7"), ("src/main.rs", Some(42)));
        assert_eq!(split_line("src/main.rs"), ("src/main.rs", None));
        assert_eq!(
            split_line(r"C:\Users\me\shot.png"),
            (r"C:\Users\me\shot.png", None)
        );
        assert_eq!(
            split_line("C:/Users/me/main.rs:42:7"),
            ("C:/Users/me/main.rs", Some(42))
        );
        assert_eq!(split_line(r"d:\a.rs:3"), (r"d:\a.rs", Some(3)));
        // A letter and a colon alone are not a drive.
        assert_eq!(split_line("a:b"), ("a", None));
    }

    #[cfg(windows)]
    #[test]
    fn a_windows_path_is_a_target() {
        let file = std::env::temp_dir().join("giverny-drive-probe.png");
        std::fs::write(&file, b"x").unwrap();
        let text = format!("saved {} ok", file.display());
        assert_eq!(
            target_at(&text, 8, std::path::Path::new("/")),
            Some(ClickTarget::File(file.clone(), None))
        );
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn quotes_and_brackets_bound_the_token() {
        let dir = std::env::temp_dir().join(format!("giverny-click2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("f.txt"), b"x").unwrap();
        let text = "(\"f.txt\")";
        assert_eq!(
            target_at(text, 3, &dir),
            Some(ClickTarget::File(dir.join("f.txt"), None))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
