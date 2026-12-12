# Xbox port: status and decisions

Last updated: 2026-12-12.

## Where things stand

| Phase | State |
|---|---|
| 0: CI pipeline and hardware spike | Built in CI (artifact `xbox-spike-3`). **Waiting for the console test** ([PHASE0-TEST.md](PHASE0-TEST.md)). |
| 1: Horizon builds for UWP | Not started. Waits on the phase 0 report. |
| 2: CoreWindow host inside Horizon | Not started. |
| 3: Playable on Xbox | Not started. |
| 4: Sound | Not started. The spike already tests XAudio2. |

## Source

- The handoff's snapshot `e140ea091018715d4688e529c0735cab361294c7` is **not** in the upstream repository.
  As the handoff says, work continues from the newest upstream `main`: currently
  `0d806559d613565b3aeca564fd2e94c311c2078b` (2026-12-11). The handoff's file:line references
  will have drifted and get re-checked as each phase touches them.
- **Prepared game data must come from the same commit as the Xbox build.** When phase 1 has a
  working build, run `horizon-prepare` from that exact commit on the PC, not from an older install.
- Upstream pins Rust **1.99.1** (`tools/ci/rust-version`), wgpu **30.0.1**, windows **0.62.2**. The
  spike uses the same versions.

## Decisions made here (beyond the handoff)

- **Repository layout.** This repo isn't a GitHub fork of Horizon. Phase 0 needs no Horizon code
  except wgpu-hal, so it lives under `xbox/` with its own copy of wgpu-hal. For phase 1, Horizon's
  source comes into this repo. The plan is to merge upstream's history so the repo works as a fork,
  and to turn off upstream's own workflows so they don't use up Actions minutes.
- **The wgpu-hal changes** are `SurfaceTarget::CoreWindow` plus `CreateSwapChainForCoreWindow`
  (commit "wgpu-hal DX12: add a CoreWindow surface for UWP"), and, on UWP targets only, skipping
  the setupapi.dll lookup for the adapter's PCI bus id. The CI import audit flagged setupapi as a
  start-up import outside the supported-API list. Both changes are also
  `xbox/patches/wgpu-hal-uwp.patch`, checked to apply cleanly to upstream `0d80655`.
- **Import audit is strict.** CI fails if the exe statically imports a function outside the
  App Certification Kit's supported-API list, because the console may refuse to load such an exe.
  ntdll's native API (used by Rust's std and by mio) is the exception: every Windows has it.
  Delay-loaded DLLs are reported but allowed. They only matter if the code calls them.
- **C runtime: the normal UWP one.** The exe links the store CRT (`vcruntime140_app.dll` plus the OS's
  UCRT). That DLL comes from the `Microsoft.VCLibs.140.00` framework package, which every build
  artifact includes under `Dependencies/x64`. The static CRT (`+crt-static`) isn't used: MSVC ships
  no store build of it.
- **Build environment: no `vcvarsall x64 uwp` around cargo.** That would link the build scripts
  against the store CRT too, and they couldn't run on the build machine. Instead the exe alone gets
  `/LIBPATH:<MSVC>\lib\x64\store` (from `xbox/spike/build.rs`), which the linker searches before
  `LIB`. For phase 1's C code (mimalloc, ring), the UWP defines go in through
  `CFLAGS_x86_64-uwp-windows-msvc`.
- **Delay-loading.** DLLs that might be missing on the console (user32, gdi32, ole32, advapi32,
  shell32, ws2_32, d3d12, dxgi and others; see `build.rs`) are delay-loaded. A missing one then fails
  only the call that needs it, instead of stopping the exe from starting with no report.
- **Package format `.appx`**, version `0.1.<run number>.0`, so each build installs over the last.
  It's signed with a new self-signed certificate each run. Adding the repository secrets
  `XBOX_SIGNING_PFX_BASE64` and `XBOX_SIGNING_PFX_PASSWORD` makes every build use one certificate.
- **Package identity** `UnofficialHorizonXboxPort.Spike`, display name "Horizon port spike
  (unofficial)", publisher `CN=UnofficialHorizonXboxPort`, and plain generated images (rule 5).

## Build machine facts (GitHub `windows-latest`, checked 2026-12-11)

- Windows Server 2025, Visual Studio 2026 18.12 (MSVC 14.52.37025), Windows SDK 10.0.26100.
- MakeAppx, SignTool, MakePri, and the App Certification Kit's `SupportedAPIs-x64.xml` are present.
  So is the UWP VCLibs package. `delayimp.lib` exists only in the desktop lib folder.
- **2 vCPUs and 8 GB RAM**, because the repo is private. Disk free: about 27 GB on C:, about 110 GB on D:.
  A full Horizon build will be slow on this. On a private repo, Windows runners also use up the
  monthly free Actions minutes faster than Linux ones. Making the repo public would give 4 vCPUs and
  no minute limit. The repo holds no Minecraft files, so making it public would be safe.

## Phase 0 build (CI run 3, commit `b0a7910`)

- `xbox-spike.exe` is 5 MB, linked with `/APPCONTAINER`, Windows GUI subsystem, 136 MiB stack reserve.
- It links the store CRT (`vcruntime140_app.dll`) and the OS's UCRT. The package depends on
  `Microsoft.VCLibs.140.00` 14.0.33519.0 or later, and the artifact includes that package.
- Import audit: 25 DLLs loaded at start-up, every function on the supported-API list except ntdll's
  native API. dxgi, oleaut32, user32 and ws2_32 are delay-loaded. The user32 functions outside the
  list (`QueryDisplayConfig` and friends, `GetClientRect`) are only reached through wgpu-hal's
  Win32 window path, never through the CoreWindow surface.
- Signed with a self-signed `CN=UnofficialHorizonXboxPort` certificate. A new one is made on each run,
  unless the `XBOX_SIGNING_PFX_*` secrets are set.
- Run 1 failed because PowerShell split `-Zbuild-std=std,panic_unwind` at the comma. Run 2 built,
  but the audit found start-up imports of setupapi and `GetActiveProcessorCount`. Run 3 removed both.

## What the phase 0 report answers

| Open question (HANDOFF.md section 6) | Report section |
|---|---|
| Do user32/gdi32/opengl32/advapi32/shell32/comctl32/ole32 exist? | DLLs |
| Resource binding tier, highest shader model | Direct3D 12 and DXGI |
| What `std::env::args()` holds at activation | Process start |
| Does `IFrameworkView::Run` get the 136 MiB stack? Can a 136 MiB thread start? | Process start, Threads and stacks |
| `available_parallelism` 6 or 8? Largest swap chain? | CPU, Display |
| Does codeGeneration give executable memory? Are the `*FromApp` calls needed? | Executable memory |
| Does mio's `\Device\Afd` polling work? Does `CreateHardLinkW` work in LocalState? | Network, Files |
| Is VCLibs needed? Does the dynamic store CRT load? | The app starting at all; DLLs (`vcruntime140_app.dll` loaded) |
| Memory limit (Game 5 GB or App 1 GB), GPU budget | Memory, Direct3D 12 and DXGI |
| Does cpal's `MMDeviceEnumerator` work? Does XAudio2? | Audio |
| Does wgpu present through a CoreWindow on the console? | wgpu, Frame loop (and what you see) |
| Does controller input arrive? | Frame loop (gamepad lines) |

Device Portal questions (self-signed packages, zip upload with `extract=true`, the LocalState size
cap) get answered by the install itself and by phase 1's data upload.
