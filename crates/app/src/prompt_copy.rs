//! A copy button at the right end of each prompt the user sent, on the
//! screen of a Claude or Codex tab: a click puts that prompt on the
//! clipboard, in full and as it was sent.
//!
//! What the screen shows is not the prompt. Both agents fold a long paste
//! into a tag (`[Pasted text #1 +40 lines]`) and wrap long lines, and a wrap
//! looks the same as a line break typed. So each prompt on screen is matched
//! to the tab's prompt history (from the agents' hooks, and their
//! transcripts on resume), and the screen's own text is copied only when
//! no prompt in it can be told for sure.

use eframe::egui::{self, Rect, Sense, Stroke, StrokeKind, Vec2};
use giverny_core::tabs::TabId;
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use crate::chrome::{Chrome, mix};
use crate::prompt_bar;

/// How long a button shows a check mark once it has copied.
const SHOW_DONE: Duration = Duration::from_millis(1200);

/// How an agent shows a prompt it was sent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Agent {
    /// `❯ prompt` (`>` in older versions) on a shaded block, its other rows
    /// indented two cells. The input box, under a rule, starts with `❯`
    /// too, unshaded.
    Claude,
    /// `› prompt` on a shaded block, the same. The input box's `›` is not
    /// shaded.
    Codex,
}

impl Agent {
    fn marks(self) -> &'static [char] {
        match self {
            Agent::Claude => &prompt_bar::PROMPT_MARKS,
            Agent::Codex => &['›'],
        }
    }
}

/// What a button copies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// The prompt at this index of the history it was found with.
    Prompt(usize),
    /// The prompt's rows as the screen shows them: no prompt in the history
    /// is surely this one.
    Screen(String),
}

/// A prompt on screen: the row it starts on, and what its button copies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub row: usize,
    pub what: What,
}

