//! Ctrl+hover previews of image paths.
//!
//! Claude prints the paths of the screenshots and images it makes as plain
//! text, and no terminal shows an image it was not sent. So the preview is
//! Giverny's own: hold Ctrl over a printed path to an image, where the path
//! is already underlined, and the image appears beside it.
//!
//! The UI thread never touches the file. A worker stats it, decodes it and
//! shrinks it to the size it will be drawn at. The widget asks again each
//! time a hover starts, so an image Claude has overwritten shows its new
//! pixels, and an unchanged one comes back from the cache without decoding.
//!
//! A path is resolved on this machine. With ssh or a container shell in the
//! foreground it most likely names a file on the other side, and a local file
//! that happens to share the path would be the wrong picture, shown with
//! confidence. Those tabs get a note instead.

use std::collections::VecDeque;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crossbeam_channel::{Receiver, Sender};
use egui::{Color32, Pos2, Rect, Vec2};

use crate::search::ClickTarget;

/// Extensions worth trying. Decoding goes by the file's content; this only
/// keeps Ctrl over `main.rs` from reading it.
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp"];

/// Foreground programs whose output names paths on another machine or
/// filesystem. Matched against `comm` on Linux, the process name elsewhere.
#[cfg(unix)]
const REMOTE_COMMANDS: &[&str] = &[
    "ssh",
    "autossh",
    "sshpass",
    "mosh-client",
    "mosh",
    "et",
    "telnet",
    "docker",
    "podman",
    "kubectl",
];

/// The largest image the popup shows, in points, before the window's own
/// share of it ([`max_image`]) applies.
const MAX_W: f32 = 520.0;
const MAX_H: f32 = 360.0;
/// Padding inside the popup, and between it and the window edge.
const PAD: f32 = 6.0;
/// Room under the image for the caption, in points.
const CAPTION: f32 = 18.0;
/// Between the hovered path and the popup.
const GAP: f32 = 4.0;
const CAPTION_FONT: f32 = 11.0;

/// Refused before decoding: a header claiming more than this is a mistake
/// or an attack on the allocator, not a screenshot.
const MAX_SIDE: u32 = 20_000;
const MAX_ALLOC: u64 = 256 * 1024 * 1024;
/// Decoded previews kept as textures.
const KEEP: usize = 8;
/// Answers kept for the tab that asked.
const VERDICTS: usize = 16;

/// The image a click target names, when it is one worth previewing.
pub(crate) fn image_path(target: &ClickTarget) -> Option<PathBuf> {
    let path = match target {
        ClickTarget::File(path, _) => path.clone(),
        ClickTarget::Url(url) => file_url_path(url)?,
    };
    is_image(&path).then_some(path)
}

fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// `file://[host]/path` (an OSC 8 link) → the path, when the host is this
/// machine.
fn file_url_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let (host, path) = rest.split_at(rest.find('/')?);
    let local = host.is_empty()
        || host.eq_ignore_ascii_case("localhost")
        || crate::session::local_hostname().is_some_and(|h| h.eq_ignore_ascii_case(host));
    if !local {
        return None;
    }
    let path = crate::tee::percent_decode(path.as_bytes())?;
    // `file:///C:/x` is `C:/x` on Windows.
    let drive = path.as_bytes().get(2) == Some(&b':');
    if cfg!(windows) && drive {
        return Some(PathBuf::from(&path[1..]));
    }
    Some(PathBuf::from(path))
}

/// What identifies a file's contents without reading them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    modified: Option<SystemTime>,
    len: u64,
}

/// A decoded preview, shrunk to fit.
struct Thumb {
    size: [usize; 2],
    rgba: Vec<u8>,
    /// The file's own dimensions, for the caption.
    source: [u32; 2],
    alpha: bool,
}

/// What the worker made of a request.
enum Outcome {
    /// New to the cache, changed since, or wanted at another size.
    Decoded {
        stamp: Stamp,
        thumb: Thumb,
    },
    /// The cached preview is still the file.
    Unchanged,
    /// This program is in the tab's foreground, so the path is probably not
    /// on this machine.
    Remote(String),
    Failed(String),
}

struct Request {
    ticket: u64,
    path: PathBuf,
    /// The cached preview's stamp, when it was made at this size.
    known: Option<Stamp>,
    /// Box to shrink into, in pixels.
    fit_px: [u32; 2],
    shell_pid: Option<u32>,
    ctx: egui::Context,
}

