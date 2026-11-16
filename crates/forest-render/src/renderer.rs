//! 幀流程編排：大氣 LUT → features.prepare → 陰影 → 不透明 → 大氣合成 → tonemap。

use std::sync::Arc;

use anyhow::Result;
use glam::Vec3;

use crate::atmosphere::{Atmosphere, AtmosphereLuts};
use crate::camera::{Camera, frustum_planes};
use crate::frame::{FrameCtx, RenderFeature, Shared, Targets, ViewState};
use crate::gpu::Gpu;
use crate::shadow::{fit_cascades, shadow_uniforms};
use crate::terrain::{TerrainFeature, TerrainGpu, TerrainMaps, TerrainSettings};
use crate::timing::GpuTimer;
use crate::tonemap::Tonemap;
use crate::tuning::RenderTuning;
use crate::uniforms::{FrameUniforms, SHADOW_CASCADES};

/// 渲染設定：可即時調整的值都在 [`RenderTuning`]，其餘是啟動時決定的流程選項。
#[derive(Clone, Copy, Debug)]
pub struct RenderSettings {
    pub tuning: RenderTuning,
    pub terrain_depth_prepass: bool,
    /// Fixed animation step for reproducible headless sequences.
    pub fixed_time_step: Option<f32>,
    /// 地形 z = 0 的海拔（公里，大氣用）。
    pub ground_altitude_km: f32,
    pub terrain: TerrainSettings,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            tuning: RenderTuning::default(),
            terrain_depth_prepass: true,
            fixed_time_step: None,
            ground_altitude_km: 0.3,
            terrain: TerrainSettings::default(),
        }
    }
}

impl RenderSettings {
    pub fn sun_dir(&self) -> Vec3 {
        self.tuning.sun.dir()
    }
}

/// 疊在 tonemap 輸出上的額外繪製（調參面板）。用 [`FrameCtx::begin_overlay`] 開 pass。
pub type Overlay<'a> = &'a mut dyn FnMut(&mut FrameCtx, &wgpu::TextureView);

pub struct Renderer {
    gpu: Gpu,
    shared: Shared,
    targets: Targets,
    timer: GpuTimer,
    atmosphere: Atmosphere,
    air: crate::air::Air,
    water: Option<crate::water::Water>,
    tonemap: Tonemap,
    taa: crate::taa::Taa,
    gi: crate::gi::Gi,
    terrain_gpu: Arc<TerrainGpu>,
    terrain_feature: TerrainFeature,
    features: Vec<Box<dyn RenderFeature>>,
    pub settings: RenderSettings,
    frame_index: u64,
    start: std::time::Instant,
    last_view: Option<ViewState>,
    auto_exposure: crate::exposure::AutoExposure,
    /// 目前實際使用的 EV100。
    current_ev: f32,
    /// 上一幀的時間（秒），風動畫的 motion vector 用。
    prev_time: f32,
    /// 風累積的位移（公尺）：雲場、谷霧流動、山嵐飄移。改風速時畫面不會跳。
    cloud_offset: [f64; 2],
    valley_offset: [f64; 2],
    mist_drift: f64,
}

impl Renderer {
    pub fn new(
        gpu: Gpu,
        size: (u32, u32),
        terrain: &forest_terrain::Terrain,
        settings: RenderSettings,
    ) -> Result<Self> {
        Self::new_with_trail(gpu, size, terrain, settings, crate::trail::Trail::default())
    }

    pub fn new_with_trail(
        gpu: Gpu,
        size: (u32, u32),
        terrain: &forest_terrain::Terrain,
        settings: RenderSettings,
        trail: crate::trail::Trail,
    ) -> Result<Self> {
        let zones = crate::zones::ZoneMap::flat(crate::zones::LEGACY_BASE_ELEVATION);
        Self::new_with_zones(gpu, size, terrain, settings, trail, &zones)
    }

