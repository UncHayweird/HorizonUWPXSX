# Sunset

**Sunset** is an unofficial, personal game port that runs on an Xbox in Developer Mode, as a
sideloaded UWP game drawing with DirectX 12. It is a test build for personal use.

This repository and its build packages hold no game files from the original game's makers. The
game data comes from your own copy of the game, prepared on your own PC
([docs/xbox/HANDOFF.md](docs/xbox/HANDOFF.md), section 2). Don't share prepared game files.

## Status

Worlds play at a steady 60 fps with VSync on, and well over 100 fps with it off; sound works.
Being worked on: start-up time, saving when the console suspends the game. Waiting on approval:
online sign-in. Details, decisions and every console test:
[docs/xbox/STATUS.md](docs/xbox/STATUS.md).

## Layout

| Path | What |
|---|---|
| `docs/xbox/STATUS.md` | Where things stand, decisions made, what the console has answered. |
| `docs/xbox/NEXT-SESSION.md` | The working notes: what each build changes and what to check. |
| `docs/xbox/HANDOFF.md` | The original plan and source map. |
| `docs/xbox/PHASE0-TEST.md`, `PHASE2-TEST.md`, `PHASE3-TEST.md` | Install-and-test steps for the console (short, phone-friendly). |
| `docs/xbox/UPSTREAM-CHANGES.md` | Every file this project changes inside `horizon/`, with the date and the reason. |
| `horizon/` | The game's source, with this project's changes (see Credits and licence). |
| `horizon/third_party/winit/` | winit with a UWP (CoreWindow) backend, so the game's window code runs unchanged. |
| `horizon/third_party/wgpu-hal/` | wgpu-hal with a CoreWindow surface for DirectX 12; also as a patch in `xbox/patches/`. |
| `xbox/uwp-host/` | Starts the game as a UWP app: one CoreApplication view, the game on its thread. |
| `xbox/spike/` | The first hardware test app (standalone crate, `x86_64-uwp-windows-msvc`). |
| `xbox/AppxManifest.xml`, `xbox/AppxManifest.game.xml`, `xbox/Assets/` | Package manifests (test app, game) and generated images. |
| `xbox/tools/` | Packing and signing, the import audit, the image generator. |
| `.github/workflows/xbox-horizon.yml` | Builds, audits, packs and signs the game, plus the desktop tool that prepares the game files. |
| `.github/workflows/xbox-dxc.yml` | Builds the DirectX Shader Compiler (`dxcompiler.dll`) from its open-source code for the game package. |
| `.github/workflows/xbox.yml` | The same for the first test app. |

## Building

Every build runs on GitHub Actions (`windows-latest`). Open **Actions**, pick the newest green run
of `xbox-horizon.yml`, and download the package artifact. Install it with Device Portal over the
old one; never uninstall first, which deletes the uploaded game files and worlds.

## Credits and licence

Sunset is built on [Horizon](https://github.com/horizon-rust/horizon), a Rust reimplementation of
Minecraft: Java Edition, used under the GNU LGPL 3.0 or later. Horizon's source is in `horizon/`
with its licence and notices; every change this project makes there is listed in
[docs/xbox/UPSTREAM-CHANGES.md](docs/xbox/UPSTREAM-CHANGES.md). Sunset is not made or supported by
the Horizon project. Horizon's code and this project's changes to it are LGPL-3.0-or-later
([LICENSE](LICENSE), [LICENSES/GPL-3.0.txt](LICENSES/GPL-3.0.txt)). `horizon/third_party/wgpu-hal`
is MIT OR Apache-2.0 (gfx-rs developers), with this project's changes under the same terms.

The game package also carries `dxcompiler.dll`, which GitHub Actions builds from the source of the
[DirectX Shader Compiler](https://github.com/microsoft/DirectXShaderCompiler) (University of
Illinois/NCSA Open Source License). It is not Microsoft's release binary. Its licence
(`DXC-LICENSE.txt`), third-party notices (`DXC-ThirdPartyNotices.txt`) and a note of the release
tag and commit it was built from (`DXC-NOTICE.txt`) sit beside it in the package.

All trademarks mentioned here belong to their owners. This project isn't affiliated with or
endorsed by them.
