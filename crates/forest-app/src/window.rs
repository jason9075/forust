//! 視窗模式：自由相機（WASD + 滑鼠右鍵拖曳），標題列顯示幀時間與各 pass GPU 毫秒。
//!
//! 操作：WASD 移動、E/Space 上升、Q/Ctrl 下降、Shift 加速、滾輪調速度、右鍵拖曳轉視角、
//! 1/2/3/4 切換 ground/mid/aerial/closeup preset、方向鍵調太陽、-/= 調曝光、Esc 離開。
//! F1 開關調參面板（`panel.rs`）；滑鼠在面板上時不轉相機、不調速度，打字時不移動。
//! F2 開關快速旅行清單（`travel.rs`）：點選即瞬移到該視角。

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use forest_render::{Camera, CameraPreset, Gpu, Renderer};
use glam::Vec3;
use winit::application::ApplicationHandler;
use winit::event::{
    DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

use crate::Args;

struct State {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
    panel: crate::panel::Panel,
}

struct App<'a> {
    args: &'a Args,
    terrain: forest_terrain::Terrain,
    trail: forest_render::trail::Trail,
    water: Option<forest_terrain::water::Water>,
    state: Option<State>,
    camera: Camera,
    keys: HashSet<KeyCode>,
    looking: bool,
    mouse_delta: (f32, f32),
    speed: f32,
    last_frame: Instant,
    last_title: Instant,
    frame_ms_acc: (f64, u32),
    error: Option<anyhow::Error>,
    started: Instant,
    /// 測試用：`FOREST_EXIT_AFTER_SECS` 秒後正常結束 event loop。
    exit_after: Option<Duration>,
    last_title_text: String,
    frames: u64,
    closeup_pending: bool,
    /// 測試用：`FOREST_PANEL_SHOT=x.png` 在第 240 幀把「畫面 + 面板」存成 PNG（不經過桌面截圖）。
    panel_shot: Option<String>,
}

