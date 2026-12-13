//! Unofficial Xbox port: the loading screen's renderer without the terrain's pipelines.
//!
//! The Xbox Series X's driver spends about 2 s of `CreatePipelineState` on each terrain vertex
//! shader (`vs_terrain*`, `vs_section*`), one shader at a time, and keeps what it compiled for
//! the rest of the process: a later pipeline with the same vertex shader takes milliseconds
//! (builds 10 and 15's timing). The loading screen draws no terrain, yet its renderer built
//! all of them before its first frame, about 19 of the 23 s before it showed; the renderers
//! after it got theirs from the driver's cache.
//!
//! On UWP a loading renderer gives each terrain pipeline a stand-in ([`stand_in`]: a shader
//! that draws nothing, never drawn with), and a [`WarmUp`] builds one pipeline for each
//! vertex shader on threads of its own while the loading screen and the title run. The world
//! renderer, built at the handoff, waits for it (`Renderer::terrain_warmed` lets the loading
//! screen wait without blocking), and its own terrain pipelines then come from the driver's
//! cache. Elsewhere nothing changes.
use std::{
    collections::HashSet,
    sync::{Arc, Condvar, Mutex, PoisonError},
    time::{Duration, Instant},
};

/// Whether loading renderers leave their terrain pipelines to a [`WarmUp`]: on UWP, unless
/// `HORIZON_TERRAIN_LATER` is `0`, `off` or `false` (the Xbox host sets variables from
/// LocalState's `environment.txt`). A value read once.
pub(crate) fn later() -> bool {
    static LATER: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *LATER.get_or_init(|| {
        cfg!(target_vendor = "uwp")
            && !std::env::var("HORIZON_TERRAIN_LATER").is_ok_and(|v| {
                matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "0" | "off" | "false"
                )
            })
    })
}

/// How many vertex shaders the driver is asked for at once. Build 15 asked for 5 and 7 at once,
/// and the driver got through them about 1.4 times as fast as one after another.
const AT_ONCE: usize = 4;

/// A terrain vertex shader: one whose pipelines took the Xbox's driver seconds.
pub(crate) fn is_terrain_vertex(entry: &str) -> bool {
    entry.starts_with("vs_terrain") || entry.starts_with("vs_section")
}

/// The two-line shader of [`stand_in`]: its one vertex lies outside the clip volume.
const STAND_IN: &str = "
@vertex fn vs() -> @builtin(position) vec4<f32> { return vec4(2.0, 2.0, 2.0, 1.0); }
@fragment fn fs() -> @location(0) vec4<f32> { return vec4(0.0); }
";

/// A pipeline in place of `desc` for a renderer that draws no terrain: the same targets,
/// depth, samples and primitive state, so it fits any pass `desc` would, from a shader that
/// reads nothing and draws nothing. Kept, so every loading renderer shares it.
pub(crate) fn stand_in(
    kept: &super::reuse::On<'_>,
    desc: &wgpu::RenderPipelineDescriptor<'_>,
) -> wgpu::RenderPipeline {
    let module = kept.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Horizon terrain stand-in"),
        source: wgpu::ShaderSource::Wgsl(STAND_IN.into()),
    });
    let layout = kept.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Horizon terrain stand-in layout"),
        ..Default::default()
    });
    let targets: Vec<Option<wgpu::ColorTargetState>> = desc
        .fragment
        .as_ref()
        .map_or_else(Vec::new, |f| f.targets.to_vec());
    kept.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Horizon terrain stand-in"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: desc.primitive,
        depth_stencil: desc.depth_stencil.clone(),
        multisample: desc.multisample,
        fragment: desc.fragment.as_ref().map(|_| wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &targets,
        }),
        multiview_mask: desc.multiview_mask,
        cache: None,
    })
}

/// A stage's shader, entry point and constants, owned.
struct Stage {
    module: wgpu::ShaderModule,
    entry: Option<String>,
    constants: Vec<(String, f64)>,
    zero_workgroup_memory: bool,
}

