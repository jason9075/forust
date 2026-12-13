//! wgpu instance / adapter / device 建立。

use anyhow::{Context, Result};

/// 渲染器需要、且本專案假設可用的 native feature（Vulkan 桌面 GPU）。
pub const REQUIRED_FEATURES: wgpu::Features = wgpu::Features::FLOAT32_FILTERABLE;

/// 有就開、沒有也能跑的 feature。後續 pass（GPU 散佈、cluster LOD）會用到其中幾個。
/// 植被 pass 需要的 feature（BC 貼圖、texture binding array、indirect count）。
pub const VEGETATION_FEATURES: wgpu::Features = wgpu::Features::TEXTURE_COMPRESSION_BC
    .union(wgpu::Features::TEXTURE_BINDING_ARRAY)
    .union(wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING)
    .union(wgpu::Features::MULTI_DRAW_INDIRECT_COUNT)
    .union(wgpu::Features::INDIRECT_FIRST_INSTANCE)
    .union(wgpu::Features::SHADER_DRAW_INDEX);

pub fn optional_features() -> wgpu::Features {
    wgpu::Features::TIMESTAMP_QUERY
        | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS
        | wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES
        | wgpu::Features::DEPTH_CLIP_CONTROL
        | wgpu::Features::MULTI_DRAW_INDIRECT_COUNT
        | wgpu::Features::INDIRECT_FIRST_INSTANCE
        | wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
        | wgpu::Features::SUBGROUP
        | wgpu::Features::SHADER_INT64
        | wgpu::Features::SHADER_INT64_ATOMIC_MIN_MAX
        | wgpu::Features::IMMEDIATES
        | wgpu::Features::TEXTURE_COMPRESSION_BC
        | wgpu::Features::TEXTURE_BINDING_ARRAY
        | wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING
        | wgpu::Features::SHADER_DRAW_INDEX
        | wgpu::Features::PRIMITIVE_INDEX
}

/// GPU 裝置與佇列。所有 pass 共用。
pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub features: wgpu::Features,
}

impl Gpu {
    /// 只開 Vulkan 後端的 instance。
    pub fn create_instance() -> wgpu::Instance {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::VULKAN;
        wgpu::Instance::new(desc)
    }

    /// 建立裝置。視窗模式傳入 surface 以挑選可呈現的 adapter。
    pub fn new(instance: wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<Self> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: surface,
            apply_limit_buckets: false,
        }))
        .context("找不到 Vulkan adapter")?;

        let available = adapter.features();
        anyhow::ensure!(
            available.contains(REQUIRED_FEATURES),
            "adapter 缺少必要 feature: {:?}",
            REQUIRED_FEATURES - available
        );
        let features = REQUIRED_FEATURES | (optional_features() & available);

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("forest-device"),
            required_features: features,
            required_limits: adapter.limits(),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        }))
        .context("request_device 失敗")?;

        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            features,
        })
    }

    /// 無視窗（headless / 測試）。
    pub fn headless() -> Result<Self> {
        Self::new(Self::create_instance(), None)
    }

    pub fn adapter_name(&self) -> String {
        let info = self.adapter.get_info();
        format!("{} ({:?})", info.name, info.backend)
    }
}