struct Reply {
    ticket: u64,
    path: PathBuf,
    fit_px: [u32; 2],
    outcome: Outcome,
}

struct Entry {
    path: PathBuf,
    stamp: Stamp,
    fit_px: [u32; 2],
    texture: egui::TextureHandle,
    source: [u32; 2],
    alpha: bool,
    used: u64,
}

enum Verdict {
    Ready,
    Remote(String),
    Failed(String),
}

/// Previews shared by every tab: the worker, decoded textures, and the
/// answers to recent requests.
pub struct Previews {
    requests: Option<Sender<Request>>,
    reply_tx: Sender<Reply>,
    replies: Receiver<Reply>,
    entries: Vec<Entry>,
    verdicts: VecDeque<(u64, Verdict)>,
    tickets: u64,
    clock: u64,
    /// The transparency checkerboard, and whether it was made for dark mode.
    checker: Option<(bool, egui::TextureHandle)>,
}

impl Default for Previews {
    fn default() -> Self {
        let (reply_tx, replies) = crossbeam_channel::unbounded();
        Self {
            requests: None,
            reply_tx,
            replies,
            entries: Vec::new(),
            verdicts: VecDeque::new(),
            tickets: 0,
            clock: 0,
            checker: None,
        }
    }
}

impl Previews {
    /// Ask for `path`'s preview, sized for this window. The answer is drawn
    /// by [`Self::paint`] with the returned ticket.
    pub(crate) fn request(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        shell_pid: Option<u32>,
    ) -> u64 {
        self.tickets += 1;
        let ticket = self.tickets;
        let ppp = ctx.pixels_per_point();
        let max = max_image(ctx.content_rect().shrink(PAD));
        let fit_px = [
            (max.x * ppp).round().max(1.0) as u32,
            (max.y * ppp).round().max(1.0) as u32,
        ];
        let known = self
            .entries
            .iter()
            .find(|e| e.path == path && e.fit_px == fit_px)
            .map(|e| e.stamp);
        let request = Request {
            ticket,
            path: path.to_path_buf(),
            known,
            fit_px,
            shell_pid,
            ctx: ctx.clone(),
        };
        let reply_tx = self.reply_tx.clone();
        let requests = self.requests.get_or_insert_with(|| spawn_worker(reply_tx));
        if requests.send(request).is_err() {
            // The worker is gone; the next hover starts another.
            self.requests = None;
            self.verdicts
                .push_back((ticket, Verdict::Failed("the previewer stopped".into())));
        }
        ticket
    }

