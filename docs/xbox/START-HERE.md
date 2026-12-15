# Sunset: start here (2026-12-14, after build 25)

The one file a new session needs. Deeper history, only if a question needs it:
[STATUS.md](STATUS.md) (every console test), [NEXT-SESSION.md](NEXT-SESSION.md) (per-build
notes), [UPSTREAM-CHANGES.md](UPSTREAM-CHANGES.md) (every change to Horizon's code).

## The project

- **Sunset**: an unofficial, personal port of Horizon (Rust reimplementation of Minecraft Java
  Edition 26.3, LGPL-3.0-or-later, https://github.com/horizon-rust/horizon) to **Xbox Series X
  Developer Mode**, as a sideloaded UWP *Game* drawing with DirectX 12. Goal: faster "Java"
  Minecraft on the console than the Bandit launcher.
- Repo `UncHayweird/SunsetUWP` (public). **Work on `main` only**; `git push origin main`. No pull
  request unless asked.
- Horizon is vendored under `horizon/` (base `0d80655`). Port code: `xbox/` (host
  `xbox/uwp-host`, manifests, `xbox/tools`, `xbox/launcher-design`) and patched crates in
  `horizon/third_party/` (winit with a UWP backend, wgpu-hal DX12 for CoreWindow, naga, wasmtime,
  cpal).
- Package identity `UnofficialHorizonXboxPort.Game` (to change later, keeping LocalState).

## Where it stands

**Latest build: 25 (`horizon-port-25`, commit `d081e8a`), passed on the console.** Everything
open is closed:

- Plays: worlds at 60 fps (VSync), controller, keyboard, sound, HDR10, render distance up to 32.
- Start-up (warm cache): early purple frame at once, the console's six cores at 1.0 s, title
  at ~3.1 s, world renderer ready at ~5 s. A cold first start compiles 113 shaders with DXC (+4 s).
- Leaving the game: it saves the world inside the system's suspend event (130 to 320 ms of a
  5 s deadline). The console then **ends a suspended Sunset by its own rule** (not memory: 1.7 of
  5 GiB, no limit change; next start logs `the last run was terminated by the system`). Coming
  back starts afresh at the title with nothing lost. Closed: don't spend more on it.
- Horizon's boot screen is replaced by the splash colour on Xbox (build 25).

## Build 34 (passed 2026-12-15): native mods built in CI

The xbox-horizon workflow compiles the native mods a run names (workflow input "Native mods to
build in", plus `xbox/native-mods.txt`) into the app: guide and details in
[NATIVE-MODS.md](NATIVE-MODS.md). `xbox/native-gen` fetches and checks them from Horizon's
registry and lists them in `xbox/native-mods` (empty in the repo); mods that edit the game's own
code (`[[native.mixin]]` etc.) are left out with the reason. The launcher's MODS shows them as
BUILT IN. Tested on Linux: appleskin_hzn, centered_crosshair, carryon and bridgingmod compile
together against `0d80655`; accurate_placement (a mixin) is left out. CI run 34 (a manual run
with appleskin_hzn, carryon, bridgingmod) compiled all three into the UWP exe and packed them.
**Passed on the console (2026-12-15):** MODS lists them BUILT IN; the game loads them, AppleSkin's
hunger overlay and Carry On's chest pickup work; the game saves and returns to the launcher.
Freecam+ (the user's) has a `[[native.mixin]]`, so build 34 left it out.

## Build 42: the controller reaches the mods in Options > Mods (2026-12-15, CI passed; console test next)

Build 41 passed on the console (Freecam+ toggled with U, the world saved), but in Options > Mods the
D-pad went from the search box straight to Open Mods Folder: the mod rows weren't controller targets,
so no mod could be selected and its Config button stayed off. Build 42 (run 42, same four mods)
registers the rows and the list's scrolling, and the focus selects the mod it lands on.

## Build 41: native mods that change the game's code (2026-12-15, passed on the console)

User: "all mods need support". `xbox/native-gen` now also builds mods with
`[[native.mixin]]`, `[[native.module]]` and `[[native.bridge]]`: it builds horizon-mixins (the
PC launcher's tool) from Horizon's pin with Horizon's patch plus `xbox/native-gen/mixins-sunset.patch`
(follow `#[path = "../…"]` modules; match `Game::f` to `Game<'_>::f` and methods moved to another
module), applies the mods' edits to a staged copy of `horizon/`, copies the changed files back
(module headers and generated `include!`s restored) and adds each mod's crate to the crates it
changes. Then `cargo check` of the game: each error is traced to the mod whose code it is on
(that line, with neighbours, against the mod's sources), that mod is left out, and it checks
again. Local trial with all 54 such registry mods on Rust 1.99.1: 28 compile in together
(Freecam+ included); the rest are left out with reasons (see NATIVE-MODS.md). CI run 41
(manual: `freecam_plus, appleskin_hzn, carryon, bridgingmod`) passed: the mixin tool built on the
Windows runner, Freecam+'s edit changed `perspective.rs`, the check passed and all four compiled
in. Next: the console test of `horizon-port-41`. Still refused: `[[native.state]]`,
`[[native.loop]]`, `[[internals]]`.

## Builds 31 and 32: mouse through GameInput, parked

GameInput lists the USB mouse but the console never passes its movement or clicks to this app,
as a Game or as an App (STATUS.md, Builds 31 and 32). Parked; the reader stays in.

## Build 30 (passed 2026-12-14): Horizon Settings and Mods on Options

Build 30 brings back the Options screen's Horizon Settings and Mods buttons (local pages; the
online extras stay out of the build). Console test passed with build 29's items: a resource pack
and a shader pack installed from BROWSE, listed and removed on MODS; a new modless instance
played and returned to the launcher; Horizon Settings and Mods open in the game.

## Build 29: packs in the launcher

Build 28 passed on the console (2026-12-14): the launcher, BROWSE installs (MVS), PLAY into the
game with the mods (Day Counter showed), and Quit Game back to the launcher all worked. Found: the
launcher's own folder had no options.txt, so it opened on the accessibility screen; FPS Counter is
listed as content only but its file holds code, so its install was refused.

Build 29:
- MODS and BROWSE have sub-tabs: MODS, RESOURCE PACKS, SHADER PACKS, MODPACKS (BROWSE only).
  Packs install into the instance's `resourcepacks/` or `shaderpacks/` with Horizon's own checks
  (`xbox/sunset-launcher/src/packs.rs`); MODS lists them with REMOVE (asks twice). Horizon's
  registry has no modpacks yet (2026-12-14: 78 content mods, 266 native mods, 17 Horizon shaders,
  4 shader packs, 6 resource packs, 3 data packs); MODPACKS says so.
- The host gives the launcher's folder Main's options.txt (or the accessibility questions marked
  answered).
- A mod that turns out to hold code gets a plain message.
Reported, not fixed: in the game's video settings, a pack's options won't scroll past "General"
with a controller. Likely the settings shell's collapsed page row (`settings_shell.rs`,
`page_list`, `strip_place`); waiting on a photo from the user.

Xbox Store question (user, 2026-12-14), answered: downloads would still work technically, but a
Store release needs Mojang's permission first; data-only mods fit, downloaded code likely doesn't.

## Next, in order

1. **Launcher page and mods** (next phase, not started).
   - Design approved by the user: https://claude.ai/artifact/BVqicRRGnKfTfEq8nQdrVb (private to
     them). Voxel synthwave: starfield with red glow, square striped sun (also the logo, with
     wordmark SUNSET), block hills, purple neon grid floor, blocky palms. Colours: night
     `#0a0216`, grid `#3b1477`, neon `#e06bff`, cyan `#4fd8ff`, sun `#ffe45c`, dusk `#ff3d6e`.
     Fonts: Silkscreen (headings), Space Grotesk (body). `xbox/launcher-design/make_background.py`
     draws the background (`background.png`). Boards: home 1280x720, logo, components (buttons,
     mod rows with on/off switches).
   - Mods: Horizon mods are `.hmod` packages.
     - Content mods (no code): the game reads `horizon-mods/` beside `options.txt`, enabled by
       `mod.<id>:true` in `horizon-mods.txt`, not behind `horizon-extras`. **First step: test
       one** by uploading to `LocalState\game\horizon-mods\`.
     - WebAssembly mods: same folder, wasmtime; untested. Fix first: `wasm module cache disabled:
       …\game\.horizon-cache/wasm: Access is denied`.
     - Native mods: built into the package in CI (build 34, [NATIVE-MODS.md](NATIVE-MODS.md)).
       Not loading downloaded native code at runtime. Later: mods with `[[native.mixin]]` and
       friends (Horizon's launcher patches the game's source for those: `horizon-mixins`).
     - Horizon's in-game Mods page and Browse Mods are behind `horizon-extras`, which ground rule
       4 leaves out. Turning on just that page is the user's call.
   - If the title screen shows Horizon's name or logo, change that (ground rule 5).
   - Done so far: builds 26 to 29 (above). Open: WebAssembly mods, native mods built in CI,
     resource and shader packs from the registry, a search box on BROWSE.
2. **Updates from the launcher** (user asked 2026-12-14; start after build 27 passes on the console).
   - The launcher checks for a newer Sunset build, downloads it and installs it over itself.
   - Needs: builds published as GitHub Releases, because Actions artifacts need a token and the
     console holds none. The repo is public. Publishing is the user's decision, still to be made.
   - The package signing certificate is a fixed secret (`XBOX_SIGNING_PFX_BASE64`), so every
     build has the same publisher and installs over the last one.
   - Unknown, test first: whether a Dev Mode app may install a package itself
     (`PackageManager.AddPackageAsync`/`RequestAddPackageAsync`, maybe the restricted
     `packageManagement` capability). If it may not, the launcher only says that an update is out.
3. **Follow Horizon's releases automatically** (user approved the plan 2026-12-14; start after
   build 27 passes). A scheduled Actions job (daily) checks https://github.com/horizon-rust/horizon
   for a new release, merges it into `horizon/` keeping the port's changes (UPSTREAM-CHANGES.md),
   and builds Sunset. Clean merge and build: a "testing" build for the user to try on the console
   before it replaces a working one. Conflict or failed build: open an issue, nothing ships.
   Update UPSTREAM-CHANGES.md's base commit on each merge. With item 2 (updates from the
   launcher), the console then updates itself. A new Minecraft version still needs the game data
   prepared again on the user's PC; the user isn't concerned about that for now (waiting on Mojang).
4. **Mouse (parked for good by the user, 2026-12-15).** Builds 4 and 8 got nothing
   from a USB mouse through CoreWindow (no pointer events, no `MouseDevice.MouseMoved`). The
   user says a USB mouse works in Bandit Launcher on the same console. Its README says its
   input goes through Microsoft's GameInput API (gamepads named; its USB-mouse build isn't
   described). So: read the mouse with GameInput ourselves (Microsoft's public API and docs
   only; copy nothing from Bandit): `GameInputCreate`, readings of kind `GameInputKindMouse`
   (relative deltas, buttons, wheel), fed into the UWP winit backend as `DeviceEvent::
   MouseMotion` plus a cursor position for menus. First step: log whether GameInput loads on
   the console and lists a mouse device; check the import audit accepts `GameInput.dll`.
   Idea from the user (2026-12-15, an AI chat's summary): Bandit reportedly doesn't read the
   console's USB mouse either; it takes mouse input over the local network from a second device
   (a relay app on a PC, or a touchpad web page the app serves to a phone browser). A LAN relay
   of our own would fit what builds 31 and 32 found. Copy nothing from Bandit (no code, names,
   ports or formats). Not started: the user picks when.
   Then (2026-12-15) the user confirmed Bandit takes the USB mouse directly, nothing else
   running. Microsoft's answers (Q&A 40325, 505382): a UWP app can't enable hardware mouse
   support itself; only titles Microsoft put on its list get it. Bandit likely matches that
   list by package identity; we won't borrow another app's identity. Choices put to the user:
   our own phone touchpad over Wi-Fi, or park the mouse.
   **Decided (user, 2026-12-15): mouse parked.** Their public docs confirm the native-mouse
   build packages under another company's app identity; not for Sunset. Don't reopen unless
   the user asks (a phone touchpad of our own stays possible).
5. **Online sign-in**: waiting on Mojang approving the user's Azure app ([AZURE-SETUP.md](AZURE-SETUP.md)).
   Start only when the user says it's approved.
6. **Series S and Xbox One.**

User to-dos on GitHub (remind once): set the repo description to `Sunset: an unofficial,
personal UWP game port.`; delete branch `claude/fervent-goldberg-057seu`.

## How the user works

- They don't build. GitHub Actions builds; they download the artifact, install it through
  Device Portal, test on the console and send logs: `LocalState\output.txt`,
  `output-previous.txt` (the run before), `LocalState\home\logs\latest.log`.
- Instructions: **short, literal, readable on a phone**, one numbered list, exact menu names.
- Always: **install over the old build, never uninstall first** (that deletes LocalState: worlds
  and game files).
- Game-file zips hold Minecraft's files from their own copy: remind them not to share them.
- Don't start a phase before the previous one has passed on the console.
- The mouse does nothing on the console (a UWP app can't enable it); controller and keyboard work.

## Ground rules (keep)

1. LGPL: keep Horizon's licence and notices; record every change to Horizon's code in
   `UPSTREAM-CHANGES.md` (date, files, reason).
2. No Microsoft or Mojang game files in the repo, a CI artifact or the package. Game files may
   come only from Mojang's servers, after sign-in confirms ownership, onto the user's own devices.
3. Never use Horizon's Microsoft sign-in client ID.
4. Plain client: `-p horizon-game --no-default-features --features audio,controllers`.
5. Not called Horizon, no Horizon icons: it is Sunset (`xbox/tools/make_assets.py`).
6. Copy nothing from Bandit Launcher.

Privacy: never put the user's email, home path (write `C:/Users/<user>/`) or the console's LAN IP
in the repo or reports. Never ask for or paste secrets. No model names in code, docs or commit
messages (the harness's `Co-Authored-By` trailer is the one exception, as in every commit).

## Build and CI

- The port's crates: `xbox/uwp-host` (host) and `xbox/sunset-launcher` (mod checker; `cargo test`
  in its folder runs on Linux).
- `.github/workflows/xbox-horizon.yml` builds for `x86_64-uwp-windows-msvc` (Rust 1.99.1,
  `RUSTC_BOOTSTRAP=1`, `-Zbuild-std=std,panic_unwind`, profile `fast`), runs the strict import
  audit (`xbox/tools/check_imports.py`), packs and signs the `.appx`, uploads `horizon-port-N`.
  `xbox-dxc.yml` builds `dxcompiler.dll` from source (artifact `dxcompiler`).
- ~40 min full, ~13 to 35 min cached. A push touching `horizon/**`, `xbox/uwp-host/**`, the
  manifest, Assets or the workflows starts a build and cancels a running one. Docs-only pushes
  don't; add `[skip ci]` to docs commits.
- Watch: `gh run list --repo UncHayweird/SunsetUWP`, `gh run watch <id>` (in the background).
- Local checks (no MSVC here):
  - Linux: `cargo check -p <crate>`; `horizon-client` needs `--no-default-features`.
  - UWP target, pure-Rust crates (winit, the host): from `horizon/`,
    `RUSTC_BOOTSTRAP=1 cargo +1.99.1 clippy --target x86_64-uwp-windows-msvc
    -Zbuild-std=std,panic_unwind -p winit -p xbox-uwp-host --locked -- -D warnings`.
  - wgpu-hal or UWP-only renderer code: a scratch crate outside the repo depending on `wgpu`
    (`dx12`, `std`, `parking_lot`, `wgsl`, `naga-ir`), `winit`, `log`, with `[patch.crates-io]`
    pointing `wgpu-hal`, `naga`, `winit` at `horizon/third_party/…`, pulling files in with
    `#[path = "…"] mod …;`.
- Style: Horizon files default rustfmt (edition 2024); `xbox/uwp-host` with
  `--config use_small_heuristics=Max`; vendored winit isn't rustfmt-clean: match its style by
  hand; vendored wgpu-hal is rustfmt-clean (edition 2021). Lines ≤ 100.
- `horizon/CLAUDE.md` is upstream's contributor guide: its PR, claim and labelling rules don't
  apply here; its code style and test guidance do.

## Console facts (Series X)

- GPU `SraKmd_arden` (reported IntegratedGpu), DX12, HDR10 output, 1920x1080 surface, display
  3840x2160 at 59.94 Hz. Memory limit 5 GiB.
- CPU sets: 258 to 263 become the game's (0xe) about 1 s after the window shows (the early frame
  makes it show at once); the guide takes two back while open.
- Shaders: DXC built from source (DXIL is far cheaper for the driver than FXC's DXBC); cache
  `LocalState\home\cache\dx12-shaders.bin`. The pipeline blob cache stays off (it removed the
  device: `pso_cache::ENABLED = false`).
- Suspend: raised on the window's thread inside the loop's `ProcessEvents`; deadline 5 s.
- Harmless log lines: narrator `Class not registered`, wgpu `@invariant` warnings, the wasm cache
  `Access is denied`.
- Game files: `LocalState\resources` (the folder with `horizon-resources.json`), prepared on the
  user's PC with Horizon's launcher and uploaded once with Device Portal (it unpacks a zip
  itself). Already on the console.

## Switches (`LocalState\environment.txt`, one `NAME=value` per line; the host logs each)

`HORIZON_EARLY_FRAME=0` (no early frame), `WGPU_DX12_COMPILER=fxc` (no DXC),
`HORIZON_TERRAIN_LATER=0` (terrain pipelines first), `HORIZON_WORKER_THREADS=8`.

## Key code (port side)

- Host: `xbox/uwp-host/src/lib.rs` (output capture, CPU sets, crash filter, activation and
  memory logs, `environment.txt`).
- winit UWP backend: `horizon/third_party/winit/src/platform_impl/uwp/` (`event_loop.rs`: queue,
  dispatch, suspend saved inside the wait via `SaveInWait`; `diagnostics.rs`: stall notes with
  the thread's step, frozen-process note; `mod.rs`: `pump_window`, `window_hidden`, `stage`).
- Renderer: `horizon/crates/horizon-client-render/src/gfx/early_frame.rs`, `gfx/uwp_window.rs`
  (hidden window: no frames).
- wgpu-hal: `horizon/third_party/wgpu-hal/src/dx12/` (CoreWindow surface, acquire returns
  Timeout on a timed-out wait, DXC per thread with a lock on UWP, timing logs).
- Boot screen: `horizon/crates/horizon-client/src/ui_theme.rs` (`draw_boot`).
- Suspend save: `horizon/crates/horizon-client/src/game/world/world_session.rs`
  (`save_for_suspend`).

## Parked

- Build 19's first start once ended by itself and the console restarted it; not seen since build
  21. The user's decision: look only if it recurs (leads: STATUS.md, "Console test 11").
- Optional: DXC without the one-compile-at-a-time lock (under 1 s to gain on a first start).
- Known failing test, not ours: `cargo clippy -p horizon-client-render --tests` on Linux
  (`fixtures/standard_pack_gpu_entities.rs`, missing `terrain` argument).
