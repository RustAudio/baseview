use std::error::Error as _;
use std::fmt::{Display, Formatter};
use std::num::NonZeroIsize;
use std::ptr::null_mut;

use raw_window_handle::{HandleError, HasWindowHandle, Win32WindowHandle, WindowHandle};
use windows_core::HRESULT;
use windows_sys::Win32::Foundation::ERROR_INVALID_WINDOW_HANDLE;
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow};

use crate::{Event, EventStatus, HandlerError, Window, WindowHandler, WindowSettings, WindowSize};

#[derive(Debug)]
struct BuildFailed;

impl Display for BuildFailed {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str("the handler could not be built")
    }
}

impl std::error::Error for BuildFailed {}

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

/// The handle of a window that has already been destroyed.
struct DestroyedWindow(NonZeroIsize);

impl DestroyedWindow {
    fn new() -> Self {
        let class: Vec<u16> = "STATIC".encode_utf16().chain(Some(0)).collect();

        // SAFETY: STATIC is a system class, the class name outlives the call, and every
        // optional handle or pointer is null.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null_mut(),
                0,
                0,
                0,
                10,
                10,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        let Some(handle) = NonZeroIsize::new(hwnd as isize) else {
            panic!("could not create the STATIC window");
        };

        // SAFETY: created above on this thread; afterwards only its stale handle value is used.
        assert_ne!(unsafe { DestroyWindow(hwnd) }, 0, "could not destroy the STATIC window");

        Self(handle)
    }
}

impl HasWindowHandle for DestroyedWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: the handle is only handed to window creation, which rejects it.
        Ok(unsafe { WindowHandle::borrow_raw(Win32WindowHandle::new(self.0).into()) })
    }
}

#[test]
fn failed_create_returns_the_handler_error() {
    let result =
        Window::create(WindowSettings::new(), |_| Err::<EmptyHandler, _>(BuildFailed.into()));
    let Err(error) = result else {
        panic!("creating the window should have failed");
    };

    let source = error.source().and_then(|source| source.downcast_ref::<BuildFailed>());
    assert!(source.is_some(), "expected the handler's error, got: {error}");
}

#[test]
fn failed_create_without_a_window_returns_the_system_error() {
    let parent = DestroyedWindow::new();

    let result = Window::create(WindowSettings::new().with_parent(&parent), |_| Ok(EmptyHandler));
    let Err(error) = result else {
        panic!("creating a window inside a destroyed parent should have failed");
    };

    let code = error
        .source()
        .and_then(|source| source.downcast_ref::<windows_core::Error>())
        .map(windows_core::Error::code);
    assert_eq!(code, Some(HRESULT::from_win32(ERROR_INVALID_WINDOW_HANDLE)), "got: {error}");
}