/// Text with no whitespace at all: how the screen and a prompt are
/// compared, since wrapping, indenting and line breaks are all whitespace
/// the two may spell differently.
fn squeeze(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// The rest of `row` after the mark a sent prompt starts with, if it has one.
fn after_mark(agent: Agent, row: &str) -> Option<&str> {
    let row = row.trim_start();
    agent.marks().iter().find_map(|&m| row.strip_prefix(m))
}

pub(crate) fn is_rule(row: &str) -> bool {
    let row = row.trim();
    !row.is_empty() && row.chars().all(|c| c == '─')
}

/// Tags the agents show in place of what they do not: a paste, an image.
pub(crate) const TAGS: [&str; 3] = ["[Pasted", "[Image", "[image"];

/// `text` cut at the agents' tags: the text around them, and whether there
/// were any.
fn segments(text: &str) -> (Vec<&str>, bool) {
    let mut out = Vec::new();
    let mut rest = text;
    let mut tagged = false;
    loop {
        let Some(at) = TAGS.iter().filter_map(|t| rest.find(t)).min() else {
            out.push(rest);
            return (out, tagged);
        };
        tagged = true;
        out.push(&rest[..at]);
        rest = rest[at..].find(']').map_or("", |end| &rest[at + end + 1..]);
    }
}

/// Does a prompt (`key`, squeezed) read as these pieces of the screen
/// (squeezed), with any text where a tag was between them? `open` when the
/// prompt runs on past what the screen shows: the last piece need not end
/// it.
fn fits(key: &str, pieces: &[String], open: bool) -> bool {
    let Some((first, rest)) = pieces.split_first() else {
        return false;
    };
    let Some(mut tail) = key.strip_prefix(first.as_str()) else {
        return false;
    };
    let Some((last, middle)) = rest.split_last() else {
        return open || tail.is_empty();
    };
    for piece in middle {
        match tail.find(piece.as_str()) {
            Some(at) => tail = &tail[at + piece.len()..],
            None => return false,
        }
    }
    if open {
        tail.contains(last.as_str())
    } else {
        tail.ends_with(last.as_str())
    }
}

/// A prompt's rows on screen.
struct Block {
    row: usize,
    /// Its rows' text, the mark and the indent taken off.
    lines: Vec<String>,
    /// It may go on past what the screen shows.
    open: bool,
    /// Shown the way only a sent prompt is; otherwise it counts only when
    /// it matches one.
    sure: bool,
}

/// The blocks of sent prompts that start on `rows`, from row `from` down.
fn blocks(agent: Agent, rows: &[(String, bool)], from: usize) -> Vec<Block> {
    let mut out = Vec::new();
    let mut under_rule = false;
    let mut i = 0;
    while i < rows.len() {
        let (text, shaded) = (&rows[i].0, rows[i].1);
        let in_input = under_rule && !shaded;
        under_rule = is_rule(text);
        let rest = after_mark(agent, text);
        let Some(rest) = rest.filter(|_| i >= from && !in_input) else {
            i += 1;
            continue;
        };
        if agent == Agent::Codex && !shaded {
            i += 1;
            continue;
        }
        let sure =
            shaded && (agent == Agent::Codex || text.trim_start().starts_with(agent.marks()[0]));
        let mut lines = vec![
            rest.strip_prefix(' ')
                .unwrap_or(rest)
                .trim_end()
                .to_string(),
        ];
        let mut j = i + 1;
        while shaded
            && j < rows.len()
            && rows[j].1
            && after_mark(agent, &rows[j].0).is_none()
            && !is_rule(&rows[j].0)
        {
            let row = rows[j].0.as_str();
            let row = row
                .strip_prefix("  ")
                .or_else(|| row.strip_prefix(' '))
                .unwrap_or(row);
            lines.push(row.trim_end().to_string());
            j += 1;
        }
        while lines.len() > 1 && lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        let mut open = j == rows.len();
        // Claude Code's own copy of a prompt pinned to the top row when
        // scrolled back, cut to fit.
        if let Some(last) = lines.last_mut()
            && let Some(cut) = last.strip_suffix('…')
        {
            *last = cut.to_string();
            open = true;
        }
        out.push(Block {
            row: i,
            lines,
            open,
            sure,
        });
        under_rule = false;
        i = j;
    }
    out
}

/// The prompts sent that start on `rows` (the screen, top to bottom, each
/// with whether its first cell is shaded), from row `from` down, and what
/// each one's button copies. `keys` is `history`, each [`squeeze`]d.
///
/// A block is the prompts it reads as: all of it, around any tags, or, when
/// that matches none, the start of its first row (as the pinned prompt bar
/// matches). The prompts on screen were sent in the order they are shown,
/// so each is also held between the ones above and below it, and of the
/// prompts it could be, it is the latest that leaves room for those below.
/// A block that is only a tag reads as any prompt: it is the one between
/// its neighbours only when there is exactly one.
pub fn find(
    agent: Agent,
    history: &[String],
    keys: &[String],
    rows: &[(String, bool)],
    from: usize,
) -> Vec<Found> {
    struct Seen {
        block: Block,
        any: bool,
        could_be: Vec<usize>,
    }
    let mut seen: Vec<Seen> = Vec::new();
    for block in blocks(agent, rows, from) {
        let joined = block.lines.join(" ");
        let (pieces, tagged) = segments(&joined);
        let pieces: Vec<String> = pieces.into_iter().map(squeeze).collect();
        let any = tagged && pieces.iter().all(String::is_empty);
        let mut could_be: Vec<usize> = if any {
            Vec::new()
        } else {
            (0..keys.len())
                .filter(|&k| fits(&keys[k], &pieces, block.open))
                .collect()
        };
        if could_be.is_empty() && !any {
            let start = segments(&block.lines[0]).0[0];
            let got: Vec<char> = prompt_bar::one_line(start.trim(), usize::MAX)
                .chars()
                .collect();
            if !got.is_empty() {
                could_be = (0..history.len())
                    .filter(|&k| prompt_bar::agreement(&history[k], &got).is_some())
                    .collect();
            }
        }
        if !block.sure && could_be.is_empty() {
            continue;
        }
        seen.push(Seen {
            block,
            any,
            could_be,
        });
    }

    // The earliest each can be, given the ones above, and the latest, given
    // the ones below. One that can be nothing holds no other back.
    let n = history.len();
    let mut earliest = vec![None; seen.len()];
    let mut next = 0;
    for (i, s) in seen.iter().enumerate() {
        earliest[i] = if s.any {
            (next < n).then_some(next)
        } else {
            s.could_be.iter().copied().find(|&k| k >= next)
        };
        if let Some(k) = earliest[i] {
            next = k + 1;
        }
    }
    let mut latest = vec![None; seen.len()];
    let mut below = n;
    for (i, s) in seen.iter().enumerate().rev() {
        latest[i] = if s.any {
            below.checked_sub(1)
        } else {
            s.could_be.iter().rev().copied().find(|&k| k < below)
        };
        if let Some(k) = latest[i] {
            below = k;
        }
    }

    seen.into_iter()
        .enumerate()
        .map(|(i, s)| {
            let what = match (earliest[i], latest[i]) {
                (Some(e), Some(l)) if e <= l && (!s.any || e == l) => What::Prompt(l),
                _ => match s.could_be.last() {
                    Some(&k) => What::Prompt(k),
                    None => What::Screen(s.block.lines.join("\n")),
                },
            };
            Found {
                row: s.block.row,
                what,
            }
        })
        .collect()
}

/// A history's identity, cheaply: what changes when a prompt is added or
/// the history is read back again.
fn fingerprint(history: &[String]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    history.len().hash(&mut h);
    for p in history {
        p.len().hash(&mut h);
    }
    if let Some(last) = history.last() {
        last.as_bytes()[..last.len().min(64)].hash(&mut h);
    }
    h.finish()
}

/// [`find`] for one tab, worked out again only when what it reads has
/// changed: the terminal's rows (`seq`), the history, or the rows it starts
/// from.
#[derive(Default)]
pub struct Cache {
    keys_for: Option<u64>,
    keys: Vec<String>,
    seen: Option<(u64, u64, usize, Agent)>,
    found: Vec<Found>,
}

impl Cache {
    pub fn get(
        &mut self,
        seq: u64,
        agent: Agent,
        history: &[String],
        from: usize,
        rows: impl FnOnce() -> Vec<(String, bool)>,
    ) -> &[Found] {
        let print = fingerprint(history);
        if self.keys_for != Some(print) {
            self.keys = history.iter().map(|p| squeeze(p)).collect();
            self.keys_for = Some(print);
        }
        let key = (seq, print, from, agent);
        if self.seen != Some(key) {
            self.found = find(agent, history, &self.keys, &rows(), from);
            self.seen = Some(key);
        }
        &self.found
    }

    /// What the last [`Self::get`] found.
    pub fn last(&self) -> &[Found] {
        &self.found
    }

    /// No buttons: the tab has no agent running, or something covers it.
    pub fn clear(&mut self) {
        self.seen = None;
        self.found.clear();
    }
}

/// The `n`th button from the top. By its place in the list and not its
/// row: egui lays out an area it has not seen before unseen, for a frame,
/// and as the screen scrolls the same button moves from row to row.
fn area_id(tab: TabId, n: usize) -> egui::Id {
    egui::Id::unique(("giverny-prompt-copy", tab.0, n))
}

/// The layers the buttons are drawn in: the wheel goes through them to the
/// terminal.
pub fn layers(tab: TabId, found: &[Found]) -> impl Iterator<Item = egui::LayerId> + '_ {
    (0..found.len()).map(move |n| egui::LayerId::new(egui::Order::Middle, area_id(tab, n)))
}