impl App<'_> {
    fn init(&mut self, el: &ActiveEventLoop) -> Result<()> {
        let attrs = Window::default_attributes()
            .with_title("rust-forest")
            .with_inner_size(winit::dpi::PhysicalSize::new(
                self.args.size.0,
                self.args.size.1,
            ));
        let window = Arc::new(el.create_window(attrs)?);
        let instance = Gpu::create_instance();
        let surface = instance.create_surface(window.clone())?;
        let gpu = Gpu::new(instance, Some(&surface))?;
        let size = window.inner_size();
        let caps = surface.get_capabilities(&gpu.adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| {
                *f == wgpu::TextureFormat::Bgra8UnormSrgb
                    || *f == wgpu::TextureFormat::Rgba8UnormSrgb
            })
            .unwrap_or(caps.formats[0]);
        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::Fifo
        };
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| anyhow::anyhow!("surface 不支援此 adapter"))?;
        config.format = format;
        config.present_mode = present_mode;
        surface.configure(&gpu.device, &config);
        eprintln!(
            "adapter: {}，surface {:?} {:?}",
            gpu.adapter_name(),
            format,
            present_mode
        );
        let zones = crate::make_zones(self.args, &self.terrain);
        let mut renderer = Renderer::new_with_zones(
            gpu,
            (config.width, config.height),
            &self.terrain,
            crate::settings_from(self.args)?,
            self.trail.clone(),
            &zones,
        )?;
        if let Some(w) = &self.water {
            renderer.add_water(&self.terrain, w);
        }
        crate::add_vegetation(&mut renderer, self.args)?;
        let mut panel = crate::panel::Panel::new(
            &window,
            &renderer.gpu().device,
            format,
            self.args
                .tuning
                .clone()
                .unwrap_or_else(|| "out/tuning.toml".to_owned()),
            &renderer.settings.tuning,
            std::env::var_os("FOREST_PANEL").is_some(),
        );
        panel.set_travel(crate::travel::viewpoints(
            &self.terrain,
            &self.trail,
            self.water.as_ref(),
            &zones,
            renderer.settings.tuning.micro_relief,
        ));
        panel.travel_visible = std::env::var_os("FOREST_TRAVEL").is_some();
        self.state = Some(State {
            panel,
            window,
            surface,
            config,
            renderer,
        });
        Ok(())
    }

    fn update_camera(&mut self, dt: f32) {
        let typing = self
            .state
            .as_ref()
            .is_some_and(|s| s.panel.wants_keyboard());
        let k = |c| !typing && self.keys.contains(&c);
        let mut m = Vec3::ZERO;
        if k(KeyCode::KeyW) {
            m.y += 1.0;
        }
        if k(KeyCode::KeyS) {
            m.y -= 1.0;
        }
        if k(KeyCode::KeyD) {
            m.x += 1.0;
        }
        if k(KeyCode::KeyA) {
            m.x -= 1.0;
        }
        if k(KeyCode::KeyE) || k(KeyCode::Space) {
            m.z += 1.0;
        }
        if k(KeyCode::KeyQ) || k(KeyCode::ControlLeft) {
            m.z -= 1.0;
        }
        let boost = if k(KeyCode::ShiftLeft) || k(KeyCode::ShiftRight) {
            6.0
        } else {
            1.0
        };
        let over_panel = self.state.as_ref().is_some_and(|s| s.panel.wants_pointer());
        let look = if over_panel {
            (0.0, 0.0)
        } else {
            (self.mouse_delta.0 * 0.0025, self.mouse_delta.1 * 0.0025)
        };
        self.mouse_delta = (0.0, 0.0);
        self.camera.fly(m, look, dt, self.speed * boost);

        if let Some(st) = &mut self.state {
            let s = &mut st.renderer.settings.tuning;
            let rate = 30.0 * dt;
            if k(KeyCode::ArrowLeft) {
                s.sun.azimuth_deg = (s.sun.azimuth_deg + rate).rem_euclid(360.0);
            }
            if k(KeyCode::ArrowRight) {
                s.sun.azimuth_deg = (s.sun.azimuth_deg - rate).rem_euclid(360.0);
            }
            if k(KeyCode::ArrowUp) {
                s.sun.elevation_deg = (s.sun.elevation_deg + rate).min(89.0);
            }
            if k(KeyCode::ArrowDown) {
                s.sun.elevation_deg = (s.sun.elevation_deg - rate).max(-5.0);
            }
            // 自動曝光開著時調的是補償，關著時調 EV100。
            let ev = if s.exposure.auto { -dt } else { dt };
            let target = if s.exposure.auto {
                &mut s.exposure.compensation
            } else {
                &mut s.exposure.ev100
            };
            if k(KeyCode::Equal) {
                *target -= ev;
            }
            if k(KeyCode::Minus) {
                *target += ev;
            }
        }
    }

    /// 數字鍵 preset 與 F2 清單共用：移到指定視角。
    fn travel_to(&mut self, target: crate::travel::Target) {
        match target {
            crate::travel::Target::Preset(p) => {
                self.camera = crate::preset_camera(
                    p,
                    &self.terrain,
                    &self.trail,
                    self.water.as_ref(),
                    self.state
                        .as_ref()
                        .map_or_else(forest_render::tuning::MicroReliefTuning::default, |st| {
                            st.renderer.settings.tuning.micro_relief
                        }),
                );
                self.closeup_pending = p == CameraPreset::Closeup;
            }
            crate::travel::Target::Spot { position, look } => {
                // River / lake presets widen the view; spots use the default lens.
                self.camera.fov_y = Camera::default().fov_y;
                self.camera.position = position;
                self.camera.look_at(look);
                self.closeup_pending = false;
            }
        }
    }

    fn redraw(&mut self) {
        if let Some(t) = self.state.as_mut().and_then(|st| st.panel.take_travel()) {
            self.travel_to(t);
        }
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        self.frame_ms_acc.0 += dt as f64 * 1e3;
        self.frame_ms_acc.1 += 1;
        self.update_camera(dt);
        let Some(st) = &mut self.state else { return };
        // Trees are scattered by the first frame; then the close-up can find its leaves.
        if self.closeup_pending && self.frames > 0 {
            self.closeup_pending = false;
            if let Some(c) = st.renderer.closeup_camera(&self.camera) {
                self.camera = c;
            }
        }

        let frame = match st.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                st.surface.configure(&st.renderer.gpu().device, &st.config);
                return;
            }
            _ => return,
        };
        let view = frame.texture.create_view(&Default::default());
        if self.frames == 240
            && st.panel.active()
            && let Some(path) = self.panel_shot.take()
        {
            let device = &st.renderer.gpu().device;
            let target = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("panel-shot"),
                size: wgpu::Extent3d {
                    width: st.config.width,
                    height: st.config.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: st.config.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let shot = target.create_view(&Default::default());
            let timings = st.renderer.timer().last().clone();
            st.panel.build(
                &st.window,
                &mut st.renderer.settings.tuning,
                &timings,
                &self.camera,
                dt * 1e3,
            );
            let report = serde_json::json!({
                "gpu_frame_ms": timings.total_ms,
                "passes_ms": timings.passes,
                "size": [st.config.width, st.config.height],
            });
            let _ = std::fs::write(
                std::path::Path::new(&path).with_extension("json"),
                serde_json::to_string_pretty(&report).unwrap(),
            );
            let panel = &mut st.panel;
            st.renderer.render_with(
                &self.camera,
                &shot,
                st.config.format,
                Some(&mut |ctx, output| panel.paint(ctx, output)),
            );
            match crate::headless::save_png(&st.renderer, &target, std::path::Path::new(&path)) {
                Ok(()) => eprintln!("面板截圖 → {path}"),
                Err(e) => eprintln!("面板截圖失敗：{e:#}"),
            }
        }
        if st.panel.active() {
            let timings = st.renderer.timer().last().clone();
            st.panel.build(
                &st.window,
                &mut st.renderer.settings.tuning,
                &timings,
                &self.camera,
                dt * 1e3,
            );
            let panel = &mut st.panel;
            st.renderer.render_with(
                &self.camera,
                &view,
                st.config.format,
                Some(&mut |ctx, output| panel.paint(ctx, output)),
            );
        } else {
            st.renderer.render(&self.camera, &view, st.config.format);
        }
        st.renderer.gpu().queue.present(frame);
        st.renderer.poll_timings(false);

        if now - self.last_title > Duration::from_millis(500) {
            let cpu = self.frame_ms_acc.0 / self.frame_ms_acc.1.max(1) as f64;
            self.frame_ms_acc = (0.0, 0);
            self.last_title = now;
            let t = st.renderer.timer().last();
            let mut title = format!(
                "rust-forest | {cpu:.2} ms ({:.0} fps) | gpu {:.2} ms |",
                1000.0 / cpu.max(1e-3),
                t.total_ms
            );
            for (label, ms) in &t.passes {
                title.push_str(&format!(" {label} {ms:.2}"));
            }
            st.window.set_title(&title);
            self.last_title_text = title;
        }
        self.frames += 1;
        st.window.request_redraw();
    }
}

