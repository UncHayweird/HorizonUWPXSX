//! The window: the app's one CoreWindow, which always fills the screen.

use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::cursor::Cursor;
use crate::dpi::{PhysicalPosition, PhysicalSize, Position, Size};
use crate::error::{ExternalError, NotSupportedError};
use crate::platform_impl::Fullscreen;
use crate::window::{
    CursorGrabMode, ImePurpose, ResizeDirection, Theme, UserAttentionType, WindowAttributes,
    WindowButtons, WindowLevel,
};
use crate::error;

use super::event_loop::Shared;
use super::{ActiveEventLoop, MonitorHandle, OsError, WindowId};

pub struct Window {
    shared: Arc<Shared>,
}

impl Window {
    pub(crate) fn new(
        el: &ActiveEventLoop,
        attrs: WindowAttributes,
    ) -> Result<Self, error::OsError> {
        let shared = el.shared.clone();
        if shared.window_exists.swap(true, Ordering::AcqRel) {
            return Err(os_error!(OsError::Unsupported(
                "a UWP app has one window (its CoreWindow), and it's already in use"
            )));
        }
        {
            let mut state = shared.state();
            state.title = attrs.title;
            if !attrs.visible {
                // The CoreWindow is always shown once activated; note what was asked.
                state.visible = false;
            }
            state.cursor_visible = true;
            state.cursor_grab = CursorGrabMode::None;
            state.cursor_dirty = true;
        }
        shared.window_created.store(true, Ordering::Release);
        Ok(Window { shared })
    }

    pub(crate) fn maybe_queue_on_main(&self, f: impl FnOnce(&Self) + Send + 'static) {
        f(self)
    }

    pub(crate) fn maybe_wait_on_main<R: Send>(&self, f: impl FnOnce(&Self) -> R + Send) -> R {
        f(self)
    }

    #[inline]
    pub fn id(&self) -> WindowId {
        WindowId::CORE
    }

    #[inline]
    pub fn primary_monitor(&self) -> Option<MonitorHandle> {
        Some(self.shared.monitor.clone())
    }

    #[inline]
    pub fn available_monitors(&self) -> VecDeque<MonitorHandle> {
        VecDeque::from([self.shared.monitor.clone()])
    }

    #[inline]
    pub fn current_monitor(&self) -> Option<MonitorHandle> {
        Some(self.shared.monitor.clone())
    }

    #[inline]
    pub fn scale_factor(&self) -> f64 {
        self.shared.state().scale_factor
    }

    #[inline]
    pub fn request_redraw(&self) {
        self.shared.request_redraw();
    }

    #[inline]
    pub fn pre_present_notify(&self) {}

    #[inline]
    pub fn reset_dead_keys(&self) {}

    #[inline]
    pub fn inner_position(&self) -> Result<PhysicalPosition<i32>, NotSupportedError> {
        Ok(PhysicalPosition::new(0, 0))
    }

    #[inline]
    pub fn outer_position(&self) -> Result<PhysicalPosition<i32>, NotSupportedError> {
        Ok(PhysicalPosition::new(0, 0))
    }

    #[inline]
    pub fn set_outer_position(&self, _position: Position) {}

    #[inline]
    pub fn inner_size(&self) -> PhysicalSize<u32> {
        self.shared.state().size
    }

    /// The CoreWindow is the size of the screen; asking for another size changes nothing.
    #[inline]
    pub fn request_inner_size(&self, _size: Size) -> Option<PhysicalSize<u32>> {
        Some(self.inner_size())
    }

    #[inline]
    pub fn outer_size(&self) -> PhysicalSize<u32> {
        self.inner_size()
    }

    #[inline]
    pub fn set_min_inner_size(&self, _: Option<Size>) {}

    #[inline]
    pub fn set_max_inner_size(&self, _: Option<Size>) {}

    #[inline]
    pub fn title(&self) -> String {
        self.shared.state().title.clone()
    }

    /// Kept for `title()`; a UWP game on Xbox has no title bar to show it in.
    #[inline]
    pub fn set_title(&self, title: &str) {
        self.shared.state().title = title.to_string();
    }

    #[inline]
    pub fn set_transparent(&self, _transparent: bool) {}

    #[inline]
    pub fn set_blur(&self, _blur: bool) {}

    #[inline]
    pub fn set_visible(&self, _visible: bool) {}

    #[inline]
    pub fn is_visible(&self) -> Option<bool> {
        Some(self.shared.state().visible)
    }

    #[inline]
    pub fn resize_increments(&self) -> Option<PhysicalSize<u32>> {
        None
    }

    #[inline]
    pub fn set_resize_increments(&self, _increments: Option<Size>) {}

    #[inline]
    pub fn set_resizable(&self, _resizable: bool) {}

    #[inline]
    pub fn is_resizable(&self) -> bool {
        false
    }

    #[inline]
    pub fn set_minimized(&self, _minimized: bool) {}

    #[inline]
    pub fn is_minimized(&self) -> Option<bool> {
        Some(false)
    }

    #[inline]
    pub fn set_maximized(&self, _maximized: bool) {}

    #[inline]
    pub fn is_maximized(&self) -> bool {
        true
    }

    /// The CoreWindow already covers the screen, so there's nothing to change.
    #[inline]
    pub(crate) fn set_fullscreen(&self, _fullscreen: Option<Fullscreen>) {}

