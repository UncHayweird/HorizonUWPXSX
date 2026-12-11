# Vendored third-party code

## wgpu-hal

`wgpu-hal/` is wgpu-hal 30.0.1 (MIT OR Apache-2.0, gfx-rs developers) exactly as
Horizon vendors it in `third_party/wgpu-hal`, taken from
https://github.com/horizon-rust/horizon at commit
`0d806559d613565b3aeca564fd2e94c311c2078b`. Horizon's own changes to it are listed in
Horizon's `THIRD_PARTY_NOTICES.md`.

This port adds one change on top: a CoreWindow surface for the DirectX 12 backend, so a UWP
app can present to the window CoreApplication gives it. The same change is kept as a patch in
`xbox/patches/wgpu-hal-corewindow.patch`, so it can be applied to Horizon's own copy in phase 1.

The spike (`xbox/spike`) uses this copy through `[patch.crates-io]`.
