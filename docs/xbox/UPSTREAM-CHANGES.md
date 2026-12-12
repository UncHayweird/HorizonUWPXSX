# Changes to Horizon's source

`horizon/` holds Horizon (https://github.com/horizon-rust/horizon, LGPL-3.0-or-later) at upstream
commit `0d806559d613565b3aeca564fd2e94c311c2078b`. This file lists every file this unofficial Xbox
port changes there, with the date and the reason. It is the modification notice the LGPL asks
for. `git log -- horizon/<path>` shows each change in full.

| Date | File | Change |
|---|---|---|
| 2026-12-12 | `third_party/wgpu-hal/src/dx12/mod.rs`, `instance.rs`, `adapter.rs` | DirectX 12 surface for a UWP `CoreWindow` (`SurfaceTarget::CoreWindow`, `CreateSwapChainForCoreWindow`). On UWP targets, no setupapi.dll lookup for the PCI bus id. Same as `xbox/patches/wgpu-hal-uwp.patch`. |
| 2026-12-12 | `packaging/windows/uwp.rs` (new), `packaging/windows/exe.rs` | UWP builds link the UWP C runtime (MSVC's `lib\x64\store`), delay-load desktop DLLs (the list is in `uwp.rs`), and leave out Horizon's icon. The stack reserve is unchanged. |
| 2026-12-12 | `crates/horizon-client/Cargo.toml`, `crates/horizon-client-render/Cargo.toml`, `crates/horizon-client-lib/Cargo.toml` | No `gles` wgpu backend on UWP: the Xbox has no opengl32.dll. |
| 2026-12-12 | `crates/horizon-client-render/src/gfx/device.rs` (`backend_order`) | UWP: DirectX 12 only. |
| 2026-12-12 | `crates/horizon-client-render/src/gfx/safe_start.rs` (`fallback_api_for_hang`) | UWP: no fallback API after a hang (DirectX 12 is the only one). |
| 2026-12-12 | `third_party/winit/` (new), `Cargo.toml` (`[patch.crates-io]`), `Cargo.lock`, `THIRD_PARTY_NOTICES.md` | winit 0.30.13 with a UWP backend (`src/platform_impl/uwp/`, `src/platform/uwp_windows.rs`), written for this port from the public WinRT documentation. It runs the event loop on the `CoreWindow`'s thread and maps its keyboard, mouse, focus, size and suspend/resume events to winit's. Desktop targets build winit unchanged. |
| 2026-12-12 | `crates/horizon-client/src/entry.rs` (`set_arguments`), `crates/horizon-game/src/lib.rs` (`set_arguments`) | An executable can give the game its arguments in place of the command line's. The UWP host uses it: a UWP app's command line holds only the system's `-ServerName:` switch. |
| 2026-12-12 | `crates/horizon-game/src/main.rs`, `crates/horizon-game/Cargo.toml` | UWP builds start through the port's host (`xbox/uwp-host`), which runs the game on the CoreWindow's thread with its folders in LocalState, and use the Windows subsystem. Other targets are unchanged. |
| 2026-12-12 | `Cargo.toml` (`exclude`) | `third_party/winit` and `third_party/wasmtime` are left out of the workspace, as the other patched crates are. |
| 2026-12-12 | `third_party/wasmtime/` (new), `Cargo.toml` (`[patch.crates-io]`), `Cargo.lock`, `THIRD_PARTY_NOTICES.md` | wasmtime 50.0.1 whose Windows trap handler, on UWP targets, looks up `AddVectoredContinueHandler` and `RemoveVectoredContinueHandler` at run time and goes on without them if missing. They are not on the list of calls UWP apps are sure to get, and an import the console lacks stops the game starting. Wasm traps are still caught by the exception handler. Desktop targets build wasmtime unchanged. |
| 2026-12-12 | `crates/horizon-threads/src/server_core.rs` (`os::topology`) | UWP builds don't call `GetActiveProcessorGroupCount` (not on the UWP list; the loop already gives up outside processor group 0). All Windows builds skip CPU sets that the system has reserved for another process, so the server thread is never pinned to the core the Xbox keeps for itself. |
| 2026-12-12 | `crates/horizon-client/src/game/runtime/no_resources.rs` | UWP builds with controllers read them on the "files missing" screen: A or B quits (a console player may have nothing else), and connections and the first presses are logged. Other targets are unchanged. |
| 2026-12-12 | `third_party/winit/src/platform_impl/uwp/` (`diagnostics.rs`, new; `event_loop.rs`; `mod.rs`) | The UWP backend logs to stderr what reaches the event loop: the first event of each kind, window changes, a summary every 5 s while input arrives, cursor changes, and a note when the loop stalls for 5 s outside a wait. It also shows the arrow cursor at the start, and counts controller buttons that arrive as keys. |