impl Stage {
    fn new(
        module: &wgpu::ShaderModule,
        entry: Option<&str>,
        options: &wgpu::PipelineCompilationOptions<'_>,
    ) -> Self {
        Self {
            module: module.clone(),
            entry: entry.map(str::to_owned),
            constants: options
                .constants
                .iter()
                .map(|(name, value)| ((*name).to_owned(), *value))
                .collect(),
            zero_workgroup_memory: options.zero_initialize_workgroup_memory,
        }
    }

    fn constants(&self) -> Vec<(&str, f64)> {
        self.constants
            .iter()
            .map(|(name, value)| (name.as_str(), *value))
            .collect()
    }
}

/// A vertex buffer's layout, owned.
type Buffer = (
    wgpu::BufferAddress,
    wgpu::VertexStepMode,
    Vec<wgpu::VertexAttribute>,
);

/// A render pipeline's descriptor with everything it names owned, to build on another thread
/// exactly as the renderer would have.
pub(crate) struct Order {
    label: Option<String>,
    layout: Option<wgpu::PipelineLayout>,
    vertex: Stage,
    buffers: Vec<Option<Buffer>>,
    primitive: wgpu::PrimitiveState,
    depth_stencil: Option<wgpu::DepthStencilState>,
    multisample: wgpu::MultisampleState,
    fragment: Option<(Stage, Vec<Option<wgpu::ColorTargetState>>)>,
    multiview_mask: Option<std::num::NonZeroU32>,
}

impl Order {
    pub(crate) fn new(desc: &wgpu::RenderPipelineDescriptor<'_>) -> Self {
        Self {
            label: desc.label.map(str::to_owned),
            layout: desc.layout.cloned(),
            vertex: Stage::new(
                desc.vertex.module,
                desc.vertex.entry_point,
                &desc.vertex.compilation_options,
            ),
            buffers: desc
                .vertex
                .buffers
                .iter()
                .map(|b| {
                    b.as_ref()
                        .map(|b| (b.array_stride, b.step_mode, b.attributes.to_vec()))
                })
                .collect(),
            primitive: desc.primitive,
            depth_stencil: desc.depth_stencil.clone(),
            multisample: desc.multisample,
            fragment: desc.fragment.as_ref().map(|f| {
                (
                    Stage::new(f.module, f.entry_point, &f.compilation_options),
                    f.targets.to_vec(),
                )
            }),
            multiview_mask: desc.multiview_mask,
        }
    }

    /// What the driver compiles the vertex shader from: the module (named by its id), the
    /// entry point, its constants and the layout's bindings. Pipelines that differ only past
    /// it got the first one's vertex shader from the driver's cache.
    fn vertex_key(&self) -> String {
        format!(
            "{:?} {:?} {:?} {} {:?}",
            self.vertex.module,
            self.vertex.entry,
            self.vertex.constants,
            self.vertex.zero_workgroup_memory,
            self.layout,
        )
    }

    fn build(&self, device: &wgpu::Device) -> wgpu::RenderPipeline {
        let vertex_constants = self.vertex.constants();
        let buffers: Vec<Option<wgpu::VertexBufferLayout<'_>>> = self
            .buffers
            .iter()
            .map(|b| {
                b.as_ref()
                    .map(|(stride, step, attributes)| wgpu::VertexBufferLayout {
                        array_stride: *stride,
                        step_mode: *step,
                        attributes,
                    })
            })
            .collect();
        let fragment_constants = self
            .fragment
            .as_ref()
            .map(|(stage, _)| stage.constants())
            .unwrap_or_default();
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: self.label.as_deref(),
            layout: self.layout.as_ref(),
            vertex: wgpu::VertexState {
                module: &self.vertex.module,
                entry_point: self.vertex.entry.as_deref(),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &vertex_constants,
                    zero_initialize_workgroup_memory: self.vertex.zero_workgroup_memory,
                },
                buffers: &buffers,
            },
            primitive: self.primitive,
            depth_stencil: self.depth_stencil.clone(),
            multisample: self.multisample,
            fragment: self
                .fragment
                .as_ref()
                .map(|(stage, targets)| wgpu::FragmentState {
                    module: &stage.module,
                    entry_point: stage.entry.as_deref(),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &fragment_constants,
                        zero_initialize_workgroup_memory: stage.zero_workgroup_memory,
                    },
                    targets,
                }),
            multiview_mask: self.multiview_mask,
            cache: None,
        })
    }
}

