#![windows_subsystem = "windows"]

use logilite::config::Language;
use logilite::device::{HardwareWorker, HwCommand, HwEvent};
use logilite::tray::{self, IconKey, TrayAction, TrayController, TrayViewState};
use logilite::ui::{configure_fonts_and_style, ActiveTab, AppUiState, UiOutputAction};
use logilite::win32::{
    self, CloseHandle, CreateMutexW, GetLastError, ERROR_ALREADY_EXISTS, HANDLE,
    INVALID_HANDLE_VALUE,
};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Icon, Window, WindowId};

#[derive(Debug)]
enum AppUserEvent {
    Hw(HwEvent),
    Tray(TrayAction),
}

struct GpuState {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    egui_renderer: egui_wgpu::Renderer,
    egui_state: egui_winit::State,
    egui_ctx: egui::Context,
}

struct LogiLiteApp {
    start_minimized: bool,
    resumed_once: bool,
    window: Option<Arc<Window>>,
    gpu: Option<GpuState>,
    is_visible: bool,
    last_win_icon_key: Option<IconKey>,
    last_tray_state: Option<TrayViewState>,
    ui_state: AppUiState,
    worker: HardwareWorker,
    tray: TrayController,
    next_repaint_at: Option<Instant>,
}

impl LogiLiteApp {
    fn new(
        proxy: EventLoopProxy<AppUserEvent>,
        start_minimized: bool,
        lang_override: Option<Language>,
    ) -> Self {
        let mut ui_state = AppUiState::new();
        if let Some(lang) = lang_override {
            ui_state.config.language = lang;
            ui_state.snapshot = logilite::device::DeviceSnapshot::default_for_lang(lang);
        }
        let initial_lang = ui_state.config.language;
        let initial_tray = ui_state.build_tray_state();

        let proxy_hw = proxy.clone();
        let worker = HardwareWorker::spawn(initial_lang, move |ev| {
            let _ = proxy_hw.send_event(AppUserEvent::Hw(ev));
        });

        let proxy_tray = proxy;
        let tray = TrayController::spawn(initial_tray.clone(), move |act| {
            let _ = proxy_tray.send_event(AppUserEvent::Tray(act));
        });

        Self {
            start_minimized,
            resumed_once: false,
            window: None,
            gpu: None,
            is_visible: !start_minimized,
            last_win_icon_key: None,
            last_tray_state: Some(initial_tray),
            ui_state,
            worker,
            tray,
            next_repaint_at: None,
        }
    }

    fn init_window_and_gpu(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() && self.gpu.is_some() {
            return;
        }
        let tray_state = self.ui_state.build_tray_state();
        let icon_key = tray_state.icon_key();
        let icon_rgba = tray::render_battery_icon_rgba(
            tray_state.battery_pct,
            tray_state.charging,
            tray_state.is_sleeping,
            tray_state.connected,
        );
        let win_icon = Icon::from_rgba(icon_rgba.to_vec(), 32, 32).ok();

        let attrs = Window::default_attributes()
            .with_title("LogiLite — Mouse Control Studio")
            .with_inner_size(LogicalSize::new(1120.0, 740.0))
            .with_min_inner_size(LogicalSize::new(940.0, 640.0))
            .with_visible(true)
            .with_window_icon(win_icon);

        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("create winit window"),
        );