/// Draw a button at the right end of each found prompt's first row, over
/// the grid at `grid` (its top left the first cell), `cols` cells wide,
/// each `cell` points. True when one was clicked, so the caller can hand the
/// keyboard back to the terminal.
///
/// Each button is an area of its own, just its size: the terminal takes no
/// click over another layer, and between the buttons it gets every one.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ctx: &egui::Context,
    chrome: &Chrome,
    grid: Rect,
    cols: u16,
    cell: Vec2,
    tab: TabId,
    found: &[Found],
    history: &[String],
) -> bool {
    let done = egui::Id::unique(("giverny-prompt-copied", tab.0));
    let side = side(cell.y);
    let right = (grid.min.x + f32::from(cols) * cell.x).min(grid.max.x);
    let mut clicked = false;
    for (n, f) in found.iter().enumerate() {
        let top = grid.min.y + f.row as f32 * cell.y;
        if top + cell.y > grid.max.y + 0.5 {
            continue;
        }
        let at = egui::pos2(right - side - 2.0, top + (cell.y - side) / 2.0);
        egui::Area::new(area_id(tab, n))
            .order(egui::Order::Middle)
            .fixed_pos(at)
            .constrain(false)
            .fade_in(false)
            .show(ctx, |ui| {
                let (id, rect) = ui.allocate_space(Vec2::splat(side));
                let tip = match f.what {
                    What::Prompt(_) => "Copy this prompt",
                    What::Screen(_) => "Copy this prompt as shown (its full text is not known)",
                };
                clicked |= button(ui, rect, id, chrome, (done, f.row), tip, || match &f.what {
                    What::Prompt(i) => history.get(*i).cloned(),
                    What::Screen(text) => Some(text.clone()),
                });
            });
    }
    clicked
}

