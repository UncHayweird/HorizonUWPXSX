//! Unofficial Xbox port: where the time making pipelines goes, written to stderr (the console's
//! `output.txt`). On the Xbox the first frame waits 20–25 s for pipelines and every renderer
//! rebuild as long again, while a PC takes about 2.6 s. These lines tell apart writing HLSL,
//! compiling it (FXC or DXC), shaders read back from [`super::disk_cache`], and the driver
//! building the pipeline state. UWP builds only; elsewhere every call returns at once.

use core::{
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    time::Duration,
};

#[derive(Clone, Copy)]
pub(super) enum Step {
    /// naga writing HLSL.
    Hlsl,
    /// The shader compiler.
    Compile,
    /// A shader read back from the disk cache.
    Disk,
    /// `CreatePipelineState`: the driver turning bytecode into GPU code.
    Driver,
    /// `CreatePipelineState` given what the driver built in an earlier run
    /// ([`super::pso_cache`]).
    Kept,
}

const NAMES: [&str; 5] = ["HLSL", "compile", "from disk", "driver", "driver from kept"];
static NANOS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
static COUNT: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
static PIPELINES: AtomicU64 = AtomicU64::new(0);

/// A single step this long gets its own line.
const SLOW: Duration = Duration::from_millis(500);
/// A summary line after this many pipelines.
const EVERY: u64 = 10;

/// Count `took` for `step`; `what` names the shader or pipeline for a slow step's line.
pub(super) fn add(step: Step, took: Duration, what: &str) {
    if !cfg!(target_vendor = "uwp") {
        return;
    }
    let i = step as usize;
    NANOS[i].fetch_add(u64::try_from(took.as_nanos()).unwrap_or(u64::MAX), Relaxed);
    COUNT[i].fetch_add(1, Relaxed);
    if took >= SLOW {
        std::eprintln!("dx12: {} for {what} took {} ms", NAMES[i], took.as_millis());
    }
}

/// One pipeline made; every [`EVERY`] pipelines (and the first) print the totals so far.
pub(super) fn pipeline_made() {
    if !cfg!(target_vendor = "uwp") {
        return;
    }
    let made = PIPELINES.fetch_add(1, Relaxed) + 1;
    if made != 1 && made % EVERY != 0 {
        return;
    }
    let part = |i: usize| {
        let ms = NANOS[i].load(Relaxed) / 1_000_000;
        alloc::format!("{} {} in {ms} ms", NAMES[i], COUNT[i].load(Relaxed))
    };
    std::eprintln!(
        "dx12: {made} pipelines so far; {}, {}, {} {}, {}, {}",
        part(Step::Hlsl as usize),
        part(Step::Compile as usize),
        NAMES[Step::Disk as usize],
        COUNT[Step::Disk as usize].load(Relaxed),
        part(Step::Driver as usize),
        part(Step::Kept as usize),
    );
}