    /// Take in the worker's answers. Textures are made here, on the UI thread.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(reply) = self.replies.try_recv() {
            let verdict = match reply.outcome {
                Outcome::Decoded { stamp, thumb } => {
                    let image = egui::ColorImage::from_rgba_unmultiplied(thumb.size, &thumb.rgba);
                    let texture = ctx.load_texture(
                        format!("giverny-preview-{}", reply.ticket),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    self.entries.retain(|e| e.path != reply.path);
                    self.clock += 1;
                    self.entries.push(Entry {
                        path: reply.path,
                        stamp,
                        fit_px: reply.fit_px,
                        texture,
                        source: thumb.source,
                        alpha: thumb.alpha,
                        used: self.clock,
                    });
                    if self.entries.len() > KEEP
                        && let Some(oldest) = self
                            .entries
                            .iter()
                            .enumerate()
                            .min_by_key(|(_, e)| e.used)
                            .map(|(i, _)| i)
                    {
                        self.entries.swap_remove(oldest);
                    }
                    Verdict::Ready
                }
                Outcome::Unchanged => Verdict::Ready,
                Outcome::Remote(name) => Verdict::Remote(name),
                Outcome::Failed(why) => Verdict::Failed(why),
            };
            self.verdicts.push_back((reply.ticket, verdict));
            while self.verdicts.len() > VERDICTS {
                self.verdicts.pop_front();
            }
        }
    }

    /// Draw the answer to `ticket` beside `anchor`, the hovered path's cells
    /// in points. Nothing while the worker is still on it.
    pub(crate) fn paint(&mut self, ui: &egui::Ui, ticket: u64, path: &Path, anchor: Rect) {
        let Some((_, verdict)) = self.verdicts.iter().find(|(t, _)| *t == ticket) else {
            return;
        };
        let note = match verdict {
            Verdict::Ready => None,
            Verdict::Remote(name) => Some(format!("No preview inside {name}")),
            Verdict::Failed(why) => Some(format!("No preview: {why}")),
        };
        let ctx = ui.ctx();
        let ppp = ctx.pixels_per_point();
        let bounds = ctx.content_rect().shrink(PAD);
        let visuals = &ui.style().visuals;
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::unique("giverny-image-preview"),
        ));
        let font = egui::FontId::monospace(CAPTION_FONT);

        let shown = match note {
            Some(note) => {
                let galley = painter.layout_no_wrap(note, font, visuals.weak_text_color());
                let frame = place(anchor, galley.size() + Vec2::splat(2.0 * PAD), bounds);
                frame_shape(&painter, visuals, frame, ppp);
                painter.galley(
                    snap(frame.min + Vec2::splat(PAD), ppp),
                    galley,
                    visuals.weak_text_color(),
                );
                return;
            }
            None => {
                let Some(entry) = self.entries.iter_mut().find(|e| e.path == path) else {
                    return;
                };
                self.clock += 1;
                entry.used = self.clock;
                (
                    entry.texture.id(),
                    entry.texture.resolution_vec2() / ppp,
                    entry.source,
                    entry.stamp.len,
                    entry.alpha,
                )
            }
        };
        let (texture, natural, source, bytes, alpha) = shown;

        let image = fit(natural, max_image(bounds));
        let caption = format!(
            "{} \u{d7} {} \u{b7} {}",
            source[0],
            source[1],
            human_bytes(bytes)
        );
        let galley = painter.layout_no_wrap(caption, font, visuals.weak_text_color());
        let inner_w = image.x.max(galley.size().x);
        let size = Vec2::new(inner_w + 2.0 * PAD, image.y + CAPTION + 2.0 * PAD);
        let frame = place(anchor, size, bounds);
        frame_shape(&painter, visuals, frame, ppp);

        let image_min = snap(
            frame.min + Vec2::new(PAD + (inner_w - image.x) / 2.0, PAD),
            ppp,
        );
        let image_rect = Rect::from_min_size(image_min, image);
        if alpha {
            let checker = self.checker(ctx, visuals.dark_mode);
            // Two texels per 16 points: checks of 8.
            let uv = Rect::from_min_max(Pos2::ZERO, (image / 16.0).to_pos2());
            painter.image(checker, image_rect, uv, Color32::WHITE);
        }
        painter.image(
            texture,
            image_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        let caption_pos = Pos2::new(
            frame.min.x + PAD,
            image_rect.max.y + (CAPTION - galley.size().y) / 2.0 + 1.0,
        );
        painter.galley(snap(caption_pos, ppp), galley, visuals.weak_text_color());
    }

    fn checker(&mut self, ctx: &egui::Context, dark: bool) -> egui::TextureId {
        if let Some((made_dark, texture)) = &self.checker
            && *made_dark == dark
        {
            return texture.id();
        }
        let (a, b) = if dark { (0x2b, 0x37) } else { (0xe4, 0xf0) };
        let pixels = [a, b, b, a]
            .into_iter()
            .flat_map(|g| [g, g, g, 0xff])
            .collect::<Vec<u8>>();
        let image = egui::ColorImage::from_rgba_unmultiplied([2, 2], &pixels);
        let texture = ctx.load_texture(
            "giverny-preview-checker",
            image,
            egui::TextureOptions::NEAREST_REPEAT,
        );
        let id = texture.id();
        self.checker = Some((dark, texture));
        id
    }
}

/// The popup's background: egui's own popup look, so it matches the
/// search and hint bars.
fn frame_shape(painter: &egui::Painter, visuals: &egui::Visuals, frame: Rect, ppp: f32) {
    let frame = Rect::from_min_size(snap(frame.min, ppp), frame.size());
    let radius = visuals.window_corner_radius;
    painter.add(visuals.popup_shadow.as_shape(frame, radius));
    painter.rect(
        frame,
        radius,
        visuals.window_fill(),
        visuals.window_stroke(),
        egui::StrokeKind::Inside,
    );
}

/// The image's share of the window: a preview should not cover the
/// terminal it is explaining.
fn max_image(bounds: Rect) -> Vec2 {
    Vec2::new(
        MAX_W.min(bounds.width() * 0.6),
        MAX_H.min(bounds.height() * 0.45 - CAPTION - 2.0 * PAD),
    )
    .max(Vec2::splat(32.0))
}

