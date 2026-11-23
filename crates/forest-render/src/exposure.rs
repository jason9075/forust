//! 自動曝光：GPU 測光（中央加權對數平均）→ 非同步讀回 → CPU 逐幀平滑調整 EV100。

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::frame::{FrameCtx, Targets};
use crate::gpu::Gpu;
use crate::shaders;

const IDLE: u8 = 0;
const COPIED: u8 = 1;
const MAPPING: u8 = 2;
const MAPPED: u8 = 3;

/// 目標平均亮度（pre-exposed 線性值；經 ACES 約為中灰）。
pub const KEY: f32 = 0.21;
// Dawn under a canopy needs EV 6–10; the former daylight floor crushed it.
pub const EV_MIN: f32 = 6.0;
pub const EV_MAX: f32 = 16.0;

/// 由測得的平均 log2 亮度（在 `ev_metered` 下 pre-exposed）算出目標 EV。
pub fn target_ev(ev_metered: f32, avg_log2: f32, compensation: f32) -> f32 {
    (ev_metered + avg_log2 - KEY.log2() - compensation).clamp(EV_MIN, EV_MAX)
}

// Keep resolved sky gaps off the filmic shoulder in high-contrast forests.
// The ordinary middle-grey meter remains authoritative within 0.85 EV, so a
// small sky opening cannot crush a dawn canopy. Open mountain views, whose
// bright tail is already below this HDR level, retain their original exposure.
/// T47: how far (EV) visible sky gaps may hold a forest interior below the
/// middle-grey meter. The reference forest photos sit ~1.5 EV below our fully
/// adapted under-canopy frames while their understorey/canopy contrast matches;
/// T24's 0.85 EV kept interiors near middle grey (too bright, washed green).
pub const FOREST_ADAPT_LIMIT_EV: f32 = 1.2;

fn highlight_target_ev(
    ev_metered: f32,
    avg_log2: f32,
    bright: f32,
    coverage: f32,
    compensation: f32,
) -> f32 {
    let base = target_ev(ev_metered, avg_log2, compensation);
    if !bright.is_finite() || bright <= 0.0 || !coverage.is_finite() {
        return base;
    }
    let highlight = ev_metered + (bright / 1.5).log2();
    let amount = ((coverage - 0.02) / 0.03).clamp(0.0, 1.0);
    let amount = amount * amount * (3.0 - 2.0 * amount);
    (base + (highlight - base).clamp(0.0, FOREST_ADAPT_LIMIT_EV) * amount).clamp(EV_MIN, EV_MAX)
}

pub struct AutoExposure {
    pipeline: wgpu::ComputePipeline,
    bind_group: wgpu::BindGroup,
    meter: wgpu::Buffer,
    staging: wgpu::Buffer,
    state: Arc<AtomicU8>,
    metered_ev: f32,
    pending_ev: f32,
    /// 最近一次讀回的目標 EV。
    pub target: Option<f32>,
}

