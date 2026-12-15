# Handoff to the next session (updated 2026-12-14: the suspend work is closed (the console ends a suspended Sunset by its own rule; the world is saved first); build 25 drops Horizon's boot screen on Xbox; launcher designed)

> **New session? Read [START-HERE.md](START-HERE.md) first; it replaces this file as the starting point.**

Read this first, then [STATUS.md](STATUS.md) (status, findings per console test, decisions),
[UPSTREAM-CHANGES.md](UPSTREAM-CHANGES.md) (every change to Horizon's code) and the original
brief [HANDOFF.md](HANDOFF.md). Build 7 passed phase 3 (STATUS.md, "Phase 3 console test 3");
its second test ran out of memory at render distance 80 ("Phase 3 console test 4"). Sound
works and VSync off gives over 140 fps ("Console test 5"). Build 16 brought the loading screen
from 23 s to 4 s and the world renderer to 13 s ("Console test 9"). Build 17 showed the console
gives the game its six cores only once its window shows, about 8 s in ("Console test 10").
Build 19 (DXC, and a frame as soon as the surface exists) got the cores at 2.3 s and the world
renderer at 6 s, but its first start, the one that compiled the shaders, ended by itself
("Console test 11").
Build 21 (a DXC compiler for each thread, one compile at a time, a window that answers every 100
ms) went through on both starts, with the cores at 1.0 to 1.5 s ("Console test 12").
Left for another app, build 21 froze and the console ended it ("Console test 13"); build 22
stops drawing while the window is hidden.

## Start here (after build 25)

- **Suspend: closed** (STATUS.md, "Console test 16"). The console ends a suspended Sunset by its
  own rule (`the last run was terminated by the system`, 1668 of 5120 MiB, no limit change). The
  world is saved inside the suspend event (130 to 320 ms of a 5 s deadline). Don't spend more on
  keeping it alive.
- **Build 25** fills the boot screen with the splash colour on UWP (the user asked for the
  "Horizon Loading screen" to go). **Passed** ("no horizon splash any more"). Check with the user that the start goes splash → purple →
  title and that nothing else says Horizon on the way; if the title screen itself shows Horizon's
  name or logo, that is the next thing to change (ground rule 5).
- Then the next phases: the launcher page and mods → online sign-in → Series S and Xbox One.

## Earlier: the session after build 24's suspend test

Build 23 passed the save part: the world is saved inside the system's suspend event (319 ms,
deadline 5 s). The console then ended the suspended game while it sat at Home, and it started
again on return (STATUS.md, "Console test 15"). Build 24 only adds logs. Read in `output.txt`
(the run on return) the `Activated: … the last run was …` line, and in `output-previous.txt`
the `memory N of M MiB` on the suspend line and any `App memory limit changing` line.

- `terminated by the system` with a limit lowered below the use: memory. Free what a suspended
  game needn't keep (`IDXGIDevice3::Trim`, dropping chunk meshes and caches on suspend, or a
  lower render distance), or accept it: the world is saved.
- `terminated by the system` with no limit change: a console rule (Dev Mode sideloaded games may
  not be kept suspended); accept it, and say so to the user.
- `closed by the user` or `not running`: the console relaunched rather than resumed; look at
  how the tile was selected.

Older notes for this test follow.

You get this file plus, most likely, the user's `output.txt`, `output-previous.txt` and
`latest.log` from build 24 (`horizon-port-24`) after the suspend test. They were asked: install
over the old build, open a world, press the Xbox button, go to Home only (no other game or app),
wait a full minute, go back to Sunset, note what shows, quit, send the logs. Build 22's result is
STATUS.md, "Console test 14": the suspend comes on the window's thread inside the loop's
`ProcessEvents`; build 23 saves right there.

