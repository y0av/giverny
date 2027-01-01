//! WSLg: a window left on a monitor that went away (#544).
//!
//! When a monitor is unplugged, WSLg's Weston drops its output but leaves
//! the windows that were on it where they were, off every screen still
//! there. Windows then shows such a window past the screen's edge, or
//! minimised and coming back there. Moving it from the Windows side moves
//! only the picture: Weston keeps the window where it was, so it takes no
//! clicks. What Weston does carry out is its own maximise, which puts the
//! window on an output it still has.
//!
//! So a thread watches X's monitors (RandR's, which under WSLg are Weston's
//! outputs). Each time they change, it looks for Giverny's windows that
//! overlap none of them any more, and asks the window manager to maximise
//! each. [`crate::titlebar::Maximize`] then lays the window over the work
//! area by hand, as after any window-manager maximise, and restores it onto
//! the monitor it is on now rather than the one that went.

use crate::titlebar;
use eframe::egui;
use std::ffi::{c_int, c_long, c_uchar, c_uint, c_ulong};
use std::time::Duration;
use x11_dl::xlib::{self, Display, Xlib};
use x11_dl::xrandr::Xrandr;

/// How often to look at X's monitors: a look rather than RandR's events,
/// of which none comes when a monitor (`XRRGetMonitors`'s) is added or
/// deleted on its own, and a look is two round trips to the X server.
const EVERY: Duration = Duration::from_secs(2);

/// `WM_STATE`'s iconic state (ICCCM 4.1.3.1).
const ICONIC: c_ulong = 3;

/// Start watching, on a thread and an X connection of its own. Called once
/// winit has its window, and so its X error handler, which is the whole
/// process's: a window gone between two requests here is an error winit
/// logs, not one that ends the process.
pub fn watch() {
    let spawned = std::thread::Builder::new()
        .name("wslg-lost".into())
        .spawn(|| {
            if let Err(why) = run() {
                tracing::debug!("WSLg: not watching for windows left off screen: {why}");
            }
        });
    if let Err(e) = spawned {
        tracing::debug!("WSLg: not watching for windows left off screen: {e}");
    }
}

fn run() -> Result<(), String> {
    let xlib = Xlib::open().map_err(|e| e.to_string())?;
    let xrandr = Xrandr::open().map_err(|e| e.to_string())?;
    // SAFETY: a display of this thread's own, opened here and used only
    // here; every buffer X hands back is read before it is freed.
    unsafe {
        let display = (xlib.XOpenDisplay)(std::ptr::null());
        if display.is_null() {
            return Err("no X display".into());
        }
        let root = (xlib.XDefaultRootWindow)(display);
        let mut screens = titlebar::x_monitors_on(&xlib, &xrandr, display);
        if screens.is_none() {
            (xlib.XCloseDisplay)(display);
            return Err("no RandR 1.5".into());
        }
        let x = X::new(xlib, display, root);
        // Looks left at the windows: the one at a change and the next, for a
        // window X has not moved yet at the first.
        let mut looks = 0;
        loop {
            std::thread::sleep(EVERY);
            let now = titlebar::x_monitors_on(&x.xlib, &xrandr, display);
            if now != screens {
                tracing::debug!("WSLg: X monitors now {now:?}");
                screens = now;
                looks = 2;
            }
            if looks == 0 {
                continue;
            }
            looks -= 1;
            let Some(screens) = &screens else {
                continue;
            };
            for (window, rect) in x.own_windows() {
                if off_every(rect, screens) {
                    tracing::info!(
                        "WSLg: window {window:#x} at {rect:?} is off every monitor ({screens:?}); maximising it onto one"
                    );
                    x.maximize(window);
                }
            }
            (x.xlib.XFlush)(display);
        }
    }
}

/// Whether `window` overlaps none of `screens`, all in X's pixels.
fn off_every(window: egui::Rect, screens: &[egui::Rect]) -> bool {
    !screens.iter().any(|s| s.intersect(window).is_positive())
}

/// The connection and the atoms asked of it.
struct X {
    xlib: Xlib,
    display: *mut Display,
    root: c_ulong,
    pid_atom: c_ulong,
    wm_state: c_ulong,
    net_wm_state: c_ulong,
    max_vert: c_ulong,
    max_horz: c_ulong,
}

impl X {
    /// # Safety
    /// `display` is open, and `root` its default root window.
    unsafe fn new(xlib: Xlib, display: *mut Display, root: c_ulong) -> Self {
        let atom = |name: &std::ffi::CStr| unsafe { (xlib.XInternAtom)(display, name.as_ptr(), 0) };
        X {
            pid_atom: atom(c"_NET_WM_PID"),
            wm_state: atom(c"WM_STATE"),
            net_wm_state: atom(c"_NET_WM_STATE"),
            max_vert: atom(c"_NET_WM_STATE_MAXIMIZED_VERT"),
            max_horz: atom(c"_NET_WM_STATE_MAXIMIZED_HORZ"),
            xlib,
            display,
            root,
        }
    }

    /// This process's top-level windows that are on screen or minimised,
    /// with where X has each one's client area. Weston puts each in a
    /// frame of its own, so they are the root's children or theirs.
    fn own_windows(&self) -> Vec<(c_ulong, egui::Rect)> {
        let pid = c_ulong::from(std::process::id());
        let mut found = Vec::new();
        for top in self.children(self.root) {
            for window in std::iter::once(top).chain(self.children(top)) {
                if self.card32(window, self.pid_atom) != Some(pid) {
                    continue;
                }
                if !self.shown_or_minimised(window) {
                    continue;
                }
                if let Some(rect) = self.rect(window) {
                    found.push((window, rect));
                }
            }
        }
        found
    }

