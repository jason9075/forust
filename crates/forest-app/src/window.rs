//! 視窗模式：自由相機（WASD + 滑鼠右鍵拖曳），標題列顯示幀時間與各 pass GPU 毫秒。
//!
//! 操作：WASD 移動、E/Space 上升、Q/Ctrl 下降、Shift 加速、滾輪調速度、右鍵拖曳轉視角、
//! 1/2/3/4 切換 ground/mid/aerial/closeup preset、方向鍵調太陽、-/= 調曝光、Esc 離開。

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
}

struct App<'a> {
    args: &'a Args,
    terrain: forest_terrain::Terrain,
    trail: forest_render::trail::Trail,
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
        let mut renderer = Renderer::new_with_zones(
            gpu,
            (config.width, config.height),
            &self.terrain,
            crate::settings_from(self.args),
            self.trail.clone(),
            &crate::make_zones(self.args, &self.terrain),
        )?;
        crate::add_vegetation(&mut renderer, self.args)?;
        self.state = Some(State {
            window,
            surface,
            config,
            renderer,
        });
        Ok(())
    }

    fn update_camera(&mut self, dt: f32) {
        let k = |c| self.keys.contains(&c);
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
        let look = (self.mouse_delta.0 * 0.0025, self.mouse_delta.1 * 0.0025);
        self.mouse_delta = (0.0, 0.0);
        self.camera.fly(m, look, dt, self.speed * boost);

        if let Some(st) = &mut self.state {
            let s = &mut st.renderer.settings;
            let rate = 30.0 * dt;
            if k(KeyCode::ArrowLeft) {
                s.sun_azimuth_deg += rate;
            }
            if k(KeyCode::ArrowRight) {
                s.sun_azimuth_deg -= rate;
            }
            if k(KeyCode::ArrowUp) {
                s.sun_elevation_deg = (s.sun_elevation_deg + rate).min(89.0);
            }
            if k(KeyCode::ArrowDown) {
                s.sun_elevation_deg = (s.sun_elevation_deg - rate).max(-5.0);
            }
            if k(KeyCode::Equal) {
                s.ev100 -= dt;
            }
            if k(KeyCode::Minus) {
                s.ev100 += dt;
            }
        }
    }

    fn redraw(&mut self) {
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
        st.renderer.render(&self.camera, &view, st.config.format);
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
        match event {
            WindowEvent::CloseRequested => el.exit(),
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
                                KeyCode::Escape => {
                                    el.exit();
                                    None
                                }
                                _ => None,
                            };
                            if let Some(p) = preset {
                                self.camera = p.camera_with_trail(&self.terrain, &self.trail);
                                self.closeup_pending = p == CameraPreset::Closeup;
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
                self.looking = state == ElementState::Pressed;
            }
            WindowEvent::MouseWheel { delta, .. } => {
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
        {
            self.mouse_delta.0 += delta.0 as f32;
            self.mouse_delta.1 += delta.1 as f32;
        }
    }
}

pub fn run(args: &Args) -> Result<()> {
    let (terrain, trail) = crate::make_terrain(args);
    let camera = crate::camera_from(args, &terrain, &trail);
    let el = EventLoop::new()?;
    el.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        args,
        terrain,
        trail,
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
    };
    el.run_app(&mut app)?;
    if let Some(e) = app.error {
        return Err(e);
    }
    Ok(())
}
