//! A game started without its prepared files (the game build run by hand, not
//! through a launcher): a window that says where to get them
//! (`horizon_client::no_resources`) and quits when it is closed. No loader, no
//! crash report: nothing went wrong in the game.
use super::*;
use horizon_client::no_resources::{Action, NoResources};
use winit::event::MouseButton;

struct Missing {
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    gui: UiResources,
    screen: NoResources,
    /// The pointer in physical pixels.
    pointer: (f64, f64),
    api: horizon_client::graphics::GraphicsApi,
    settings: Settings,
    error: Option<Box<dyn std::error::Error>>,
    /// Unofficial Xbox port: the controllers, as most console players have nothing else. A or B
    /// quits, and the log says which controllers the game sees.
    #[cfg(all(target_vendor = "uwp", feature = "controllers"))]
    pads: Option<gilrs::Gilrs>,
}

/// Shows the screen until the player closes it.
pub(super) fn show(looked_in: &std::path::Path, settings: &Settings) -> Result<()> {
    // The player's language, from the strings compiled in: there are no prepared ones.
    horizon_client::lang::set(horizon_client::lang::Language::load(
        &[],
        &settings.language,
    ));
    let mut app = Missing {
        window: None,
        renderer: None,
        gui: UiResources {
            atlas: HudAtlas::build(&horizon_assets::resource_source::ResourceSource::directory(
                looked_in.to_path_buf(),
            ))?,
            panorama: Arc::new(horizon_client::gfx::panorama::Faces::colour([0; 4])),
            splashes: Arc::from(""),
        },
        screen: NoResources::new(looked_in, horizon_hooks::engine::get_the_game()),
        pointer: (0.0, 0.0),
        api: settings.horizon.effective_api(),
        settings: settings.clone(),
        error: None,
        #[cfg(all(target_vendor = "uwp", feature = "controllers"))]
        pads: open_pads(),
    };

    EventLoop::new()?.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}

impl Missing {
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

    fn click(&mut self, event_loop: &ActiveEventLoop) {
        let mut batch = HudBatch::new(self.size(), self.settings.gui_scale_inputs());
        match self.with_ui(&mut batch, |ui| self.screen.click(ui)) {
            Some(Action::Open(address)) => packs::open_uri(address),
            Some(Action::Quit) => event_loop.exit(),
            None => {}
        }
    }
}

impl ApplicationHandler for Missing {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attributes =
            horizon_client::window::with_icon(Window::default_attributes().with_title("Horizon"))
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
            } => self.click(event_loop),
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && event.physical_key == PhysicalKey::Code(KeyCode::Escape) =>
            {
                event_loop.exit()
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
        if self.pad_quits() {
            event_loop.exit();
            return;
        }
        // Wake now and then for Ctrl+C in the console; redraws come with events.
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_millis(250),
        ));
    }
}

/// Unofficial Xbox port: opens the controllers for the screen, and logs those already there.
#[cfg(all(target_vendor = "uwp", feature = "controllers"))]
fn open_pads() -> Option<gilrs::Gilrs> {
    match gilrs::Gilrs::new() {
        Ok(pads) => {
            let mut any = false;
            for (_, pad) in pads.gamepads() {
                log::info!("Controller connected: {}", pad.name());
                any = true;
            }
            if !any {
                log::info!("No controller connected yet");
            }
            Some(pads)
        }
        Err(e) => {
            log::warn!("Horizon: controllers are unavailable: {e}");
            None
        }
    }
}

#[cfg(all(target_vendor = "uwp", feature = "controllers"))]
impl Missing {
    /// Reads the controllers' events; true when A or B was pressed. Logs connections and the
    /// first few presses, so a tester's log shows whether the controller reached the game.
    fn pad_quits(&mut self) -> bool {
        static LOGGED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let Some(pads) = &mut self.pads else {
            return false;
        };
        let mut quit = false;
        while let Some(gilrs::Event { id, event, .. }) = pads.next_event() {
            match event {
                gilrs::EventType::Connected => {
                    log::info!("Controller connected: {}", pads.gamepad(id).name());
                }
                gilrs::EventType::Disconnected => log::info!("Controller disconnected"),
                gilrs::EventType::ButtonPressed(button, _) => {
                    if LOGGED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 10 {
                        log::info!("Controller button pressed: {button:?}");
                    }
                    quit |= matches!(button, gilrs::Button::South | gilrs::Button::East);
                }
                _ => {}
            }
        }
        quit
    }
}
