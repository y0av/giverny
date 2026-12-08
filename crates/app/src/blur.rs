//! Frosted glass behind a see-through window (`window.blur`).
//!
//! A window never sees what is behind it, so the blur has to be the
//! compositor's: Giverny can only ask. On Wayland it asks through the
//! standard background-effect protocol (KWin 6.5 and later offer it, and
//! dropped the KDE-only one), falling back to winit's KDE blur for an older
//! Plasma. On X11 it sets the window property KWin reads, and on macOS
//! winit asks the window server. Everywhere else the asking does nothing.
//!
//! The extra windows are egui viewports, and egui does not hand out their
//! winit windows, so eframe (patched, see `vendor/eframe`) tells this module
//! about every window it opens. Weak references only: a closed window is
//! eframe's to drop.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use winit::window::Window;

static WANTED: AtomicBool = AtomicBool::new(false);
static WINDOWS: Mutex<Vec<Weak<Window>>> = Mutex::new(Vec::new());

/// Before the first window opens: whether it should open blurred, and the
/// hook that hears about every window after it.
pub fn install(on: bool) {
    WANTED.store(on, Ordering::Relaxed);
    eframe::on_window_opened(opened);
}

fn opened(window: &Arc<Window>) {
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
    wayland::opened(window);
    let mut windows = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    windows.retain(|w| w.strong_count() > 0);
    windows.push(Arc::downgrade(window));
    if WANTED.load(Ordering::Relaxed) {
        apply(window, true);
    }
}

/// Blur behind every open window, or stop. Whether that changed anything:
/// a change shows from the next frame on.
pub fn set(on: bool) -> bool {
    if WANTED.swap(on, Ordering::Relaxed) == on {
        return false;
    }
    let windows: Vec<Arc<Window>> = WINDOWS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .filter_map(Weak::upgrade)
        .collect();
    tracing::info!(
        "window.blur: {} behind {} window(s)",
        if on { "asking for blur" } else { "no blur" },
        windows.len()
    );
    for window in &windows {
        apply(window, on);
    }
    true
}

