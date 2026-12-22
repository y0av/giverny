//! The input method's echo of our own cursor updates, which on KDE Plasma
//! kept the window drawing 60 frames a second, a full core, for as long as a
//! terminal had focus.
//!
//! A focused terminal keeps IME enabled (it offers a cursor area every
//! frame), and egui-winit sends that area to the platform again after every
//! pass that had any input event. On Wayland that is text-input
//! `set_cursor_rectangle` and `commit`. KWin, with an input method running
//! (`plasma-keyboard`, fcitx5), answers each commit with `done`, and winit
//! turns every `done` into an empty pre-edit. That is an input event: egui
//! draws another pass for it, egui-winit sends the cursor area again, and the
//! loop never ends. Seen on KWin 6.8 with plasma-keyboard.
//!
//! An empty pre-edit while nothing is being composed changes nothing, so it
//! is dropped before egui sees it, which ends the loop after one round trip.
//! One that ends a composition is kept: a text field showing pre-edit text
//! needs it to clear.
//!
//! egui-winit 0.38 sends the cursor area only when it moves, which ends the
//! loop at its source. This stays as the second guard: an echo that still
//! arrives costs no frame.

/// Remove the empty pre-edits that arrive while nothing is being composed.
/// `composing` carries whether the last pre-edit had text, from one pass to
/// the next.
pub fn drop_idle_preedits(events: &mut Vec<egui::Event>, composing: &mut bool) {
    events.retain(|event| match event {
        egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
            let keep = *composing || !text.is_empty();
            *composing = !text.is_empty();
            keep
        }
        egui::Event::Ime(egui::ImeEvent::Commit(_)) => {
            *composing = false;
            true
        }
        _ => true,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preedit(text: &str) -> egui::Event {
        egui::Event::Ime(egui::ImeEvent::Preedit {
            text: text.into(),
            active_range_chars: None,
        })
    }

    fn commit(text: &str) -> egui::Event {
        egui::Event::Ime(egui::ImeEvent::Commit(text.into()))
    }

    #[test]
    fn an_echo_with_nothing_composed_is_dropped() {
        let mut composing = false;
        let mut events = vec![preedit("")];
        drop_idle_preedits(&mut events, &mut composing);
        assert!(events.is_empty());
        assert!(!composing);
    }

    #[test]
    fn other_events_pass_untouched() {
        let mut composing = false;
        let mut events = vec![preedit(""), egui::Event::Text("a".into()), preedit("")];
        drop_idle_preedits(&mut events, &mut composing);
        assert_eq!(events, vec![egui::Event::Text("a".into())]);
    }

    #[test]
    fn a_composition_and_its_end_are_kept() {
        let mut composing = false;
        let mut events = vec![preedit("ש")];
        drop_idle_preedits(&mut events, &mut composing);
        assert_eq!(events, vec![preedit("ש")]);
        assert!(composing);

        // winit reports a `done` that commits as an empty pre-edit, then the
        // commit: the empty one clears the field's pre-edit text.
        let mut events = vec![preedit(""), commit("שלום")];
        drop_idle_preedits(&mut events, &mut composing);
        assert_eq!(events, vec![preedit(""), commit("שלום")]);
        assert!(!composing);

        // The echo of the next cursor update is idle again.
        let mut events = vec![preedit("")];
        drop_idle_preedits(&mut events, &mut composing);
        assert!(events.is_empty());
    }

    #[test]
    fn composing_carries_across_passes() {
        let mut composing = false;
        drop_idle_preedits(&mut vec![preedit("ab")], &mut composing);
        // Cancelled in a later pass: the empty pre-edit must reach the field.
        let mut events = vec![preedit("")];
        drop_idle_preedits(&mut events, &mut composing);
        assert_eq!(events, vec![preedit("")]);
    }
}