/// A button's side, in points, on rows `row` points high.
pub(crate) fn side(row: f32) -> f32 {
    row.max(12.0)
}

/// What a button draws.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Icon {
    Copy,
    Cut,
}

/// A copy button at `rect`: a click puts `text()` on the clipboard, and a
/// check mark shows for a moment after. `done` is where that moment is
/// kept, and which of the buttons sharing it it was. True when clicked.
pub(crate) fn button(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    chrome: &Chrome,
    done: (egui::Id, usize),
    tip: &str,
    text: impl FnOnce() -> Option<String>,
) -> bool {
    icon_button(ui, rect, id, chrome, done, tip, Icon::Copy, text)
}

/// [`button`], drawing `icon`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn icon_button(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    chrome: &Chrome,
    (done, which): (egui::Id, usize),
    tip: &str,
    icon: Icon,
    text: impl FnOnce() -> Option<String>,
) -> bool {
    let ctx = ui.ctx().clone();
    let copied = ctx
        .data(|d| d.get_temp::<(usize, Instant)>(done))
        .is_some_and(|(at, when)| at == which && when.elapsed() < SHOW_DONE);
    let response = ui.interact(rect, id, Sense::click());
    paint(ui.painter(), rect, chrome, icon, response.hovered(), copied);
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip);
    if !response.clicked() {
        return false;
    }
    if let Some(text) = text() {
        ctx.copy_text(text);
        ctx.data_mut(|d| d.insert_temp(done, (which, Instant::now())));
        ctx.request_repaint_after(SHOW_DONE);
    }
    true
}

/// Two sheets, one over the other, or scissors; a check mark once copied.
/// Laid on whole pixels, so its one-pixel lines stay sharp at any scale.
///
/// At rest it is faint and see-through: it sits over the end of a prompt's
/// row, and a long row reaches the edge. Hovered, it is solid.
fn paint(p: &egui::Painter, r: Rect, chrome: &Chrome, icon: Icon, hover: bool, copied: bool) {
    let ppp = p.pixels_per_point();
    let px = 1.0 / ppp;
    let snap = |v: f32| (v * ppp).round() / ppp;
    let fill = if hover {
        mix(chrome.panel, chrome.fg, 0.30)
    } else {
        chrome.fg.gamma_multiply(0.06)
    };
    p.rect_filled(r.shrink(1.0), 3.0, fill);
    let ink = if copied {
        chrome.accent
    } else if hover {
        chrome.fg
    } else {
        chrome.fg.gamma_multiply(0.40)
    };
    let s = r.height();
    let c = r.center();
    if copied {
        let tick = vec![
            c + Vec2::new(-0.26 * s, 0.0),
            c + Vec2::new(-0.08 * s, 0.18 * s),
            c + Vec2::new(0.26 * s, -0.18 * s),
        ];
        p.add(egui::Shape::line(tick, Stroke::new(1.6, ink)));
        return;
    }
    let line = Stroke::new(ppp.round().max(1.0) * px, ink);
    if icon == Icon::Cut {
        scissors(p, c, s, line);
        return;
    }
    let sheet = |x: f32, y: f32| {
        Rect::from_min_max(
            egui::pos2(snap(c.x + x * s), snap(c.y + y * s)),
            egui::pos2(snap(c.x + (x + 0.40) * s), snap(c.y + (y + 0.48) * s)),
        )
    };
    let back = sheet(-0.30, -0.32);
    let front = sheet(-0.10, -0.16);
    // Only the part of the back sheet the front one does not cover: with
    // nothing opaque on top, the hidden part would show through.
    let h = line.width / 2.0;
    let edge = vec![
        egui::pos2(front.min.x, back.max.y - h),
        egui::pos2(back.min.x + h, back.max.y - h),
        egui::pos2(back.min.x + h, back.min.y + h),
        egui::pos2(back.max.x - h, back.min.y + h),
        egui::pos2(back.max.x - h, front.min.y),
    ];
    p.add(egui::Shape::line(edge, line));
    p.rect_stroke(front, 1.5, line, StrokeKind::Inside);
}

