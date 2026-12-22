//! What a theme can change besides its palette: the rail's own colours, the
//! colours of bands a program paints by value, a texture behind the text,
//! and the shapes the chrome is drawn in.
//!
//! Every part is optional, and [`Look::default`] is the plain look: a theme
//! that sets none of it is drawn exactly as its palette alone says.

use alacritty_terminal::vte::ansi::Rgb;
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Color32, Pos2, Rect, Shape, Stroke};

#[derive(Debug, Clone, Default)]
pub struct Look {
    /// The rail as a surface of its own. `None`: the terminal's background,
    /// lifted a little.
    pub rail: Option<Rail>,
    /// Colours for the bands Claude Code paints in 24-bit colour, which no
    /// palette reaches. `None` leaves them as sent.
    pub bands: Option<Bands>,
    /// Behind the terminal's text.
    pub texture: Texture,
    pub form: Form,
}

#[derive(Debug, Clone)]
pub struct Rail {
    pub bg: Color32,
    pub fg: Color32,
    pub accent: Color32,
    /// Sunk into the rail: the view switch's track, text fields.
    pub well: Color32,
    /// Category colours; `None` reads them from the palette as usual.
    pub cats: Option<[Color32; 8]>,
    pub texture: Texture,
}

/// The chrome's shapes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Form {
    /// Corner radius of rows and buttons. `None` keeps each one's own.
    pub round: Option<f32>,
    /// Width of outlines, in points.
    pub line: f32,
    /// Height of a usage meter's bar.
    pub meter: f32,
    pub selected: Selected,
}

impl Default for Form {
    fn default() -> Self {
        Form {
            round: None,
            line: 1.0,
            meter: 6.0,
            selected: Selected::Bar,
        }
    }
}

/// How the rail marks the tab you are on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Selected {
    /// A tint of the category's colour, with a bar of it at the left.
    Bar,
    /// A solid block, its text and mark in `text`.
    Fill { fill: Color32, text: Color32 },
    /// A frame around it.
    Outline {
        fill: Color32,
        edge: Color32,
        text: Color32,
    },
}

/// Backgrounds of what Claude Code paints in its own 24-bit colours.
#[derive(Debug, Clone, Copy)]
pub struct Bands {
    pub added: Color32,
    pub removed: Color32,
    /// The changed words inside an added or removed line.
    pub added_word: Color32,
    pub removed_word: Color32,
    /// Behind a prompt you sent.
    pub prompt: Color32,
}

impl Bands {
    /// The band `rgb` stands for, when it is exactly one of Claude Code's.
    ///
    /// A table and not a rule about hue: a rule would also catch the cells
    /// of an image or a gradient that happen to be green. A version of
    /// Claude Code with other colours shows them as it sends them.
    pub fn of(&self, rgb: Rgb) -> Option<Color32> {
        Some(match (rgb.r, rgb.g, rgb.b) {
            (2, 40, 0) | (34, 92, 43) => self.added,
            (61, 1, 0) | (122, 41, 54) => self.removed,
            (4, 71, 0) | (56, 166, 96) => self.added_word,
            (92, 2, 0) | (179, 89, 107) => self.removed_word,
            (50, 50, 50) | (55, 55, 55) => self.prompt,
            _ => return None,
        })
    }
}

/// Drawn over a flat background and under everything else. It stands still,
/// so it costs nothing between frames.
#[derive(Debug, Clone, Default)]
pub struct Texture {
    pub wash: Option<Wash>,
    pub pattern: Option<Pattern>,
}

/// A gradient of see-through colour across the whole surface.
#[derive(Debug, Clone)]
pub struct Wash {
    /// Degrees clockwise from straight up: 180 runs top to bottom.
    pub angle: f32,
    /// (place from 0.0 to 1.0, colour), in order.
    pub stops: Vec<(f32, Color32)>,
}

#[derive(Debug, Clone)]
pub enum Pattern {
    /// Squared paper: a line every `step` points, every `major`th of them in
    /// `strong`.
    Grid {
        step: f32,
        major: u32,
        line: Color32,
        strong: Color32,
    },
    /// Horizontal lines a point thick, every `step` points.
    Scanlines { step: f32, line: Color32 },
}

impl Texture {
    pub fn is_none(&self) -> bool {
        self.wash.is_none() && self.pattern.is_none()
    }

    /// The part of it that falls in `clip`, laid out across `area`: two
    /// neighbours painted with the same `area` meet without a seam.
    pub fn shapes(&self, area: Rect, clip: Rect, opacity: f32) -> Vec<Shape> {
        let clip = clip.intersect(area);
        if self.is_none() || !clip.is_positive() {
            return Vec::new();
        }
        let mut out = Vec::new();
        if let Some(wash) = &self.wash {
            out.push(Shape::mesh(wash.mesh(area, clip, opacity)));
        }
        let lines = |step: f32, from: f32, lo: f32, hi: f32| {
            let first = ((lo - from) / step).ceil().max(0.0) as u32;
            let last = ((hi - from) / step).floor().max(0.0) as u32;
            (first..=last).map(move |i| (i, from + i as f32 * step))
        };
        match &self.pattern {
            Some(Pattern::Grid {
                step,
                major,
                line,
                strong,
            }) => {
                let stroke = |i: u32| {
                    let c = if i.is_multiple_of(*major) {
                        strong
                    } else {
                        line
                    };
                    Stroke::new(1.0, c.gamma_multiply(opacity))
                };
                for (i, x) in lines(*step, area.min.x, clip.min.x, clip.max.x) {
                    out.push(Shape::vline(x, clip.y_range(), stroke(i)));
                }
                for (i, y) in lines(*step, area.min.y, clip.min.y, clip.max.y) {
                    out.push(Shape::hline(clip.x_range(), y, stroke(i)));
                }
            }
            Some(Pattern::Scanlines { step, line }) => {
                let stroke = Stroke::new(1.0, line.gamma_multiply(opacity));
                for (_, y) in lines(*step, area.min.y, clip.min.y, clip.max.y) {
                    out.push(Shape::hline(clip.x_range(), y, stroke));
                }
            }
            None => {}
        }
        out
    }

