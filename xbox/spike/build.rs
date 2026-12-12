//! Link settings for the UWP exe.
//!
//! - `/STACK`: Horizon's main-thread reserve (128 MiB + 8 MiB, packaging/executable_link.rs), so
//!   the report shows whether the thread CoreApplication runs the view on gets it.
//! - `/DELAYLOAD`: every DLL that might be missing on the Xbox is loaded on first use instead of at
//!   start-up. A missing DLL then fails only the call that needs it, and the report says which,
//!   instead of the app failing to start with no report at all.

use std::env;
use std::path::PathBuf;

const DELAY_LOAD: &[&str] = &[
    "advapi32.dll",
    "bcrypt.dll",
    "comctl32.dll",
    "d3d12.dll",
    "d3dcompiler_47.dll",
    "dcomp.dll",
    "dxgi.dll",
    "gdi32.dll",
    "iphlpapi.dll",
    "ole32.dll",
    "oleaut32.dll",
    "opengl32.dll",
    "propsys.dll",
    "rpcrt4.dll",
    "shell32.dll",
    "user32.dll",
    "userenv.dll",
    "winmm.dll",
    "ws2_32.dll",
];

fn main() {
    println!("cargo:rerun-if-env-changed=VCToolsInstallDir");
    println!("cargo:rerun-if-env-changed=SPIKE_BUILD_ID");
    if let Ok(id) = env::var("SPIKE_BUILD_ID") {
        println!("cargo:rustc-env=SPIKE_BUILD_ID={id}");
    }

    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    println!("cargo:rustc-link-arg-bins=/STACK:{}", 136 * 1024 * 1024);

    let Ok(tools) = env::var("VCToolsInstallDir") else {
        println!("cargo:warning=VCToolsInstallDir is not set: no store CRT path, no delay-loading");
        return;
    };
    let lib = PathBuf::from(tools).join("lib").join("x64");

    // The UWP C runtime (msvcrt.lib -> vcruntime140_app.dll + the OS's UCRT), for this exe only.
    // /LIBPATH is searched before LIB, so the desktop CRT the build scripts use is not picked up.
    // (Running cargo inside `vcvarsall x64 uwp` instead would link the build scripts against the
    // store CRT too, and they could not run on the build machine.)
    if env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("uwp") {
        println!("cargo:rustc-link-arg-bins=/LIBPATH:{}", lib.join("store").display());
    }

    // The delay-load helper. Only the desktop lib folder has delayimp.lib, so give its full path
    // rather than adding that folder to the search path.
    let delayimp = lib.join("delayimp.lib");
    if !delayimp.exists() {
        println!("cargo:warning={} not found: no delay-loading", delayimp.display());
        return;
    }
    println!("cargo:rustc-link-arg-bins={}", delayimp.display());
    for dll in DELAY_LOAD {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{dll}");
    }
    // LNK4199: /DELAYLOAD for a DLL nothing imports. Expected for some of the list.
    println!("cargo:rustc-link-arg-bins=/IGNORE:4199");
}
