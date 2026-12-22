//! The theme, applied to Giverny's own chrome.
//!
//! The rail, the settings screen and the overlays used to be painted in
//! hardcoded Monet colours, so picking Gruvbox recoloured the grid and left
//! everything around it unchanged. The accents here are taken from the
//! theme's own ANSI palette — a terminal theme already says what its red,
//! yellow and cyan are, and using them is what makes the chrome belong to it.

use eframe::egui::{self, Color32};
use giverny_term::render::look::{Form, Selected};
use giverny_term::render::opacity::see_through;
use giverny_term::render::theme::Theme;

#[derive(Debug, Clone, Copy)]
pub struct Chrome {
    /// Panel background: the theme's background, lifted slightly so the rail
    /// reads as a separate surface from the terminal beside it.
    pub panel: Color32,
    pub fg: Color32,
    /// Secondary text — paths, keys, hints.
    pub dim: Color32,
    /// Cyan: selection, headings, "live".
    pub accent: Color32,
    /// Yellow: attention, changed-from-default, warnings.
    pub amber: Color32,
    /// Red: degraded, critical.
    pub poppy: Color32,
    /// Green: healthy.
    pub green: Color32,
    /// Category colours, read from the theme in the order the Monet ones
    /// were picked: wisteria, teal, sunlight, poppy, pond, garden, rose,
    /// water. A fixed palette painted every theme's rail in Monet pastels.
    pub cats: [Color32; 8],
    /// Around the terminal's grid. The panel's colour, unless the theme
    /// gives the rail one of its own: then the terminal runs to the edges.
    pub surround: Color32,
    /// Sunk into the panel, where the theme says how.
    pub well: Option<Color32>,
    pub form: Form,
}

/// WCAG contrast ratio between two colours: 1.0 for identical, 21.0 for
/// black on white.
fn contrast(a: Color32, b: Color32) -> f32 {
    let lum = |c: Color32| {
        let f = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.039_28 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    };
    let (x, y) = (lum(a).max(lum(b)), lum(a).min(lum(b)));
    (x + 0.05) / (y + 0.05)
}

pub(crate) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// Secondary text: `fg` most of the way it can go toward `bg` and still be
/// read on `panel`.
fn dim_on(fg: Color32, bg: Color32, panel: Color32) -> Color32 {
    [0.45, 0.40, 0.35, 0.30, 0.25]
        .into_iter()
        .map(|t| mix(fg, bg, t))
        .find(|d| contrast(*d, panel) >= 3.0)
        .unwrap_or(fg)
}

impl Chrome {
    pub fn from_theme(theme: &Theme) -> Self {
        // Bright variants read better as UI accents on either polarity.
        let pick = |dark: usize, light: usize| {
            if theme.is_light() {
                theme.ansi[light]
            } else {
                theme.ansi[dark]
            }
        };
        let panel = mix(
            theme.bg,
            theme.fg,
            if theme.is_light() { 0.05 } else { 0.06 },
        );
        // Secondary text sits 45% of the way back toward the background, or
        // nearer the text where that would leave it too faint on the rail —
        // a background that is itself a colour (Workbench's blue) or a light
        // one pulls a fixed mix below what can be read.
        let dim = dim_on(theme.fg, theme.bg, panel);
        Chrome {
            panel,
            fg: theme.fg,
            dim,
            accent: theme.accent.unwrap_or_else(|| pick(14, 6)),
            amber: pick(11, 3),
            poppy: pick(9, 1),
            green: pick(10, 2),
            cats: {
                let a = &theme.ansi;
                [
                    a[5],
                    a[6],
                    a[3],
                    a[1],
                    a[4],
                    a[2],
                    mix(a[9], a[13], 0.5),
                    a[14],
                ]
            },
            surround: if theme.look.rail.is_some() {
                theme.bg
            } else {
                panel
            },
            well: None,
            form: theme.look.form,
        }
        .with_cats(theme)
    }