/// `natural` scaled into `max`, never enlarged: a 16-pixel icon is shown at
/// 16 pixels.
fn fit(natural: Vec2, max: Vec2) -> Vec2 {
    let scale = (max.x / natural.x).min(max.y / natural.y).min(1.0);
    natural * scale
}

/// Under the path when it fits, over it when it does not, and pressed
/// against the window edge sideways. Starts at the path's first cell, so
/// the popup holds still while the pointer moves along it.
fn place(anchor: Rect, size: Vec2, bounds: Rect) -> Rect {
    let below = anchor.max.y + GAP;
    let above = anchor.min.y - GAP - size.y;
    let y = if below + size.y <= bounds.max.y {
        below
    } else if above >= bounds.min.y {
        above
    } else if bounds.max.y - anchor.max.y >= anchor.min.y - bounds.min.y {
        (bounds.max.y - size.y).max(bounds.min.y)
    } else {
        bounds.min.y
    };
    let x = anchor.min.x.min(bounds.max.x - size.x).max(bounds.min.x);
    Rect::from_min_size(Pos2::new(x, y), size)
}

/// Onto the pixel grid, so the image is drawn one texel per pixel.
fn snap(p: Pos2, ppp: f32) -> Pos2 {
    Pos2::new((p.x * ppp).round() / ppp, (p.y * ppp).round() / ppp)
}

fn human_bytes(n: u64) -> String {
    const K: f64 = 1024.0;
    let f = n as f64;
    if f < K {
        format!("{n} B")
    } else if f < K * K {
        format!("{:.0} KB", f / K)
    } else {
        format!("{:.1} MB", f / (K * K))
    }
}

fn spawn_worker(replies: Sender<Reply>) -> Sender<Request> {
    let (tx, rx) = crossbeam_channel::unbounded();
    // On failure the closure, and the receiver with it, is dropped: the send
    // that follows fails and says so.
    if let Err(e) = std::thread::Builder::new()
        .name("giverny-preview".into())
        .spawn(move || worker(rx, replies))
    {
        tracing::warn!("image preview worker: {e}");
    }
    tx
}

fn worker(requests: Receiver<Request>, replies: Sender<Reply>) {
    while let Ok(mut request) = requests.recv() {
        // Only the latest hover is still wanted.
        while let Ok(newer) = requests.try_recv() {
            request = newer;
        }
        let Request {
            ticket,
            path,
            known,
            fit_px,
            shell_pid,
            ctx,
        } = request;
        let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
            examine(&path, known, fit_px, shell_pid)
        }))
        .unwrap_or_else(|_| Outcome::Failed("the decoder crashed".into()));
        let reply = Reply {
            ticket,
            path,
            fit_px,
            outcome,
        };
        if replies.send(reply).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

fn examine(path: &Path, known: Option<Stamp>, fit_px: [u32; 2], shell: Option<u32>) -> Outcome {
    if let Some(name) = shell.and_then(remote_foreground) {
        return Outcome::Remote(name);
    }
    let meta = match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => meta,
        Ok(_) => return Outcome::Failed("not a file".into()),
        Err(e) => return Outcome::Failed(io_reason(&e)),
    };
    let stamp = Stamp {
        modified: meta.modified().ok(),
        len: meta.len(),
    };
    if known == Some(stamp) {
        return Outcome::Unchanged;
    }
    match decode(path, fit_px) {
        Ok(thumb) => Outcome::Decoded { stamp, thumb },
        Err(e) => Outcome::Failed(image_reason(&e)),
    }
}

fn decode(path: &Path, fit_px: [u32; 2]) -> image::ImageResult<Thumb> {
    let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let image = reader.decode()?;
    let source = [image.width(), image.height()];
    let image = if source[0] > fit_px[0] || source[1] > fit_px[1] {
        image.thumbnail(fit_px[0], fit_px[1])
    } else {
        image
    };
    let rgba = image.into_rgba8();
    let alpha = rgba.pixels().any(|p| p.0[3] < 255);
    Ok(Thumb {
        size: [rgba.width() as usize, rgba.height() as usize],
        rgba: rgba.into_raw(),
        source,
        alpha,
    })
}

fn image_reason(e: &image::ImageError) -> String {
    use image::ImageError;
    match e {
        ImageError::Unsupported(_) => "format not supported".into(),
        ImageError::Limits(_) => "too large to preview".into(),
        ImageError::IoError(e) => io_reason(e),
        _ => "not a readable image".into(),
    }
}

