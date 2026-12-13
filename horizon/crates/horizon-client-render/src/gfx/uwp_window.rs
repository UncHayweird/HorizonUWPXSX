//! Unofficial Xbox port: what a frame asks the UWP window backend (`third_party/winit`).
//!
//! An Xbox stops showing a game's frames the moment another app or the Home screen covers it,
//! and suspends the game a few seconds later. A frame presented in between waits inside the
//! swap chain for a display that never takes it, on the thread that has to handle the suspend;
//! the system then ends the game instead of suspending it. So a hidden window's frames are
//! refused as occluded ones are, and the steps that wait on the swap chain are named for the
//! backend's note about an event loop that stopped coming round. Elsewhere both do nothing.

/// Whether the system has said the window is hidden.
pub(super) fn hidden() -> bool {
    #[cfg(target_vendor = "uwp")]
    {
        winit::platform::windows::window_hidden()
    }
    #[cfg(not(target_vendor = "uwp"))]
    {
        false
    }
}

/// Names what the window's thread does next, for the log.
pub(super) fn stage(_name: &'static str) {
    #[cfg(target_vendor = "uwp")]
    winit::platform::windows::stage(_name);
}
