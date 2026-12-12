# Handoff to the next session (updated 2026-12-12, build 7 passed)

Read this first, then [STATUS.md](STATUS.md) (status, findings per console test, decisions),
[UPSTREAM-CHANGES.md](UPSTREAM-CHANGES.md) (every change to Horizon's code) and the original
brief [HANDOFF.md](HANDOFF.md). Build 7 passed phase 3 (STATUS.md, "Phase 3 console test 3").

## The project

- A port of **Horizon** (Rust reimplementation of Minecraft Java Edition 26.3,
  LGPL-3.0-or-later, https://github.com/horizon-rust/horizon) to **Xbox Developer Mode**: a
  sideloaded UWP *Game* drawing with DirectX 12.
- **The user's goal:** a faster alternative to the Bandit launcher: higher-fps "Java" Minecraft
  on console. Target is the **Xbox Series X** first; Xbox One and Series S later.
- Repo `UncHayweird/SunsetUWP` (**public**; renamed by the user from `HorizonUWPXSX`; this
  session attached it with `add_repo`). Work branch `claude/fervent-goldberg-057seu`; push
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
5. Don't call the app "Horizon" or use Horizon's icons: it is **Sunset** (user's choice), with our
   own generated images (`xbox/tools/make_assets.py`); its description says it is an unofficial
   port of Horizon.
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
| 3: Playable | **Done** (build 7: worlds play at a steady 60 fps, VSync on). |
| 4: Sound | Likely working: build 7 decoded music and sounds all session. Ask whether it is audible. |
| 5: Online sign-in (optional) | Not started. The user has a free Azure account, no app registered yet; `AZURE-SETUP.md` is not needed yet. |

## What build 7 changes, and what to check

Build 6's results (STATUS.md, "Phase 3 console test 2"): the canonicalize fallback fired as
expected and `horizon-data.bin` was written; both starts then crashed ~32 s in with
`0xc0000008` (STATUS_INVALID_HANDLE) on thread `cpal_wasapi_out`. Whether text is readable was
not reported.

1. **The crash.** cpal 0.16.0 called `SetThreadPriority(HANDLE(thread_id))`; the console checks
   handles strictly. `horizon/third_party/cpal` is cpal 0.16.0 with cpal 0.17's fix
   (`GetCurrentThread()`), wired in through `[patch.crates-io]`.
   - No "The game crashed" line, title screen stays up = fixed. Ask whether sound plays.
   - Another crash: the report now reads "exception … at 0x… (<module path> + 0x…) on thread …".
     For `horizon-client.exe`, map the offset with `build-info/horizon_client.pdb`.
2. **Text:** the test now asks whether text is readable. If still boxes, see build 6's notes in
   STATUS.md (fonts: `horizon-client-render/src/font.rs`: `font_ids` → `list_under` → `walk`).
3. **Sunset** (user's request): display name "Sunset", synthwave images
   (`xbox/tools/make_assets.py`; the splash image's edges must equal the manifest's
   BackgroundColor `#1a0b2e`, which the script asserts). The identity
   (`UnofficialHorizonXboxPort.Game`, `CN=UnofficialHorizonXboxPort`) and the artifact name
   `horizon-port-N` / `HorizonPort` stay on purpose: changing them would make a new package
   without the uploaded game files. The user said "don't change the appx name yet".
4. World creation and play: still untested.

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
- `xbox/uwp-host` is written in rustfmt's `use_small_heuristics=Max` style (no config file):
  `rustfmt --edition 2024 --config skip_children=true,use_small_heuristics=Max <file>`.
  Horizon's own files use the default style.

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

## Open items after build 7

1. **Frame rate above 60.** The 60 fps lock is VSync (Fifo, vanilla's default `enableVsync`).
   With VSync off, `horizon-client-input/src/window.rs` `vsync_present_mode` picks Immediate if
   the surface offers it, else Mailbox. The user was asked to try VSync off with Max Framerate
   Unlimited and read the fps on F3. Showing more than 60 on screen needs a 120 Hz output mode
   and a TV that takes it; a UWP app on Xbox asks for one through
   `Windows.Graphics.Display.Core.HdmiDisplayInformation` (not tried yet).
2. Shader compile time: ~25 s at start and 21–27 s at every renderer rebuild (HDR switch).
   DXC beside the exe and/or a pipeline cache.
3. Sound: confirm it is audible (phase 4).
4. CPU sets not found (pools sized to 8); mouse not delivered. Parked.
5. CI cache: build 7 filled it (full build, 44 min; "Save compiled crates" took 78 s). Check how
   long the next code change takes.
