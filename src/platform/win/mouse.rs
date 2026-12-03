use crate::platform::BaseviewWindow;
use crate::wrappers::win32::window::{HWnd, WmMouse};
use crate::{Event, MouseButton, MouseEvent, ScrollDelta};
use dpi::PhysicalPosition;
use windows_sys::Win32::Foundation::WPARAM;

impl WmMouse for BaseviewWindow {
    fn on_move(&self, window: HWnd, position: PhysicalPosition<i16>, wparam: WPARAM) {
        if self.window_state.mouse_was_outside_window.get() {
            // this makes Windows track whether the mouse leaves the window.
            // When the mouse leaves it results in a `WM_MOUSELEAVE` event.
            // Couldn't find a good way to track whether the mouse enters,
            // but if `WM_MOUSEMOVE` happens, the mouse must have entered.
            let _ = window.start_cursor_leave_tracking();
            self.window_state.mouse_was_outside_window.set(false);

            self.handle_event(Event::Mouse(MouseEvent::CursorEntered));
        }

        let move_event = Event::Mouse(MouseEvent::CursorMoved {
            position: position.cast(),
            modifiers: self
                .window_state
                .keyboard_state
                .borrow()
                .get_modifiers_from_mouse_wparam(wparam),
        });

        self.handle_event(move_event);
    }

    fn on_leave(&self, _: HWnd) {
        self.window_state.mouse_was_outside_window.set(true);
        self.handle_event(Event::Mouse(MouseEvent::CursorLeft));
    }

    fn on_wheel(&self, _: HWnd, delta: ScrollDelta, wparam: WPARAM) {
        let event = Event::Mouse(MouseEvent::WheelScrolled {
            delta,
            modifiers: self
                .window_state
                .keyboard_state
                .borrow()
                .get_modifiers_from_mouse_wparam(wparam),
        });

        self.handle_event(event);
    }

    fn on_capture_changed(&self, window: HWnd, window_gaining_capture: Option<HWnd>) {
        if window_gaining_capture != Some(window) {
            // Don't release the capture here: Windows sends this message after the capture has
            // already moved, so releasing it would take it away from the window that now has it.
            let previous_counter = self.window_state.mouse_button_counter.replace(0);

            if previous_counter == 0 {
                self.handle_event(Event::Mouse(MouseEvent::CursorLeft));
                self.window_state.mouse_was_outside_window.set(true);
            }
        }
    }

    fn on_button(&self, window: HWnd, button: MouseButton, down: bool, wparam: WPARAM) {
        let mut mouse_button_counter = self.window_state.mouse_button_counter.get();
        let modifiers =
            self.window_state.keyboard_state.borrow().get_modifiers_from_mouse_wparam(wparam);

        let event = if down {
            // Capture the mouse cursor on button down
            mouse_button_counter = mouse_button_counter.saturating_add(1);
            window.set_capture();

            MouseEvent::ButtonPressed { button, modifiers }
        } else {
            mouse_button_counter = mouse_button_counter.saturating_sub(1);

            // Release the mouse cursor capture when all buttons are released
            if mouse_button_counter == 0 {
                HWnd::release_capture();
            }

            MouseEvent::ButtonReleased { button, modifiers }
        };

        self.window_state.mouse_button_counter.set(mouse_button_counter);
        self.handle_event(Event::Mouse(event));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::sync::Arc;

    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::{HWND, WPARAM};
    use windows_sys::Win32::System::SystemServices::MK_LBUTTON;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetCapture, SetCapture};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_LBUTTONDOWN};

    use crate::{
        Event, EventStatus, HandlerError, Window, WindowHandler, WindowSettings, WindowSize,
    };

    struct EmptyHandler;

    impl WindowHandler for EmptyHandler {
        fn draw(&self) -> Result<(), HandlerError> {
            Ok(())
        }

        fn resized(&self, _new_size: WindowSize) -> Result<(), HandlerError> {
            Ok(())
        }

        fn on_event(&self, _event: Event) -> EventStatus {
            EventStatus::Ignored
        }
    }

    /// Creates a window that is never shown, and returns it with its `HWND`.
    fn hidden_window() -> (Window, HWND) {
        let hwnd = Arc::new(AtomicIsize::new(0));
        let builder_hwnd = Arc::clone(&hwnd);

        let window = Window::create(WindowSettings::new(), move |context| {
            if let Ok(RawWindowHandle::Win32(handle)) =
                context.window_handle().map(|handle| handle.as_raw())
            {
                builder_hwnd.store(handle.hwnd.get(), Ordering::Relaxed);
            }
            Ok(EmptyHandler)
        });
        let window = match window {
            Ok(window) => window,
            Err(error) => panic!("could not create the window: {error}"),
        };

        let hwnd = hwnd.load(Ordering::Relaxed);
        assert_ne!(hwnd, 0, "the handler builder didn't get a Win32 window handle");

        (window, hwnd as HWND)
    }

    #[test]
    fn capture_transfer_keeps_the_new_owner() {
        let (_first_window, first) = hidden_window();
        let (_second_window, second) = hidden_window();

        // A button press makes the first window take the capture.
        // SAFETY: `first` is a live window created on this thread.
        unsafe { SendMessageW(first, WM_LBUTTONDOWN, MK_LBUTTON as WPARAM, 0) };
        // SAFETY: GetCapture has no preconditions.
        let owner = unsafe { GetCapture() };
        assert_eq!(owner, first, "the button press should capture the mouse");

        // The second window takes the capture while the button is still down. The first
        // window gets WM_CAPTURECHANGED for this before SetCapture returns.
        // SAFETY: `second` is a live window created on this thread.
        let previous_owner = unsafe { SetCapture(second) };
        assert_eq!(previous_owner, first);
        // SAFETY: GetCapture has no preconditions.
        let owner = unsafe { GetCapture() };
        assert_eq!(owner, second, "the second window lost the capture it just took");
    }
}