    /// Reported as windowed: borderless fullscreen in name only, and claiming it would make the
    /// app offer a way out that does nothing.
    #[inline]
    pub(crate) fn fullscreen(&self) -> Option<Fullscreen> {
        None
    }

    #[inline]
    pub fn set_decorations(&self, _decorations: bool) {}

    #[inline]
    pub fn is_decorated(&self) -> bool {
        false
    }

    #[inline]
    pub fn set_window_level(&self, _level: WindowLevel) {}

    #[inline]
    pub fn set_window_icon(&self, _window_icon: Option<crate::icon::Icon>) {}

    #[inline]
    pub fn set_ime_cursor_area(&self, _position: Position, _size: Size) {}

    #[inline]
    pub fn set_ime_allowed(&self, _allowed: bool) {}

    #[inline]
    pub fn set_ime_purpose(&self, _purpose: ImePurpose) {}

    #[inline]
    pub fn focus_window(&self) {}

    #[inline]
    pub fn request_user_attention(&self, _request_type: Option<UserAttentionType>) {}

    #[inline]
    pub fn set_cursor(&self, _cursor: Cursor) {}

    #[inline]
    pub fn set_cursor_position(&self, _position: Position) -> Result<(), ExternalError> {
        Err(ExternalError::NotSupported(NotSupportedError::new()))
    }

    /// Any grab hides the pointer and makes the mouse relative; `DeviceEvent::MouseMotion`
    /// keeps reporting movement.
    pub fn set_cursor_grab(&self, mode: CursorGrabMode) -> Result<(), ExternalError> {
        {
            let mut state = self.shared.state();
            state.cursor_grab = mode;
            state.cursor_dirty = true;
        }
        self.wake_if_elsewhere();
        Ok(())
    }

    pub fn set_cursor_visible(&self, visible: bool) {
        {
            let mut state = self.shared.state();
            state.cursor_visible = visible;
            state.cursor_dirty = true;
        }
        self.wake_if_elsewhere();
    }

    #[inline]
    pub fn drag_window(&self) -> Result<(), ExternalError> {
        Err(ExternalError::NotSupported(NotSupportedError::new()))
    }

    #[inline]
    pub fn drag_resize_window(&self, _direction: ResizeDirection) -> Result<(), ExternalError> {
        Err(ExternalError::NotSupported(NotSupportedError::new()))
    }

    #[inline]
    pub fn show_window_menu(&self, _position: Position) {}

    #[inline]
    pub fn set_cursor_hittest(&self, _hittest: bool) -> Result<(), ExternalError> {
        Err(ExternalError::NotSupported(NotSupportedError::new()))
    }

    fn core_window_ptr(&self) -> std::ptr::NonNull<std::ffi::c_void> {
        std::ptr::NonNull::new(self.shared.core_window as *mut std::ffi::c_void)
            .expect("the CoreWindow pointer is never null")
    }

    #[cfg(feature = "rwh_04")]
    #[inline]
    pub fn raw_window_handle_rwh_04(&self) -> rwh_04::RawWindowHandle {
        let mut handle = rwh_04::WinRtHandle::empty();
        handle.core_window = self.core_window_ptr().as_ptr();
        rwh_04::RawWindowHandle::WinRt(handle)
    }

    #[cfg(feature = "rwh_05")]
    #[inline]
    pub fn raw_window_handle_rwh_05(&self) -> rwh_05::RawWindowHandle {
        let mut handle = rwh_05::WinRtWindowHandle::empty();
        handle.core_window = self.core_window_ptr().as_ptr();
        rwh_05::RawWindowHandle::WinRt(handle)
    }

    #[cfg(feature = "rwh_05")]
    #[inline]
    pub fn raw_display_handle_rwh_05(&self) -> rwh_05::RawDisplayHandle {
        rwh_05::RawDisplayHandle::Windows(rwh_05::WindowsDisplayHandle::empty())
    }

    /// The CoreWindow (`ICoreWindow`), for `CreateSwapChainForCoreWindow`.
    #[cfg(feature = "rwh_06")]
    #[inline]
    pub fn raw_window_handle_rwh_06(&self) -> Result<rwh_06::RawWindowHandle, rwh_06::HandleError> {
        Ok(rwh_06::RawWindowHandle::WinRt(rwh_06::WinRtWindowHandle::new(self.core_window_ptr())))
    }

    #[cfg(feature = "rwh_06")]
    #[inline]
    pub fn raw_display_handle_rwh_06(
        &self,
    ) -> Result<rwh_06::RawDisplayHandle, rwh_06::HandleError> {
        Ok(rwh_06::RawDisplayHandle::Windows(rwh_06::WindowsDisplayHandle::new()))
    }

    #[inline]
    pub fn set_enabled_buttons(&self, _buttons: WindowButtons) {}

    #[inline]
    pub fn enabled_buttons(&self) -> WindowButtons {
        WindowButtons::empty()
    }

    #[inline]
    pub fn theme(&self) -> Option<Theme> {
        Some(Theme::Dark)
    }

    #[inline]
    pub fn has_focus(&self) -> bool {
        self.shared.state().focused
    }

    #[inline]
    pub fn set_theme(&self, _theme: Option<Theme>) {}

    #[inline]
    pub fn set_content_protected(&self, _protected: bool) {}

    fn wake_if_elsewhere(&self) {
        if !self.shared.on_ui_thread() {
            self.shared.wake();
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // The CoreWindow stays; a later `create_window` may use it again.
        self.shared.window_exists.store(false, Ordering::Release);
    }
}