    /// `zones` places the terrain in Taiwan's vegetation belts (see `zones.rs`).
    pub fn new_with_zones(
        gpu: Gpu,
        size: (u32, u32),
        terrain: &forest_terrain::Terrain,
        settings: RenderSettings,
        trail: crate::trail::Trail,
        zones: &crate::zones::ZoneMap,
    ) -> Result<Self> {
        let maps = TerrainMaps::build(terrain);
        let terrain_gpu = Arc::new(TerrainGpu::new(&gpu, terrain, &maps, trail, zones));
        let luts = AtmosphereLuts::new(&gpu);
        let shared = Shared::new(
            &gpu,
            &luts.transmittance_view,
            settings.tuning.shadow.map_size,
            &terrain_gpu.trail_view,
        );
        let targets = Targets::new(&gpu.device, size);
        let timer = GpuTimer::new(&gpu.device, &gpu.queue);
        let air = crate::air::Air::new(&gpu, &shared, &targets, &terrain_gpu);
        let atmosphere = Atmosphere::new(&gpu, &shared, &targets, luts, air.view());
        let tonemap = Tonemap::new(&gpu, &targets);
        let taa = crate::taa::Taa::new(&gpu, &targets);
        let gi = crate::gi::Gi::new(&gpu, &shared, &targets);
        let auto_exposure = crate::exposure::AutoExposure::new(&gpu, &targets);
        let terrain_feature = TerrainFeature::new(
            &gpu,
            &shared,
            terrain,
            terrain_gpu.clone(),
            settings.terrain,
        );
        Ok(Self {
            gpu,
            shared,
            targets,
            timer,
            atmosphere,
            air,
            water: None,
            tonemap,
            taa,
            gi,
            terrain_gpu,
            terrain_feature,
            features: Vec::new(),
            settings,
            frame_index: 0,
            start: std::time::Instant::now(),
            last_view: None,
            auto_exposure,
            current_ev: settings.tuning.exposure.ev100,
            prev_time: 0.0,
            cloud_offset: [0.0; 2],
            valley_offset: [0.0; 2],
            mist_drift: 0.0,
        })
    }

    pub fn add_water(
        &mut self,
        terrain: &forest_terrain::Terrain,
        water: &forest_terrain::water::Water,
    ) {
        self.terrain_gpu.upload_banks(&self.gpu, &water.banks);
        self.terrain_gpu
            .upload_water_depth(&self.gpu, &water.depth_m);
        self.water = Some(crate::water::Water::new(
            &self.gpu,
            &self.shared,
            &self.targets,
            &self.terrain_gpu,
            terrain,
            water,
        ));
    }

    pub fn gpu(&self) -> &Gpu {
        &self.gpu
    }

    pub fn shared(&self) -> &Shared {
        &self.shared
    }

    pub fn targets(&self) -> &Targets {
        &self.targets
    }

    /// 地形高度 / 法線 / 遮罩貼圖（GPU 散佈等 pass 共用）。
    pub fn terrain_gpu(&self) -> &Arc<TerrainGpu> {
        &self.terrain_gpu
    }

    pub fn timer(&self) -> &GpuTimer {
        &self.timer
    }

    pub fn timer_mut(&mut self) -> &mut GpuTimer {
        &mut self.timer
    }

    /// 註冊新的渲染功能。依加入順序執行各 hook（地形永遠是第一個）。
    pub fn add_feature(&mut self, feature: Box<dyn RenderFeature>) {
        self.features.push(feature);
    }

    /// Load the optional baked macro canopy. Missing/stale data keeps terrain fallback.
    pub fn load_forest_proxy(
        &mut self,
        path: &std::path::Path,
        params: &forest_terrain::TerrainParams,
    ) {
        if let Err(error) = self
            .terrain_feature
            .load_forest_proxy(&self.gpu, path, params)
        {
            eprintln!("forest proxy fallback: {error}");
        }
        self.shared.proxy_enabled = self.terrain_feature.proxy_enabled();
    }

