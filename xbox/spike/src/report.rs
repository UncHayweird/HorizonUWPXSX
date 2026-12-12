//! The report file, `LocalState\spike-report.txt`.
//!
//! Every line goes straight to the file (no buffering), so if a probe crashes the process the
//! report still holds everything up to the section that crashed. The section header is written
//! before its probe runs, so the last header in a cut-off report names the culprit.

use std::fmt::Write as _;
use std::fs::File;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

struct Report {
    file: Mutex<Option<File>>,
    path: PathBuf,
    start: Instant,
}

static REPORT: OnceLock<Report> = OnceLock::new();

pub const FILE_NAME: &str = "spike-report.txt";

/// Opens `<dir>\spike-report.txt`, keeping the previous run's report as `spike-report.prev.txt`.
pub fn open(dir: &Path) -> std::io::Result<PathBuf> {
    let path = dir.join(FILE_NAME);
    if path.exists() {
        let _ = std::fs::rename(&path, dir.join("spike-report.prev.txt"));
    }
    let file = File::create(&path)?;
    let _ = REPORT.set(Report { file: Mutex::new(Some(file)), path: path.clone(), start: Instant::now() });
    Ok(path)
}

pub fn path() -> Option<PathBuf> {
    REPORT.get().map(|r| r.path.clone())
}

/// Seconds since the report was opened, for timestamps.
pub fn elapsed() -> f64 {
    REPORT.get().map(|r| r.start.elapsed().as_secs_f64()).unwrap_or(0.0)
}

fn write_raw(text: &str) {
    if let Some(report) = REPORT.get() {
        let mut guard = report.file.lock().unwrap_or_else(|poison| poison.into_inner());
        if let Some(file) = guard.as_mut() {
            let _ = file.write_all(text.as_bytes());
        }
    }
}

/// Writes one line.
pub fn line(text: impl AsRef<str>) {
    let mut out = String::new();
    for l in text.as_ref().lines() {
        let _ = writeln!(out, "{l}");
    }
    if out.is_empty() {
        out.push('\n');
    }
    write_raw(&out);
}

/// Writes `key: value`, aligned.
pub fn kv(key: &str, value: impl std::fmt::Display) {
    line(format!("  {key:<34} {value}"));
}

/// Starts a section. Written before the section's probe runs.
pub fn section(title: &str) {
    write_raw(&format!("\n## {title}  (t={:.2}s)\n", elapsed()));
}

/// Runs one probe inside its own section. Errors and panics are written and do not stop later
/// probes. (A hard crash such as an access violation still ends the process; the section header
/// is already on disk then.)
pub fn probe(title: &str, f: impl FnOnce() -> crate::Res) {
    section(title);
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(Ok(())) => {}
        Ok(Err(err)) => line(format!("  ERROR: {err}")),
        Err(payload) => line(format!("  PANIC: {}", panic_message(&*payload))),
    }
}

pub fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "(non-string panic payload)".to_owned()
    }
}

/// Records panics, with location and backtrace, before the default handling runs.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        line(format!(
            "\n!! panic on thread {:?} at {}: {}\n{}",
            thread.name().unwrap_or("<unnamed>"),
            info.location().map(|l| l.to_string()).unwrap_or_default(),
            panic_message(info.payload()),
            std::backtrace::Backtrace::force_capture(),
        ));
        previous(info);
    }));
}

/// Sends `log` records (wgpu and wgpu-hal use it) to the report: warnings and errors from
/// everything, and info from wgpu-hal, which logs swap-chain and adapter failures there.
struct ReportLogger;

impl log::Log for ReportLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::Level::Warn
            || (metadata.level() <= log::Level::Info && metadata.target().starts_with("wgpu_hal"))
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            line(format!("  [t={:.2}s] log {} {}: {}", elapsed(), record.level(), record.target(), record.args()));
        }
    }

    fn flush(&self) {}
}

pub fn install_logger() {
    static LOGGER: ReportLogger = ReportLogger;
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}