    /// Every colour this can lay over the background, for checking that text
    /// is still readable on it.
    pub fn colours(&self) -> Vec<Color32> {
        let mut all: Vec<Color32> = self
            .wash
            .iter()
            .flat_map(|w| w.stops.iter().map(|s| s.1))
            .collect();
        match &self.pattern {
            Some(Pattern::Grid { line, strong, .. }) => all.extend([*line, *strong]),
            Some(Pattern::Scanlines { line, .. }) => all.push(*line),
            None => {}
        }
        all
    }
}

impl Wash {
    /// The colour at `t` along the gradient.
    fn at(&self, t: f32) -> Color32 {
        let Some(first) = self.stops.first() else {
            return Color32::TRANSPARENT;
        };
        let mut prev = *first;
        for &stop in &self.stops {
            if t <= stop.0 {
                let span = (stop.0 - prev.0).max(f32::EPSILON);
                return prev
                    .1
                    .lerp_to_gamma(stop.1, ((t - prev.0) / span).clamp(0.0, 1.0));
            }
            prev = stop;
        }
        prev.1
    }

    /// `clip` as a lattice coloured at its corners: close enough to the exact
    /// gradient at this size, and the same colours wherever it is cut.
    fn mesh(&self, area: Rect, clip: Rect, opacity: f32) -> Mesh {
        const N: u32 = 16;
        let (sin, cos) = self.angle.to_radians().sin_cos();
        let length = (area.width() * sin.abs() + area.height() * cos.abs()).max(1.0);
        let centre = area.center();
        let mut mesh = Mesh::default();
        for row in 0..=N {
            for col in 0..=N {
                let pos = Pos2::new(
                    clip.min.x + clip.width() * col as f32 / N as f32,
                    clip.min.y + clip.height() * row as f32 / N as f32,
                );
                let d = pos - centre;
                let t = (d.x * sin - d.y * cos) / length + 0.5;
                mesh.vertices.push(Vertex {
                    pos,
                    uv: WHITE_UV,
                    color: self.at(t).gamma_multiply(opacity),
                });
            }
        }
        for row in 0..N {
            for col in 0..N {
                let i = row * (N + 1) + col;
                mesh.add_triangle(i, i + 1, i + N + 1);
                mesh.add_triangle(i + 1, i + N + 1, i + N + 2);
            }
        }
        mesh
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wash() -> Wash {
        Wash {
            angle: 180.0,
            stops: vec![
                (0.0, Color32::from_rgb(200, 0, 0)),
                (0.5, Color32::TRANSPARENT),
                (1.0, Color32::from_rgb(0, 0, 200)),
            ],
        }
    }

    #[test]
    fn a_wash_runs_through_its_stops() {
        let w = wash();
        assert_eq!(w.at(-1.0), Color32::from_rgb(200, 0, 0));
        assert_eq!(w.at(0.0), Color32::from_rgb(200, 0, 0));
        assert_eq!(w.at(0.5), Color32::TRANSPARENT);
        assert_eq!(w.at(2.0), Color32::from_rgb(0, 0, 200));
        assert!(w.at(0.25).r() > 90 && w.at(0.25).r() < 110);
    }

    /// The grid paints its share of the texture over the margin's: the two
    /// have to agree where they meet.
    #[test]
    fn two_pieces_of_one_area_meet_without_a_seam() {
        let area = Rect::from_min_max(Pos2::ZERO, Pos2::new(100.0, 160.0));
        let top = Rect::from_min_max(Pos2::ZERO, Pos2::new(100.0, 40.0));
        let rest = Rect::from_min_max(Pos2::new(0.0, 40.0), area.max);
        let w = wash();
        let last = w.mesh(area, top, 1.0).vertices.last().unwrap().color;
        let first = w.mesh(area, rest, 1.0).vertices[0].color;
        // The same place reached by two sums: at most a rounding step apart.
        for (a, b) in last.to_array().into_iter().zip(first.to_array()) {
            assert!(a.abs_diff(b) <= 1, "{last:?} vs {first:?}");
        }
    }

    #[test]
    fn only_claudes_own_colours_are_bands() {
        let c = |v| Color32::from_gray(v);
        let bands = Bands {
            added: c(1),
            removed: c(2),
            added_word: c(3),
            removed_word: c(4),
            prompt: c(5),
        };
        let of = |r, g, b| bands.of(Rgb { r, g, b });
        assert_eq!(of(2, 40, 0), Some(c(1)));
        assert_eq!(of(122, 41, 54), Some(c(2)));
        assert_eq!(of(4, 71, 0), Some(c(3)));
        assert_eq!(of(92, 2, 0), Some(c(4)));
        assert_eq!(of(55, 55, 55), Some(c(5)));
        assert_eq!(of(3, 40, 0), None, "a neighbour in a gradient");
        assert_eq!(of(0, 0, 0), None);
    }
}