    /// 載入植被並加進幀流程（在地形之後）。
    pub fn add_vegetation(
        &mut self,
        mut settings: crate::vegetation::VegetationSettings,
    ) -> Result<()> {
        settings.apply_tuning(&self.settings.tuning.vegetation);
        self.terrain_feature
            .load_forest_floor(&self.gpu, &settings.baked_dir)?;
        let veg = crate::vegetation::VegetationFeature::new(
            &self.gpu,
            &self.shared,
            &self.targets,
            &self.terrain_gpu,
            settings,
        )?;
        for (id, why) in &veg.rejected {
            eprintln!("植被：排除 {id}（{why}）");
        }
        self.features.push(Box::new(veg));
        Ok(())
    }

    /// Close-up preset: 0.4 m from a sunlit leaf cluster of the broadleaf tree nearest
    /// to `base`. Needs one rendered frame so the trees exist; `None` without vegetation.
    pub fn closeup_camera(&self, base: &Camera) -> Option<Camera> {
        let (eye, target) = self
            .features
            .iter()
            .find_map(|f| f.closeup(&self.gpu, base.position, self.settings.sun_dir()))?;
        let mut camera = *base;
        camera.position = eye;
        camera.look_at(target);
        Some(camera)
    }

    /// Explicit offline sequence diagnostics; never used by normal frames.
    pub fn capture_target(
        &self,
        around: glam::Vec3,
        layer: u32,
        species: &str,
    ) -> Option<crate::frame::VegetationTarget> {
        self.features
            .iter()
            .find_map(|f| f.capture_target(&self.gpu, around, layer, species))
    }
    pub fn synchronize_statistics(&mut self) {
        for f in &mut self.features {
            f.sync_stats(&self.gpu);
        }
    }
    /// 目前使用的 EV100（自動曝光開啟時會變動）。
    pub fn current_ev(&self) -> f32 {
        self.current_ev
    }

    /// 各 feature 上一幀的統計。
    pub fn stats(&self) -> Vec<(String, f64)> {
        let mut out = vec![("ev100".to_owned(), self.current_ev as f64)];
        self.terrain_feature.stats(&mut out);
        for f in &self.features {
            f.stats(&mut out);
        }
        out
    }

    pub fn last_view(&self) -> Option<&ViewState> {
        self.last_view.as_ref()
    }

    pub fn resize(&mut self, size: (u32, u32)) {
        if size == self.targets.size || size.0 == 0 || size.1 == 0 {
            return;
        }
        self.targets = Targets::new(&self.gpu.device, size);
        self.air.resize(&self.gpu, &self.targets, &self.terrain_gpu);
        if let Some(w) = &mut self.water {
            w.resize(&self.gpu, &self.targets, &self.terrain_gpu);
        }
        self.atmosphere
            .resize(&self.gpu, &self.targets, self.air.view());
        self.taa = crate::taa::Taa::new(&self.gpu, &self.targets);
        self.gi = crate::gi::Gi::new(&self.gpu, &self.shared, &self.targets);
        self.last_view = None;
        self.tonemap.resize(&self.gpu, &self.targets);
        self.auto_exposure.resize(&self.gpu, &self.targets);
        self.terrain_feature.resize(&self.gpu, &self.targets);
        for f in &mut self.features {
            f.resize(&self.gpu, &self.targets);
        }
    }

