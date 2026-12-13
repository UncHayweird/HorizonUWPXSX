//! Unofficial Xbox port: a function the application asks to run after each pipeline is made,
//! on the thread that made it.
//!
//! Horizon's renderers make their pipelines on the window's thread, for seconds on a start that
//! compiles its shaders, and the console's window has to go on handling its messages meanwhile.
//! Horizon's hook lets it (`horizon-client-render`'s `early_frame`).

use std::sync::OnceLock;

static HOOK: OnceLock<fn()> = OnceLock::new();

/// Runs `hook` after each render or compute pipeline from now on, on the thread that made it.
/// Only the first call counts.
pub fn set(hook: fn()) {
    let _ = HOOK.set(hook);
}

/// Called after each pipeline.
pub(super) fn call() {
    if let Some(hook) = HOOK.get() {
        hook();
    }
}
