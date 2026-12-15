//! Horizon: native Rust client for Minecraft Java Edition 26.3 gameplay.
#![forbid(unsafe_code)]
// The unofficial Xbox port: a UWP app has no console.
#![cfg_attr(target_vendor = "uwp", windows_subsystem = "windows")]

/// Identifies this executable as the game for launcher imports. `main` reads it so the
/// linker keeps it; it carries neither an API version nor a per-build id.
static GAME_IDENTITY: [u8; horizon_mod_package::game_identity::MARK.len()] =
    horizon_mod_package::game_identity::MARK;

#[cfg(not(target_vendor = "uwp"))]
fn main() {
    horizon_guest_stack::run_main(|| {
        std::hint::black_box(&GAME_IDENTITY);
        horizon_game::main();
    });
}

/// The unofficial Xbox port: the game runs as a UWP app's one view, on its CoreWindow's thread
/// (`xbox/uwp-host` in the port's repository), with its folders in the app's LocalState.
#[cfg(target_vendor = "uwp")]
fn main() {
    xbox_uwp_host::run(|folders| {
        horizon_game::set_arguments(folders.game_arguments());
        horizon_guest_stack::run_main(|| {
            std::hint::black_box(&GAME_IDENTITY);
            horizon_game::main_with_native(
                sunset_native_mods::entries(),
                sunset_native_mods::BUILT,
            );
        });
    });
}