    fn children(&self, window: c_ulong) -> Vec<c_ulong> {
        let (mut root, mut parent) = (0, 0);
        let mut list: *mut c_ulong = std::ptr::null_mut();
        let mut n: c_uint = 0;
        // SAFETY: the list is copied out before it is freed.
        unsafe {
            if (self.xlib.XQueryTree)(
                self.display,
                window,
                &mut root,
                &mut parent,
                &mut list,
                &mut n,
            ) == 0
                || list.is_null()
            {
                return Vec::new();
            }
            let kids = std::slice::from_raw_parts(list, n as usize).to_vec();
            (self.xlib.XFree)(list.cast());
            kids
        }
    }

    /// The first 32-bit item of a property, if the window has it.
    fn card32(&self, window: c_ulong, property: c_ulong) -> Option<c_ulong> {
        let mut kind: c_ulong = 0;
        let mut format: c_int = 0;
        let (mut items, mut after): (c_ulong, c_ulong) = (0, 0);
        let mut data: *mut c_uchar = std::ptr::null_mut();
        // SAFETY: format-32 data comes as C longs; read before it is freed.
        unsafe {
            let ok = (self.xlib.XGetWindowProperty)(
                self.display,
                window,
                property,
                0,
                1,
                0,
                0, // AnyPropertyType
                &mut kind,
                &mut format,
                &mut items,
                &mut after,
                &mut data,
            ) == 0;
            if data.is_null() {
                return None;
            }
            let value =
                (ok && format == 32 && items >= 1).then(|| *data.cast::<c_long>() as c_ulong);
            (self.xlib.XFree)(data.cast());
            value
        }
    }

    /// Mapped, or iconic: not a window Giverny has hidden on purpose.
    fn shown_or_minimised(&self, window: c_ulong) -> bool {
        // SAFETY: a plain struct X fills in.
        let mapped = unsafe {
            let mut attributes: xlib::XWindowAttributes = std::mem::zeroed();
            (self.xlib.XGetWindowAttributes)(self.display, window, &mut attributes) != 0
                && attributes.map_state != xlib::IsUnmapped
        };
        mapped || self.card32(window, self.wm_state) == Some(ICONIC)
    }

    /// The window's client area, in the root's coordinates.
    fn rect(&self, window: c_ulong) -> Option<egui::Rect> {
        let (mut root, mut child) = (0, 0);
        let (mut x, mut y, mut ax, mut ay) = (0, 0, 0, 0);
        let (mut w, mut h, mut border, mut depth) = (0, 0, 0, 0);
        // SAFETY: plain out-parameters.
        unsafe {
            if (self.xlib.XGetGeometry)(
                self.display,
                window,
                &mut root,
                &mut x,
                &mut y,
                &mut w,
                &mut h,
                &mut border,
                &mut depth,
            ) == 0
                || (self.xlib.XTranslateCoordinates)(
                    self.display,
                    window,
                    self.root,
                    0,
                    0,
                    &mut ax,
                    &mut ay,
                    &mut child,
                ) == 0
            {
                return None;
            }
        }
        (w > 0 && h > 0).then(|| {
            egui::Rect::from_min_size(
                egui::pos2(ax as f32, ay as f32),
                egui::vec2(w as f32, h as f32),
            )
        })
    }

    /// Ask the window manager to maximise `window` (EWMH `_NET_WM_STATE`,
    /// add both maximised states, from an application).
    fn maximize(&self, window: c_ulong) {
        let mut data = xlib::ClientMessageData::new();
        data.set_long(0, 1);
        data.set_long(1, self.max_vert as c_long);
        data.set_long(2, self.max_horz as c_long);
        data.set_long(3, 1);
        let mut event = xlib::XEvent {
            client_message: xlib::XClientMessageEvent {
                type_: xlib::ClientMessage,
                serial: 0,
                send_event: xlib::True,
                display: self.display,
                window,
                message_type: self.net_wm_state,
                format: 32,
                data,
            },
        };
        // SAFETY: an event X copies out before returning.
        unsafe {
            (self.xlib.XSendEvent)(
                self.display,
                self.root,
                xlib::False,
                xlib::SubstructureRedirectMask | xlib::SubstructureNotifyMask,
                &mut event,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f32, y: f32, w: f32, h: f32) -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
    }

    #[test]
    fn a_window_where_an_unplugged_monitor_was_is_off_every_one() {
        // A 2880×1800 laptop, after the 2560×1080 screen right of it went.
        let screens = [r(0.0, 0.0, 2880.0, 1800.0)];
        assert!(off_every(r(2884.0, 40.0, 1482.0, 1095.0), &screens));
        // Even a sliver on the laptop is a window the user can reach.
        assert!(!off_every(r(2800.0, 40.0, 1482.0, 1095.0), &screens));
        // Touching the edge is not overlapping it.
        assert!(off_every(r(2880.0, 40.0, 1482.0, 1095.0), &screens));
        assert!(!off_every(r(100.0, 100.0, 800.0, 600.0), &screens));
    }
}
