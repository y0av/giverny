//! Running an egui frame in a test, with no renderer behind it.

/// `Context::run_ui` for a test. The frame's texture changes are dropped:
/// no renderer is there to take them, and egui asserts that every one is
/// either handed over or cleared.
pub trait RunFrame {
    fn run_frame(&self, input: egui::RawInput, ui: impl FnMut(&mut egui::Ui)) -> egui::FullOutput;
}

impl RunFrame for egui::Context {
    fn run_frame(&self, input: egui::RawInput, ui: impl FnMut(&mut egui::Ui)) -> egui::FullOutput {
        let mut out = self.run_ui(input, ui);
        out.textures_delta.clear();
        out
    }
}