        let dx12 = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..Default::default()
        });
        let surface = dx12
            .create_surface(Arc::clone(&window))
            .expect("create wgpu DX12 surface");

        let adapter = pollster::block_on(dx12.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .or_else(|| {
            pollster::block_on(dx12.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                force_fallback_adapter: true,
            }))
        })
        .expect("find compatible DX12 GPU or WARP adapter");

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("logilite-wgpu-device"),
                required_features: wgpu::Features::empty(),
                required_limits:
                    wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            },
            None,
        ))
        .expect("request wgpu device");

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);

        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: vec![],
            desired_maximum_frame_latency: 1,
        };
        surface.configure(&device, &config);

        let egui_ctx = egui::Context::default();
        configure_fonts_and_style(&egui_ctx);

        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            Some(device.limits().max_texture_dimension_2d as usize),
        );

        let egui_renderer = egui_wgpu::Renderer::new(&device, format, None, 1, false);

        self.gpu = Some(GpuState {
            surface,
            device,
            queue,
            config,
            egui_renderer,
            egui_state,
            egui_ctx,
        });
        self.window = Some(window);
        self.last_win_icon_key = Some(icon_key);
        self.is_visible = true;
        if self.last_tray_state.as_ref() != Some(&tray_state) {
            self.last_tray_state = Some(tray_state.clone());
            self.tray.update(tray_state);
        }

        if let Some(w) = &self.window {
            w.focus_window();
            w.request_redraw();
        }
    }

    fn sync_tray_and_window_icon(&mut self) {
        let tray_state = self.ui_state.build_tray_state();
        let key = tray_state.icon_key();
        if self.last_tray_state.as_ref() != Some(&tray_state) {
            self.last_tray_state = Some(tray_state.clone());
            self.tray.update(tray_state);
        }

        if self.is_visible && self.last_win_icon_key != Some(key) {
            if let Some(w) = &self.window {
                let (pct, charging, sleeping, connected) = key;
                let rgba = tray::render_battery_icon_rgba(pct, charging, sleeping, connected);
                if let Ok(icon) = Icon::from_rgba(rgba.to_vec(), 32, 32) {
                    w.set_window_icon(Some(icon));
                }
                self.last_win_icon_key = Some(key);
            }
        }
    }

    fn show_window(&mut self, event_loop: &ActiveEventLoop) {
        self.is_visible = true;
        self.ui_state.win_scroll_lines = win32::get_windows_scroll_lines();
        self.worker.send(HwCommand::PollBattery);

        if self.window.is_none() || self.gpu.is_none() {
            self.init_window_and_gpu(event_loop);
            return;
        }
        if let Some(w) = &self.window {
            w.set_minimized(false);
            w.set_visible(true);
            w.focus_window();
            w.request_redraw();
        }
    }

    fn hide_to_tray(&mut self) {
        if self.ui_state.flush_pending_config_save() {
            self.sync_tray_and_window_icon();
        }
        self.is_visible = false;
        self.next_repaint_at = None;
        self.last_win_icon_key = None;

        // Flush GPU work and drop DX12 swapchain/device BEFORE destroying the window HWND.
        if let Some(gpu) = self.gpu.as_ref() {
            gpu.device.poll(wgpu::Maintain::Wait);
        }
        self.gpu = None;
        self.window = None;
        win32::trim_working_set();
    }

    fn shutdown(&mut self, event_loop: &ActiveEventLoop) {
        self.hide_to_tray();
        self.worker.shutdown();
        self.tray.shutdown();
        event_loop.exit();
    }

    fn render_frame(&mut self, event_loop: &ActiveEventLoop) {
        if !self.is_visible {
            return;
        }
        let (Some(window), Some(gpu)) = (self.window.as_ref(), self.gpu.as_mut()) else {
            return;
        };
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        if gpu.config.width != size.width || gpu.config.height != size.height {
            gpu.config.width = size.width;
            gpu.config.height = size.height;
            gpu.surface.configure(&gpu.device, &gpu.config);
        }

        let raw_input = gpu.egui_state.take_egui_input(window);
        let mut ui_actions = Vec::new();
        let full_output = gpu.egui_ctx.run(raw_input, |ctx| {
            ui_actions = self.ui_state.render(ctx);
        });

        gpu.egui_state
            .handle_platform_output(window, full_output.platform_output);

        // Schedule next repaint only if egui actually requested one
        if let Some(vp) = full_output.viewport_output.get(&egui::ViewportId::ROOT) {
            if vp.repaint_delay.is_zero() {
                window.request_redraw();
                self.next_repaint_at = None;
            } else if vp.repaint_delay < Duration::from_secs(3600) {
                self.next_repaint_at = Some(Instant::now() + vp.repaint_delay);
            } else {
                self.next_repaint_at = None;
            }
        }

        let tris = gpu
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);

        for (id, image_delta) in &full_output.textures_delta.set {
            gpu.egui_renderer
                .update_texture(&gpu.device, &gpu.queue, *id, image_delta);
        }

        let screen_desc = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [gpu.config.width, gpu.config.height],
            pixels_per_point: full_output.pixels_per_point,
        };

        let mut surface_needs_redraw = false;
        match gpu.surface.get_current_texture() {
            Ok(frame) => {
                let view = frame
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default());
                let mut encoder =
                    gpu.device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("logilite-encoder"),
                        });

                gpu.egui_renderer.update_buffers(
                    &gpu.device,
                    &gpu.queue,
                    &mut encoder,
                    &tris,
                    &screen_desc,
                );

                {
                    let rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("logilite-egui-pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color {
                                    r: 10.0 / 255.0,
                                    g: 10.0 / 255.0,
                                    b: 12.0 / 255.0,
                                    a: 1.0,
                                }),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        occlusion_query_set: None,
                        timestamp_writes: None,
                    });
                    let mut rpass_static = rpass.forget_lifetime();
                    gpu.egui_renderer
                        .render(&mut rpass_static, &tris, &screen_desc);
                }

                gpu.queue.submit(Some(encoder.finish()));
                frame.present();
            }
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                gpu.surface.configure(&gpu.device, &gpu.config);
                surface_needs_redraw = true;
            }
            Err(_) => {}
        }

        for id in &full_output.textures_delta.free {
            gpu.egui_renderer.free_texture(id);
        }

        if surface_needs_redraw {
            window.request_redraw();
        }

        // Dispatch UI actions after rendering
        for act in ui_actions {
            match act {
                UiOutputAction::Hw(cmd) => self.worker.send(cmd),
                UiOutputAction::HideToTray => self.hide_to_tray(),
                UiOutputAction::SyncTray => self.sync_tray_and_window_icon(),
                UiOutputAction::QuitApp => {
                    self.shutdown(event_loop);
                    break;
                }
            }
        }
    }
}