impl ApplicationHandler for App<'_> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.state.is_none()
            && let Err(e) = self.init(el)
        {
            self.error = Some(e);
            el.exit();
            return;
        }
        if let Some(st) = &self.state {
            st.window.request_redraw();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        // 面板先看事件：它吃掉的（點按鈕、拖滑桿、打字、在面板上捲動）不再拿去控制相機。
        let mut over_panel = false;
        if let Some(st) = &mut self.state {
            let pressed = |key| {
                matches!(
                    &event,
                    WindowEvent::KeyboardInput { event: k, .. }
                        if k.state == ElementState::Pressed
                            && !k.repeat
                            && k.physical_key == PhysicalKey::Code(key)
                )
            };
            let (f1, f2) = (pressed(KeyCode::F1), pressed(KeyCode::F2));
            if f1 || f2 {
                if f1 {
                    st.panel.visible = !st.panel.visible;
                } else {
                    st.panel.travel_visible = !st.panel.travel_visible;
                }
                self.looking = false;
                self.mouse_delta = (0.0, 0.0);
                return;
            }
            let consumed = st.panel.on_event(&st.window, &event);
            over_panel = st.panel.wants_pointer();
            let released = matches!(
                &event,
                WindowEvent::KeyboardInput { event: k, .. } if k.state == ElementState::Released
            ) || matches!(
                &event,
                WindowEvent::MouseInput {
                    state: ElementState::Released,
                    ..
                }
            );
            // 放開的事件一律往下傳，按住的鍵才不會卡住。
            if consumed && !released {
                return;
            }
        }
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Focused(false) => {
                self.keys.clear();
                self.looking = false;
                self.mouse_delta = (0.0, 0.0);
            }
            WindowEvent::Resized(size) => {
                if let Some(st) = &mut self.state
                    && size.width > 0
                    && size.height > 0
                {
                    st.config.width = size.width;
                    st.config.height = size.height;
                    st.surface.configure(&st.renderer.gpu().device, &st.config);
                    st.renderer.resize((size.width, size.height));
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    match event.state {
                        ElementState::Pressed => {
                            self.keys.insert(code);
                            let preset = match code {
                                KeyCode::Digit1 => Some(CameraPreset::Ground),
                                KeyCode::Digit2 => Some(CameraPreset::Mid),
                                KeyCode::Digit3 => Some(CameraPreset::Aerial),
                                KeyCode::Digit4 => Some(CameraPreset::Closeup),
                                KeyCode::Digit5 => Some(CameraPreset::River),
                                KeyCode::Digit6 => Some(CameraPreset::Lake),
                                KeyCode::Escape => {
                                    el.exit();
                                    None
                                }
                                _ => None,
                            };
                            if let Some(p) = preset {
                                self.travel_to(crate::travel::Target::Preset(p));
                            }
                        }
                        ElementState::Released => {
                            self.keys.remove(&code);
                        }
                    }
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Right,
                ..
            } => {
                self.looking = state == ElementState::Pressed && !over_panel;
            }
            WindowEvent::MouseWheel { delta, .. } if !over_panel => {
                let d = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 50.0,
                };
                self.speed = (self.speed * 1.2f32.powf(d)).clamp(0.5, 2000.0);
            }
            WindowEvent::RedrawRequested => {
                self.redraw();
                if self.exit_after.is_some_and(|d| self.started.elapsed() > d) {
                    eprintln!(
                        "FOREST_EXIT_AFTER_SECS 到期：{} 幀，最後標題「{}」",
                        self.frames, self.last_title_text
                    );
                    el.exit();
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _el: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event
            && self.looking
            && !self.state.as_ref().is_some_and(|s| s.panel.wants_pointer())
        {
            self.mouse_delta.0 += delta.0 as f32;
            self.mouse_delta.1 += delta.1 as f32;
        }
    }
}

pub fn run(args: &Args) -> Result<()> {
    let (terrain, trail, water) = crate::make_terrain(args);
    let relief = crate::settings_from(args)?.tuning.micro_relief;
    let camera = crate::camera_from(args, &terrain, &trail, water.as_ref(), relief);
    let el = EventLoop::new()?;
    el.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        args,
        terrain,
        trail,
        water,
        state: None,
        camera,
        keys: HashSet::new(),
        looking: false,
        mouse_delta: (0.0, 0.0),
        speed: if args.camera == CameraPreset::Closeup {
            1.0
        } else {
            12.0
        },
        last_frame: Instant::now(),
        last_title: Instant::now(),
        frame_ms_acc: (0.0, 0),
        error: None,
        started: Instant::now(),
        exit_after: std::env::var("FOREST_EXIT_AFTER_SECS")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
            .map(Duration::from_secs_f32),
        last_title_text: String::new(),
        frames: 0,
        closeup_pending: args.camera == CameraPreset::Closeup && args.pos.is_none(),
        panel_shot: std::env::var("FOREST_PANEL_SHOT").ok(),
    };
    el.run_app(&mut app)?;
    if let Some(e) = app.error {
        return Err(e);
    }
    Ok(())
}
