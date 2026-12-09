//! A cut button at the right end of Claude's input line: a click puts what
//! is typed there on the clipboard and clears it, to set a draft aside.
//!
//! Claude Code clears its input on Ctrl+C only while nothing runs; mid-turn
//! the same key interrupts Claude, and so does Esc. So the button is there
//! only while the tab is idle, and it clears with the Ctrl+C a person would
//! type. Claude keeps the draft it cleared: Up brings it back.
//!
//! The text is the screen's. Claude wraps long lines itself, so a wrap and a
//! line break typed look alike: a row is taken to carry on the one above
//! when its first word would not have fitted there, the test the terminal's
//! right-to-left layout uses. A paste shows as its tag (`[Pasted text #1 +40
//! lines]`) and is copied as one; the tooltip says so, and Up has it whole.

use eframe::egui::{self, Rect, Vec2};
use giverny_core::tabs::TabId;

use crate::chrome::Chrome;
use crate::prompt_copy::{self, Icon};

/// How far short of the last column Claude may wrap a line and still count
/// as having wrapped it: it keeps margins.
const WRAP_SLACK: usize = 6;

/// Columns the mark (`❯ `) and the indent of the rows under it take.
pub const TEXT_COLUMN: usize = 2;

/// What is typed in Claude's input box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    /// The view row its first line is on.
    pub row: usize,
    pub text: String,
    /// It holds a paste or an image, which the screen shows only as a tag.
    pub tagged: bool,
}

/// Claude's input box on `rows` (the view, top to bottom, each with whether
/// its first cell is shaded): between the last two rules on screen, `❯ text`
/// and its indented rows, and nothing else. A permission prompt or any other
/// dialog there is not the input. `faint(row)` says whether a row's text is
/// all hint, like the `Try "…"` placeholder of an empty box. `cols` is the
/// grid's width.
pub fn find(rows: &[(String, bool)], cols: usize, faint: impl Fn(usize) -> bool) -> Option<Input> {
    let mut rules = rows
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, (text, _))| prompt_copy::is_rule(text))
        .map(|(i, _)| i);
    let bottom = rules.next()?;
    let top = rules.next()?;
    let first = top + 1;
    if first >= bottom {
        return None;
    }
    let (head, shaded) = &rows[first];
    if *shaded {
        return None;
    }
    let rest = head.strip_prefix('❯')?;
    let rest = rest.strip_prefix(['\u{a0}', ' ']).unwrap_or(rest);
    let mut text = rest.trim_end().to_string();
    let mut prev = head.as_str();
    for (row, shaded) in &rows[first + 1..bottom] {
        if *shaded {
            return None;
        }
        if row.trim().is_empty() {
            text.push('\n');
        } else {
            let line = row.strip_prefix("  ")?.trim_end();
            text.push(if continues(prev, row, cols) {
                ' '
            } else {
                '\n'
            });
            text.push_str(line);
        }
        prev = row;
    }
    let text = text.trim_end().to_string();
    let placeholder = text.starts_with("Try \"") && text.ends_with('"') && !text.contains('\n');
    // A picker's options under a rule (`❯ 1. Yes` over `  2. No`) read the
    // same as two typed lines; Ctrl+C on a picker is not a clear.
    let options = text.lines().count() > 1
        && text
            .lines()
            .take(2)
            .enumerate()
            .all(|(i, l)| l.starts_with(&format!("{}. ", i + 1)));
    if text.trim().is_empty() || placeholder || options || (first..bottom).all(faint) {
        return None;
    }
    let tagged = prompt_copy::TAGS.iter().any(|t| text.contains(t));
    Some(Input {
        row: first,
        text,
        tagged,
    })
}

/// Is `this` the rest of the line `prev` started, wrapped by Claude? Its
/// first word would not have fitted at the end of `prev`.
fn continues(prev: &str, this: &str, cols: usize) -> bool {
    let prev: Vec<char> = prev.chars().collect();
    let Some(prev_end) = prev.iter().rposition(|c| !c.is_whitespace()) else {
        return false;
    };
    let word = this
        .trim_start()
        .chars()
        .take_while(|c| !c.is_whitespace())
        .count();
    word > 0 && prev_end + 2 + word > cols.saturating_sub(WRAP_SLACK)
}

/// The input found on screen, read again only when the screen changes.
#[derive(Default)]
pub struct Cache {
    seen: Option<u64>,
    input: Option<Input>,
}

impl Cache {
    /// The input for the screen at `seq` (`TermSession::content_seq`).
    pub fn get(&mut self, seq: u64, read: impl FnOnce() -> Option<Input>) -> Option<&Input> {
        if self.seen != Some(seq) {
            self.input = read();
            self.seen = Some(seq);
        }
        self.input.as_ref()
    }

    pub fn clear(&mut self) {
        self.seen = None;
        self.input = None;
    }
}

fn area_id(tab: TabId) -> egui::Id {
    egui::Id::unique(("giverny-prompt-cut", tab.0))
}

