//! Unofficial Xbox port: a frame in the splash screen's colour as soon as the first renderer's
//! surface is configured, before its pipelines are built.
//!
//! The Xbox gives a Game the six cores set aside for it (CPU sets 258 to 263, flagged "allocated
//! to this process") only once its window shows. Build 17 logged the change from 0xa to 0xe 1.5
//! to 2.6 s after the loading screen's first frame, which came at 6.4 s. Until then the game
//! shares two cores with the system. A CoreWindow shows once it is activated and has presented a
//! frame, and the activation completes only when its dispatcher runs. The loading screen's first
//! frame waited for its renderer's pipelines (3 to 6 s on two cores), and the event loop for the
//! whole build. So the first renderer presents a plain frame before its pipelines, then lets the
//! window handle its messages (`winit::platform::windows::pump_window`) until it shows, for up to
//! half a second.
//!
//! Once it shows, the window goes on handling its messages while the game is busy on its thread
//! ([`answer_window`]): after each pipeline, at most every 100 ms, and while the world renderer
//! waits for the terrain's. Build 19's renderers kept the window's thread for up to 4.4 s at a
//! time, and its first start ended soon after, with no crash report (console test 11).
//!
//! `HORIZON_EARLY_FRAME=0` (in LocalState's `environment.txt`) turns both off. Elsewhere nothing
//! changes.
#[cfg(target_vendor = "uwp")]
use std::{
    cell::Cell,
    sync::OnceLock,
    thread::{self, ThreadId},
    time::Duration,
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

/// The splash screen's background in `xbox/AppxManifest.game.xml`, `#1a0b2e`.
const SPLASH: [u8; 3] = [0x1a, 0x0b, 0x2e];

/// Whether this call is the process's one early frame: on UWP, the first call, unless
/// `HORIZON_EARLY_FRAME` is `0`, `off` or `false`. A renderer on a new device after a lost one
/// shows the frame it had instead.
fn wanted() -> bool {
    static DONE: AtomicBool = AtomicBool::new(false);
    cfg!(target_vendor = "uwp")
        && !std::env::var("HORIZON_EARLY_FRAME").is_ok_and(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "0" | "off" | "false"
            )
        })
        && !DONE.swap(true, Ordering::Relaxed)
}

/// `SPLASH` as the clear colour of a surface in `format`: an sRGB or float format takes linear
/// values, an 8-bit or 10-bit UNORM one the stored ones.
fn clear_colour(format: wgpu::TextureFormat) -> wgpu::Color {
    let linear = format.is_srgb()
        || matches!(
            format,
            wgpu::TextureFormat::Rgba16Float | wgpu::TextureFormat::Rgba32Float
        );
    let channel = |byte: u8| {
        let stored = f64::from(byte) / 255.0;
        if !linear {
            stored
        } else if stored <= 0.04045 {
            stored / 12.92
        } else {
            ((stored + 0.055) / 1.055).powf(2.4)
        }
    };
    wgpu::Color {
        r: channel(SPLASH[0]),
        g: channel(SPLASH[1]),
        b: channel(SPLASH[2]),
        a: 1.0,
    }
}

/// Presents one frame in the splash screen's colour on `surface`, configured as `config`, then
/// lets the window handle its messages. Once per process, on UWP only.
pub(super) fn present(
    surface: &wgpu::Surface<'_>,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    config: &wgpu::SurfaceConfiguration,
) {
    if !wanted() {
        return;
    }
    let started = Instant::now();
    let frame = match surface.get_current_texture() {
        wgpu::CurrentSurfaceTexture::Success(frame)
        | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
        other => {
            log::info!("Horizon renderer: no early frame: the surface gave none ({other:?})");
            return;
        }
    };
    let view = frame.texture.create_view(&Default::default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Early frame"),
    });
    drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("Early frame clear"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(clear_colour(config.format)),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    }));
    queue.submit([encoder.finish()]);
    queue.present(frame);
    log::info!(
        "Horizon renderer: early frame in the splash screen's colour presented in {} ms, before the pipelines",
        started.elapsed().as_millis()
    );
    log::logger().flush();
    #[cfg(target_vendor = "uwp")]
    {
        show_window();
        keep_answering();
    }
}

/// The longest the window's messages are handled for, waiting for it to show; the game's other
/// threads go on meanwhile.
#[cfg(target_vendor = "uwp")]
const SHOW_WAIT: std::time::Duration = std::time::Duration::from_millis(500);

/// Lets the window handle its messages until it shows, for up to `SHOW_WAIT`, and logs how it
/// went.
#[cfg(target_vendor = "uwp")]
fn show_window() {
    let started = Instant::now();
    let visible = loop {
        let visible = winit::platform::windows::pump_window();
        if visible != Some(false) || started.elapsed() >= SHOW_WAIT {
            break visible;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    log::info!(
        "Horizon renderer: the window handled its messages for {} ms after the early frame; visible: {}",
        started.elapsed().as_millis(),
        match visible {
            Some(true) => "yes",
            Some(false) => "not yet",
            None => "unknown (no CoreWindow on this thread)",
        }
    );
}

/// How often the window handles its messages while the game is busy on its thread.
#[cfg(target_vendor = "uwp")]
const ANSWER_EVERY: Duration = Duration::from_millis(100);

/// The window's thread, once the early frame has shown the window.
#[cfg(target_vendor = "uwp")]
static WINDOW_THREAD: OnceLock<ThreadId> = OnceLock::new();

/// From now on, lets the window handle its messages after each pipeline made on this thread.
#[cfg(target_vendor = "uwp")]
fn keep_answering() {
    if WINDOW_THREAD.set(thread::current().id()).is_ok() {
        wgpu::hal::dx12::after_pipeline::set(answer_window);
        log::info!(
            "Horizon renderer: the window handles its messages every {} ms while its thread builds pipelines",
            ANSWER_EVERY.as_millis()
        );
    }
}

/// Lets the window handle its messages, if this is the window's thread, the early frame showed the
/// window and `ANSWER_EVERY` has passed since this last did; otherwise does nothing. Cheap enough
/// to call after each pipeline.
pub(super) fn answer_window() {
    #[cfg(target_vendor = "uwp")]
    {
        thread_local! {
            static LAST: Cell<Option<Instant>> = const { Cell::new(None) };
        }
        if WINDOW_THREAD.get() != Some(&thread::current().id()) {
            return;
        }
        let now = Instant::now();
        if LAST
            .get()
            .is_some_and(|last| now.duration_since(last) < ANSWER_EVERY)
        {
            return;
        }
        LAST.set(Some(now));
        let _ = winit::platform::windows::pump_window();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_srgb_surface_gets_the_splash_colour_in_linear_light() {
        // #1a0b2e: 26/255 is 0.0103 in linear light, 11/255 is 0.0033, 46/255 is 0.0273.
        let c = clear_colour(wgpu::TextureFormat::Bgra8UnormSrgb);
        assert!((c.r - 0.0103).abs() < 0.0005, "{c:?}");
        assert!((c.g - 0.0033).abs() < 0.0005, "{c:?}");
        assert!((c.b - 0.0273).abs() < 0.0005, "{c:?}");
        let raw = clear_colour(wgpu::TextureFormat::Bgra8Unorm);
        assert!((raw.r - 26.0 / 255.0).abs() < 1e-9, "{raw:?}");
    }
}
