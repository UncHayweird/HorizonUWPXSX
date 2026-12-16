# Sunset

**Sunset** is an unofficial, personal game port that runs on an Xbox in Developer Mode, as a
sideloaded UWP game drawing with DirectX 12. It is a test build for personal use.

This repository and its build packages hold no game files from the original game's makers. The
game data comes from your own copy of the game, prepared on your own PC
([docs/xbox/HANDOFF.md](docs/xbox/HANDOFF.md), section 2). Don't share prepared game files.

## Consoles

| Console | State |
|---|---|
| Xbox Series X | **Works.** Tested and verified; every console test so far ran on one. |
| Xbox Series S | **May work: untested and unverified.** Nobody has run Sunset on one yet. |
| Xbox One (any model) | **May work: untested and unverified.** Nobody has run Sunset on one yet. |

Nothing in the package is limited to the Series X, but it is the only console Sunset has been
tried on. On a Series S or an Xbox One it might not start, or might run slower.

## Status

On a Series X, worlds play at a steady 60 fps with VSync on, and well over 100 fps with it off.
Sound, a controller and a USB keyboard work; a mouse doesn't. Sunset starts in its own launcher:
instances, a mod checker, and content mods, resource packs and shader packs from Horizon's registry.
Native mods are compiled into the build by GitHub Actions
([docs/xbox/NATIVE-MODS.md](docs/xbox/NATIVE-MODS.md)). Signing in with a Microsoft account that
owns Minecraft: Java Edition plays as your account, with your name and skin (online servers aren't
tested on the console yet). Signed out, the game plays offline. Details, decisions and every console
test: [docs/xbox/STATUS.md](docs/xbox/STATUS.md).

## Layout

| Path | What |
|---|---|
| `docs/xbox/INSTALL.md` | Installing a release on an Xbox in Developer Mode. |
| `docs/xbox/STATUS.md` | Where things stand, decisions made, what the console has answered. |
| `docs/xbox/NATIVE-MODS.md` | Choosing the native mods a build compiles in (works from a phone). |
| `docs/xbox/AZURE-SETUP.md` | How the port's own sign-in app was registered. |
| `docs/xbox/NEXT-SESSION.md` | The working notes: what each build changes and what to check. |
| `docs/xbox/HANDOFF.md` | The original plan and source map. |
| `docs/xbox/PHASE0-TEST.md`, `PHASE2-TEST.md`, `PHASE3-TEST.md` | Install-and-test steps for the console (short, phone-friendly). |
| `docs/xbox/UPSTREAM-CHANGES.md` | Every file this project changes inside `horizon/`, with the date and the reason. |
| `horizon/` | The game's source, with this project's changes (see Credits and licence). |
| `horizon/third_party/winit/` | winit with a UWP (CoreWindow) backend, so the game's window code runs unchanged. |
| `horizon/third_party/wgpu-hal/` | wgpu-hal with a CoreWindow surface for DirectX 12; also as a patch in `xbox/patches/`. |
| `xbox/uwp-host/` | Starts the game as a UWP app: one CoreApplication view, the game on its thread. |
| `xbox/sunset-launcher/` | The launcher's logic: instances, the mod checker, downloads, Microsoft sign-in. |
| `xbox/native-gen/`, `xbox/native-mods/` | The CI step that fetches the chosen native mods and compiles them in. |
| `xbox/spike/` | The first hardware test app (standalone crate, `x86_64-uwp-windows-msvc`). |
| `xbox/AppxManifest.xml`, `xbox/AppxManifest.game.xml`, `xbox/Assets/` | Package manifests (test app, game) and generated images. |
| `xbox/tools/` | Packing and signing, the import audit, the licence list, the image generator. |
| `xbox/release-notes.md` | The text of a GitHub release (the workflow fills in the build and commit). |
| `.github/workflows/xbox-horizon.yml` | Builds, audits, packs and signs the game, plus the desktop tool that prepares the game files. |
| `.github/workflows/xbox-dxc.yml` | Builds the DirectX Shader Compiler (`dxcompiler.dll`) from its open-source code for the game package. |
| `.github/workflows/xbox.yml` | The same for the first test app. |

## Download and install

Releases are on the [Releases page](https://github.com/UncHayweird/SunsetUWP/releases), without
native mods built in. [docs/xbox/INSTALL.md](docs/xbox/INSTALL.md) explains the install: Dev
Mode, the game files from your own copy, Device Portal.

## Building

Every build runs on GitHub Actions (`windows-latest`): `xbox-horizon.yml`, also from the GitHub
app, with the native mods to compile in ([docs/xbox/NATIVE-MODS.md](docs/xbox/NATIVE-MODS.md)).
Its package artifact installs like a release. With **release** ticked (and no native mods), the
run also makes a draft GitHub release of the build. Install over the old Sunset; never uninstall
first, which deletes the uploaded game files and worlds.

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