fn io_reason(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "file not found".into(),
        std::io::ErrorKind::PermissionDenied => "permission denied".into(),
        _ => e.to_string(),
    }
}

#[cfg(unix)]
fn is_remote(name: &str) -> bool {
    REMOTE_COMMANDS.contains(&name)
}

/// The remote-shell program in the foreground of `shell_pid`'s terminal.
///
/// Linux reads the terminal's foreground process group from the shell's
/// `stat`: that is the job the shell handed the terminal to, so a local
/// Claude running `ssh host ls` as a tool does not count, and `ssh` started
/// as the tab's own command does.
#[cfg(target_os = "linux")]
fn remote_foreground(shell_pid: u32) -> Option<String> {
    let stat = std::fs::read_to_string(format!("/proc/{shell_pid}/stat")).ok()?;
    let group = foreground_group(&stat)?;
    let comm = std::fs::read_to_string(format!("/proc/{group}/comm")).ok()?;
    let name = comm.trim();
    is_remote(name).then(|| name.to_string())
}

/// `tpgid`, the eighth field of `/proc/<pid>/stat`. `comm` (the second) may
/// hold spaces and parentheses, so fields are counted from its last `)`.
#[cfg(target_os = "linux")]
fn foreground_group(stat: &str) -> Option<u32> {
    let (_, rest) = stat.rsplit_once(')')?;
    let group: i64 = rest.split_whitespace().nth(5)?.parse().ok()?;
    u32::try_from(group).ok().filter(|&g| g > 0)
}

/// Elsewhere there is no `tpgid` to read: the shell itself, or its newest
/// child, which is what `procs::foreground_command` takes for the
/// foreground too.
#[cfg(all(unix, not(target_os = "linux")))]
fn remote_foreground(shell_pid: u32) -> Option<String> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let shell = Pid::from_u32(shell_pid);
    let newest_child = sys
        .processes()
        .values()
        .filter(|p| p.parent() == Some(shell))
        .max_by_key(|p| p.start_time());
    [sys.process(shell), newest_child]
        .into_iter()
        .flatten()
        .map(|p| p.name().to_string_lossy().into_owned())
        .find(|name| is_remote(name))
}

