# eframe (patched)

Upstream [eframe](https://github.com/emilk/egui/tree/0.35.0/crates/eframe)
0.35.0 (MIT OR Apache-2.0, see `LICENSE-MIT`) with two changes:

1. Backported from eframe 0.38 ([egui#8326]): `check_redraw_requests` in
   `src/native/run.rs` no longer switches the event loop to `ControlFlow::Poll`
   after asking a window to redraw, and always leaves it on `Wait` or
   `WaitUntil`.
2. Giverny's own, not upstream (marked `GIVERNY PATCH`):
   `eframe::on_window_opened` sets a hook called with every winit window
   eframe opens, the root's and every viewport's. Giverny's `window.blur`
   (`crates/app/src/blur.rs`) needs the winit window to ask the compositor
   for blur, and egui hands out none for its viewports, not even in 0.38.

It is applied to the whole build with `[patch.crates-io]` in the workspace root.

## Why a fork exists at all

On Wayland, winit delivers `RedrawRequested` only once the compositor sends a
frame callback, and KWin sends none to a minimized window. eframe 0.35 polled
the event loop until the redraw arrived, so a minimized Giverny kept a whole
CPU core busy without drawing a single frame. winit 0.30 cannot tell a Wayland
client that it is minimized, so eframe's own guard for invisible windows never
fires there.

Moving to eframe 0.38 or later makes change 1 unnecessary. Change 2 has to
come along (it is a few lines in `src/native/winit_integration.rs` and at the
four places a window is made: two in `wgpu_integration.rs`, two in
`glow_integration.rs`), or be replaced by an upstream way to reach a
viewport's window, before this fork can go.

[egui#8326]: https://github.com/emilk/egui/issues/8326
