//! A parked tab's preview: the screen its program last drew, replayed into a
//! terminal with nothing behind it, and drawn grayed.
//!
//! The screen is saved by [`crate::session::TermSession::screen_ansi`] as one
//! line per row, styles as SGR, behind a header naming the size it was drawn
//! at. Replaying it here needs no program and no PTY: the bytes go straight
//! into an `alacritty_terminal::Term` the same renderer then draws. A preview
//! narrower than the saved screen cuts its rows at the edge instead of
//! re-wrapping them (fullscreen Claude and Codex lay out their own lines, so
//! re-wrapped they would read worse than cut), and a taller one leaves the
//! space above empty, so the end of the conversation sits where it did.

use std::sync::Arc;

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::{Config, Term, test::TermSize};
use alacritty_terminal::vte::ansi::Processor;
use egui::epaint::Mesh;
use egui::{Color32, CursorIcon, PointerButton, Response, Sense, Shape, Ui, Vec2};

use crate::render::bidi::RowOrder;
use crate::render::mesh::{self, BuildParams, Snapshot};
use crate::render::opacity::see_through;
use crate::widget::{RenderShared, cell_at, grid_cell};

const MAGIC: &str = "giverny-screen 1";

/// The first line of a saved screen.
pub(crate) fn header(cols: u16, rows: u16) -> String {
    format!("{MAGIC} {cols} {rows}\n")
}

/// A saved screen, as [`crate::session::TermSession::screen_ansi`] wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    /// The size it was drawn at.
    pub cols: u16,
    pub rows: u16,
    /// Its rows, `\r\n` between them.
    pub body: String,
}

impl Saved {
    /// `None` for text that is not a saved screen (or one from a format this
    /// build does not read).
    pub fn parse(text: &str) -> Option<Saved> {
        let (head, body) = text.split_once('\n')?;
        let mut size = head.strip_prefix(MAGIC)?.split_whitespace();
        let cols = size.next()?.parse().ok()?;
        let rows = size.next()?.parse().ok()?;
        Some(Saved {
            cols,
            rows,
            body: body.to_string(),
        })
    }

    /// The text as written to disk: header and body.
    pub fn to_text(&self) -> String {
        let mut out = header(self.cols, self.rows);
        out.push_str(&self.body);
        out
    }

    fn lines(&self) -> usize {
        self.body.split("\r\n").count()
    }
}

/// Replay `saved` into a terminal `cols` by `rows`, its last row on the
/// bottom row.
fn replay(saved: &Saved, cols: u16, rows: u16) -> Term<VoidListener> {
    let mut term = Term::new(
        Config {
            scrolling_history: 0,
            ..Config::default()
        },
        &TermSize::new(cols as usize, rows as usize),
        VoidListener,
    );
    let pad = (rows as usize).saturating_sub(saved.lines());
    let mut bytes = String::with_capacity(saved.body.len() + pad * 2 + 8);
    // No cursor: nothing is typing here.
    bytes.push_str("\x1b[?25l");
    for _ in 0..pad {
        bytes.push_str("\r\n");
    }
    bytes.push_str(&saved.body);
    let mut parser: Processor = Processor::new();
    parser.advance(&mut term, bytes.as_bytes());
    term
}

/// `c` as gray, partway to the background: the parked look.
fn grayed(c: Color32, bg: Color32) -> Color32 {
    let [r, g, b, a] = c.to_array();
    if a == 0 {
        return c;
    }
    // Colors here are premultiplied, so the background is brought to the
    // same alpha before mixing.
    let l = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
    let k = a as f32 / 255.0;
    let mix = |bg: u8| (l * 0.55 + bg as f32 * k * 0.45).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(mix(bg.r()), mix(bg.g()), mix(bg.b()), a)
}

struct Cached {
    origin_px: Vec2,
    generation: u32,
    meshes: Vec<Arc<Mesh>>,
    orders: Vec<(u16, RowOrder)>,
}

/// One parked tab's preview.
pub struct FrozenView {
    saved: Saved,
    /// The replayed terminal and the size it was replayed at.
    term: Option<((u16, u16), Term<VoidListener>)>,
    cached: Option<Cached>,
    dirty: bool,
}

impl FrozenView {
    pub fn new(saved: Saved) -> Self {
        FrozenView {
            saved,
            term: None,
            cached: None,
            dirty: true,
        }
    }

    pub fn saved(&self) -> &Saved {
        &self.saved
    }

