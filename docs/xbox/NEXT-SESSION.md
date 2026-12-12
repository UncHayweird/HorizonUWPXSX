# Handoff to the next session (written 2026-12-12)

Read this first, then [STATUS.md](STATUS.md) (status, findings per console test, decisions),
[UPSTREAM-CHANGES.md](UPSTREAM-CHANGES.md) (every change to Horizon's code) and the original
brief [HANDOFF.md](HANDOFF.md). The user will paste the results of testing build 6 after this.

## The project

- A port of **Horizon** (Rust reimplementation of Minecraft Java Edition 26.3,
  LGPL-3.0-or-later, https://github.com/horizon-rust/horizon) to **Xbox Developer Mode**: a
  sideloaded UWP *Game* drawing with DirectX 12.
- **The user's goal:** a faster alternative to the Bandit launcher: higher-fps "Java" Minecraft
  on console. Target is the **Xbox Series X** first; Xbox One and Series S later.
- Repo `UncHayweird/HorizonUWPXSX` (private). Work branch `claude/fervent-goldberg-057seu`; push
  with `git push -u origin claude/fervent-goldberg-057seu`. No pull request unless the user asks.
- Horizon is vendored as source under `horizon/` (base commit `0d80655`). Port code lives in
  `xbox/` (host, manifests, tools) and in patched crates under `horizon/third_party/`.

## How the user works (their instructions)

- All builds run in GitHub Actions on `windows-latest`. The user only downloads the artifact,
  installs it through Device Portal, tests on the console and reports back (logs, photos).
- Instructions for the user: **short, literal, readable on a phone.** One numbered list of
  steps, exact menu names, no background they don't need.
- Don't start a phase before the previous one has passed on the console.
- When telling the user to install a new build: **install over the old one, never uninstall
  first** (uninstalling deletes LocalState, including the uploaded game files).
- Any zip or folder of game files holds Minecraft's files from the user's own copy: remind them
  not to share it.
- Keep in mind for later (user's words): Esc on a keyboard works; the mouse does nothing.

## Ground rules (from the brief; must keep)

1. LGPL-3.0: keep Horizon's licence and notices; every change stays as source in this repo
   (record it in `UPSTREAM-CHANGES.md`; third-party notices in `horizon/THIRD_PARTY_NOTICES.md`).
2. No Microsoft or Mojang game files in the repo, a CI artifact, or the package. Amended by the
   user's decision (in STATUS.md): game files may be downloaded only from Mojang's own servers,
   only after sign-in confirms Java Edition ownership, only onto the user's own PC or console.
3. Never use Horizon's Microsoft sign-in client ID.
4. Build the plain client: `-p horizon-game --no-default-features --features audio,controllers`.
5. Don't call the app "Horizon" or use Horizon's icons: it is "Horizon port (unofficial)", with
   generated images (`xbox/tools/make_assets.py`).
6. Write the Xbox host, the wgpu-hal patch and the audio code fresh. Copy nothing from Bandit
   Launcher (custom licence).

Privacy and safety: never put the user's email, home path (write `C:/Users/<user>/`) or the
console's LAN IP into the repo or reports. Never ask the user to paste a secret; never create
or paste client secrets. No model names in code, docs or commits.

## Phases

| Phase | State |
|---|---|
| 0: CI and hardware spike | Done (passed on the Series X). |
| 1: Horizon builds for UWP | Done. |
| 2: CoreWindow host | Done (build 4 passed on the console). |
| 3: Playable | **In progress.** Build 6 is built and was tested by the user; results come next. |
| 4: Sound | Not started (cpal's WASAPI output was already found by build 5). |
| 5: Online sign-in (optional) | Not started. The user has a free Azure account, no app registered yet; `AZURE-SETUP.md` is not needed yet. |

## What build 6 (commit `ff574b9`, CI run xbox-horizon #6, green) changed, and what to check

1. **Text drawn as boxes (build 5).** Likely cause: `fs::canonicalize` fails on the console.
   Horizon's folder walk (`horizon-assets/src/resource_source.rs` `walk`) silently skips any
   folder it can't canonicalize, so no fonts were found (also atlas textures, models: anything
   found by listing). `horizon_core::prepared_files::canonicalize` (new) falls back on UWP to
   `std::path::absolute` for any error but NotFound, and logs **"Horizon: canonical path refused
   (…); using the absolute path"** once. Used by the walk, `prepared_files` (writing
   `horizon-data.bin`), `title.rs` `world_request_entry`, and local copies in
   `horizon-chunk-store/src/vfs.rs` (`rename`) and `horizon-server-files/src/durable.rs`
   (`replace`; the launcher's tests mount that file alone, hence the copy).
   - That log line present + readable text = cause confirmed.
   - Boxes still there and no such line = wrong guess; look again (fonts:
     `horizon-client-render/src/font.rs`: `font_ids` → `list_under` → `walk`; `read_json` is
     silent on errors).
   - `horizon-data.bin not written: Access is denied` in build 5 may have been canonicalize too,
     not a read-only folder. See whether build 6 writes it ("wrote horizon-data.bin").
2. **2 of 3 starts crashed** right after "window visible: true", with no message. The host
   (`xbox/uwp-host/src/lib.rs` `report_crashes`) now sets an unhandled exception filter, looked
   up at run time, that prints **"The game crashed: exception 0x… at 0x… (exe base 0x…, offset
   0x…) on thread …"**, plus the address for access violations. On UWP Rust prints nothing for
   a stack overflow (`0xc00000fd`), so that is a suspect. To map the offset: take
   `build-info/horizon_client.pdb` from the `horizon-port-6` artifact and `horizon-client.exe`
   from inside the `.appx` (a zip); offset + image base (normally `0x140000000`) → function, for
   example with `llvm-symbolizer` (not tried yet).
3. **World saving** uses the same fallback, so "create world" should get past saving. Untested.

## CI

- `.github/workflows/xbox-horizon.yml`: job `horizon` builds `horizon-client.exe` for
  `x86_64-uwp-windows-msvc` (Rust 1.99.1, `RUSTC_BOOTSTRAP=1`, `-Zbuild-std=std,panic_unwind`,
  profile `fast`), runs the strict import audit (`xbox/tools/check_imports.py` against
  `SupportedAPIs-x64.xml`, with a CONFIRMED list of calls phase 0 found on the console), packs and
  signs the `.appx` (`xbox/tools/package.ps1`), and uploads `horizon-port-N` (`.appx`, `.cer`,
  `build-info/` with imports, audit, pdb). Job `horizon-prepare` builds a desktop
  `horizon-prepare.exe`. `xbox.yml` builds the phase 0 spike.
- Docs-only pushes don't trigger the build. `[skip ci]` in a commit message skips it too.
- Concurrency cancels a running build when the branch gets a new push.
- **A full build takes ~42 minutes.** Commit `9d88966` (not yet run) replaced rust-cache with a
  cache of the whole `horizon/target` plus `xbox/tools/ci_mtimes.py`, which gives unchanged files
  an old mtime so cargo rebuilds only changed crates. The first run with it is a full build that
  fills the cache; later runs should be faster. Check in that run: the "Rebuild only what
  changed" step's list, and whether "Save compiled crates" succeeds (10 GB repo cache limit). If
  it misbehaves (stale code: compare the build number at the top of `output.txt`), revert to
  rust-cache.
- The proxy here blocks the Actions logs and caches APIs; run and job status (with step times)
  work through `gh api repos/UncHayweird/HorizonUWPXSX/actions/runs…`.
- Local checks: `cargo check` on Linux works for most crates. For the UWP target,
  `RUSTC_BOOTSTRAP=1 cargo +1.99.1 check -p <crate> --target x86_64-uwp-windows-msvc
  -Zbuild-std=std,panic_unwind` works only for pure-Rust crates (C build scripts need MSVC).
  `cargo check -p horizon-client` on Linux needs `--no-default-features` (no ALSA headers).
- Pending, layout only: rustfmt wants changes in `horizon/crates/horizon-core/src/prepared_files.rs`
  (one line) and `xbox/uwp-host/src/game_files.rs`. Fold them into the next real push.

## Console facts (Series X, measured)

- GPU "SraKmd_arden" reported as IntegratedGpu; DirectX 12; HDR10; 1920x1080; 60 fps with Fifo.
- Shaders: FXC only (no `dxcompiler.dll` on the console). Build 4/5's first frame took ~20–24 s,
  nearly all of it FXC creating pipelines. Fix later: ship `dxcompiler.dll` + `dxil.dll` beside
  the exe (Horizon uses DXC on integrated GPUs when the DLL is there) and/or a pipeline cache.
- Memory limit 5 GiB as a Game. No CPU set is marked "allocated to this process", even after
  the window is up, so pools use all 8 processors (an Xbox game is meant to get 6).
- Controller works through gilrs (Windows.Gaming.Input). Keyboard works. **Mouse: no events at
  all** (parked).
- Narrator: "Class not registered" (harmless). wgpu `@invariant` warnings (harmless).
  `wasm module cache disabled … Access is denied` in `game\.horizon-cache` (harmless; wasm mods
  only).
- The view thread runs the game with a 136 MiB stack (Horizon's `horizon_guest_stack` needs it).

## Game files on the console

- Package `UnofficialHorizonXboxPort.Game`; data in `LocalAppData\UnofficialHorizonXboxPort.Game_…\LocalState`.
- The game reads prepared resources from `LocalState\resources` (the folder holding
  `horizon-resources.json`). The user made them with Horizon's own launcher on their PC:
  `%APPDATA%\horizon-launcher\versions\<version>\.local\horizon-client\26.3` (layout SCHEMA 7,
  OUTPUT_VERSION 5, unchanged between our base and upstream). `.26.3.partial-*` folders are
  incomplete copies and are no use.
- **Device Portal's file explorer unpacks an uploaded .zip by itself** into a folder named after
  it. The user uploaded `26.3.zip`, then renamed the resulting `26.3` folder to `resources`. That
  folder is already on the console and survives updates. The host's own zip unpacker
  (`xbox/uwp-host/src/game_files.rs`) never runs as a result; it's harmless, and could be removed
  or replaced by "adopt any LocalState folder holding `horizon-resources.json`".
- Logs: `LocalState\output.txt` (stdout/stderr of this start), `output-previous.txt` (the start
  before), and the game's log `LocalState\home\logs\latest.log`.
- Test steps for the user: [PHASE3-TEST.md](PHASE3-TEST.md).

## Build 5 results (for comparison)

Resources loaded in 5.6 s (35,723 block states, 1,658 items, 67 biomes); 7 worker threads; the
title/onboarding screen drew with its panorama at 60 fps; controller connected; audio device
found. Problems: all text as boxes; 2 of 3 starts crashed silently; `horizon-data.bin` not
written (Access is denied).

## Open items after build 6's results

1. Act on the results above (text, crash report, world creation and play).
2. Shader start time (DXC beside the exe and/or a cache).
3. CPU sets not found (pools sized to 8); mouse not delivered. Parked.
4. Check that the new CI cache works and how long a small change takes.
5. Update STATUS.md with build 6's findings; record any Horizon code change in UPSTREAM-CHANGES.md.
