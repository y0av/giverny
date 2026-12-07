# eframe (patched)

Upstream [eframe](https://github.com/emilk/egui/tree/0.35.0/crates/eframe)
0.35.0 (MIT OR Apache-2.0, see `LICENSE-MIT`) with one change, backported from
eframe 0.38 ([egui#8326]): `check_redraw_requests` in `src/native/run.rs` no
longer switches the event loop to `ControlFlow::Poll` after asking a window to
redraw, and always leaves it on `Wait` or `WaitUntil`.

It is applied to the whole build with `[patch.crates-io]` in the workspace root.

## Why a fork exists at all

On Wayland, winit delivers `RedrawRequested` only once the compositor sends a
frame callback, and KWin sends none to a minimized window. eframe 0.35 polled
the event loop until the redraw arrived, so a minimized Giverny kept a whole
CPU core busy without drawing a single frame. winit 0.30 cannot tell a Wayland
client that it is minimized, so eframe's own guard for invisible windows never
fires there.

Delete this fork when Giverny moves to eframe 0.38 or later.

[egui#8326]: https://github.com/emilk/egui/issues/8326
