//! What reached the event loop, written to stderr for the port's log (the UWP host sends stderr to
//! `LocalState\output.txt`): the first event of each kind, window changes, a summary every five
//! seconds while events come in, a note when the loop stops coming round (the app busy or stuck
//! inside one of its handlers), and one when the window goes two seconds without handling its
//! messages (the loop's waits and `pump_window` handle them).
//!
//! On a console there is no debugger to hand, so this is how a tester's log shows whether input
//! reached the game at all.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

/// How often a summary may be written, and how many at most (an hour of play at one every five
/// seconds would be 720 lines).
const SUMMARY_EVERY: Duration = Duration::from_secs(5);
const MAX_SUMMARIES: u32 = 120;
/// How long the loop may go without coming round, outside a wait, before it's reported.
const STALL: Duration = Duration::from_secs(5);
/// How long the window may go without handling its messages, outside a wait, before it's
/// reported.
const UNANSWERED: Duration = Duration::from_secs(2);

/// When the CoreWindow last handled its messages, in ms since `EPOCH`.
static HANDLED_MS: AtomicU64 = AtomicU64::new(0);
static EPOCH: OnceLock<Instant> = OnceLock::new();

fn epoch_ms() -> u64 {
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Notes that the CoreWindow has just handled its messages: after the loop's `ProcessEvents` and
/// `pump_window`'s.
pub(crate) fn handled() {
    HANDLED_MS.store(epoch_ms(), Ordering::Relaxed);
}

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Key = 0,
    Text,
    Pointer,
    Wheel,
    MouseMotion,
    /// Controller and remote buttons, which the CoreWindow also reports as keys.
    ControllerKey,
    Frame,
}

const KINDS: usize = 7;
const NAMES: [&str; KINDS] = [
    "keys",
    "text",
    "pointer",
    "wheel",
    "mouse motion",
    "controller buttons as keys",
    "frames drawn",
];

pub(crate) struct Diagnostics {
    start: Instant,
    counts: [AtomicU32; KINDS],
    /// One bit per kind whose first event has been written.
    seen: AtomicU32,
    summaries: AtomicU32,
    last_summary_ms: AtomicU64,
    /// When the loop last came round, in ms since `start`.
    heartbeat_ms: AtomicU64,
    /// The loop is waiting for events on purpose, not stuck.
    waiting: AtomicBool,
    stopped: AtomicBool,
}

pub(crate) fn line(text: std::fmt::Arguments<'_>) {
    eprintln!("winit (UWP): {text}");
}

impl Diagnostics {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            start: Instant::now(),
            counts: Default::default(),
            seen: AtomicU32::new(0),
            summaries: AtomicU32::new(0),
            last_summary_ms: AtomicU64::new(0),
            heartbeat_ms: AtomicU64::new(0),
            waiting: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
        })
    }

    fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    /// Counts one event of `kind`, and writes `detail` if it's the first.
    pub(crate) fn event(&self, kind: Kind, detail: impl FnOnce() -> String) {
        self.counts[kind as usize].fetch_add(1, Ordering::Relaxed);
        let bit = 1 << kind as u32;
        if self.seen.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
            let seconds = self.start.elapsed().as_secs_f32();
            line(format_args!("first of the {} at {seconds:.1} s: {}", NAMES[kind as usize], detail()));
        }
    }

    /// The loop came round. Writes a summary if one is due and anything came in.
    pub(crate) fn beat(&self, focused: bool, visible: bool) {
        let now = self.now_ms();
        self.heartbeat_ms.store(now, Ordering::Relaxed);
        let last = self.last_summary_ms.load(Ordering::Relaxed);
        if now.saturating_sub(last) < SUMMARY_EVERY.as_millis() as u64 {
            return;
        }
        self.last_summary_ms.store(now, Ordering::Relaxed);
        let counts: Vec<u32> = self.counts.iter().map(|c| c.swap(0, Ordering::Relaxed)).collect();
        let input: u32 = counts[..Kind::Frame as usize].iter().sum();
        if input == 0 {
            return;
        }
        if self.summaries.fetch_add(1, Ordering::Relaxed) >= MAX_SUMMARIES {
            return;
        }
        let parts: Vec<String> = counts
            .iter()
            .zip(NAMES)
            .filter(|(count, _)| **count > 0)
            .map(|(count, name)| format!("{count} {name}"))
            .collect();
        line(format_args!(
            "last {:.0} s: {}; window focused {focused}, visible {visible}",
            (now - last) as f32 / 1000.0,
            parts.join(", ")
        ));
    }

    pub(crate) fn set_waiting(&self, waiting: bool) {
        if !waiting {
            self.heartbeat_ms.store(self.now_ms(), Ordering::Relaxed);
        }
        self.waiting.store(waiting, Ordering::Relaxed);
    }

    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }

    /// Starts a thread that reports when the loop stops coming round, and when it comes back, and
    /// the same for the window's messages.
    pub(crate) fn watch(self: &Arc<Self>) {
        let this = self.clone();
        handled();
        let _ = thread::Builder::new().name("winit-uwp-watch".into()).spawn(move || {
            let mut stalled_since: Option<u64> = None;
            let mut unanswered_since: Option<u64> = None;
            while !this.stopped.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_secs(1));
                let waiting = this.waiting.load(Ordering::Relaxed);
                let handled = HANDLED_MS.load(Ordering::Relaxed);
                let now = epoch_ms();
                let unanswered =
                    !waiting && now.saturating_sub(handled) >= UNANSWERED.as_millis() as u64;
                match (unanswered, unanswered_since) {
                    (true, None) => {
                        unanswered_since = Some(handled);
                        line(format_args!(
                            "the window hasn't handled its messages for {:.0} s",
                            now.saturating_sub(handled) as f32 / 1000.0
                        ));
                    },
                    (false, Some(since)) => {
                        unanswered_since = None;
                        // A wait handles the messages as they come.
                        let again = if waiting { now } else { handled };
                        line(format_args!(
                            "the window handled its messages again after {:.1} s",
                            again.saturating_sub(since) as f32 / 1000.0
                        ));
                    },
                    _ => {},
                }
                let beat = this.heartbeat_ms.load(Ordering::Relaxed);
                let now = this.now_ms();
                let stuck = !this.waiting.load(Ordering::Relaxed)
                    && now.saturating_sub(beat) >= STALL.as_millis() as u64;
                match (stuck, stalled_since) {
                    (true, None) => {
                        stalled_since = Some(beat);
                        line(format_args!(
                            "the event loop hasn't come round for {:.0} s: the game is busy or \
                             stuck inside one of its handlers (drawing, most likely)",
                            (now - beat) as f32 / 1000.0
                        ));
                    },
                    (false, Some(since)) => {
                        stalled_since = None;
                        line(format_args!(
                            "the event loop is running again after {:.1} s",
                            (this.heartbeat_ms.load(Ordering::Relaxed).max(since) - since) as f32
                                / 1000.0
                        ));
                    },
                    _ => {},
                }
            }
        });
    }
}
