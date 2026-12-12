//! IFrameworkView::Run: activate the window, run the probes, then draw with wgpu on DirectX 12
//! through the CoreWindow surface until the window closes.
//!
//! The picture: a background whose colour cycles, and a spinning triangle. The left stick moves
//! the triangle, A turns it white. A changing picture means wgpu presents on the console.

use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use raw_window_handle::{RawDisplayHandle, RawWindowHandle, WinRtWindowHandle, WindowsDisplayHandle};
use windows::Gaming::Input::{Gamepad, GamepadButtons};
use windows::Graphics::Display::DisplayInformation;
use windows::System::MemoryManager;
use windows::UI::Core::{CoreProcessEventsOption, CoreWindow};
use windows::core::Interface;

use crate::probes::{ThreadInfo, timed};
use crate::report;
use crate::view::WindowState;

const SHADER: &str = r#"
struct Params { time: f32, aspect: f32, offset: vec2<f32>, white: f32, _pad0: f32, _pad1: f32, _pad2: f32 };
@group(0) @binding(0) var<uniform> p: Params;

struct VsOut { @builtin(position) pos: vec4<f32>, @location(0) color: vec3<f32> };

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VsOut {
    let a = p.time * 1.5 + f32(i) * 2.0943951;
    var xy = vec2<f32>(cos(a), sin(a)) * 0.45;
    xy.x = xy.x * p.aspect;
    var c = vec3<f32>(1.0, 0.2, 0.2);
    if (i == 1u) { c = vec3<f32>(0.2, 1.0, 0.2); }
    if (i == 2u) { c = vec3<f32>(0.2, 0.4, 1.0); }
    var out: VsOut;
    out.pos = vec4<f32>(xy + p.offset, 0.0, 1.0);
    out.color = mix(c, vec3<f32>(1.0, 1.0, 1.0), p.white);
    return out;
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
"#;

pub fn run(window: &CoreWindow, state: Arc<WindowState>) -> windows::core::Result<()> {
    report::section("IFrameworkView::Run");
    report::kv("thread", ThreadInfo::current());
    window.Activate()?;
    let dispatcher = window.Dispatcher()?;
    let pump = || {
        let _ = dispatcher.ProcessEvents(CoreProcessEventsOption::ProcessAllIfPresent);
    };
    pump();

    crate::probes::run_all(window, &pump);

    let mut gfx = None;
    report::probe("wgpu on DirectX 12 through the CoreWindow surface", || {
        gfx = Some(Gfx::new(window)?);
        Ok(())
    });
    pump();

    report::section("Frame loop");
    report::line(match gfx {
        Some(_) => "  drawing. Stats follow at 10 s, 60 s and then every 5 minutes.",
        None => "  wgpu did not start, so nothing is drawn. The report is complete.",
    });

    let start = Instant::now();
    let mut stats = FrameStats::default();
    let mut next_checkpoint = Duration::from_secs(10);
    let mut pad = PadWatch::default();
    let mut last_frame = Instant::now();
    loop {
        if dispatcher.ProcessEvents(CoreProcessEventsOption::ProcessAllIfPresent).is_err() {
            break;
        }
        if state.closed.load(Ordering::Acquire) {
            break;
        }
        if !state.visible.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(50));
            last_frame = Instant::now();
            continue;
        }
        let input = pad.read();
        match gfx.as_mut() {
            Some(gfx) => {
                if state.resized.swap(false, Ordering::AcqRel) {
                    gfx.resize(window);
                }
                gfx.frame(start.elapsed().as_secs_f32(), &input, &mut stats);
            }
            None => std::thread::sleep(Duration::from_millis(16)),
        }
        let now = Instant::now();
        stats.record(now - last_frame);
        last_frame = now;

        if start.elapsed() >= next_checkpoint {
            stats.report(start.elapsed());
            stats = FrameStats { surface_errors: stats.surface_errors, ..Default::default() };
            next_checkpoint = if next_checkpoint < Duration::from_secs(60) {
                Duration::from_secs(60)
            } else {
                next_checkpoint + Duration::from_secs(300)
            };
            if next_checkpoint == Duration::from_secs(60) {
                report::line("  === the report is complete; the app keeps drawing until closed ===");
            }
        }
    }
    report::line(format!("  [t={:.2}s] frame loop ended", report::elapsed()));
    Ok(())
}

/// The window's size in physical pixels. On Xbox a DirectX CoreWindow is not scaled.
fn physical_size(window: &CoreWindow) -> (u32, u32) {
    let bounds = window.Bounds().unwrap_or_default();
    let scale = DisplayInformation::GetForCurrentView()
        .and_then(|d| d.RawPixelsPerViewPixel())
        .unwrap_or(1.0);
    let w = (bounds.Width as f64 * scale).round().max(1.0) as u32;
    let h = (bounds.Height as f64 * scale).round().max(1.0) as u32;
    (w, h)
}