0. **Read the suspend test's logs** ("Build 22" below has what changed). What each outcome
   looks like:
   - **Suspended and resumed (the pass):** `the system is suspending the app: N ms before its
     deadline; told on the window's thread; the loop is in: the loop's wait …`, `Horizon:
     suspending: the world is saved (N ms)`, `suspending: saved inside the system's event; the
     app took N ms`; later `the process was frozen for N s`, `resuming`, `the app is leaving the
     background`, `window visible: true`, and play goes on in the same `output.txt`. Note the
     deadline and which thread the handler ran on.
   - **Resumed, but the picture is gone or the game crashes:** the DirectX 12 device may not
     survive a suspend on the console (console test 7's `The GPU device instance has been
     suspended` was another cause, but the same error). Look for `DeviceLost`, `Parent device is
     lost`, or frames refused for good (`NotDrawn`). The fix would be to make the surface, or the
     renderer, again on `resuming`.
   - **The loop still stuck:** `the window hasn't handled its messages for N s (its thread is
     in: …)` and `the event loop hasn't come round … (in: …)` now name the step. `presenting the
     frame` or `acquiring the frame's swap chain image` means the swap chain still waits while
     hidden (then look at `Present`'s flags and the present mode); another step is a new lead.
     With `suspending: the loop didn't get to it in N ms`, the process was suspended as it stood
     and should go on after `resuming`.
   - **No `the system is suspending the app` line at all, and a fresh start on return:** the
     handler never ran, so `Suspending` is delivered on the window's thread and that thread was
     stuck; the stall lines say where.
   - **Hidden but never visible again:** `the CoreWindow says it is visible, and no event said
     so` is the backstop for a lost `VisibilityChanged`. If frames stop for good after a resume
     without it, read `CoreWindow.Visible` less trustingly.
   - **Ended while away, after a clean suspend:** `output-previous.txt` ends after `suspending:
     the app took N ms` and `output.txt` starts from the banner. A console may end a suspended
     game to start another; the world was saved.
1. **Build 21's numbers** (the baseline; STATUS.md, "Console test 12"). Second start, warm
   cache: UI bundle 1146 ms, CPU sets 0xe at 1.0 s, resources 2.4 s, loading screen 3083 ms,
   background terrain 398 ms, world renderer 5306 ms, handoff 2145 ms. First start, compiling
   113 shaders: CPU sets at 1.5 s, loading screen 5278 ms, world renderer 8289 ms.
2. **If a start ever ends by itself again** (build 19's first start did, and the console started
   the game again by itself; build 21 has not): STATUS.md, "Console test 11", has what is known
   and the leads. To tell the two candidate causes apart, have the user upload `environment.txt`
   with `HORIZON_EARLY_FRAME=0` (no early frame and no answering, as in build 18), then
   `WGPU_DX12_COMPILER=fxc` (no DXC). Clear the shader cache between tries so DXC compiles again:
   delete `LocalState\home\cache\dx12-shaders.bin` in Device Portal's file explorer. The user's
   decision (2026-12-13): look further only if it happens again.
3. **If the game doesn't start or the start-up misbehaves:** the user can upload
   `environment.txt` to LocalState: `HORIZON_TERRAIN_LATER=0` (terrain pipelines first again) or
   `HORIZON_WORKER_THREADS=8` (the old pool size), `HORIZON_EARLY_FRAME=0` (no early frame, no
   answering), `WGPU_DX12_COMPILER=fxc` (no DXC). The host logs each line it sets.
4. **The Xbox Store** (STATUS.md, "The Xbox Store"): not possible with this UWP build; it needs
   Mojang/Microsoft's permission, ID@Xbox and a GDK port. Nothing to do unless the user gets
   permission.
5. **Then, in order:** the launcher page and mods → online sign-in (once Mojang approves) →
   Series S and Xbox One. The two small fixes listed here before are closed: `creating the
   pipelines` now follows the early frame at once, and the far terrain is baked again only after
   a setting changes (STATUS.md, "Console test 12"). Optional: try DXC without the one-at-a-time
   lock ("Build 21" below); it costs a first start under a second, so there is little to gain.
6. **User to-dos still open on GitHub:**
   - Set the repo description to `Sunset: an unofficial, personal UWP game port.`
   - Delete the branch `claude/fervent-goldberg-057seu`.

### Launcher design (approved by the user, 2026-12-13)

- **Design file:** https://claude.ai/artifact/BVqicRRGnKfTfEq8nQdrVb (private to the user). Three
  boards:
  - Launcher home, 1280x720.
  - Logo.
  - Components: colours, type, buttons, mod rows with on/off switches.
- **Look:** voxel synthwave, from the user's reference (a synthwave sunset with a grid floor):
  - Starfield with a red glow.
  - A square, striped sun.
  - Hills made of blocks in rounded, one-block steps.
  - A purple neon grid floor with the sun's reflection.
  - Blocky palm trees, purple cubes with cyan outlines like the hills.
- **Logo:** the square sun itself, which is solid on top with bands thinning downward on a
  32-unit grid, plus the wordmark SUNSET.
- **Colours:** night `#0a0216`, grid `#3b1477`, neon `#e06bff`, cyan `#4fd8ff`, sun `#ffe45c`,
  dusk `#ff3d6e`.
- **Fonts:** Silkscreen for headings, Space Grotesk for body text.
- **Background:** `xbox/launcher-design/make_background.py` draws it; a render is in
  `background.png`.
- **Not built yet.** It is a mock-up only. Building it into the game (a launcher page and the
  mods list) is its own phase. Mods notes: "Mods on the console" below.

## The project

- A port of **Horizon** (Rust reimplementation of Minecraft Java Edition 26.3,
  LGPL-3.0-or-later, https://github.com/horizon-rust/horizon) to **Xbox Developer Mode**: a
  sideloaded UWP *Game* drawing with DirectX 12.
- **The user's goal:** a faster alternative to the Bandit launcher: higher-fps "Java" Minecraft
  on console. Target is the **Xbox Series X** first; Xbox One and Series S later.
- Repo `UncHayweird/SunsetUWP` (**public**; renamed by the user from `HorizonUWPXSX`; this
  session attached it with `add_repo`). **Work on `main`** (the user's decision, 2026-12-12:
  no other branches); push with `git push origin main`. No pull request unless the user asks.
  The old work branch `claude/fervent-goldberg-057seu` is merged into `main` (fast-forward).
- The repo is public: the front page (README) names the console once, as the platform, and
  Horizon only in "Credits and licence" (the LGPL needs that credit, its licence and notices, and
  UPSTREAM-CHANGES.md to stay). Descriptive file and folder names (`xbox/`, `horizon/`) are fine
  (user). The package identity `UnofficialHorizonXboxPort.Game` changes after the big bugs are
  fixed, with a step that keeps LocalState (a new identity is a new app on the console).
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
- The mouse does nothing on the console, and a UWP app can't turn it on (STATUS.md, "Phase 3
  console test 4"). The user knows; keyboard and controller work.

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
| 4: Sound | **Done** (the user heard it on build 7). |
| 5: Online sign-in (optional) | Approved by Mojang (the user, 2026-12-15). The port's own Azure app's client ID is `0f97f63e-7782-4a3c-9eff-f1faa62803af` (a public client ID, not a secret). Start after the all-mods build passes on the console, as the user asked. |

## Mods on the console (the user asked, 2026-12-12; not started, a new phase)

Horizon mods are one `.hmod` package each (`docs/modding/src/introduction.md`,
`start/installing.md`), of three kinds:

1. **Content mods** (blocks, items, textures, recipes, world generation; no code): the game reads
   `horizon-mods/` beside `options.txt` at start, and a line `mod.<id>:true` in
   `horizon-mods.txt` turns one on. Loading is not behind `horizon-extras`, so the console build
   may load them today: upload a `.hmod` with Device Portal into `LocalState\game\horizon-mods\`
   and add the line. **First step: test one.** No launcher needed.
2. **WebAssembly mods** (`mod.wasm`): same folder, run in wasmtime's sandbox. The package has the
   `codeGeneration` capability (JIT), and the port's wasmtime patch covers the trap handler; the
   log shows `wasm module cache disabled: …\game\.horizon-cache/wasm: Access is denied` (a path
   bug to fix first). Untested.
3. **Native mods** (Rust source): the desktop launcher compiles them on the player's PC; the
   console has no compiler and can't load an outside DLL. The way in would be to build chosen
   native mods into the package in GitHub Actions (CI as the console's "launcher"). Needs a look at
   how native mods link (`docs/native-mods.md`).

The in-game **Mods** page and its **Browse Mods** (which downloads content mods from Horizon's
registry) are behind `horizon-extras`, which ground rule 4 leaves out (it also brings Play with
Friends, cosmetics, presence and the official server). Turning on only the Mods page would be a
port change and the user's decision on ground rule 4.

## Build 23 (run 23: build 22 plus the save inside the system's suspend event)

STATUS.md, "Console test 14" and "Build 23". `event_loop.rs`: `SaveInWait` lends the app's
`Suspended` handler to the wait through a thread-local raw pointer (lifetime erased, cleared by
the guard's `Drop`); the `Suspending` callback calls `save_in_wait()` first and takes a deferral
only when that returns false. `diagnostics.rs`: `FROZEN` (4 s). If a resumed game shows a black
or frozen picture, the device or swap chain may need making again on `resuming`.
If the console still ends the game while it is suspended at Home, ask the user how much time
passed, and consider `IDXGIDevice3::Trim` on suspend (Microsoft asks it of DirectX apps) to
leave the console more memory.

## Build 22 (run 22: build 21 plus a suspend that works when the game is left)

Build 21's suspend test (STATUS.md, "Console test 13"): half a second after the window lost the
focus the game paused and saved; some time later its window's thread stopped inside a handler,
before `window visible: false` was logged; no suspend line; a fresh process 18 s after the pause.

- **wgpu-hal** (`dx12/mod.rs`, `acquire_texture`): a frame-latency wait that times out (wgpu-core
  gives it 1 s) now returns `SurfaceError::Timeout`. Before, the frame went on to `Present`.
  The game refuses such a frame (`NotDrawn::AcquireTimeout`) and its `idle` tries again, so
  while frames can't be had the loop comes round about once a second.
- **winit (UWP)**: `WINDOW_HIDDEN` is set inside the `VisibilityChanged` handler (false at the
  start, whatever the window says, so start-up draws as before); `Shared::recheck_hidden` asks
  `CoreWindow.Visible` each round while hidden. The `Suspending` deferral sits in
  `Shared::suspend`; the loop takes it before the app's `Suspended` handler and completes it
  after; the `winit-uwp-suspend` thread takes it instead if the loop is late (deadline minus
  1.5 s, between 0.5 and 3.5 s). A suspend that reaches the loop late still runs the app's
  handler (a save) and logs `suspending: reached the loop N ms late`.
- **Renderer** (`gfx/uwp_window.rs`, `gfx.rs`): `hidden()` makes the frame's acquire answer
  `Occluded` without touching the swap chain; `stage(…)` names acquire, submit and present.
  The paused game then runs its loop at 60 rounds a second without drawing
  (`event_loop::redraw_flow`), which is what a minimised desktop window does.
- **Diagnostics** (`diagnostics.rs`): `stage` (the window's thread only), the stage in both
  stall lines, `still hasn't come round after N s` every 5 s (12 at most).
- **Checked here:** UWP-target clippy of winit, the host, wgpu-hal and `gfx/uwp_window.rs`
  (the scratch crate way, as before); `cargo check -p horizon-client-render` on Linux. The UWP
  lines in `gfx.rs` itself only compile in CI.
- **Leads kept:** if a stall's step is not enough, the watch thread could print the stuck
  thread's stack (`SuspendThread`, `GetThreadContext`, `RtlVirtualUnwind`, looked up at run
  time as the host's crash filter is; nothing may allocate while the thread is suspended), to
  be matched against the build's PDB.

## Build 21 (run 21: build 19 plus DXC made safe for threads and a window that keeps answering)

Run 20 held the same changes without the lock on DXC's compiles; run 21's push cancelled it, so
there is no build 20.

- `third_party/wgpu-hal/src/dx12/shader_compilation.rs`: `CompilerDynamicDxc` keeps a compiler
  for each thread that compiles (made with `DxcCreateInstance` the first time the thread
  compiles) instead of sharing one. DXC's wiki ("Using dxc.exe and dxcompiler.dll", under
  "DXCompiler DLL interface"; checked 2026-12-13 in the wiki's git repository): objects made by
  `DxcCreateInstance` aren't thread-safe; use them on the thread that made them.
  On UWP a lock also lets only one compile run at a time (`one_at_a_time`), in case the trouble
  is inside the DLL and not the shared object: the console can't be debugged, and a compile
  waits only once, as the disk cache keeps its result. So `dx12: … compile N in N ms` now counts
  the wait too. Other targets compile on several threads at once, as before. The disk cache's
  name for it is now `dxc <major>.<minor>`, so a new DXC compiles afresh, and build 21's first
  start compiles everything (the case that ended build 19's first start).
  Build 21's first start was fine (STATUS.md, "Console test 12"), so the lock can be tried
  without; it costs the first start under a second, and nothing after it.
- `third_party/wgpu-hal/src/dx12/after_pipeline.rs` (new): `wgpu::hal::dx12::after_pipeline::set`
  takes a function wgpu-hal runs after each render and compute pipeline, on the thread that
  made it.
- `crates/horizon-client-render/src/gfx/early_frame.rs`: after the early frame shows the window,
  `answer_window` is that function. On the window's thread it runs `pump_window` at most every
  100 ms; elsewhere it does nothing. `terrain_warm.rs`'s `WarmUp::wait` wakes every 100 ms to
  call it. `HORIZON_EARLY_FRAME=0` turns it off with the early frame.
- `third_party/winit/src/platform_impl/uwp/diagnostics.rs`: the loop's `ProcessEvents` and
  `pump_window` note when the window last handled its messages; the watch thread logs `the
  window hasn't handled its messages for N s` past 2 s (not while the loop waits), and `the
  window handled its messages again after N s`.
- The host already had a crash report (`report_crashes`, an unhandled-exception filter); build
  19's first start ended without one.
- Checked here: wgpu-hal (`dx12`) and `early_frame.rs` built alone for the UWP target with clippy
  (a scratch crate that depends on the patched wgpu, wgpu-hal and winit), winit's and the host's
  clippy for the UWP target, `rustfmt`, the renderer crate's library under clippy on Linux (no
  warnings in the changed files) and its colour test.
- Found on the way: `cargo clippy -p horizon-client-render --tests` doesn't compile
  (`fixtures/standard_pack_gpu_entities.rs` calls `Renderer::new` without the `terrain` argument
  build 16 added). The game's build doesn't use it. Not fixed here; the user has a task card
  for it.

## Build 19 (run 19: build 18 plus an early frame)

- `crates/horizon-client-render/src/gfx/early_frame.rs` (new), called in `Renderer::new` once
  the surface is configured, for the process's first renderer on UWP: acquire, clear to the
  splash screen's `#1a0b2e` (`xbox/AppxManifest.game.xml`), present. Then
  `winit::platform::windows::pump_window` runs `CoreDispatcher::ProcessEvents(ProcessAllIfPresent)`
  every 10 ms until the window is visible (at most 500 ms), so its activation completes while
  `resumed` is still building the pipelines.
  The UWP backend's handlers only queue events, and the app's handlers never run inside
  `ProcessEvents`, so no app code runs there.
- Why: build 17's CPU sets turned the game's (0xe) only after the first frame and the event
  loop's return, at 7.9 and 9.1 s. Until then the game had 2 shared cores, and its 5 loader
  workers and 6-thread pools made the start slower than build 16's (STATUS.md, "Console test 10").
- Off switch: `HORIZON_EARLY_FRAME=0`. Checked here: winit's `clippy` for the UWP target,
  `rustfmt`, the colour test on Linux.

## Build 18 (run 18: build 17 plus DXC built from source)

- `dxcompiler.dll` from DirectXShaderCompiler's source, built by `xbox-dxc.yml`
  (`xbox/tools/build_dxc.ps1`, tag v1.9.2609, commit 01b62ad). Static C runtime; SPIR-V, DXIL
  conversion and tests off. A probe shader is compiled and must come out signed. The cache keeps
  the DLL by tag and script hash. Run 1 took 27 minutes; from the cache it takes a minute or two.
- `xbox-horizon.yml` runs it as its `dxc` job (`horizon` needs it), checks its imports
  (`check_imports.py --dll --strict`: 141, all on the list), downloads its artifact, and
  `package.ps1 -Extra` puts the DLL, `DXC-LICENSE.txt` (NCSA), `DXC-ThirdPartyNotices.txt` and
  `DXC-NOTICE.txt` beside `horizon-client.exe`. `build-info/dxc-import-check.txt` has the
  listing.
- No change to Horizon's code: `gfx/dx12_compiler.rs` picks DXC on an integrated GPU when the
  DLL is beside the exe, and the console reports one. wgpu-hal hides an adapter under Shader
  Model 6.0 on a DXC instance: the Series X has 6.4. An Xbox One would likely keep FXC this way.
- `xbox-dxc.yml` runs alone only by hand (`workflow_dispatch`). A push to it or to
  `build_dxc.ps1` starts `xbox-horizon` instead, so the DLL isn't built twice.

## Build 17 (run 17, after build 16's test)

Pushed to `main` without `[skip ci]`.

- **Cores** (`xbox/uwp-host/src/lib.rs`, `report_resources`): on an Xbox, the CPU sets marked
  "allocated" but not this process's (0xa in build 16: 258 to 263) are counted as the game's, so
  `HORIZON_WORKER_THREADS` is 6 (build 16 set 2). `watch_cpu_sets` logs the flags each time they
  change in the first minute.
- **Controller in the startup menu** (`third_party/winit` UWP backend,
  `set_controller_as_keys`; `loading_screen.rs`): while the startup menu shows, the
  CoreWindow's controller keys reach it as Enter (A), Escape (B) and the arrows (D-pad, left
  stick), which move and press its keyboard focus. Off from `Loading::finish`, when the game
  reads the controller through gilrs.
- Checked here: `clippy` of `winit` and `xbox-uwp-host` for `x86_64-uwp-windows-msvc`,
  `rustfmt` of the changed Horizon file. The `horizon-client` lines are UWP-only and compile only
  in CI.
- **Result** (STATUS.md, "Console test 10"): the controller works on the title. The six cores
  became the game's (0xe) only after the window showed, at 7.9 and 9.1 s; until then the
  pools' extra threads slowed the start (loading screen 6.4 s, against 4.0 s in build 16).

## Build 16 (run 16, after build 15's test)

Pushed to `main` without `[skip ci]`.

**Result (STATUS.md, "Console test 9"):** loading screen at 4.0 to 4.4 s, background build 6.7 s
(15 s on the first start after installing), world renderer at 12.9 s (20.8 s). The pools got 2
threads: the host misread the six CPU sets marked 0xa. The controller did nothing until the
handoff.

- **Terrain pipelines in the background** (`horizon-client-render/src/gfx/terrain_warm.rs`):
  `Renderer::new` takes `terrain` (false from `loading_renderer`). On UWP such a renderer
  records each `vs_terrain*`/`vs_section*` pipeline (`pipeline_with`) as an owned `Order` and
  gets a kept stand-in (same targets, depth, samples; a shader that draws nothing). At the end
  of its pipelines, `Reuse::warm_up_later` starts a `WarmUp`: one order per vertex shader
  (module, entry, constants, layout), 4 threads at once, pipelines held until a world renderer
  is built (`end_warm_up`), in case the driver keeps a compiled shader only while a pipeline
  uses it. A renderer that draws terrain waits for it first (logs `waited N ms` if it did).
  `Loading::ready_for_handoff` returns false while it runs (`Renderer::terrain_warmed`), unless
  a world is waiting to open. `par::PIPELINES_AT_ONCE` is false again.
- **Switch:** the host sets every `NAME=value` line of LocalState's `environment.txt` before the
  game starts; `HORIZON_TERRAIN_LATER=0` (or `off`, `false`) turns the background build off.
- **Cores** (`xbox/uwp-host/src/lib.rs`, `report_resources`, `cpu_sets`, `on_xbox`): no build
  has found a CPU set marked as the game's, so pools ran 8 threads on the 6 cores a Game gets.
  The host logs every set once (`CPU sets (id: flags; 2 another process's, 4 this one's)`),
  then sets `HORIZON_WORKER_THREADS` to the sets marked as the game's, else those no other
  process holds, else 6 when the device family is `Windows.Xbox` (windows feature
  `System_Profile`). The one-second retry loop at every start is gone.
- **Game files** (`Folders::resources`): the zip unpacker and the `zip` dependency are removed.
  The host uses `LocalState\resources` if it holds `horizon-resources.json`, else the one other
  LocalState folder that does (Device Portal's `26.3`), moving nothing; it logs `Game files:
  using …` or `Game files: none found …`.
- **Import audit** (`xbox/tools/check_imports.py --strict`) fails when it could not check
  anything: no supported-API list, an empty one, no header text, or no imports parsed.
- Removed a committed `__pycache__/*.pyc`; `.gitignore` has `__pycache__/`.
- Left for the mods phase: the wasm module cache's `Access is denied`
  (`horizon-mod-wasm/src/module_cache.rs`, Windows `prepare_folder` checks owners and ACLs,
  which an AppContainer probably can't read). Security code; change it only with a console test.
- Checked here: `cargo check` and `clippy` of `horizon-client-render` and `horizon-client`
  (`--no-default-features`) on Linux, and of `xbox-uwp-host` for `x86_64-uwp-windows-msvc`.

## Run 15 (after run 13): fewer terrain pipelines, built at once

**Result (STATUS.md, "Console test 8"):** loading screen at 23.3 s (build 10: 26.6 s). The
driver got through pipelines started at once only ~1.4 times as fast, and pipelines sharing a
vertex shader each compiled it again; build 16 turns this off and builds the terrain vertex
shaders in the background instead.

Build 10's log (STATUS.md, "Console test 6"): of the ~24 s before the first frame, ~20 s are ten
terrain pipelines at ~2 s each, built one after another; a pipeline that repeats a vertex and
fragment shader pair (the "flipped" ones) is fast, so the driver keeps compiled shader pairs for
the process.

- `crates/horizon-client-render/src/gfx.rs` (`Renderer::new`): the per-section vertex-buffer
  terrain set ("Terrain solid", "… opaque", "… cutout", "… (mirrored)", "… (flipped)") was built
  and then thrown away wherever flat draws replace it with the pulled set (the console: ~6.7 s).
  It is now built only where flat draws are off. Every target.
- `crates/horizon-client-render/src/par.rs` (`PIPELINES_AT_ONCE`, `start`, `Started`): UWP builds
  start each slow terrain pipeline on a thread of its own (32 MiB stack) and wait for them
  together: the flat set (`gfx/flat.rs`, `Flat::new`, 7 pipelines; its closures are now `Sync`)
  and the pulled set (5). Elsewhere each is built where it was, in the same order.
- Check in `output.txt`: "loading screen shown after N ms" (build 10: 26.6 s; the goal is under
  10 s), the per-pipeline "dx12: driver for … took" lines (they overlap now, so the summary's
  driver total adds up to more than the wall time), and that the world draws as before.
- Not yet: the flat set and the pulled set one after the other (the pulled set needs
  `Flat::draw_layout`); a renderer rebuild (HDR switch) gets the same gains.

## Run 13: the pipeline blob cache off again

Run 12 (builds 12 and 13) could not start on the console: the first `GetCachedBlob` removed the
device (STATUS.md, "Console test 7"). Run 13 sets `pso_cache::ENABLED = false` and is otherwise
run 12: build 11's refresh-rate request, build 13's suspend save, the timing log. The test is
build 13's (below). Start-up stays at ~25 s; next ideas for it, in order: create the renderer's
pipelines on several threads (the driver builds them one at a time today; `CreatePipelineState`
is free-threaded), DXC beside the exe (DXIL may build faster in the driver than FXC's DXBC), and
only then `ID3D12PipelineLibrary` (same driver path as the blob; a failure crashes the game).

## Build 13 (after build 12): save when the console suspends the game

Item 2 of the user's list; the same CI run as build 12. Horizon had no `suspended` handler, so a world was saved only by the
pause menu (vanilla's "Saving and pausing game...", which doesn't wait for the chunks) and the
5-minute autosave; an Xbox may close a suspended game later without notice.

- `Game::save_for_suspend` (`game/world/world_session.rs`): in a singleplayer world, runs
  `save_game_with(true)` on the server thread through `Integrated::call` (between two ticks,
  paused or not; 10 s timeout) and logs `Horizon: suspending: the world is saved (N ms)`.
  Skipped for a splitscreen guest, a closing save already running, the title screen, a world
  still opening, and a remote server. Forwarded through `App` (loading screen) and `Split`.
- The winit backend logs `winit (UWP): suspending: N ms left before the system's deadline`
  (`SuspendingOperation.Deadline`; UWP's documented budget is about 5 s) and `the app took N ms`.
- To check: whether the console suspends the game at all when it goes Home or to sleep, the
  deadline it gives, and that the save fits in it. The run that was suspended and then closed is
  in `output-previous.txt` at the next start.
- Not done: `IDXGIDevice3::Trim` on suspend (wgpu doesn't expose it); the audio stream across a
  suspend.

## Build 12 (after build 11): keep what the driver built

Build 10's timing (STATUS.md, "Console test 6"): the shader cache works, and the ~25 s before
the first frame is the driver's `CreatePipelineState`, mostly ~11 terrain pipelines at ~2 s each.
Committed with `[skip ci]` while build 11 ran (green, 22 min); it builds in the same CI run as
build 13.

- `third_party/wgpu-hal/src/dx12/pso_cache.rs` (new): after the driver builds a pipeline (5 ms
  or more), its `GetCachedBlob` goes to `LocalState\home\cache\dx12-pipelines.bin`
  (`disk_cache.rs`, same format as the shader file); the next run passes it back in `CachedPSO`.
  Key: FNV-128 of the serialized root signature (`PipelineLayoutShared::signature_key`), the
  shaders' bytecode and the fixed-function state written through `Debug`. A blob the driver
  refuses is built again without it and written over. UWP builds only.
- Check in `output.txt`: `dx12: driver shader cache support flags 0x…` (bit 1 must be set),
  `dx12: cache …dx12-pipelines.bin: N pipelines read` (0 on the first start, ~100+ after),
  and the summary's `driver from kept N in … ms`. First start: as slow as before (it fills the
  file). Second start: the goal is a first frame in a few seconds. Also an HDR switch: the
  first one per format still builds, later ones should be quick.
- If the flags lack bit 1, or `the driver gives no pipeline blob`: try `ID3D12PipelineLibrary`
  (bit 2), or create the terrain pipelines on several threads.

## Build 11 (after build 10): fastest refresh rate

Committed with `[skip ci]` while build 10 ran (a push would have cancelled it); start it by hand
once build 10 has finished and saved the cache:
`gh api -X POST repos/UncHayweird/SunsetUWP/actions/workflows/xbox-horizon.yml/dispatches -f ref=main`.

- `third_party/winit/src/platform_impl/uwp/display_mode.rs` (new): at start, and when the window
  shows again, asks for the supported HDMI mode with the highest refresh rate at the current
  resolution (STATUS.md, "Highest refresh rate"). The monitor the game reads (F3's `@…Hz`, frame
  pacing) is read again after the answer.
- Check in `output.txt`: `winit (UWP): display: now 1920x1080 at 59.94 Hz, …; offered: …`, then
  either "already at the fastest rate" (the user's 60 Hz monitor) or "asking for …" and
  "granted/refused". Nothing should change on the user's screen. A 120 Hz display is needed to
  see a switch; none is available to the user.
- Not tried: HDR together with a mode change (the request uses the overload without an HDR
  option); the console reverting the mode while suspended (the re-request covers it).

## What build 10 changes, and what to check

Build 7's second test (STATUS.md, "Phase 3 console test 4"): Present Mode Immediate did nothing
(it only applies with VSync off), and render distance 80 crashed with `memory allocation of
524288 bytes failed` (the console's 5 GiB limit); 32 played fine.

Build 8 (the cap alone) was cancelled by build 9's push. Build 9 failed in CI (see the CI
section: the repository rename broke the cache). Build 10 is the same code with the cache fixed.

1. **Render distance cap.** UWP builds cap it at 32 (`MAX_RENDER_DISTANCE` in
   `horizon-client-render/src/options_file.rs`), vanilla's limit. The slider stops at 32. The
   saved 80 reads as the default 12 on the first start, so the game starts. Check: no crash at 32
   while flying in a big world.
2. **Pipeline timing** (`third_party/wgpu-hal/src/dx12/timing.rs`): `output.txt` now has
   `dx12: shader cache …: N shaders read` at start, then `dx12: N pipelines so far; HLSL …,
   compile …, from disk …, driver …` every 10 pipelines, and a line for any step over 500 ms.
   Read it to decide the fix for the 20–25 s waits:
   - "compile" large: FXC is the cost and the disk cache isn't helping (check "shaders read" on
     a second start: 0 means the cache isn't written; look for `dx12: shader cache … <error>`).
   - "driver" large: the console's driver is the cost; FXC caching can't help. Next step would be
     an `ID3D12PipelineLibrary` cache of the pipeline states, or fewer pipelines at start.
   - Neither: the wait is elsewhere in the renderer rebuild.
   Ask the user to start the game twice and send both `output.txt` files (second start is
   `output.txt`, first is `output-previous.txt`).
3. Mouse: nothing to check (parked for good).

## CI

- `.github/workflows/xbox-horizon.yml`: job `horizon` builds `horizon-client.exe` for
  `x86_64-uwp-windows-msvc` (Rust 1.99.1, `RUSTC_BOOTSTRAP=1`, `-Zbuild-std=std,panic_unwind`,
  profile `fast`), runs the strict import audit (`xbox/tools/check_imports.py` against
  `SupportedAPIs-x64.xml`, with a CONFIRMED list of calls phase 0 found on the console), packs and
  signs the `.appx` (`xbox/tools/package.ps1`), and uploads `horizon-port-N` (`.appx`, `.cer`,
  `build-info/` with imports, audit, pdb). Job `horizon-prepare` builds a desktop
  `horizon-prepare.exe`. Job `dxc` (`xbox-dxc.yml`, called as a reusable workflow) gives
  `horizon` the self-built `dxcompiler.dll` as artifact `dxcompiler`. `xbox.yml` builds the
  phase 0 spike.
- Docs-only pushes don't trigger the build. `[skip ci]` in a commit message skips it too.
- Concurrency cancels a running build when the branch gets a new push.
- **A full build takes ~42 minutes.** The cache holds the whole `horizon/target`;
  `xbox/tools/ci_mtimes.py` gives unchanged files an old mtime so cargo rebuilds only changed
  crates. Its key holds the repository's name: build scripts keep the folder they were built in
  (`env!("CARGO_MANIFEST_DIR")`), and the runner checks out to `D:\a\<repo>\<repo>`. Build 9
  restored build 7's cache after the rename to SunsetUWP and failed in `horizon-client-lib`'s
  build script ("discovering ingredient tests … cannot find the path", looking in
  `D:\a\HorizonUWPXSX`). Build 10 starts a fresh cache (full build). If the repository is
  renamed again, the next build is a full one, by design. If the cache misbehaves otherwise
  (stale code: compare the build number at the top of `output.txt`), revert to rust-cache.
- GitHub keeps a branch's caches to that branch, and lets every branch read the default
  branch's (`main`). The old work branch's caches don't reach `main`: run 14 (`main`, started by
  hand when the work moved there) is a full build that fills `main`'s cache.
- Job logs: `gh api repos/UncHayweird/SunsetUWP/actions/jobs/<job id>/logs` works now (it was
  blocked before). Error annotations: `gh api repos/UncHayweird/SunsetUWP/check-runs/<job id>/annotations`.
  Run and job status with step times: `gh api repos/UncHayweird/SunsetUWP/actions/runs…`.
- Local checks: `cargo check` on Linux works for most crates. For the UWP target,
  `RUSTC_BOOTSTRAP=1 cargo +1.99.1 check -p <crate> --target x86_64-uwp-windows-msvc
  -Zbuild-std=std,panic_unwind` works only for pure-Rust crates (C build scripts need MSVC).
  `cargo check -p horizon-client` on Linux needs `--no-default-features` (no ALSA headers).
  The renderer crate pulls in mimalloc (C), so for UWP-only code in it, or in wgpu-hal (not a
  workspace member, so `-p` takes no features for it), use a scratch crate outside the repo:
  depend on `wgpu` (`dx12`, `std`, `parking_lot`, `wgsl`, `naga-ir`), `winit` and `log`,
  `[patch.crates-io]` `wgpu-hal`, `naga` and `winit` to `horizon/third_party/…`, copy
  `horizon/Cargo.lock`, and pull the file in with `#[path = "…"] mod …;` (build 21 did this for
  `early_frame.rs`).
- `xbox/uwp-host` is written in rustfmt's `use_small_heuristics=Max` style (no config file):
  `rustfmt --edition 2024 --config skip_children=true,use_small_heuristics=Max <file>`.
  Horizon's own files use the default style.

## Console facts (Series X, measured)

- GPU "SraKmd_arden" reported as IntegratedGpu; DirectX 12; HDR10; 1920x1080; 60 fps with Fifo.
- Shaders: FXC up to build 17 (no `dxcompiler.dll` on the console); from build 18 a DXC built
  from source (STATUS.md, "DXC without Microsoft's indemnity"; no `dxil.dll` needed), working
  since build 19. From FXC's DXBC the driver spent 2 to 2.6 s on each terrain vertex shader;
  from DXIL the 8 take 0.4 s together (build 19). It keeps compiled vertex shaders for the
  process, and builds pipelines started at once only partly in parallel (builds 15 and 16).
- Memory limit 5 GiB as a Game. At start CPU sets 256 and 257 are free (0x0) and 258 to 263 are
  set aside (0xa: allocated, real time). Once the window shows, 258 to 263 become the game's (0xe)
  and the system takes 256 and 257 (0xa) (build 17, at 7.9 and 9.1 s; build 19 with its early
  frame, at 2.3 s; build 21, whose window also answers every 100 ms while the renderers build,
  at 1.0 and 1.5 s). Until then the game runs on 256 and 257, shared with the system. Phase 0's
  spike drew at once and saw them as its own. Build 19's first start saw 256 and 257 taken at
  2.2 s while the six stayed 0xa until it ended, 4 s later, and the console started the game
  again by itself (the user saw it); build 21's starts have not shown that.
- A first start with a cold shader cache compiles 113 shaders with DXC, 4.2 s one at a time
  (build 21); later starts read them from `home\cache\dx12-shaders.bin`.
- Controller works through gilrs (Windows.Gaming.Input). Keyboard works. **Mouse: no events at
  all**, even with the arrow cursor set; Microsoft says a UWP app can't enable hardware mouse
  support itself (parked for good).
- Render distance 32 plays; 80 runs out of the 5 GiB (build 8 caps it at 32).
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
  folder is already on the console and survives updates. The host's own zip unpacker never ran
  as a result, and was removed after build 15: the host now uses `LocalState\resources`, or else
  the one other LocalState folder holding `horizon-resources.json` (so the rename is optional),
  and logs `Game files: using …` or `Game files: none found`.
- Logs: `LocalState\output.txt` (stdout/stderr of this start), `output-previous.txt` (the start
  before), and the game's log `LocalState\home\logs\latest.log`.
- Test steps for the user: [PHASE3-TEST.md](PHASE3-TEST.md).

## Build 5 results (for comparison)

Resources loaded in 5.6 s (35,723 block states, 1,658 items, 67 biomes); 7 worker threads; the
title/onboarding screen drew with its panorama at 60 fps; controller connected; audio device
found. Problems: all text as boxes; 2 of 3 starts crashed silently; `horizon-data.bin` not
written (Access is denied).

## Open items after build 8

1. **Fastest refresh rate (build 11).** VSync off gives over 140 fps at render distance 30. The
   user wants the port to use the highest refresh rate any player's display allows, though their
   own is a 60 Hz monitor (FreeSync, 48–72 Hz). Build 11 asks for it (see above). Later: a way to
   turn it off, and HDR with the mode request.
2. Shader compile time: ~25 s at start and 21–27 s at every renderer rebuild (HDR switch).
   DXC beside the exe and/or a pipeline cache.
3. Sound: done.
4. CPU sets not found (pools sized to 8). After build 15: the host logs each CPU set's id and
   flags (`CPU sets (id: flags; …)`), then sizes the pools to the sets marked as the game's, else
   those no other process holds, else 6 on an Xbox (`Processors: 8 visible, 6 for the game's
   thread pools (…)`). No more one-second wait at start. Mouse: not possible for this app.
5. CI cache: build 10 is a full build that fills the new cache. Note how long the next code
   change takes after it.
6. Memory: with the cap, watch for out-of-memory at 32 on long sessions. Measure the limit on
   Xbox One and Series S before trusting 32 there.