    fn frame_uniforms(
        &self,
        camera: &Camera,
        view: &ViewState,
        time: f32,
        jitter: [f32; 2],
    ) -> FrameUniforms {
        let (w, h) = self.targets.size;
        let s = &self.settings;
        let t = &s.tuning;
        let fog_base = t.haze.base_height_m.unwrap_or(self.terrain_gpu.min_height);
        let mist_wind = t.mist.wind_dir_deg.to_radians().sin_cos();
        FrameUniforms {
            view: view.view.to_cols_array_2d(),
            proj: view.proj.to_cols_array_2d(),
            view_proj: view.view_proj.to_cols_array_2d(),
            inv_view_proj: (view.view.inverse() * view.proj.inverse()).to_cols_array_2d(),
            camera_pos: camera.position.extend(camera.near).to_array(),
            sun_dir: view.sun_dir.extend(t.sun.illuminance).to_array(),
            resolution: [w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32],
            exposure: [
                1.0 / (1.2 * 2f32.powf(self.current_ev)),
                self.current_ev,
                time,
                self.frame_index as f32,
            ],
            fog: [
                t.haze.density_per_km * 1e-3,
                1.0 / t.haze.scale_height_m.max(1.0),
                fog_base,
                t.haze.max_opacity,
            ],
            world: [
                self.terrain_gpu.extent,
                s.ground_altitude_km,
                self.terrain_gpu.meters_per_texel,
                self.terrain_gpu.size as f32,
            ],
            camera_forward: camera.forward().extend(camera.fov_y).to_array(),
            unjittered_view_proj: (camera.proj(w as f32 / h as f32) * view.view).to_cols_array_2d(),
            prev_view_proj: self
                .last_view
                .as_ref()
                .map_or(camera.proj(w as f32 / h as f32) * view.view, |v| {
                    v.camera.proj(w as f32 / h as f32) * v.view
                })
                .to_cols_array_2d(),
            canopy: [
                crate::forest_proxy::GEOMETRY_FADE_START,
                crate::forest_proxy::GEOMETRY_FADE_END,
                if self.shared.proxy_enabled {
                    crate::forest_proxy::PROXY_FADE_START
                } else {
                    0.0
                },
                if self.shared.proxy_enabled {
                    crate::forest_proxy::PROXY_FADE_END
                } else {
                    0.0
                },
            ],
            clouds: [
                f32::from(t.clouds.enabled),
                t.clouds.base_m,
                t.clouds.depth_m.max(50.0),
                t.clouds.density_per_km * 1e-3,
            ],
            taa: [jitter[0], jitter[1], self.prev_time, f32::from(t.taa)],
            trail: self.terrain_gpu.trail.gpu(),
            zone: [
                self.terrain_gpu.base_elevation,
                t.weather.wetness.clamp(0.0, 1.0),
                t.debug_view as u32 as f32,
                t.mist.outside_belt,
            ],
            cloud_shape: [
                self.cloud_offset[0] as f32,
                self.cloud_offset[1] as f32,
                t.clouds.erosion,
                t.clouds.shadow_strength.clamp(0.0, 1.0),
            ],
            valley: [
                if t.valley_fog.enabled {
                    t.valley_fog.density_per_km.max(0.0) * 1e-3
                } else {
                    0.0
                },
                self.terrain_gpu.min_height + t.valley_fog.top_m,
                t.valley_fog.soft_m.max(1.0),
                t.valley_fog.billow_m,
            ],
            valley2: [
                self.valley_offset[0] as f32,
                self.valley_offset[1] as f32,
                1.0 / t.valley_fog.billow_scale_m.max(50.0),
                t.valley_fog.self_shadow.clamp(0.0, 1.0),
            ],
            mist: [
                if t.mist.enabled {
                    t.mist.density_per_km.max(0.0) * 1e-3
                } else {
                    0.0
                },
                t.mist.height_m.max(1.0),
                t.mist.windward.clamp(0.0, 1.0),
                t.mist.patchiness.clamp(0.0, 1.0),
            ],
            cloud_profile: [
                t.clouds.base_variation_m.max(0.0),
                t.clouds.base_softness_m.max(1.0),
                0.0,
                0.0,
            ],
            volume: [
                self.terrain_gpu.min_height,
                self.terrain_gpu.max_height,
                t.volume.reach_m.clamp(500.0, 32000.0),
                t.volume.steps.clamp(16, 128) as f32,
            ],
            mist2: [
                mist_wind.1,
                mist_wind.0,
                1.0 / t.mist.scale_m.max(20.0),
                self.mist_drift as f32,
            ],
        }
    }