impl AutoExposure {
    pub fn new(gpu: &Gpu, targets: &Targets) -> Self {
        let device = &gpu.device;
        let module = shaders::module(device, "exposure", &shaders::exposure());
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("auto-exposure"),
            layout: None,
            module: &module,
            entry_point: Some("meter_main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let meter = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("exposure-meter"),
            size: 16,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("exposure-staging"),
            size: 16,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = Self::make_bg(device, &pipeline, targets, &meter);
        Self {
            pipeline,
            bind_group,
            meter,
            staging,
            state: Arc::new(AtomicU8::new(IDLE)),
            metered_ev: 0.0,
            pending_ev: 0.0,
            target: None,
        }
    }

    fn make_bg(
        device: &wgpu::Device,
        pipeline: &wgpu::ComputePipeline,
        targets: &Targets,
        meter: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("auto-exposure"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&targets.resolved_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: meter.as_entire_binding(),
                },
            ],
        })
    }

    pub fn resize(&mut self, gpu: &Gpu, targets: &Targets) {
        self.bind_group = Self::make_bg(&gpu.device, &self.pipeline, targets, &self.meter);
    }

    /// 在大氣合成之後、tonemap 之前呼叫。`ev` 為本幀使用的 EV100。
    pub fn record(&mut self, ctx: &mut FrameCtx, ev: f32) {
        {
            let mut pass = ctx.begin_compute("auto-exposure");
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        if self.state.load(Ordering::Acquire) == IDLE {
            ctx.encoder
                .copy_buffer_to_buffer(&self.meter, 0, &self.staging, 0, 16);
            self.pending_ev = ev;
            self.state.store(COPIED, Ordering::Release);
        }
    }

    /// 每幀開始時呼叫（需要有人 poll device）。回傳新讀到的目標 EV。
    pub fn poll(&mut self, compensation: f32) -> Option<f32> {
        match self.state.load(Ordering::Acquire) {
            COPIED => {
                self.metered_ev = self.pending_ev;
                self.state.store(MAPPING, Ordering::Release);
                let st = self.state.clone();
                self.staging
                    .slice(..)
                    .map_async(wgpu::MapMode::Read, move |r| {
                        st.store(if r.is_ok() { MAPPED } else { IDLE }, Ordering::Release);
                    });
                None
            }
            MAPPED => {
                let avg = self.staging.slice(..).get_mapped_range().ok().map(|v| {
                    let values = bytemuck::cast_slice::<u8, f32>(&v);
                    [values[0], values[1], values[2]]
                });
                self.staging.unmap();
                self.state.store(IDLE, Ordering::Release);
                let t = avg
                    .filter(|a| a[0].is_finite())
                    .map(|a| highlight_target_ev(self.metered_ev, a[0], a[1], a[2], compensation));
                if t.is_some() {
                    self.target = t;
                }
                t
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bright_tail_preserves_open_views_and_bounds_forest_adaptation() {
        let average = KEY.log2();
        assert_eq!(highlight_target_ev(13.0, average, 0.9, 1.0, 0.0), 13.0);
        assert!(
            (highlight_target_ev(10.0, average, 3.0, 1.0, 0.0)
                - (10.0 + (3.0f32 / 1.5).log2().min(FOREST_ADAPT_LIMIT_EV)))
            .abs()
                < 1e-5
        );
        // Exposure invariance: the same physical scene metered one EV lower.
        assert!(
            (highlight_target_ev(9.0, average + 1.0, 6.0, 1.0, 0.0)
                - highlight_target_ev(10.0, average, 3.0, 1.0, 0.0))
            .abs()
                < 1e-5
        );
        assert_eq!(highlight_target_ev(8.0, average, f32::NAN, 1.0, 0.0), 8.0);
        assert_eq!(
            highlight_target_ev(10.0, average, 8.0, 0.001, 0.0),
            10.0,
            "an isolated sun/glint sample must not darken the whole forest"
        );
    }

    #[test]
    fn target_ev_moves_toward_key() {
        // 量到正好是 KEY → EV 不變。
        assert!((target_ev(13.0, KEY.log2(), 0.0) - 13.0).abs() < 1e-5);
        // 太暗（低 2 stop）→ EV 降 2（曝光增加）。
        assert!((target_ev(13.0, KEY.log2() - 2.0, 0.0) - 11.0).abs() < 1e-5);
        // A dawn forest must be allowed to expose below the former daylight floor.
        assert!((target_ev(10.0, KEY.log2() - 1.5, 0.0) - 8.5).abs() < 1e-5);
        assert!((target_ev(10.0, KEY.log2(), 1.5) - 8.5).abs() < 1e-5);
        assert_eq!(target_ev(10.0, -100.0, 0.0), EV_MIN);
        // 夾在範圍內。
        assert_eq!(target_ev(13.0, 20.0, 0.0), EV_MAX);
    }
}