/// Two blades crossing above two finger rings, pointing up.
fn scissors(p: &egui::Painter, c: egui::Pos2, s: f32, line: Stroke) {
    let ring = 0.12 * s;
    let left = c + Vec2::new(-0.17 * s, 0.22 * s);
    let right = c + Vec2::new(0.17 * s, 0.22 * s);
    p.circle_stroke(left, ring, line);
    p.circle_stroke(right, ring, line);
    // Each blade leaves the top of its ring and crosses to the other side.
    let top = |at: egui::Pos2| at - Vec2::new(0.0, ring);
    p.line_segment([top(left), c + Vec2::new(0.20 * s, -0.34 * s)], line);
    p.line_segment([top(right), c + Vec2::new(-0.20 * s, -0.34 * s)], line);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(spec: &[(&str, bool)]) -> Vec<(String, bool)> {
        spec.iter().map(|(t, s)| (t.to_string(), *s)).collect()
    }

    fn history(prompts: &[&str]) -> Vec<String> {
        prompts.iter().map(|p| p.to_string()).collect()
    }

    fn found(agent: Agent, h: &[String], r: &[(String, bool)], from: usize) -> Vec<Found> {
        let keys: Vec<String> = h.iter().map(|p| squeeze(p)).collect();
        find(agent, h, &keys, r, from)
    }

    fn at(row: usize, what: What) -> Found {
        Found { row, what }
    }

    #[test]
    fn a_claude_prompt_is_copied_whole_from_the_history() {
        let h = history(&["fix the build\nthen run the tests", "and lint"]);
        let r = rows(&[
            ("❯ fix the build", true),
            ("  then run the tests", true),
            ("", false),
            ("● Done.", false),
            ("❯ and lint", true),
            ("", false),
            ("─────────────", false),
            ("❯ half typed", false),
            ("─────────────", false),
        ]);
        assert_eq!(
            found(Agent::Claude, &h, &r, 0),
            [at(0, What::Prompt(0)), at(4, What::Prompt(1))]
        );
    }

    #[test]
    fn a_word_wrapped_anywhere_still_matches() {
        let h = history(&["look at https://example.com/a/very/long/path please"]);
        let r = rows(&[
            ("❯ look at https://example.com/a/ve", true),
            ("  ry/long/path please", true),
        ]);
        assert_eq!(found(Agent::Claude, &h, &r, 0), [at(0, What::Prompt(0))]);
    }

    #[test]
    fn a_paste_is_copied_in_full() {
        let h = history(&[
            "why does this fail:\nerror[E0308]\n  at main.rs:4",
            "thanks",
        ]);
        let r = rows(&[
            ("❯ why does this fail: [Pasted text #1 +2 lines]", true),
            ("● Because…", false),
            ("❯ thanks", true),
        ]);
        assert_eq!(
            found(Agent::Claude, &h, &r, 0),
            [at(0, What::Prompt(0)), at(2, What::Prompt(1))]
        );
    }

    #[test]
    fn a_paste_alone_is_the_prompt_between_its_neighbours_or_shown_as_is() {
        let h = history(&["first", "<a long log>", "last"]);
        let r = rows(&[
            ("❯ first", true),
            ("❯ [Pasted text #1 +40 lines]", true),
            ("❯ last", true),
        ]);
        assert_eq!(
            found(Agent::Claude, &h, &r, 0),
            [
                at(0, What::Prompt(0)),
                at(1, What::Prompt(1)),
                at(2, What::Prompt(2))
            ]
        );
        // With nothing below it, it could be the latest prompt or one sent
        // before it scrolled: what the screen shows is copied.
        let h = history(&["first", "<a log>", "<another log>"]);
        let r = rows(&[("❯ first", true), ("❯ [Pasted text #2 +9 lines]", true)]);
        assert_eq!(
            found(Agent::Claude, &h, &r, 0),
            [
                at(0, What::Prompt(0)),
                at(1, What::Screen("[Pasted text #2 +9 lines]".into()))
            ]
        );
    }

    #[test]
    fn the_same_prompt_twice_is_each_its_own() {
        let h = history(&["yes", "do the next one", "yes"]);
        let r = rows(&[
            ("❯ yes", true),
            ("❯ do the next one", true),
            ("❯ yes", true),
        ]);
        assert_eq!(
            found(Agent::Claude, &h, &r, 0),
            [
                at(0, What::Prompt(0)),
                at(1, What::Prompt(1)),
                at(2, What::Prompt(2))
            ]
        );
    }

    #[test]
    fn unknown_prompts_copy_their_rows_and_quotes_are_not_prompts() {
        let r = rows(&[
            ("❯ /model", true),
            ("> a quoted line in an answer", false),
            ("❯ two lines", true),
            ("  of it", true),
        ]);
        assert_eq!(
            found(Agent::Claude, &[], &r, 0),
            [
                at(0, What::Screen("/model".into())),
                at(2, What::Screen("two lines\nof it".into()))
            ]
        );
    }

    #[test]
    fn the_top_row_is_left_to_the_pinned_bar() {
        let h = history(&["fix the build"]);
        let r = rows(&[("❯ fix the build", true), ("● Done.", false)]);
        assert_eq!(found(Agent::Claude, &h, &r, 1), []);
    }

    #[test]
    fn a_prompt_running_off_the_bottom_matches_by_its_start() {
        let h = history(&["one\ntwo\nthree", "one\nfour"]);
        let r = rows(&[("● …", false), ("❯ one", true), ("  two", true)]);
        assert_eq!(found(Agent::Claude, &h, &r, 0), [at(1, What::Prompt(0))]);
    }

    #[test]
    fn codex_prompts_are_its_shaded_rows() {
        let h = history(&["ot\ndhing else."]);
        let r = rows(&[
            ("  >_ OpenAI Codex (v0.172.0)", false),
            ("", true),
            ("› ot", true),
            ("  dhing else.", true),
            ("", true),
            ("• Could you clarify?", false),
            ("› Ask Codex to do anything", false),
        ]);
        assert_eq!(found(Agent::Codex, &h, &r, 0), [at(2, What::Prompt(0))]);
        assert_eq!(
            found(Agent::Codex, &[], &r, 0),
            [at(2, What::Screen("ot\ndhing else.".into()))]
        );
    }

    #[test]
    fn a_click_on_a_button_copies_its_prompt() {
        use crate::test_frame::RunFrame;
        use giverny_term::render::theme::Theme;
        let ctx = egui::Context::default();
        let chrome = Chrome::from_theme(&Theme::monet_dark());
        let h = history(&["fix the build\nthen run the tests"]);
        let grid = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(400.0, 200.0));
        let cell = Vec2::new(8.0, 16.0);
        let found = [at(2, What::Prompt(0)), at(5, What::Screen("/model".into()))];
        let frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(grid),
                events,
                ..Default::default()
            };
            let mut clicked = false;
            let out = ctx.run_frame(input, |ui| {
                clicked = show(ui.ctx(), &chrome, grid, 50, cell, TabId(1), &found, &h);
            });
            let copied: Vec<String> = out
                .platform_output
                .commands
                .into_iter()
                .filter_map(|c| match c {
                    egui::OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .collect();
            (clicked, copied)
        };
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        // An area is laid out unseen the first time it is shown.
        assert_eq!(frame(vec![]), (false, vec![]));
        frame(vec![]);
        // The button sits at the right end of row 2.
        let pos = egui::pos2(400.0 - 2.0 - 8.0, 2.0 * 16.0 + 8.0);
        assert!(
            ctx.layer_id_at(pos)
                .is_some_and(|l| layers(TabId(1), &found).any(|b| b == l))
        );
        assert!(
            ctx.layer_id_at(egui::pos2(200.0, 40.0))
                .is_some_and(|l| layers(TabId(1), &found).all(|b| b != l)),
            "the rest of the row is the terminal's"
        );
        frame(vec![egui::Event::PointerMoved(pos), press(pos, true)]);
        assert_eq!(
            frame(vec![press(pos, false)]),
            (true, vec!["fix the build\nthen run the tests".to_string()])
        );
        let pos = egui::pos2(pos.x, 5.0 * 16.0 + 8.0);
        frame(vec![egui::Event::PointerMoved(pos), press(pos, true)]);
        assert_eq!(
            frame(vec![press(pos, false)]),
            (true, vec!["/model".to_string()])
        );
    }

    #[test]
    fn the_cache_reads_the_screen_only_when_something_changed() {
        let h = history(&["fix the build"]);
        let mut cache = Cache::default();
        let mut reads = 0;
        let get = |cache: &mut Cache, seq: u64, h: &[String], reads: &mut i32| {
            cache
                .get(seq, Agent::Claude, h, 0, || {
                    *reads += 1;
                    rows(&[("❯ fix the build", true)])
                })
                .to_vec()
        };
        assert_eq!(get(&mut cache, 1, &h, &mut reads), [at(0, What::Prompt(0))]);
        get(&mut cache, 1, &h, &mut reads);
        assert_eq!(reads, 1);
        get(&mut cache, 2, &h, &mut reads);
        let h2 = history(&["fix the build", "and lint"]);
        get(&mut cache, 2, &h2, &mut reads);
        assert_eq!(reads, 3);
    }
}