#[cfg(not(unix))]
fn remote_foreground(_shell_pid: u32) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_image_paths_are_previewed() {
        let file = |p: &str| ClickTarget::File(PathBuf::from(p), None);
        assert!(image_path(&file("/tmp/shot.png")).is_some());
        assert!(image_path(&file("/tmp/Photo.JPEG")).is_some());
        assert!(image_path(&file("/tmp/anim.gif")).is_some());
        assert!(image_path(&file("/tmp/main.rs")).is_none());
        assert!(image_path(&file("/tmp/png")).is_none());
        let url = |u: &str| ClickTarget::Url(u.into());
        assert!(image_path(&url("https://example.com/a.png")).is_none());
    }

    #[test]
    fn file_urls_are_local_paths() {
        assert_eq!(
            file_url_path("file:///tmp/my%20shot.png"),
            Some(PathBuf::from("/tmp/my shot.png"))
        );
        assert_eq!(
            file_url_path("file://localhost/tmp/a.png"),
            Some(PathBuf::from("/tmp/a.png"))
        );
        assert_eq!(file_url_path("file://elsewhere.invalid/tmp/a.png"), None);
        assert_eq!(file_url_path("https://example.com/a.png"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_foreground_group_is_read_past_an_awkward_comm() {
        let stat = "4242 (my (odd) sh) S 1 4242 4242 34816 5150 4194304 0 0";
        assert_eq!(foreground_group(stat), Some(5150));
        let detached = "4242 (sh) S 1 4242 4242 0 -1 4194304 0 0";
        assert_eq!(foreground_group(detached), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn this_process_is_not_a_remote_shell() {
        assert_eq!(remote_foreground(std::process::id()), None);
    }

    #[cfg(unix)]
    #[test]
    fn remote_shells_are_known_by_name() {
        assert!(is_remote("ssh"));
        assert!(is_remote("mosh-client"));
        assert!(!is_remote("claude"));
        assert!(!is_remote("sshd"));
    }

    #[test]
    fn large_images_shrink_and_small_ones_keep_their_size() {
        let max = Vec2::new(400.0, 300.0);
        assert_eq!(fit(Vec2::new(1600.0, 900.0), max), Vec2::new(400.0, 225.0));
        assert_eq!(fit(Vec2::new(300.0, 1200.0), max), Vec2::new(75.0, 300.0));
        assert_eq!(fit(Vec2::new(16.0, 16.0), max), Vec2::new(16.0, 16.0));
    }

    #[test]
    fn the_popup_goes_under_the_path_then_over_it() {
        let bounds = Rect::from_min_max(Pos2::ZERO, Pos2::new(800.0, 600.0));
        let size = Vec2::new(200.0, 150.0);
        let near_top = Rect::from_min_size(Pos2::new(100.0, 40.0), Vec2::new(80.0, 16.0));
        let r = place(near_top, size, bounds);
        assert_eq!(r.min, Pos2::new(100.0, 56.0 + GAP));

        let near_bottom = Rect::from_min_size(Pos2::new(100.0, 560.0), Vec2::new(80.0, 16.0));
        let r = place(near_bottom, size, bounds);
        assert_eq!(r.max.y, 560.0 - GAP);

        let at_right = Rect::from_min_size(Pos2::new(750.0, 40.0), Vec2::new(40.0, 16.0));
        let r = place(at_right, size, bounds);
        assert_eq!(r.max.x, 800.0);
    }

    #[test]
    fn a_popup_too_tall_for_either_side_stays_in_the_window() {
        let bounds = Rect::from_min_max(Pos2::ZERO, Pos2::new(800.0, 300.0));
        let anchor = Rect::from_min_size(Pos2::new(10.0, 140.0), Vec2::new(80.0, 16.0));
        let r = place(anchor, Vec2::new(200.0, 200.0), bounds);
        assert!(bounds.contains_rect(r), "{r:?}");
    }

    #[test]
    fn sizes_read_like_a_file_manager() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(245 * 1024), "245 KB");
        assert_eq!(human_bytes(3 * 1024 * 1024 + 300 * 1024), "3.3 MB");
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("giverny-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    #[test]
    fn a_big_image_is_shrunk_on_decode_and_keeps_its_size_in_the_caption() {
        let path = scratch("big.png");
        image::RgbImage::from_pixel(3000, 1000, image::Rgb([10, 20, 30]))
            .save(&path)
            .unwrap();
        let thumb = decode(&path, [600, 400]).unwrap();
        assert_eq!(thumb.source, [3000, 1000]);
        assert_eq!(thumb.size, [600, 200]);
        assert_eq!(thumb.rgba.len(), 600 * 200 * 4);
        assert!(!thumb.alpha);
    }

    #[test]
    fn transparency_is_noticed() {
        let path = scratch("clear.png");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([0, 0, 0, 0]))
            .save(&path)
            .unwrap();
        let thumb = decode(&path, [600, 400]).unwrap();
        assert_eq!(thumb.size, [8, 8]);
        assert!(thumb.alpha);
    }

    #[test]
    fn jpeg_decodes() {
        let path = scratch("photo.jpg");
        image::RgbImage::from_pixel(64, 48, image::Rgb([200, 100, 50]))
            .save(&path)
            .unwrap();
        assert_eq!(decode(&path, [600, 400]).unwrap().source, [64, 48]);
    }

    #[test]
    fn a_file_that_is_not_an_image_says_so() {
        let path = scratch("fake.png");
        std::fs::write(&path, b"not an image at all").unwrap();
        let Outcome::Failed(why) = examine(&path, None, [600, 400], None) else {
            panic!("decoded garbage");
        };
        assert!(
            why == "format not supported" || why == "not a readable image",
            "{why}"
        );
    }

    #[test]
    fn an_unchanged_file_is_not_decoded_again() {
        let path = scratch("same.png");
        image::RgbImage::from_pixel(4, 4, image::Rgb([1, 2, 3]))
            .save(&path)
            .unwrap();
        let Outcome::Decoded { stamp, .. } = examine(&path, None, [600, 400], None) else {
            panic!("first look decodes");
        };
        assert!(matches!(
            examine(&path, Some(stamp), [600, 400], None),
            Outcome::Unchanged
        ));
    }

    #[test]
    fn a_missing_file_is_named() {
        let path = scratch("gone.png");
        let _ = std::fs::remove_file(&path);
        let Outcome::Failed(why) = examine(&path, None, [600, 400], None) else {
            panic!("missing file decoded");
        };
        assert_eq!(why, "file not found");
    }
}
