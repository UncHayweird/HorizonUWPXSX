# HorizonUWPXSX (Sunset)

**Sunset** is an unofficial, personal port of [Horizon](https://github.com/horizon-rust/horizon) (a Rust
reimplementation of Minecraft Java Edition, LGPL-3.0-or-later) to an Xbox in Developer Mode, as a
sideloaded UWP game drawing with DirectX 12.

Not made by or affiliated with the Horizon project, Mojang or Microsoft. No Minecraft game files
are in this repository or its packages: the game data comes from your own copy of Minecraft,
prepared on your PC (docs/xbox/HANDOFF.md, section 2).

## Status

**Phase 0: hardware spike.** A small UWP test app that reports what the console allows, and
draws with wgpu on DirectX 12 through a CoreWindow surface. Test steps:
[docs/xbox/PHASE0-TEST.md](docs/xbox/PHASE0-TEST.md). Progress and decisions:
[docs/xbox/STATUS.md](docs/xbox/STATUS.md).

## Layout

| Path | What |
|---|---|
| `docs/xbox/HANDOFF.md` | The full plan and the source map of Horizon. |
| `docs/xbox/STATUS.md` | Where things stand, decisions made, what the console has answered. |
| `docs/xbox/PHASE0-TEST.md`, `PHASE2-TEST.md`, `PHASE3-TEST.md` | Install-and-test steps for the console (short, phone-friendly). |
| `horizon/` | Horizon's source (upstream `0d80655`, imported with `git subtree --squash`), with this port's changes. |
| `docs/xbox/UPSTREAM-CHANGES.md` | Every file this port changes inside `horizon/`, with the date and the reason. |
| `xbox/spike/` | The phase 0 test app (standalone crate, `x86_64-uwp-windows-msvc`). |
| `xbox/uwp-host/` | Starts the game as a UWP app: one CoreApplication view, the game on its thread. Unpacks the game files the player uploads as a zip. |
| `horizon/third_party/winit/` | winit with a UWP (CoreWindow) backend, so Horizon's window code runs unchanged. |
| `xbox/patches/` | The wgpu-hal changes (a CoreWindow surface for DirectX 12) as a patch against upstream. |
| `xbox/AppxManifest.xml`, `xbox/AppxManifest.game.xml`, `xbox/Assets/` | Package manifests (spike, game) and plain generated images. |
| `xbox/tools/` | Packing and signing, the import audit, the image generator. |
| `.github/workflows/xbox.yml` | Builds, audits, packs and signs the spike on a Windows runner. |
| `.github/workflows/xbox-horizon.yml` | The same for the game, plus a desktop `horizon-prepare.exe` from the same commit. |

## Building

Every build runs on GitHub Actions (`windows-latest`): open **Actions**, then **xbox**, and download
the newest artifact. To check the code on Linux without linking:

```sh
cd xbox/spike
RUSTC_BOOTSTRAP=1 cargo +1.99.1 check --target x86_64-uwp-windows-msvc -Zbuild-std=std,panic_unwind
```

## Licence

Horizon's code and this port's changes to it are LGPL-3.0-or-later. `horizon/third_party/wgpu-hal`
is MIT OR Apache-2.0 (gfx-rs developers), with this port's changes under the same terms.
