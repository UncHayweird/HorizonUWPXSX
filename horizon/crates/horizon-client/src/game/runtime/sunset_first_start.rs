//! Unofficial Xbox port: the console's launcher run started with no game files (no
//! `horizon-resources.json`). Instead of the "files missing" screen (`no_resources`), a window
//! signs the player in and makes the files (`horizon_client::sunset_first_start`), then the app
//! restarts to use them. Set up like `no_resources`: its own winit loop, the bundled fonts.
use super::*;
use horizon_client::sunset_first_start::FirstStart;
use winit::event::MouseButton;

struct Setup {
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    gui: UiResources,
    screen: FirstStart,
    /// The pointer in physical pixels.
    pointer: (f64, f64),
    api: horizon_client::graphics::GraphicsApi,
    settings: Settings,
    error: Option<Box<dyn std::error::Error>>,
    /// The last redraw asked for while the screen changes by itself.
    last_redraw: Instant,
    /// The controllers: A goes on, B stops or quits.
    #[cfg(all(target_vendor = "uwp", feature = "controllers"))]
    pads: Option<gilrs::Gilrs>,
}

/// Shows the screen until the player quits or the app restarts. `looked_in` is the empty
/// resources folder the host chose, `LocalState\resources`.
pub(super) fn show(looked_in: &std::path::Path, settings: &Settings) -> Result<()> {
    // LocalState, from the port's host; else the resources folder's parent, which it is.
    let state = std::env::var_os("SUNSET_LOCAL_STATE")
        .map(std::path::PathBuf::from)
        .or_else(|| looked_in.parent().map(std::path::Path::to_path_buf))
        .unwrap_or_else(|| looked_in.to_path_buf());
    let mut app = Setup {
        window: None,
        renderer: None,
        gui: UiResources {
            atlas: HudAtlas::build(&horizon_assets::resource_source::ResourceSource::directory(
                looked_in.to_path_buf(),
            ))?,
            panorama: Arc::new(horizon_client::gfx::panorama::Faces::colour([0; 4])),
            splashes: Arc::from(""),
        },
        screen: FirstStart::new(state),
        pointer: (0.0, 0.0),
        api: settings.horizon.effective_api(),
        settings: settings.clone(),
        error: None,
        last_redraw: Instant::now(),
        #[cfg(all(target_vendor = "uwp", feature = "controllers"))]
        pads: gilrs::Gilrs::new()
            .map_err(|e| log::warn!("Horizon: controllers are unavailable: {e}"))
            .ok(),
    };

    EventLoop::new()?.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}

impl Setup {
    fn size(&self) -> [u32; 2] {
        self.renderer
            .as_ref()
            .map_or([1280, 720], |r| [r.config.width, r.config.height])
    }

    /// `f` over a Ui of the window's size, the cursor where the pointer is.
    fn with_ui<R>(
        &self,
        batch: &mut HudBatch,
        f: impl FnOnce(&mut horizon_client::ui_theme::Ui) -> R,
    ) -> R {
        let cursor = (
            self.pointer.0 as f32 / batch.scale,
            self.pointer.1 as f32 / batch.scale,
        );
        let mut ui = horizon_client::ui_theme::Ui::new(&self.gui.atlas, batch, cursor);
        let result = f(&mut ui);
        ui.finish();
        result
    }

    fn draw(&mut self) {
        let mut batch = HudBatch::new(self.size(), self.settings.gui_scale_inputs());
        self.with_ui(&mut batch, |ui| self.screen.draw(ui));
        let Some(renderer) = &mut self.renderer else {
            return;
        };
        match renderer.render(&loading_frame(&batch)) {
            Ok(true) => return,
            Ok(false) => {}
            Err(e) => log::warn!("Horizon: frame failed: {e}"),
        }
        // The frame was not shown (the first one often isn't): the glyphs it
        // rasterized never reached the atlas, so draw them again next frame.
        horizon_client::ui_theme::reset_atlas();
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn click(&mut self) {
        let mut batch = HudBatch::new(self.size(), self.settings.gui_scale_inputs());
        let cursor = (
            self.pointer.0 as f32 / batch.scale,
            self.pointer.1 as f32 / batch.scale,
        );
        let ui = horizon_client::ui_theme::Ui::new(&self.gui.atlas, &mut batch, cursor);
        self.screen.click(&ui);
        ui.finish();
    }

    fn redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}

impl ApplicationHandler for Setup {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attributes =
            horizon_client::window::with_icon(Window::default_attributes().with_title("Sunset"))
                .with_inner_size(winit::dpi::LogicalSize::new(1040.0, 700.0));
        let made = event_loop
            .create_window(attributes)
            .map_err(Into::into)
            .and_then(|window| {
                let window = Arc::new(window);
                let renderer = loading_renderer(
                    window.clone(),
                    false,
                    Some(&self.gui.atlas),
                    Some(&self.gui.panorama),
                    None,
                    self.api,
                    false,
                    horizon_client::graphics::RayTracingMode::Auto,
                )?;
                Ok((window, renderer))
            });
        match made {
            Ok((window, renderer)) => {
                window.request_redraw();
                self.window = Some(window);
                self.renderer = Some(renderer);
            }
            Err(e) => {
                self.error = Some(e);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(window) = self.window.clone().filter(|w| w.id() == id) else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(r) = &mut self.renderer {
                    r.resize(size.width, size.height);
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::CursorMoved { position, .. } => {
                self.pointer = (position.x, position.y);
                window.request_redraw();
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                self.click();
                window.request_redraw();
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                match event.physical_key {
                    PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter) => {
                        self.screen.accept()
                    }
                    PhysicalKey::Code(KeyCode::Escape) => self.screen.back(),
                    _ => {}
                }
                window.request_redraw();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if horizon_threads::stop_requests() > 0 {
            event_loop.exit();
            return;
        }
        #[cfg(all(target_vendor = "uwp", feature = "controllers"))]
        self.read_pads();
        let before = self.screen.busy();
        self.screen.poll();
        if self.screen.quits() {
            event_loop.exit();
            return;
        }
        // The countdown and the progress change by themselves; a stage that ended changes the
        // screen too.
        let due = self.last_redraw.elapsed() >= Duration::from_millis(250);
        if ((before || self.screen.busy()) && due) || before != self.screen.busy() {
            self.last_redraw = Instant::now();
            self.redraw();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_millis(250),
        ));
    }
}

#[cfg(all(target_vendor = "uwp", feature = "controllers"))]
impl Setup {
    /// Reads the controllers' events: A goes on, B stops or quits.
    fn read_pads(&mut self) {
        let Some(pads) = &mut self.pads else {
            return;
        };
        let mut pressed = Vec::new();
        while let Some(gilrs::Event { id, event, .. }) = pads.next_event() {
            match event {
                gilrs::EventType::Connected => {
                    log::info!("Controller connected: {}", pads.gamepad(id).name());
                }
                gilrs::EventType::ButtonPressed(button, _) => pressed.push(button),
                _ => {}
            }
        }
        for button in pressed {
            match button {
                gilrs::Button::South => self.screen.accept(),
                gilrs::Button::East => self.screen.back(),
                _ => continue,
            }
            self.redraw();
        }
    }
}