/// The layer the button is drawn in: the wheel goes through it to the
/// terminal.
pub fn layer(tab: TabId) -> egui::LayerId {
    egui::LayerId::new(egui::Order::Middle, area_id(tab))
}

/// Draw the button at the right end of the input's first row, over the grid
/// at `grid`, `cols` cells wide, each `cell` points. True when clicked: the
/// text is on the clipboard, and the caller clears the input and hands the
/// keyboard back to the terminal.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ctx: &egui::Context,
    chrome: &Chrome,
    grid: Rect,
    cols: u16,
    cell: Vec2,
    tab: TabId,
    input: &Input,
) -> bool {
    let side = prompt_copy::side(cell.y);
    let right = (grid.min.x + f32::from(cols) * cell.x).min(grid.max.x);
    let top = grid.min.y + input.row as f32 * cell.y;
    if top + cell.y > grid.max.y + 0.5 {
        return false;
    }
    let at = egui::pos2(right - side - 2.0, top + (cell.y - side) / 2.0);
    let tip = if input.tagged {
        "Cut: copy what is typed and clear it. A paste is copied as its tag; Up brings the whole draft back"
    } else {
        "Cut: copy what is typed and clear it. Up brings it back"
    };
    let done = egui::Id::unique(("giverny-prompt-cut-done", tab.0));
    let mut clicked = false;
    egui::Area::new(area_id(tab))
        .order(egui::Order::Middle)
        .fixed_pos(at)
        .constrain(false)
        .fade_in(false)
        .show(ctx, |ui| {
            let (id, rect) = ui.allocate_space(Vec2::splat(side));
            clicked =
                prompt_copy::icon_button(ui, rect, id, chrome, (done, 0), tip, Icon::Cut, || {
                    Some(input.text.clone())
                });
        });
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULE: &str = "────────────────────────────────────────";
    const COLS: usize = 40;

    fn rows(rows: &[&str]) -> Vec<(String, bool)> {
        rows.iter().map(|r| (r.to_string(), false)).collect()
    }

    fn typed(screen: &[&str]) -> Option<Input> {
        find(&rows(screen), COLS, |_| false)
    }

    #[test]
    fn the_input_is_between_the_last_two_rules() {
        let screen = [
            "⏺ Done.",
            RULE,
            "❯\u{a0}fix the flaky test",
            RULE,
            "  ? for shortcuts",
        ];
        assert_eq!(
            typed(&screen),
            Some(Input {
                row: 2,
                text: "fix the flaky test".into(),
                tagged: false,
            })
        );
    }

    #[test]
    fn a_wrapped_line_is_joined_and_a_typed_break_kept() {
        let screen = [
            RULE,
            "❯ the quick brown fox jumps over the",
            "  lazy dog",
            "  second line",
            RULE,
        ];
        assert_eq!(
            typed(&screen).unwrap().text,
            "the quick brown fox jumps over the lazy dog\nsecond line"
        );
    }

    #[test]
    fn an_empty_box_or_its_placeholder_offers_nothing() {
        assert_eq!(typed(&[RULE, "❯\u{a0}", RULE]), None);
        assert_eq!(typed(&[RULE, "❯ Try \"fix lint errors\"", RULE]), None);
        let grey = find(
            &rows(&[RULE, "❯ how does this work?", RULE]),
            COLS,
            |_| true,
        );
        assert_eq!(grey, None, "all of it drawn faint is a hint");
    }

    #[test]
    fn a_dialog_between_the_rules_is_not_the_input() {
        let screen = [
            RULE,
            " Bash command",
            "   rm -rf build",
            " Do you want to proceed?",
            " ❯ 1. Yes",
            "   2. No",
            RULE,
        ];
        assert_eq!(typed(&screen), None);
        assert_eq!(typed(&[RULE, "❯ 1. Yes", "2. No", RULE]), None);
        assert_eq!(typed(&[RULE, "❯ 1. Yes", "  2. No", RULE]), None);
    }

    #[test]
    fn a_sent_prompt_is_not_the_input() {
        let mut screen = rows(&[RULE, "❯ already sent", RULE]);
        screen[1].1 = true;
        assert_eq!(find(&screen, COLS, |_| false), None);
    }

    #[test]
    fn one_rule_is_not_a_box() {
        assert_eq!(typed(&["❯ draft", RULE]), None);
    }

    #[test]
    fn a_paste_is_flagged() {
        let input = typed(&[RULE, "❯ explain [Pasted text #1 +40 lines]", RULE]).unwrap();
        assert!(input.tagged);
    }

    #[test]
    fn the_cache_reads_again_only_when_the_screen_changes() {
        let mut cache = Cache::default();
        let mut reads = 0;
        for seq in [1, 1, 2] {
            cache.get(seq, || {
                reads += 1;
                None
            });
        }
        assert_eq!(reads, 2);
    }
}
