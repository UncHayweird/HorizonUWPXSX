# Vendored third-party code

## wgpu-hal

`wgpu-hal/` is wgpu-hal 30.0.1 (MIT OR Apache-2.0, gfx-rs developers) exactly as
Horizon vendors it in `third_party/wgpu-hal`, taken from
https://github.com/horizon-rust/horizon at commit
`0d806559d613565b3aeca564fd2e94c311c2078b`. Horizon's own changes to it are listed in
Horizon's `THIRD_PARTY_NOTICES.md`.

This port adds two changes on top, both in the DirectX 12 backend:

- a CoreWindow surface, so a UWP app can present to the window CoreApplication gives it;
- on UWP targets, no setupapi.dll lookup for the adapter's PCI bus id. setupapi is a desktop DLL,
  and a static import of it can stop the exe from loading on the Xbox. The id stays empty.

The same changes are kept as a patch in `xbox/patches/wgpu-hal-uwp.patch`, so they can be applied
to Horizon's own copy in phase 1.

The spike (`xbox/spike`) uses this copy through `[patch.crates-io]`.