fn apply(window: &Window, on: bool) {
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
    {
        if wayland::apply(window, on) {
            return;
        }
        x11::apply(window, on);
    }
    // macOS, and Wayland compositors with only KDE's older blur protocol; a
    // no-op everywhere else.
    window.set_blur(on);
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
mod wayland {
    //! `ext-background-effect-v1`, on a connection of our own to winit's
    //! display: a queue of its own, so nothing here touches winit's events.

    use std::collections::HashMap;
    use std::sync::Mutex;

    use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
    use wayland_backend::client::{Backend, ObjectId};
    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::{
        wl_compositor::WlCompositor, wl_region::WlRegion, wl_registry::WlRegistry,
        wl_surface::WlSurface,
    };
    use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
    use wayland_protocols::ext::background_effect::v1::client::{
        ext_background_effect_manager_v1::{self, ExtBackgroundEffectManagerV1},
        ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
    };
    use winit::window::Window;

    /// Where the blur region ends: past any surface, and the compositor
    /// clips it to the surface's size.
    const EVERYWHERE: i32 = 1 << 20;

    #[derive(Default)]
    struct Caps {
        blur: bool,
    }

    impl Dispatch<WlRegistry, GlobalListContents> for Caps {
        fn event(
            _: &mut Self,
            _: &WlRegistry,
            _: <WlRegistry as Proxy>::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<ExtBackgroundEffectManagerV1, ()> for Caps {
        fn event(
            caps: &mut Self,
            _: &ExtBackgroundEffectManagerV1,
            event: ext_background_effect_manager_v1::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let ext_background_effect_manager_v1::Event::Capabilities {
                flags: WEnum::Value(flags),
            } = event
            {
                caps.blur = flags.contains(ext_background_effect_manager_v1::Capability::Blur);
            }
        }
    }

    wayland_client::delegate_noop!(Caps: ignore WlCompositor);
    wayland_client::delegate_noop!(Caps: ignore WlRegion);
    wayland_client::delegate_noop!(Caps: ignore ExtBackgroundEffectSurfaceV1);

    struct Effects {
        conn: Connection,
        queue: EventQueue<Caps>,
        caps: Caps,
        compositor: WlCompositor,
        manager: ExtBackgroundEffectManagerV1,
        /// By the surface's address.
        surfaces: HashMap<usize, ExtBackgroundEffectSurfaceV1>,
    }

    /// `None` until a Wayland window asks; then the protocol, or `Err` for a
    /// compositor without it (asked once).
    static EFFECTS: Mutex<Option<Result<Effects, ()>>> = Mutex::new(None);

    fn handles(window: &Window) -> Option<(*mut std::ffi::c_void, *mut std::ffi::c_void)> {
        let RawDisplayHandle::Wayland(display) = window.display_handle().ok()?.as_raw() else {
            return None;
        };
        let RawWindowHandle::Wayland(surface) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        Some((display.display.as_ptr(), surface.surface.as_ptr()))
    }

    fn connect(display: *mut std::ffi::c_void) -> Result<Effects, String> {
        // SAFETY: winit's display, open for as long as its windows are, and
        // the windows are what this is used for.
        let backend = unsafe { Backend::from_foreign_display(display.cast()) };
        let conn = Connection::from_backend(backend);
        let (globals, mut queue) = registry_queue_init::<Caps>(&conn).map_err(|e| e.to_string())?;
        let qh = queue.handle();
        let manager: ExtBackgroundEffectManagerV1 = globals
            .bind(&qh, 1..=1, ())
            .map_err(|_| "the compositor does not offer ext-background-effect-v1".to_string())?;
        let compositor: WlCompositor = globals.bind(&qh, 1..=4, ()).map_err(|e| e.to_string())?;
        let mut caps = Caps::default();
        // The capabilities come when the manager is bound.
        queue.roundtrip(&mut caps).map_err(|e| e.to_string())?;
        if !caps.blur {
            return Err("the compositor's background effects do not include blur".into());
        }
        Ok(Effects {
            conn,
            queue,
            caps,
            compositor,
            manager,
            surfaces: HashMap::new(),
        })
    }

    /// A window just opened: a surface at an address a closed window used is
    /// a new surface.
    pub fn opened(window: &Window) {
        let Some((_, surface)) = handles(window) else {
            return;
        };
        if let Some(Ok(effects)) = EFFECTS.lock().unwrap_or_else(|e| e.into_inner()).as_mut()
            && let Some(old) = effects.surfaces.remove(&(surface as usize))
        {
            old.destroy();
        }
    }

    /// Ask for blur behind `window`, or stop. `false` when this is not a
    /// Wayland window or the compositor does not speak the protocol, so the
    /// caller can try another way.
    pub fn apply(window: &Window, on: bool) -> bool {
        let Some((display, surface)) = handles(window) else {
            return false;
        };
        let mut slot = EFFECTS.lock().unwrap_or_else(|e| e.into_inner());
        let effects = slot.get_or_insert_with(|| {
            connect(display).map_err(|why| {
                tracing::info!("window.blur: {why}; trying KDE's older blur");
            })
        });
        let Ok(effects) = effects else {
            return false;
        };
        // Capabilities can change while running; read any that came.
        let _ = effects.queue.dispatch_pending(&mut effects.caps);
        let key = surface as usize;
        let qh = effects.queue.handle();
        if on {
            if !effects.caps.blur || effects.surfaces.contains_key(&key) {
                return true;
            }
            // SAFETY: winit's live surface; the proxy made here is used only
            // while the window holding it is open.
            let Ok(id) = (unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) })
            else {
                return false;
            };
            let Ok(surface) = WlSurface::from_id(&effects.conn, id) else {
                return false;
            };
            let effect = effects.manager.get_background_effect(&surface, &qh, ());
            let region = effects.compositor.create_region(&qh, ());
            region.add(0, 0, EVERYWHERE, EVERYWHERE);
            effect.set_blur_region(Some(&region));
            region.destroy();
            effects.surfaces.insert(key, effect);
        } else if let Some(effect) = effects.surfaces.remove(&key) {
            effect.set_blur_region(None);
            effect.destroy();
        }
        // Applied on the surface's next commit, which is the next frame.
        let _ = effects.conn.flush();
        true
    }
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
mod x11 {
    use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
    use winit::window::Window;
    use x11_dl::xlib::{False, PropModeReplace, XA_CARDINAL, Xlib};

    /// KWin on X11 blurs behind a window that carries
    /// `_KDE_NET_WM_BLUR_BEHIND_REGION`; an empty region means all of it.
    /// winit leaves X11 out, so this sets it. Other window managers ignore
    /// it.
    pub fn apply(window: &Window, on: bool) {
        let (Ok(display), Ok(handle)) = (window.display_handle(), window.window_handle()) else {
            return;
        };
        let (RawDisplayHandle::Xlib(display), RawWindowHandle::Xlib(handle)) =
            (display.as_raw(), handle.as_raw())
        else {
            return;
        };
        let Some(display) = display.display else {
            return;
        };
        let Ok(xlib) = Xlib::open() else {
            return;
        };
        let display = display.as_ptr().cast();
        // SAFETY: winit's open connection and its window, used from the
        // thread winit uses them from.
        unsafe {
            let atom =
                (xlib.XInternAtom)(display, c"_KDE_NET_WM_BLUR_BEHIND_REGION".as_ptr(), False);
            if on {
                (xlib.XChangeProperty)(
                    display,
                    handle.window,
                    atom,
                    XA_CARDINAL,
                    32,
                    PropModeReplace,
                    std::ptr::null(),
                    0,
                );
            } else {
                (xlib.XDeleteProperty)(display, handle.window, atom);
            }
            (xlib.XFlush)(display);
        }
    }
}