    fn with_cats(mut self, theme: &Theme) -> Self {
        if let Some(cats) = theme.look.rail.as_ref().and_then(|r| r.cats) {
            self.cats = cats;
        }
        self
    }

    /// The rail's own: the rest of the chrome's, unless the theme colours the
    /// rail apart from it.
    pub fn rail(theme: &Theme) -> Self {
        let base = Self::from_theme(theme);
        let Some(rail) = &theme.look.rail else {
            return base;
        };
        Chrome {
            panel: rail.bg,
            fg: rail.fg,
            dim: dim_on(rail.fg, rail.bg, rail.bg),
            accent: rail.accent,
            well: Some(rail.well),
            ..base
        }
    }

    /// The corner radius of something `height` tall that is `own` round by
    /// itself.
    pub fn corner(&self, own: f32, height: f32) -> f32 {
        self.form.round.map_or(own, |r| r.min(height / 2.0))
    }

    /// Text on a button filled with the accent: the panel or the text
    /// colour, whichever stands out more against it, or black or white
    /// where neither stands out enough (a mid-tone accent).
    pub fn on_accent(&self) -> Color32 {
        let best = |a: Color32, b: Color32| {
            if contrast(a, self.accent) >= contrast(b, self.accent) {
                a
            } else {
                b
            }
        };
        let theirs = best(self.panel, self.fg);
        if contrast(theirs, self.accent) >= 4.5 {
            theirs
        } else {
            best(Color32::BLACK, Color32::WHITE)
        }
    }

    /// The fill egui puts behind a selected option.
    fn selection(&self) -> Color32 {
        mix(self.panel, self.accent, 0.55)
    }

    /// Text on that fill, which the accent itself is too close to.
    pub fn on_selection(&self) -> Color32 {
        let fill = self.selection();
        [self.fg, self.panel, Color32::BLACK, Color32::WHITE]
            .into_iter()
            .find(|c| contrast(*c, fill) >= 4.5)
            .unwrap_or(self.fg)
    }

    /// What the selected tab is written in, where it is not simply the rail's
    /// text on a tint: its mark, its title, its second line.
    pub fn selected_ink(&self) -> Option<(Color32, Color32, Color32)> {
        match self.form.selected {
            Selected::Bar => None,
            Selected::Fill { fill, text } | Selected::Outline { fill, text, .. } => {
                Some((text, text, mix(text, fill, 0.2)))
            }
        }
    }

    /// Mark a row as the selected one; `own` is its category's colour.
    pub fn paint_selected(&self, p: &egui::Painter, row: egui::Rect, own: Color32) {
        let round = self.corner(4.0, row.height());
        match self.form.selected {
            Selected::Bar => {
                p.rect_filled(row, round, own.gamma_multiply(0.16));
                let bar = egui::Rect::from_min_size(row.min, egui::vec2(3.0, row.height()));
                p.rect_filled(bar, 2.0, own);
            }
            Selected::Fill { fill, .. } => {
                p.rect_filled(row, round, fill);
            }
            Selected::Outline { fill, edge, .. } => {
                let stroke = egui::Stroke::new(self.form.line, edge);
                p.rect(row, round, fill, stroke, egui::StrokeKind::Inside);
            }
        }
    }

    /// The colour a category with this index wears.
    pub fn category(&self, index: usize) -> Color32 {
        self.cats[index % self.cats.len()]
    }

    /// Push it into egui, so panels, text fields and buttons follow too.
    /// `opacity` is the window's: below 1.0 the panels let the desktop
    /// through, and nothing else does.
    pub fn apply(&self, ctx: &egui::Context, theme: &Theme, opacity: f32) {
        // egui keeps a style for a dark system and one for a light system,
        // and `set_visuals` writes only the one in use. On macOS the
        // system's appearance arrives after the first frame, so a Mac in
        // light mode switched to egui's untouched light style: a white rail
        // under this theme's light text. Both get ours, so the chrome
        // follows Giverny's theme and never the system's.
        let v = self.visuals(theme, opacity);
        ctx.set_visuals_of(egui::Theme::Dark, v.clone());
        ctx.set_visuals_of(egui::Theme::Light, v);
        // egui's floating scrollbars are drawn *over* the last ~10px of the
        // content, so as soon as the rail has enough tabs to scroll, the "+"
        // and close buttons at the right edge end up underneath the bar.
        // Reserve the width instead — only when a bar is actually shown, so
        // short rails keep the full width.
        ctx.all_styles_mut(|s| {
            s.spacing.scroll.floating_allocated_width = s.spacing.scroll.bar_width;
        });
    }

