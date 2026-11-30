use super::*;
use crate::platform::PlatformError;
use std::cell::{Cell, OnceCell};
use std::mem::ManuallyDrop;
use std::ptr::NonNull;
use std::rc::Rc;

type Initializer<W> = dyn FnOnce(HWnd) -> W + 'static;

/// Data owned by the Win32 window.
///
/// This is the data behind the `GWLP_USERDATA` pointer.
pub struct WindowData<W> {
    initializer: Cell<Option<Box<Initializer<W>>>>,
    inner_impl: OnceCell<W>,
    // The error that made WM_NCCREATE or WM_CREATE abort the window creation, if any.
    // CreateWindowExW only returns NULL in that case, so this is how create_window gets it back.
    creation_error: Cell<Option<PlatformError>>,
    // Keep this around to ensure the class is not de-registered while this window is open
    _window_class: RegisteredClass,
}

impl<W: WindowImpl> WindowData<W> {
    pub fn new(initializer: impl FnOnce(HWnd) -> W + 'static, class: RegisteredClass) -> Rc<Self> {
        Rc::new(Self {
            initializer: Cell::new(Some(Box::new(initializer))),
            inner_impl: OnceCell::new(),
            creation_error: Cell::new(None),
            _window_class: class,
        })
    }

    /// Returns an owned pointer from the given raw pointer, without transferring ownership.
    pub unsafe fn handle<T>(
        raw: NonNull<WindowData<W>>, handler: impl FnOnce(&WindowData<W>) -> T,
    ) -> T {
        let this = ManuallyDrop::new(Rc::from_raw(raw.as_ptr()));
        let this = Rc::clone(&this);
        handler(&this)
    }

    pub fn initialize(
        &self, window: HWnd,
    ) -> core::result::Result<(), crate::platform::PlatformError> {
        let Some(initializer) = self.initializer.take() else {
            panic!("WindowData is already initialized");
        };

        if self.inner_impl.set(initializer(window)).is_err() {
            // Should not be possible
            unreachable!("WindowData is already initialized");
        }

        if let Some(inner) = self.inner_impl.get() {
            inner.non_client_create(window)?;
        }

        Ok(())
    }

    pub fn on_create(
        &self, window: HWnd,
    ) -> core::result::Result<(), crate::platform::PlatformError> {
        if let Some(inner) = self.inner_impl.get() {
            inner.after_create(window)?;
        }

        Ok(())
    }

    pub fn destroy_started(&self, window: HWnd) {
        if let Some(inner) = self.inner_impl.get() {
            inner.before_destroy(window);
        }
    }

    pub fn inner(&self) -> Option<&W> {
        self.inner_impl.get()
    }

    pub fn set_creation_error(&self, error: PlatformError) {
        self.creation_error.set(Some(error));
    }

    pub fn take_creation_error(&self) -> Option<PlatformError> {
        self.creation_error.take()
    }
}
