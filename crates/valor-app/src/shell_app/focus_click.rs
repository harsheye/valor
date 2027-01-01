use egui::{Event, PointerButton, RawInput, ViewportId};
use valor_player::{PlaybackState, SharedSnapshot};

pub(super) struct FocusClicks {
    snapshot: SharedSnapshot,
    main: Window,
    detached: Window,
}

impl FocusClicks {
    pub(super) fn new(snapshot: SharedSnapshot) -> Self {
        Self {
            snapshot,
            main: Window::default(),
            detached: Window::default(),
        }
    }
}

impl egui::Plugin for FocusClicks {
    fn debug_name(&self) -> &'static str {
        "Valor activation clicks"
    }

    fn input_hook(&mut self, _: &egui::Context, input: &mut RawInput) {
        let window = if input.viewport_id == ViewportId::ROOT {
            &mut self.main
        } else if input.viewport_id == super::detached::id() {
            &mut self.detached
        } else {
            return;
        };
        window.filter(
            input,
            || {
                !matches!(
                    self.snapshot.read().state,
                    PlaybackState::Idle | PlaybackState::Finished | PlaybackState::Error
                )
            },
            primary_down,
        );
    }
}

// AppKit can deliver window activation one frame before the mouse event.
// Check the physical button only on activation, never use a timing debounce.
#[cfg(target_os = "macos")]
fn primary_down() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceButtonState(source: i32, button: u32) -> bool;
    }
    // Combined session state, left button.
    unsafe { CGEventSourceButtonState(0, 0) }
}

#[cfg(not(target_os = "macos"))]
fn primary_down() -> bool {
    false
}

#[derive(Default)]
struct Window {
    focused: Option<bool>,
    awaiting_press: bool,
    swallowing: bool,
}

impl Window {
    fn filter(&mut self, input: &mut RawInput, active: impl Fn() -> bool, down: impl Fn() -> bool) {
        let focused = input.viewport().focused.unwrap_or(input.focused);
        let previous = self.focused.replace(focused);
        let gained = focused
            && (previous == Some(false)
                || input
                    .events
                    .iter()
                    .any(|e| matches!(e, Event::WindowFocused(true))));
        let mut activating = gained && active();
        if !focused {
            self.awaiting_press = false;
        }
        let mut consumed = false;
        input.events.retain(|event| {
            let Event::PointerButton {
                button: PointerButton::Primary,
                pressed,
                ..
            } = event
            else {
                return true;
            };
            if *pressed {
                self.swallowing = activating || self.awaiting_press || (!focused && active());
                self.awaiting_press = false;
                activating = false;
            }
            if self.swallowing {
                consumed = true;
                self.swallowing = *pressed;
                false
            } else {
                true
            }
        });
        if !consumed && (activating || self.awaiting_press) {
            self.awaiting_press = down();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mouse(pressed: bool) -> Event {
        Event::PointerButton {
            pos: egui::Pos2::ZERO,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }

    fn frame(window: &mut Window, focused: bool, down: bool, events: Vec<Event>) -> Vec<Event> {
        let mut raw = RawInput {
            focused,
            events,
            ..Default::default()
        };
        window.filter(&mut raw, || true, || down);
        raw.events
    }

    #[test]
    fn activation_consumes_one_click_even_if_release_is_later() {
        let mut w = Window::default();
        frame(&mut w, false, false, vec![]);
        assert_eq!(
            frame(
                &mut w,
                true,
                true,
                vec![Event::WindowFocused(true), mouse(true)]
            ),
            vec![Event::WindowFocused(true)]
        );
        assert_eq!(
            frame(
                &mut w,
                true,
                false,
                vec![mouse(false), mouse(true), mouse(false)]
            ),
            vec![mouse(true), mouse(false)]
        );
    }

    #[test]
    fn activation_before_or_after_mouse_down() {
        let mut w = Window::default();
        frame(&mut w, false, false, vec![]);
        frame(&mut w, true, true, vec![]);
        assert!(frame(&mut w, true, false, vec![mouse(true), mouse(false)]).is_empty());
        assert!(frame(&mut w, false, true, vec![mouse(true)]).is_empty());
        assert!(frame(&mut w, true, false, vec![mouse(false)]).is_empty());
    }

    #[test]
    fn keyboard_focus_and_idle_library_keep_normal_clicks() {
        let mut w = Window::default();
        frame(&mut w, false, false, vec![]);
        frame(&mut w, true, false, vec![Event::WindowFocused(true)]);
        assert_eq!(
            frame(&mut w, true, false, vec![mouse(true), mouse(false)]).len(),
            2
        );
        let mut raw = RawInput {
            focused: true,
            events: vec![Event::WindowFocused(true), mouse(true), mouse(false)],
            ..Default::default()
        };
        w.filter(&mut raw, || false, || false);
        assert_eq!(raw.events.len(), 3);
    }
}