struct Gfx {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    params: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    // Keeps the instance alive as long as the surface.
    _instance: wgpu::Instance,
}

impl Gfx {
    fn new(window: &CoreWindow) -> crate::Res<Self> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::DX12;
        desc.flags = wgpu::InstanceFlags::empty();
        // FXC (d3dcompiler_47.dll, part of the OS); DXC is not bundled.
        desc.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc;
        let (instance, took) = timed(|| wgpu::Instance::new(desc));
        report::kv("wgpu::Instance::new", format!("{took:?}"));

        let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::DX12));
        report::kv("wgpu DX12 adapters", adapters.len());
        for adapter in &adapters {
            let info = adapter.get_info();
            report::line(format!("    {} ({:?}, {:?}, driver {:?})", info.name, info.backend, info.device_type, info.driver));
        }
        if adapters.is_empty() {
            return Err("wgpu found no DX12 adapter (see the Direct3D 12 section: Game type? binding tier?)".into());
        }
        drop(adapters);

        let core_window = NonNull::new(window.as_raw()).ok_or("CoreWindow pointer is null")?;
        let surface = unsafe {
            instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: Some(RawDisplayHandle::Windows(WindowsDisplayHandle::new())),
                raw_window_handle: RawWindowHandle::WinRt(WinRtWindowHandle::new(core_window)),
            })
        }
        .map_err(|e| format!("create_surface (CoreWindow): {e}"))?;
        report::kv("create_surface (CoreWindow)", "ok");

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: Some(&surface),
            apply_limit_buckets: false,
        }))
        .map_err(|e| format!("request_adapter: {e}"))?;
        let info = adapter.get_info();
        // The same line Horizon logs (crates/horizon-client-render/src/gfx/device.rs).
        report::kv("renderer", format!("{} ({:?}, {:?})", info.name, info.backend, info.device_type));
        report::line(format!("  adapter info: {info:#?}"));
        report::line(format!("  features: {:?}", adapter.features()));
        report::line(format!("  limits: {:#?}", adapter.limits()));
        report::line(format!("  downlevel: {:#?}", adapter.get_downlevel_capabilities()));

        let caps = surface.get_capabilities(&adapter);
        report::kv("surface formats", format!("{:?}", caps.formats));
        report::kv("surface present modes", format!("{:?}", caps.present_modes));
        report::kv("surface alpha modes", format!("{:?}", caps.alpha_modes));
        report::kv("surface usages", format!("{:?}", caps.usages));

        // Horizon asks for the adapter's own limits (gfx/surface_setup.rs).
        let (device, took) = timed(|| {
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("spike"),
                required_features: wgpu::Features::empty(),
                required_limits: adapter.limits(),
                ..Default::default()
            }))
        });
        let (device, queue) = device.map_err(|e| format!("request_device: {e}"))?;
        report::kv("request_device", format!("ok in {took:?}"));
        device.on_uncaptured_error(Arc::new(|e| report::line(format!("  !! wgpu error: {e}"))));

        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let ((pipeline, params, bind_group), took) = timed(|| {
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("spike"),
                source: wgpu::ShaderSource::Wgsl(SHADER.into()),
            });
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("spike"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("spike"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let format = pick_format(&caps.formats);
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("spike"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
            let params = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("spike params"),
                size: 32,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("spike"),
                layout: &layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: params.as_entire_binding() }],
            });
            (pipeline, params, bind_group)
        });
        match pollster::block_on(scope.pop()) {
            Some(e) => report::kv("shader + pipeline (FXC)", format!("ERROR after {took:?}: {e}")),
            None => report::kv("shader + pipeline (FXC)", format!("ok in {took:?}")),
        }

        let (width, height) = physical_size(window);
        let mut config = surface
            .get_default_config(&adapter, width, height)
            .ok_or("the surface is not supported by the adapter")?;
        config.format = pick_format(&caps.formats);
        config.present_mode = wgpu::PresentMode::Fifo;
        config.alpha_mode = wgpu::CompositeAlphaMode::Opaque;
        config.desired_maximum_frame_latency = 2;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        surface.configure(&device, &config);
        match pollster::block_on(scope.pop()) {
            Some(e) => return Err(format!("surface.configure {width}x{height}: {e}").into()),
            None => report::kv("surface.configure", format!("{width} x {height} {:?} {:?}", config.format, config.present_mode)),
        }
        report::kv("AppMemoryUsage after setup", memory_usage());

        Ok(Self { surface, device, queue, config, pipeline, params, bind_group, _instance: instance })
    }

    fn resize(&mut self, window: &CoreWindow) {
        let (width, height) = physical_size(window);
        if (width, height) != (self.config.width, self.config.height) {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
            report::line(format!("  [t={:.2}s] surface reconfigured to {width} x {height}", report::elapsed()));
        }
    }

    fn frame(&mut self, time: f32, input: &PadInput, stats: &mut FrameStats) {
        let texture = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            other => {
                stats.surface_errors += 1;
                if stats.surface_errors <= 5 {
                    report::line(format!("  [t={:.2}s] get_current_texture: {other:?}", report::elapsed()));
                }
                if matches!(other, wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost) {
                    self.surface.configure(&self.device, &self.config);
                }
                return;
            }
        };
        let view = texture.texture.create_view(&wgpu::TextureViewDescriptor::default());

        let aspect = self.config.height as f32 / self.config.width.max(1) as f32;
        let params: [f32; 8] = [time, aspect, input.x * 0.5, input.y * 0.5, if input.a { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0];
        let bytes: Vec<u8> = params.iter().flat_map(|f| f.to_le_bytes()).collect();
        self.queue.write_buffer(&self.params, 0, &bytes);

        let (r, g, b) = hue(time * 0.1);
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("spike") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("spike"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: r * 0.6, g: g * 0.6, b: b * 0.6, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(texture);
        stats.frames += 1;
    }
}

