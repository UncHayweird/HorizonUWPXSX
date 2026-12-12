//! Phase 0 hardware probe for the unofficial Xbox port of Horizon.
//!
//! A UWP CoreApplication that writes `LocalState\spike-report.txt` with what the console allows
//! (DLLs, threads and stacks, memory, files, sockets, audio, executable memory, Direct3D 12), then
//! draws with wgpu on DirectX 12 through the CoreWindow surface added to Horizon's wgpu-hal.
//!
//! A screen whose colour keeps changing means wgpu presents on the console. The left stick moves
//! the triangle and A turns it white, which shows controller input works.
//!
//! Written fresh for this port from public documentation: Microsoft Learn and the windows-rs
//! `core_app` sample's use of the `windows` crate. See docs/xbox/HANDOFF.md, phase 0.

#![windows_subsystem = "windows"]

#[cfg(not(windows))]
compile_error!("xbox-spike builds only for Windows targets (x86_64-uwp-windows-msvc).");

mod d3d12_probe;
mod net_probe;
mod probes;
mod render;
mod report;
mod view;

use windows::ApplicationModel::Core::{CoreApplication, IFrameworkViewSource};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};

pub type Res<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn main() {
    // Taken first, before anything else runs on this thread.
    let main_thread = probes::ThreadInfo::current();
    let args: Vec<_> = std::env::args_os().collect();

    report::install_panic_hook();
    report::install_logger();
    let dir = probes::local_state();
    let opened = match &dir {
        Ok(dir) => report::open(dir).map_err(|e| e.to_string()),
        Err(e) => Err(e.clone()),
    };
    if opened.is_err() {
        // Without LocalState there is nowhere the user can fetch the report from, but try TEMP.
        let _ = report::open(&std::env::temp_dir());
    }

    report::line("Xbox port spike report (unofficial Horizon port, phase 0)");
    report::line(format!("spike version {}", env!("CARGO_PKG_VERSION")));
    report::line(format!("build {}", option_env!("SPIKE_BUILD_ID").unwrap_or("local")));
    if let Err(e) = &opened {
        report::line(format!("!! could not open the report in LocalState: {e}"));
    }

    report::section("Process start (main)");
    report::kv("report file", report::path().map(|p| p.display().to_string()).unwrap_or_default());
    report::kv("main thread", &main_thread);
    report::kv("std::env::args_os()", format!("{args:?}"));
    report::kv("GetCommandLineW", probes::command_line());

    // WinRT on this thread. CoreApplication::Run gives the view its own thread.
    if let Err(e) = unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
        report::kv("RoInitialize", e);
    }

    let source: IFrameworkViewSource = view::ViewSource.into();
    report::line(format!("  calling CoreApplication::Run (t={:.2}s)", report::elapsed()));
    match CoreApplication::Run(&source) {
        Ok(()) => report::line(format!("\nCoreApplication::Run returned (t={:.2}s)", report::elapsed())),
        Err(e) => report::line(format!("\n!! CoreApplication::Run failed: {e}")),
    }
}