    pub fn visuals(&self, theme: &Theme, opacity: f32) -> egui::Visuals {
        let mut v = if theme.is_light() {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        // The rail and the space around the grid. Each is lifted from the
        // terminal by the same tint it always was, and over the same desktop
        // the difference between them survives the alpha.
        v.panel_fill = see_through(self.surround, opacity);
        // Menus, popups and the palette float over the terminal and stay
        // solid: they are read against whatever is under them.
        v.window_fill = self.panel;
        v.faint_bg_color = mix(self.panel, self.fg, 0.05);
        v.extreme_bg_color = self.well.unwrap_or(theme.bg);
        // Per-widget strokes rather than `override_text_color`, which is a
        // blunt instrument: it also overrides the hyperlink colour, so links
        // come out looking like plain text.
        v.widgets.noninteractive.fg_stroke.color = self.fg;
        v.widgets.inactive.fg_stroke.color = self.fg;
        v.widgets.hovered.fg_stroke.color = self.fg;
        v.widgets.active.fg_stroke.color = self.fg;
        v.widgets.open.fg_stroke.color = self.fg;
        v.hyperlink_color = self.accent;
        v.selection.bg_fill = self.selection();
        v.selection.stroke.color = theme.bg;
        v.widgets.noninteractive.bg_fill = self.panel;
        v.widgets.inactive.bg_fill = mix(self.panel, self.fg, 0.10);
        v.widgets.inactive.weak_bg_fill = mix(self.panel, self.fg, 0.07);
        v.widgets.hovered.bg_fill = mix(self.panel, self.fg, 0.18);
        v.widgets.hovered.weak_bg_fill = mix(self.panel, self.fg, 0.14);
        v.widgets.active.bg_fill = mix(self.panel, self.accent, 0.35);
        v.widgets.active.weak_bg_fill = mix(self.panel, self.accent, 0.28);
        if let Some(round) = self.form.round {
            let w = &mut v.widgets;
            for state in [
                &mut w.noninteractive,
                &mut w.inactive,
                &mut w.hovered,
                &mut w.active,
                &mut w.open,
            ] {
                state.corner_radius = egui::CornerRadius::same(round as u8);
            }
            // Menus and windows hold text to their corners.
            v.menu_corner_radius = egui::CornerRadius::same(round.min(12.0) as u8);
            v.window_corner_radius = v.menu_corner_radius;
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_appearance_does_not_change_the_chrome() {
        for theme in [Theme::monet_dark(), Theme::by_name("monet-light")] {
            let chrome = Chrome::from_theme(&theme);
            let ctx = egui::Context::default();
            chrome.apply(&ctx, &theme, 1.0);
            for system in [egui::Theme::Light, egui::Theme::Dark] {
                ctx.set_theme(system);
                let v = &ctx.global_style().visuals;
                assert_eq!(v.panel_fill, chrome.panel, "{system:?} system");
                assert_eq!(v.widgets.noninteractive.fg_stroke.color, chrome.fg);
            }
        }
    }

    #[test]
    fn chrome_follows_the_theme_rather_than_one_palette() {
        let monet = Chrome::from_theme(&Theme::monet_dark());
        let gruvbox = Chrome::from_theme(&Theme::gruvbox());
        assert_ne!(monet.panel, gruvbox.panel, "rail background is themed");
        assert_ne!(monet.accent, gruvbox.accent, "accents are themed");
    }

    /// The house theme keeps the categories it always had; only rose, which
    /// no ANSI slot holds, comes out a shade different.
    #[test]
    fn monet_keeps_its_category_colours() {
        let c = Chrome::from_theme(&Theme::monet_dark());
        let rgb = |v: u32| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
        for (i, want) in [0x9a86b8, 0x5fa3a3, 0xd9b55f, 0xc35b4e, 0x5b7fa6, 0x7ba25a]
            .into_iter()
            .enumerate()
        {
            assert_eq!(c.cats[i], rgb(want), "category {i}");
        }
    }

    /// Every built-in can be read: text against the background, and the rail's
    /// secondary text distinct from both the rail and the primary text.
    #[test]
    fn every_theme_is_readable() {
        for name in Theme::NAMES {
            let theme = Theme::by_name(name);
            let c = Chrome::from_theme(&theme);
            assert!(
                contrast(theme.fg, theme.bg) >= 7.0,
                "{name}: text on background"
            );
            assert!(contrast(c.dim, c.panel) >= 3.0, "{name}: hints on the rail");
            assert!(contrast(c.dim, c.fg) >= 1.5, "{name}: hints look like text");
            assert_ne!(c.accent, c.amber, "{name}: selection looks like attention");
            assert!(
                contrast(c.on_accent(), c.accent) >= 4.5,
                "{name}: a filled button's label"
            );
            assert!(
                contrast(c.on_selection(), c.selection()) >= 4.5,
                "{name}: a selected option"
            );
        }
    }

    /// The rail, the tab selected on it, and the terminal under its texture
    /// and its diffs: text on each can be read, in every theme.
    #[test]
    fn every_look_is_readable() {
        for name in Theme::NAMES {
            let theme = Theme::by_name(name);
            let c = Chrome::rail(&theme);
            // Workbench's lifted blue is a shade under 7.
            assert!(contrast(c.fg, c.panel) >= 6.0, "{name}: text on the rail");
            assert!(contrast(c.dim, c.panel) >= 3.0, "{name}: hints on the rail");
            assert_ne!(c.accent, c.amber, "{name}: live looks like attention");
            if theme.look.rail.is_some() {
                for cat in c.cats {
                    assert!(contrast(cat, c.panel) >= 3.0, "{name}: category {cat:?}");
                }
            }
            if let Some((_, text, dim)) = c.selected_ink() {
                let fill = match c.form.selected {
                    Selected::Fill { fill, .. } | Selected::Outline { fill, .. } => fill,
                    Selected::Bar => unreachable!(),
                };
                assert!(contrast(text, fill) >= 4.5, "{name}: the selected tab");
                assert!(contrast(dim, fill) >= 3.0, "{name}: its second line");
            }
            for tint in theme.look.texture.colours() {
                let ground = theme.bg.blend(tint);
                assert!(
                    contrast(theme.fg, ground) >= 7.0,
                    "{name}: text over {tint:?}"
                );
            }
            if let Some(rail) = &theme.look.rail {
                for tint in rail.texture.colours() {
                    let ground = rail.bg.blend(tint);
                    assert!(
                        contrast(c.dim, ground) >= 3.0,
                        "{name}: hints over {tint:?}"
                    );
                }
            }
            if let Some(b) = theme.look.bands {
                // The text Claude Code sends with each, its own and not the
                // theme's: plain code, then the +/- signs and syntax colours.
                let rgb = Color32::from_rgb;
                for band in [b.added, b.removed, b.added_word, b.removed_word, b.prompt] {
                    let code = rgb(248, 248, 242);
                    assert!(contrast(code, band) >= 4.5, "{name}: code on {band:?}");
                }
                for (ink, band) in [
                    (rgb(120, 225, 120), b.added),
                    (rgb(230, 219, 116), b.added),
                    (rgb(166, 226, 46), b.added),
                    (rgb(200, 150, 255), b.added),
                    (rgb(225, 115, 115), b.removed),
                    (rgb(153, 153, 153), b.prompt),
                ] {
                    let ratio = contrast(ink, band);
                    assert!(ratio >= 2.5, "{name}: {ink:?} on {band:?} is {ratio}");
                }
                // And the two are told apart from the ground and each other.
                assert_ne!(b.added, b.removed);
            }
        }
    }

    /// A theme that says nothing about its look gets the rail it always had.
    #[test]
    fn a_plain_theme_has_one_chrome() {
        let theme = Theme::monet_dark();
        let (c, r) = (Chrome::from_theme(&theme), Chrome::rail(&theme));
        assert_eq!((c.panel, c.fg, c.dim), (r.panel, r.fg, r.dim));
        assert_eq!((c.accent, c.cats), (r.accent, r.cats));
        assert_eq!(c.surround, c.panel);
        assert_eq!(c.corner(4.0, 40.0), 4.0);
        assert!(c.selected_ink().is_none());
    }

    /// A solid window gets the panels it always had.
    #[test]
    fn solid_visuals_are_unchanged() {
        for name in Theme::NAMES {
            let theme = Theme::by_name(name);
            let c = Chrome::from_theme(&theme);
            let v = c.visuals(&theme, 1.0);
            assert_eq!(v.panel_fill, c.surround, "{name}");
            assert_eq!(v.window_fill, c.panel, "{name}");
            assert_eq!(v.extreme_bg_color, theme.bg, "{name}");
        }
    }

    /// See-through changes the panels' alpha and nothing else: popups,
    /// selection and every widget fill stay as solid as before.
    #[test]
    fn see_through_touches_only_the_panel_alpha() {
        for name in Theme::NAMES {
            let theme = Theme::by_name(name);
            let c = Chrome::from_theme(&theme);
            let solid = c.visuals(&theme, 1.0);
            let mut clear = c.visuals(&theme, 0.92);
            assert_eq!(clear.panel_fill.a(), 235, "{name}");
            let [r, g, b, _] = clear.panel_fill.to_srgba_unmultiplied();
            for (got, want) in [
                (r, c.surround.r()),
                (g, c.surround.g()),
                (b, c.surround.b()),
            ] {
                assert!(got.abs_diff(want) <= 1, "{name}: panel hue moved");
            }
            clear.panel_fill = solid.panel_fill;
            assert!(
                clear == solid,
                "{name}: something besides the panel changed"
            );
        }
    }

    /// The rail is a lifted surface; at the opacity the docs suggest it still
    /// differs from the terminal beside it by the tint it had when solid.
    #[test]
    fn the_rail_still_reads_as_its_own_surface() {
        for name in Theme::NAMES {
            let theme = Theme::by_name(name);
            let c = Chrome::rail(&theme);
            let rail = see_through(c.panel, 0.92);
            let grid = see_through(theme.bg, 0.92);
            let step = |x: Color32, y: Color32| {
                x.r().abs_diff(y.r()) as u32
                    + x.g().abs_diff(y.g()) as u32
                    + x.b().abs_diff(y.b()) as u32
            };
            assert!(
                step(rail, grid) * 100 >= step(c.panel, theme.bg) * 85,
                "{name}: rail blends into the grid"
            );
        }
    }

    #[test]
    fn a_theme_can_name_its_own_accent() {
        let c = Chrome::from_theme(&Theme::workbench());
        assert_eq!(c.accent, Color32::from_rgb(0xff, 0x88, 0x00));
    }

    #[test]
    fn light_themes_get_readable_text() {
        for theme in [Theme::monet_light(), Theme::monet_dark()] {
            let c = Chrome::from_theme(&theme);
            let lum = |x: Color32| x.r() as i32 + x.g() as i32 + x.b() as i32;
            // Text must contrast with the panel it sits on, and `dim` must
            // land between the two rather than vanishing into either.
            assert!(
                (lum(c.fg) - lum(c.panel)).abs() > 150,
                "text too close to the panel"
            );
            let between =
                (lum(c.dim) - lum(c.panel)).abs() > 40 && (lum(c.dim) - lum(c.fg)).abs() > 40;
            assert!(between, "dim text is indistinguishable");
        }
    }
}