    /// 錄製並送出一幀，輸出到 `output`（格式 `format`，通常是 sRGB）。
    pub fn render(
        &mut self,
        camera: &Camera,
        output: &wgpu::TextureView,
        format: wgpu::TextureFormat,
    ) {
        self.render_with(camera, output, format, None);
    }

    /// 同 [`Self::render`]，tonemap 之後再呼叫 `overlay`（同一個 encoder，計時一併列入）。
    pub fn render_with(
        &mut self,
        camera: &Camera,
        output: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        overlay: Option<Overlay<'_>>,
    ) {
        let tuning = self.settings.tuning;
        self.shared
            .set_cloud_coverage(&self.gpu, tuning.clouds.coverage);
        self.atmosphere.set_params(
            &self.gpu,
            tuning.atmosphere.rayleigh.max(0.0),
            tuning.atmosphere.mie.max(0.0),
            tuning.sun.tint(),
        );
        for f in &mut self.features {
            f.tune(&self.gpu, &tuning);
        }
        if tuning.exposure.auto {
            self.auto_exposure.poll(tuning.exposure.compensation);
            if let Some(t) = self.auto_exposure.target {
                // 逐幀趨近（以幀計而非時間，headless 可重現）。
                self.current_ev += (t - self.current_ev) * 0.12;
            }
        } else {
            self.current_ev = tuning.exposure.ev100;
        }
        let (w, h) = self.targets.size;
        let aspect = w as f32 / h as f32;
        let sun_dir = self.settings.sun_dir();
        let view_m = camera.view();
        let mut proj = camera.proj(aspect);
        let jitter = if tuning.taa {
            crate::taa::jitter(self.frame_index)
        } else {
            [0.0; 2]
        };
        let jitter = [jitter[0] / w as f32, jitter[1] / h as f32];
        proj.z_axis.x -= 2.0 * jitter[0];
        proj.z_axis.y += 2.0 * jitter[1];
        let time = self.settings.fixed_time_step.map_or_else(
            || self.start.elapsed().as_secs_f32(),
            |dt| self.frame_index as f32 * dt,
        );
        let dt = if self.frame_index == 0 {
            0.0
        } else {
            (time - self.prev_time).clamp(0.0, 0.25)
        };
        let cloud_wind = tuning.clouds.wind();
        let previous = self
            .last_view
            .as_ref()
            .map_or(camera.proj(aspect) * view_m, |v| {
                v.camera.proj(aspect) * v.view
            });
        let cut = self.last_view.as_ref().is_none_or(|v| {
            v.camera.position.distance(camera.position) > 10.0
                || v.camera.forward().dot(camera.forward()) < 0.7
        });
        let view_proj = proj * view_m;
        let cascades = fit_cascades(camera, aspect, sun_dir, &tuning.shadow);
        let view = ViewState {
            camera: *camera,
            size: (w, h),
            view: view_m,
            proj,
            view_proj,
            frustum: frustum_planes(&view_proj),
            cascades,
            sun_dir,
            frame_index: self.frame_index,
        };
        let q = &self.gpu.queue;
        q.write_buffer(
            &self.shared.frame_buffer,
            0,
            bytemuck::bytes_of(&self.frame_uniforms(camera, &view, time, jitter)),
        );
        q.write_buffer(
            &self.shared.shadow_buffer,
            0,
            bytemuck::bytes_of(&shadow_uniforms(&cascades, &tuning.shadow)),
        );
        self.tonemap.ensure_format(&self.gpu, format);

        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        self.timer.begin_frame();
        let mut features = std::mem::take(&mut self.features);
        {
            let mut ctx = FrameCtx {
                gpu: &self.gpu,
                shared: &self.shared,
                targets: &self.targets,
                view: &view,
                encoder: &mut encoder,
                timer: &mut self.timer,
                shadow_cleared: [false; SHADOW_CASCADES],
                opaque_cleared: false,
            };
            self.atmosphere.compute(&mut ctx);
            self.terrain_feature.prepare(&mut ctx);
            for f in &mut features {
                f.prepare(&mut ctx);
            }
            for c in 0..SHADOW_CASCADES as u32 {
                self.terrain_feature.shadow(&mut ctx, c);
                for f in &mut features {
                    f.shadow(&mut ctx, c);
                }
                if !ctx.shadow_cleared[c as usize] {
                    drop(ctx.begin_shadow("shadow:clear", c));
                }
            }
            let terrain_prepass = self.settings.terrain_depth_prepass && !features.is_empty();
            if terrain_prepass {
                drop(ctx.begin_opaque("opaque:clear"));
                self.terrain_feature.depth(&mut ctx);
            } else {
                self.terrain_feature.opaque(&mut ctx);
            }
            for f in &mut features {
                f.opaque(&mut ctx);
            }
            self.terrain_feature.proxy(&mut ctx);
            if terrain_prepass {
                self.terrain_feature.opaque(&mut ctx);
            }
            if !ctx.opaque_cleared {
                drop(ctx.begin_opaque("opaque:clear"));
            }
            self.gi.record(&mut ctx, &tuning.gi, cut, jitter);
            if let Some(w) = &self.water {
                w.record(&mut ctx, &tuning.water);
            }
            self.air.record(&mut ctx, &tuning.air);
            self.atmosphere.composite(&mut ctx);
            if tuning.debug_view == crate::tuning::DebugView::Overdraw {
                for f in &features {
                    f.debug_overdraw(&mut ctx);
                }
            }
            self.taa.record(
                &mut ctx,
                previous,
                jitter,
                [
                    1.0 / (1.2 * 2f32.powf(self.current_ev)),
                    time - self.prev_time,
                    if tuning.clouds.enabled {
                        tuning.clouds.base_m + tuning.clouds.depth_m / 3.0
                    } else {
                        0.0
                    },
                    cloud_wind[0] * dt,
                    cloud_wind[1] * dt,
                ],
                tuning.taa && tuning.debug_view != crate::tuning::DebugView::Overdraw,
                cut,
            );
            if tuning.exposure.auto && tuning.debug_view != crate::tuning::DebugView::Overdraw {
                self.auto_exposure.record(&mut ctx, self.current_ev);
            }
            self.tonemap.run(
                &mut ctx,
                output,
                format,
                [
                    tuning.exposure.contrast,
                    tuning.exposure.saturation,
                    f32::from(tuning.debug_view == crate::tuning::DebugView::Overdraw),
                ],
            );
            if let Some(overlay) = overlay {
                overlay(&mut ctx, output);
            }
        }
        self.features = features;
        self.timer.resolve(&mut encoder);
        self.gpu.queue.submit([encoder.finish()]);
        self.timer.after_submit();
        self.frame_index += 1;
        self.last_view = Some(view);
        self.prev_time = time;
        // 風的位移在提交後才前進：下一幀看到的是「這一幀 + dt」。
        let wrap = |v: &mut f64, add: f32, period: f64| *v = (*v + add as f64).rem_euclid(period);
        let tile = crate::clouds::FIELD_TILE_M as f64;
        wrap(&mut self.cloud_offset[0], cloud_wind[0] * dt, tile);
        wrap(&mut self.cloud_offset[1], cloud_wind[1] * dt, tile);
        let flow = tuning.valley_fog.flow_dir_deg.to_radians().sin_cos();
        let flow_step = tuning.valley_fog.flow_speed * dt;
        wrap(&mut self.valley_offset[0], flow.1 * flow_step, tile);
        wrap(&mut self.valley_offset[1], flow.0 * flow_step, tile);
        wrap(&mut self.mist_drift, tuning.mist.drift_speed * dt, tile);
    }

