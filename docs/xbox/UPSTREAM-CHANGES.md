# Changes to Horizon's source

`horizon/` holds Horizon (https://github.com/horizon-rust/horizon, LGPL-3.0-or-later) at upstream
commit `0d806559d613565b3aeca564fd2e94c311c2078b`. This file lists every file this unofficial Xbox
port changes there, with the date and the reason. It is the modification notice the LGPL asks
for. `git log -- horizon/<path>` shows each change in full.

| Date | File | Change |
|---|---|---|
| 2026-12-12 | `third_party/wgpu-hal/src/dx12/mod.rs`, `instance.rs`, `adapter.rs` | DirectX 12 surface for a UWP `CoreWindow` (`SurfaceTarget::CoreWindow`, `CreateSwapChainForCoreWindow`). On UWP targets, no setupapi.dll lookup for the PCI bus id. Same as `xbox/patches/wgpu-hal-uwp.patch`. |
