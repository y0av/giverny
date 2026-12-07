# eframe (patched)

Upstream [eframe](https://github.com/emilk/egui/tree/0.38.0/crates/eframe)
0.38.0 (MIT OR Apache-2.0, see `LICENSE-MIT`) with one change of Giverny's
own, not upstream (marked `GIVERNY PATCH`): `eframe::on_window_opened` sets a
hook called with every winit window eframe opens, the root's and every
viewport's. Giverny's `window.blur` (`crates/app/src/blur.rs`) needs the
winit window to ask the compositor for blur, and egui hands out none for its
viewports.

It is applied to the whole build with `[patch.crates-io]` in the workspace root.

## Moving to a newer eframe

Copy the new release's `src`, `data` and `Cargo.toml` over these, then put the
hook back: `on_window_opened` and `window_opened` in
`src/native/winit_integration.rs`, the re-export in `src/lib.rs`, and a
`window_opened` call wherever a window is wrapped in its `Arc`: two places in
`src/native/wgpu_integration.rs` (the root window and a viewport's), two in
`src/native/glow_integration.rs`. `grep -rn "GIVERNY PATCH" src` lists them.
If egui ever offers a way to reach a viewport's winit window, or blur through
`ViewportBuilder`, the fork can go.

Before eframe 0.38 this copy also carried a backport of eframe 0.36.2's fix for
a busy-looping event loop on Wayland ([egui#8398]); 0.38 has it upstream.

[egui#8398]: https://github.com/emilk/egui/pull/8398