fn pick_format(formats: &[wgpu::TextureFormat]) -> wgpu::TextureFormat {
    // Horizon draws to a non-sRGB Bgra8Unorm swap chain (gfx/surface_setup.rs).
    if formats.contains(&wgpu::TextureFormat::Bgra8Unorm) {
        wgpu::TextureFormat::Bgra8Unorm
    } else {
        formats.first().copied().unwrap_or(wgpu::TextureFormat::Bgra8Unorm)
    }
}

fn hue(t: f32) -> (f64, f64, f64) {
    let h = (t.fract() * 6.0) as f64;
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    match h as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    }
}

fn memory_usage() -> String {
    match (MemoryManager::AppMemoryUsage(), MemoryManager::AppMemoryUsageLimit()) {
        (Ok(used), Ok(limit)) => format!("{:.0} MiB of {:.0} MiB", used as f64 / 1048576.0, limit as f64 / 1048576.0),
        (Err(e), _) | (_, Err(e)) => format!("(error: {e})"),
    }
}

#[derive(Default)]
struct FrameStats {
    frames: u64,
    loops: u64,
    total: Duration,
    worst: Duration,
    surface_errors: u64,
}

impl FrameStats {
    fn record(&mut self, dt: Duration) {
        self.loops += 1;
        self.total += dt;
        self.worst = self.worst.max(dt);
    }

    fn report(&self, at: Duration) {
        let avg_ms = if self.loops > 0 { self.total.as_secs_f64() * 1000.0 / self.loops as f64 } else { 0.0 };
        report::line(format!(
            "  [t={:.0}s] {} frames presented, average {:.2} ms ({:.1} fps), worst {:.1} ms, surface errors {}, memory {}",
            at.as_secs_f64(),
            self.frames,
            avg_ms,
            if avg_ms > 0.0 { 1000.0 / avg_ms } else { 0.0 },
            self.worst.as_secs_f64() * 1000.0,
            self.surface_errors,
            memory_usage(),
        ));
    }
}

#[derive(Default)]
struct PadInput {
    x: f32,
    y: f32,
    a: bool,
}

/// Reads the first gamepad through Windows.Gaming.Input and notes the first input it sees.
#[derive(Default)]
struct PadWatch {
    seen_pad: bool,
    seen_a: bool,
    seen_stick: bool,
}

impl PadWatch {
    fn read(&mut self) -> PadInput {
        let Ok(pads) = Gamepad::Gamepads() else { return PadInput::default() };
        let Ok(pad) = pads.GetAt(0) else { return PadInput::default() };
        if !self.seen_pad {
            self.seen_pad = true;
            report::line(format!("  [t={:.2}s] gamepad found ({} connected)", report::elapsed(), pads.Size().unwrap_or(0)));
        }
        let Ok(reading) = pad.GetCurrentReading() else { return PadInput::default() };
        let a = reading.Buttons.contains(GamepadButtons::A);
        let (x, y) = (reading.LeftThumbstickX as f32, reading.LeftThumbstickY as f32);
        if a && !self.seen_a {
            self.seen_a = true;
            report::line(format!("  [t={:.2}s] gamepad A pressed: controller input works", report::elapsed()));
        }
        if (x.abs() > 0.5 || y.abs() > 0.5) && !self.seen_stick {
            self.seen_stick = true;
            report::line(format!("  [t={:.2}s] left stick moved: ({x:.2}, {y:.2})", report::elapsed()));
        }
        PadInput { x, y, a }
    }
}