    /// The preview's text, row by row: what a test or a search reads.
    pub fn text(&self) -> Vec<String> {
        let Some((_, term)) = &self.term else {
            return Vec::new();
        };
        let grid = term.grid();
        (0..grid.screen_lines() as i32)
            .map(|l| {
                (0..grid.columns())
                    .map(|c| grid[Point::new(Line(l), Column(c))].c)
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    /// Fit the replayed terminal to `cols` by `rows` of preview.
    fn fit(&mut self, cols: u16, rows: u16) {
        // At least as wide as the saved screen: a long row runs off the
        // edge and is clipped there, rather than wrapping onto the next.
        let size = (cols.max(self.saved.cols).max(2), rows.max(2));
        if self.term.as_ref().is_none_or(|(at, _)| *at != size) {
            self.term = Some((size, replay(&self.saved, size.0, size.1)));
            self.dirty = true;
        }
    }

    /// Draw the preview into the whole of `ui`'s available space. Text can
    /// be selected (and is copied when the drag ends), as in a live tab.
    pub fn show(&mut self, ui: &mut Ui, shared: &mut RenderShared) -> Response {
        let ppp = ui.ctx().pixels_per_point();
        let metrics = shared.metrics_for(shared.font_size * ppp);
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        response.clone().on_hover_cursor(CursorIcon::Text);
        let cols = (rect.width() * ppp / metrics.cell_w as f32).floor() as u16;
        let rows = (rect.height() * ppp / metrics.cell_h as f32).floor() as u16;
        self.fit(cols, rows);

        if let Some(pos) = ui.input(|i| i.pointer.interact_pos())
            && let Some((_, term)) = &mut self.term
        {
            let orders = self.cached.as_ref().map_or(&[][..], |c| &c.orders[..]);
            let (col, line, side) = grid_cell(orders, cell_at(rect, ppp, metrics, pos));
            let point = Point::new(Line(line as i32), Column(col as usize));
            let start = |ty: SelectionType| {
                let mut sel = Selection::new(ty, point, side);
                if ty != SelectionType::Simple {
                    sel.include_all();
                }
                sel
            };
            let mut copy = false;
            if response.triple_clicked() {
                term.selection = Some(start(SelectionType::Lines));
                copy = true;
            } else if response.double_clicked() {
                term.selection = Some(start(SelectionType::Semantic));
                copy = true;
            } else if response.drag_started_by(PointerButton::Primary) {
                term.selection = Some(start(SelectionType::Simple));
            } else if response.dragged_by(PointerButton::Primary) {
                if let Some(sel) = &mut term.selection {
                    sel.update(point, side);
                }
            } else if response.drag_stopped_by(PointerButton::Primary) {
                copy = true;
            } else if response.clicked() {
                term.selection = None;
            }
            if response.clicked()
                || response.double_clicked()
                || response.triple_clicked()
                || response.dragged()
                || response.drag_stopped()
            {
                self.dirty = true;
            }
            if copy
                && let Some(text) = term.selection_to_string()
                && !text.is_empty()
            {
                ui.ctx().copy_text(text);
            }
        }

        let origin_px = Vec2::new((rect.min.x * ppp).round(), (rect.min.y * ppp).round());
        let stale = self
            .cached
            .as_ref()
            .is_none_or(|c| c.origin_px != origin_px || c.generation != shared.generation);
        if (self.dirty || stale)
            && let Some((_, term)) = &self.term
        {
            let snapshot = Snapshot::capture(term, &shared.theme);
            let mut params = BuildParams {
                ctx: ui.ctx(),
                fonts: &shared.fonts,
                atlas: &mut shared.atlas,
                metrics,
                theme: &shared.theme,
                origin_px,
                pixels_per_point: ppp,
                cursor_visible: false,
                cursor_hollow: false,
            };
            let built = mesh::build(&snapshot, &mut params);
            let bg = shared.theme.bg;
            let mut meshes = Vec::with_capacity(built.glyphs.len() + 2);
            for mut mesh in std::iter::once(built.bg)
                .chain(built.glyphs)
                .chain(std::iter::once(built.decor))
            {
                for v in &mut mesh.vertices {
                    v.color = grayed(v.color, bg);
                }
                meshes.push(Arc::new(mesh));
            }
            self.cached = Some(Cached {
                origin_px,
                generation: shared.generation,
                meshes,
                orders: snapshot.orders,
            });
            self.dirty = false;
        }

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, see_through(shared.theme.bg, shared.opacity));
        if let Some(cached) = &self.cached {
            for mesh in &cached.meshes {
                if !mesh.vertices.is_empty() {
                    painter.add(Shape::Mesh(mesh.clone()));
                }
            }
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(cols: u16, rows: u16, body: &str) -> Saved {
        Saved {
            cols,
            rows,
            body: body.into(),
        }
    }

    fn rows_of(view: &mut FrozenView, cols: u16, rows: u16) -> Vec<String> {
        view.fit(cols, rows);
        view.text()
    }

    #[test]
    fn a_saved_screen_reads_back_from_its_text() {
        let s = saved(80, 24, "\x1b[0;1mhi\x1b[0m\r\nthere\x1b[0m");
        assert_eq!(Saved::parse(&s.to_text()), Some(s));
        assert_eq!(Saved::parse("not a screen\nhi"), None);
        assert_eq!(Saved::parse("giverny-screen 2 80 24\nhi"), None);
    }

    #[test]
    fn a_short_screen_sits_at_the_bottom_of_a_tall_preview() {
        let mut view = FrozenView::new(saved(10, 2, "one\r\ntwo"));
        let rows = rows_of(&mut view, 10, 4);
        assert_eq!(rows, vec!["", "", "one", "two"]);
    }

    #[test]
    fn a_tall_screen_keeps_its_last_rows_in_a_short_preview() {
        let mut view = FrozenView::new(saved(10, 4, "a\r\nb\r\nc\r\nd"));
        let rows = rows_of(&mut view, 10, 2);
        assert_eq!(rows, vec!["c", "d"]);
    }

    #[test]
    fn a_long_row_is_cut_by_a_narrow_preview_not_wrapped() {
        let mut view = FrozenView::new(saved(12, 2, "abcdefghijkl\r\nend"));
        // The terminal stays as wide as the saved screen; the paint clips.
        let rows = rows_of(&mut view, 6, 2);
        assert_eq!(rows, vec!["abcdefghijkl", "end"]);
    }

    #[test]
    fn graying_keeps_alpha_and_drops_hue() {
        let bg = Color32::from_rgb(20, 20, 20);
        let red = grayed(Color32::from_rgb(220, 40, 40), bg);
        assert_eq!(red.a(), 255);
        assert_eq!(red.r(), red.g());
        assert_eq!(red.g(), red.b());
        assert_eq!(grayed(Color32::TRANSPARENT, bg), Color32::TRANSPARENT);
    }
}