    /// 讀回上一幀 GPU 算出的天空環境光（阻塞；除錯與測試用）。
    pub fn read_sky_lighting(&self) -> crate::uniforms::SkyLighting {
        let device = &self.gpu.device;
        let size = size_of::<crate::uniforms::SkyLighting>() as u64;
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sky-readback"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(&self.shared.sky_buffer, 0, &staging, 0, size);
        self.gpu.queue.submit([enc.finish()]);
        staging.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        let out = {
            let view = staging
                .slice(..)
                .get_mapped_range()
                .expect("map sky buffer");
            *bytemuck::from_bytes(&view)
        };
        staging.unmap();
        out
    }

    /// 非阻塞地收集 GPU 計時結果。
    pub fn poll_timings(&mut self, wait: bool) -> bool {
        let poll = if wait {
            wgpu::PollType::wait_indefinitely()
        } else {
            wgpu::PollType::Poll
        };
        let _ = self.gpu.device.poll(poll);
        self.timer.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh_eval(sky: &crate::uniforms::SkyLighting, n: Vec3) -> Vec3 {
        let y = [
            0.282095,
            0.488603 * n.y,
            0.488603 * n.z,
            0.488603 * n.x,
            1.092548 * n.x * n.y,
            1.092548 * n.y * n.z,
            0.315392 * (3.0 * n.z * n.z - 1.0),
            1.092548 * n.x * n.z,
            0.546274 * (n.x * n.x - n.y * n.y),
        ];
        (0..9).fold(Vec3::ZERO, |a, i| {
            a + Vec3::from_slice(&sky.sh[i][..3]) * y[i]
        })
    }

    /// 端到端：在真的 GPU 上渲染一幀（沒有 adapter 時略過），檢查天空光照的物理量級。
    #[test]
    fn renders_frame_with_plausible_sky_lighting() {
        let Ok(gpu) = Gpu::headless() else {
            eprintln!("沒有 GPU，略過");
            return;
        };
        let t = forest_terrain::generate(&forest_terrain::TerrainParams {
            size: 256,
            ..Default::default()
        });
        let mut r = Renderer::new(gpu, (320, 180), &t, RenderSettings::default()).unwrap();
        let tex = r.gpu().device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 320,
                height: 180,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        let cam = crate::CameraPreset::Mid.camera(&t);
        for _ in 0..3 {
            r.render(&cam, &view, wgpu::TextureFormat::Rgba8UnormSrgb);
            r.poll_timings(true);
        }
        let sky = r.read_sky_lighting();
        let up = sh_eval(&sky, Vec3::Z);
        let down = sh_eval(&sky, -Vec3::Z);
        let sun = Vec3::from_slice(&sky.sun_illuminance[..3]);
        eprintln!("E_sky(up) = {up:?} lux, E(down) = {down:?}, E_sun = {sun:?}");
        // 晴天：天空漫射 5k~40k lux，偏藍；地面直射日光 50k~120k lux，偏暖。
        assert!((5_000.0..40_000.0).contains(&up.y), "天空照度 {up:?}");
        assert!(up.z > up.x, "天空光應偏藍");
        assert!((50_000.0..120_000.0).contains(&sun.y), "日光 {sun:?}");
        assert!(sun.x > sun.z, "穿過大氣的日光應偏暖");
        // 朝下的面只收到地面反射：不超過水平面總照度（天空 + 直射）的 25%（地面 albedo 遠低於此）。
        let horizontal = up.y + sun.y * r.settings.sun_dir().z;
        assert!(
            down.y < 0.25 * horizontal,
            "地面反射 {down:?} vs {horizontal}"
        );
        assert!(r.timer().last().total_ms > 0.0 || !r.timer().enabled());
        assert!(
            r.stats()
                .iter()
                .any(|(k, v)| k == "terrain_nodes_main" && *v > 0.0)
        );
    }
}