/// The terrain pipelines a loading renderer left out, being built in the background: one for
/// each vertex shader, [`AT_ONCE`] at a time. It holds what it built until a world renderer
/// on the device has its own ([`WarmUp::release`]), in case the driver keeps a compiled shader
/// only while a pipeline uses it.
#[derive(Default)]
pub(crate) struct WarmUp {
    /// How long it took, once it has finished.
    took: Mutex<Option<Duration>>,
    finished: Condvar,
    built: Mutex<Vec<wgpu::RenderPipeline>>,
}

impl WarmUp {
    /// Starts building `orders`, one per vertex shader, on threads of their own; `None` when
    /// there is nothing to build or no thread to build it on.
    pub(crate) fn start(device: &wgpu::Device, orders: Vec<Order>) -> Option<Arc<Self>> {
        let mut seen = HashSet::new();
        let orders: Vec<Order> = orders
            .into_iter()
            .filter(|order| seen.insert(order.vertex_key()))
            .collect();
        if orders.is_empty() {
            return None;
        }
        let warm = Arc::new(Self::default());
        let shaders = orders.len();
        let (device, mine) = (device.clone(), warm.clone());
        let spawned = std::thread::Builder::new()
            .name("terrain pipelines".into())
            .spawn(move || {
                let started = Instant::now();
                // Marks it finished even if a build panics, so the handoff never waits forever.
                let _finish = Finish(&mine, started);
                let next = Mutex::new(orders.into_iter());
                std::thread::scope(|scope| {
                    for _ in 0..AT_ONCE.min(shaders) {
                        // Room for wgpu's validation and naga's HLSL writer, as the render
                        // thread's big stack gives them (`par::start`).
                        let worker = std::thread::Builder::new()
                            .name("terrain pipeline".into())
                            .stack_size(32 << 20)
                            .spawn_scoped(scope, || {
                                loop {
                                    let order = next.lock().unwrap_or_else(PoisonError::into_inner).next();
                                    let Some(order) = order else { break };
                                    let pipeline = order.build(&device);
                                    mine.built
                                        .lock()
                                        .unwrap_or_else(PoisonError::into_inner)
                                        .push(pipeline);
                                }
                            });
                        if let Err(e) = worker {
                            log::warn!("Horizon renderer: no thread for a terrain pipeline: {e}");
                            break;
                        }
                    }
                });
                log::info!(
                    "Horizon renderer: terrain pipelines built in the background: {shaders} vertex shaders in {} ms",
                    started.elapsed().as_millis()
                );
            });
        match spawned {
            Ok(_) => {
                log::info!(
                    "Horizon renderer: the loading screen leaves its terrain pipelines out; {shaders} vertex shaders are built in the background"
                );
                Some(warm)
            }
            Err(e) => {
                log::warn!("Horizon renderer: no thread for the terrain pipelines: {e}");
                None
            }
        }
    }

    /// Whether it has finished.
    pub(crate) fn is_done(&self) -> bool {
        self.took
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// Waits until it has finished; how long this call waited. On the window's thread the window
    /// handles its messages meanwhile, every 100 ms (`early_frame::answer_window`).
    pub(crate) fn wait(&self) -> Duration {
        let asked = Instant::now();
        loop {
            let took = self.took.lock().unwrap_or_else(PoisonError::into_inner);
            let (took, _) = self
                .finished
                .wait_timeout_while(took, Duration::from_millis(100), |took| took.is_none())
                .unwrap_or_else(PoisonError::into_inner);
            if took.is_some() {
                return asked.elapsed();
            }
            drop(took);
            super::early_frame::answer_window();
        }
    }

    /// Lets go of what it built, once a world renderer has its own.
    pub(crate) fn release(&self) {
        self.built
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

/// Marks a [`WarmUp`] finished when dropped.
struct Finish<'a>(&'a WarmUp, Instant);

impl Drop for Finish<'_> {
    fn drop(&mut self) {
        *self.0.took.lock().unwrap_or_else(PoisonError::into_inner) = Some(self.1.elapsed());
        self.0.finished.notify_all();
    }
}