impl ApplicationHandler<AppUserEvent> for LogiLiteApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.resumed_once {
            return;
        }
        self.resumed_once = true;
        if self.start_minimized {
            // Stay pure headless tray mode: 0 MB DX12 VRAM, no Window, trimmed working set.
            self.sync_tray_and_window_icon();
            win32::trim_working_set();
        } else {
            self.init_window_and_gpu(event_loop);
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AppUserEvent) {
        match event {
            AppUserEvent::Hw(hw_ev) => {
                match hw_ev {
                    HwEvent::Snapshot(snap) => {
                        self.ui_state.apply_snapshot(*snap);
                        self.sync_tray_and_window_icon();
                    }
                    HwEvent::BatteryUpdated {
                        battery,
                        is_sleeping,
                        is_wired,
                        connected,
                    } => {
                        self.ui_state.apply_battery_update(
                            battery,
                            is_sleeping,
                            is_wired,
                            connected,
                        );
                        self.sync_tray_and_window_icon();
                    }
                    HwEvent::Toast { is_error, message } => {
                        self.ui_state.set_toast(is_error, message);
                    }
                    HwEvent::Busy(b) => {
                        self.ui_state.busy = b;
                    }
                }
                if self.is_visible {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }
            AppUserEvent::Tray(action) => match action {
                TrayAction::ShowWindow => self.show_window(event_loop),
                TrayAction::SwitchProfile(slot) => {
                    if !self.ui_state.has_unsaved_changes() {
                        self.ui_state.select_slot(slot);
                    }
                    self.worker.send(HwCommand::SwitchProfile(slot));
                    if self.is_visible {
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    }
                }
                TrayAction::QuickSetPollingRate(idx) => {
                    self.worker.send(HwCommand::QuickSetPollingRate(idx));
                }
                TrayAction::SetSurfaceMode(mode) => {
                    self.worker.send(HwCommand::SetSurfaceMode(mode));
                }
                TrayAction::SetLightforceMode(mode) => {
                    self.worker.send(HwCommand::SetLightforceMode(mode));
                }
                TrayAction::SetLanguage(lang) => {
                    let mut actions = Vec::new();
                    self.ui_state.set_language(lang, &mut actions);
                    for a in actions {
                        match a {
                            UiOutputAction::Hw(cmd) => self.worker.send(cmd),
                            UiOutputAction::SyncTray => self.sync_tray_and_window_icon(),
                            _ => {}
                        }
                    }
                    if self.is_visible {
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    }
                }
                TrayAction::HardwareTopologyChanged => {
                    self.worker.send(HwCommand::ReconcileConnection);
                }
                TrayAction::RefreshNow => {
                    self.worker.send(HwCommand::RefreshAll);
                }
                TrayAction::ToggleAutostart(enable) => {
                    let lang = self.ui_state.config.language;
                    match win32::set_autostart_lang(enable, lang) {
                        Ok(()) => {
                            self.ui_state.autostart_enabled = enable;
                            self.ui_state.set_toast(
                                false,
                                if enable {
                                    lang.pick(
                                        "Đã bật khởi động ngầm cùng Windows",
                                        "Enabled Windows startup launch",
                                    )
                                    .into()
                                } else {
                                    lang.pick(
                                        "Đã tắt khởi động cùng Windows",
                                        "Disabled Windows startup launch",
                                    )
                                    .into()
                                },
                            );
                        }
                        Err(e) => self.ui_state.set_toast(true, e),
                    }
                    if self.is_visible {
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    }
                }
                TrayAction::Quit => {
                    self.shutdown(event_loop);
                }
            },
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if self.window.as_ref().map(|w| w.id()) != Some(window_id) {
            return;
        }
        if !matches!(event, WindowEvent::RedrawRequested) {
            if let (Some(window), Some(gpu)) = (self.window.as_ref(), self.gpu.as_mut()) {
                let resp = gpu.egui_state.on_window_event(window, &event);
                if resp.repaint && self.is_visible {
                    window.request_redraw();
                }
            }
        }

        match event {
            WindowEvent::CloseRequested => {
                if self.ui_state.config.minimize_to_tray {
                    self.hide_to_tray();
                } else {
                    self.shutdown(event_loop);
                }
            }
            WindowEvent::Resized(new_size) => {
                if let Some(gpu) = self.gpu.as_mut() {
                    if new_size.width > 0 && new_size.height > 0 {
                        gpu.config.width = new_size.width;
                        gpu.config.height = new_size.height;
                        gpu.surface.configure(&gpu.device, &gpu.config);
                    }
                }
                if self.is_visible {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_frame(event_loop);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if !self.is_visible {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }
        if let Some(at) = self.next_repaint_at {
            if Instant::now() >= at {
                self.next_repaint_at = None;
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            } else {
                event_loop.set_control_flow(ControlFlow::WaitUntil(at));
                return;
            }
        }
        event_loop.set_control_flow(ControlFlow::Wait);
    }
}

struct OwnedMutex(HANDLE);

impl Drop for OwnedMutex {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let dir = logilite::config::app_data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("crash.log"), format!("{}\n", info));
    }));

    let start_minimized = std::env::args().any(|a| a == "--minimized");

    // Single-instance check: wake existing tray instance if already running (unless launched --minimized)
    let mutex_name = win32::to_wide_null("Local\\LogiLite_SingleInstance_Mutex");
    let _mutex_guard =
        OwnedMutex(unsafe { CreateMutexW(std::ptr::null_mut(), 1, mutex_name.as_ptr()) });
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        if !start_minimized {
            tray::try_wake_existing_instance();
        }
        return;
    }
    let start_tab = std::env::args().find_map(|a| {
        a.strip_prefix("--tab=").map(|t| match t {
            "buttons" => ActiveTab::Buttons,
            "scroll" => ActiveTab::Scroll,
            "system" => ActiveTab::DeviceSystem,
            _ => ActiveTab::DpiSensor,
        })
    });
    let lang_override = std::env::args().find_map(|a| {
        a.strip_prefix("--lang=").and_then(|v| {
            if v.eq_ignore_ascii_case("en") {
                Some(Language::En)
            } else if v.eq_ignore_ascii_case("vi") {
                Some(Language::Vi)
            } else {
                None
            }
        })
    });

    let event_loop = EventLoop::<AppUserEvent>::with_user_event()
        .build()
        .expect("build winit event loop");
    event_loop.set_control_flow(ControlFlow::Wait);

    let proxy = event_loop.create_proxy();
    let mut app = LogiLiteApp::new(proxy, start_minimized, lang_override);
    if let Some(tab) = start_tab {
        app.ui_state.active_tab = tab;
    }
    let _ = event_loop.run_app(&mut app);
}
