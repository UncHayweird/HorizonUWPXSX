//! Link settings for the unofficial Xbox port's UWP build (`x86_64-uwp-windows-msvc`), used by
//! `exe.rs`. Not part of upstream Horizon: see docs/xbox/UPSTREAM-CHANGES.md in the port's repo.
//!
//! - The UWP C runtime: MSVC's `lib\x64\store` folder goes first on the library path, so the
//!   `/MD` runtime the crates ask for resolves to `vcruntime140_app.dll` (from the
//!   Microsoft.VCLibs.140.00 framework package) instead of the desktop `vcruntime140.dll`, which
//!   the Xbox doesn't have. Build scripts stay on the desktop runtime because cargo isn't run
//!   inside `vcvarsall x64 uwp`.
//! - Delay-loading: DLLs outside the core UWP API set load on first call, not at start-up. The
//!   Xbox loads most of them (the phase 0 spike checked), but not every function in them, and an
//!   import the console lacks would otherwise stop the exe from loading at all. opengl32 isn't
//!   on the console at all.

/// DLLs that load on first call. Naming one the exe doesn't import only gives warning LNK4199,
/// which the arguments silence.
const DELAY_LOADED: &[&str] = &[
    "advapi32.dll",
    "bcrypt.dll",
    "cfgmgr32.dll",
    "comctl32.dll",
    "comdlg32.dll",
    "crypt32.dll",
    "d3d11.dll",
    "d3d12.dll",
    "d3dcompiler_47.dll",
    "dbghelp.dll",
    "dcomp.dll",
    "dwmapi.dll",
    "dxgi.dll",
    "gdi32.dll",
    "hid.dll",
    "imm32.dll",
    "iphlpapi.dll",
    "ncrypt.dll",
    "ole32.dll",
    "oleaut32.dll",
    "opengl32.dll",
    "powrprof.dll",
    "propsys.dll",
    "psapi.dll",
    "rpcrt4.dll",
    "secur32.dll",
    "setupapi.dll",
    "shell32.dll",
    "shlwapi.dll",
    "user32.dll",
    "userenv.dll",
    "uxtheme.dll",
    "version.dll",
    "winhttp.dll",
    "winmm.dll",
    "ws2_32.dll",
    "xinput1_4.dll",
];

/// The linker arguments for a UWP executable, or a warning to print when MSVC's folder isn't
/// known (a `cargo check` on another OS, which never links).
pub fn arguments() -> Result<Vec<String>, String> {
    println!("cargo:rerun-if-env-changed=VCToolsInstallDir");
    let tools = std::env::var("VCToolsInstallDir").map_err(|_| {
        "VCToolsInstallDir is not set: the UWP exe would link the desktop C runtime".to_string()
    })?;
    let tools = tools.trim_end_matches(['\\', '/']);
    let mut args = vec![format!("/LIBPATH:{tools}\\lib\\x64\\store")];
    // The delay-load helper exists only in the desktop folder; it calls nothing outside the core
    // API set, so it suits the store runtime too.
    args.push(format!("{tools}\\lib\\x64\\delayimp.lib"));
    args.extend(DELAY_LOADED.iter().map(|dll| format!("/DELAYLOAD:{dll}")));
    args.push("/IGNORE:4199".to_string());
    Ok(args)
}
