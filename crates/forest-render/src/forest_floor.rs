//! 林床材質：四層（落葉、腐植土、苔蘚、小徑）的貼圖陣列，地形著色器以隨機位移取樣
//! 消除平鋪感並依高度混合。`baked/ground.*` 不存在時用 `floor_gen` 的程序化備援。
use crate::floor_gen;
use crate::gpu::Gpu;
use anyhow::Result;
use bytemuck::{Pod, Zeroable};
use std::path::Path;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    /// 每層一次平鋪涵蓋的公尺數（落葉、土、苔、小徑）。
    tile_m: [f32; 4],
    /// x = 法線強度，y = 覆蓋率量測半徑（`FOREST_COVER_DEBUG=公尺`，0 = 關），
    /// z = 遠景地表材質一次平鋪的公尺數（0 = 沒有遠景材質），
    /// w = 空地灌叢實例持續繪製到的距離（公尺；0 = 沒有植被）。
    controls: [f32; 4],
}
/// Bind group, its parameter buffer and the parameters it holds.
type Bound = (wgpu::BindGroup, wgpu::Buffer, Params);

pub(crate) struct ForestFloor {
    pub layout: wgpu::BindGroupLayout,
    pub group: wgpu::BindGroup,
    params: wgpu::Buffer,
    current: Params,
}
impl ForestFloor {
    pub fn new(gpu: &Gpu) -> Self {
        let d = &gpu.device;
        let mut entries = vec![wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }];
        for binding in 1..=3 {
            entries.push(wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            });
        }
        // 7, 8: far-view terrain materials (meadow, bamboo grass, rock, scree):
        // base colour and normal arrays from `baked/far-ground.fground`.
        for binding in 7..=8 {
            entries.push(wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            });
        }
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: 6,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2Array,
                multisampled: false,
            },
            count: None,
        });
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: 5,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        });
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: 4,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        });
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("forest-floor"),
            entries: &entries,
        });
        let (group, params, current) = Self::procedural(gpu, &layout);
        Self {
            layout,
            group,
            params,
            current,
        }
    }

    /// 程序化備援：四層各自在執行緒上產生後上傳。
    fn procedural(gpu: &Gpu, layout: &wgpu::BindGroupLayout) -> Bound {
        let layers: Vec<floor_gen::LayerMips> = std::thread::scope(|s| {
            let jobs: Vec<_> = (0..floor_gen::LAYERS)
                .map(|l| s.spawn(move || floor_gen::generate(l)))
                .collect();
            jobs.into_iter()
                .map(|j| j.join().expect("floor_gen"))
                .collect()
        });
        let mips = layers[0].base.len() as u32;
        let make = |label, format, pick: fn(&floor_gen::LayerMips) -> &Vec<Vec<u8>>| {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: floor_gen::SIZE as u32,
                    height: floor_gen::SIZE as u32,
                    depth_or_array_layers: floor_gen::LAYERS as u32,
                },
                mip_level_count: mips,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            for (layer, data) in layers.iter().enumerate() {
                for (level, bytes) in pick(data).iter().enumerate() {
                    let size = (floor_gen::SIZE >> level) as u32;
                    write_level(
                        gpu,
                        &texture,
                        layer as u32,
                        level as u32,
                        bytes,
                        size,
                        1,
                        size,
                    );
                }
            }
            array_view(&texture)
        };
        let base = make("floor-base", wgpu::TextureFormat::Rgba8UnormSrgb, |l| {
            &l.base
        });
        let normal = make("floor-normal", wgpu::TextureFormat::Rgba8Unorm, |l| {
            &l.normal
        });
        let arhm = make("floor-arhm", wgpu::TextureFormat::Rgba8Unorm, |l| &l.arhm);
        Self::bind(
            gpu,
            layout,
            [&base, &normal, &arhm],
            None,
            Params {
                tile_m: [floor_gen::TILE_M; 4],
                controls: [1.0, cover_debug(), 0.0, 0.0],
            },
        )
    }

    /// A 軌烘焙的 `ground.fground`：三個四層 BC 貼圖陣列，直接從 mmap 串流上傳。
    fn baked(
        gpu: &Gpu,
        layout: &wgpu::BindGroupLayout,
        path: &Path,
        far: Option<&(Vec<wgpu::TextureView>, f32)>,
    ) -> Result<Bound> {
        let (views, tile_size_m) = Self::upload(gpu, path)?;
        Ok(Self::bind(
            gpu,
            layout,
            [&views[0], &views[1], &views[2]],
            far.map(|(v, _)| [&v[0], &v[1]]),
            Params {
                // USD metadata defines metres per repeat; all four baked layers share it.
                tile_m: [tile_size_m; 4],
                controls: [1.0, cover_debug(), far.map_or(0.0, |(_, t)| *t), 0.0],
            },
        ))
    }

    /// Upload one `.fground` (four layers, three channel arrays); returns the
    /// views and the shared metres per repeat.
    fn upload(gpu: &Gpu, path: &Path) -> Result<(Vec<wgpu::TextureView>, f32)> {
        use forest_asset::ground::{GROUND_CHANNELS, GROUND_LAYERS, MappedGround};
        let err = |e: forest_asset::AssetError| anyhow::anyhow!("{}: {e}", path.display());
        let map = MappedGround::open(path).map_err(err)?;
        let view = map.view().map_err(err)?;
        let h = *view.header();
        let formats = [
            wgpu::TextureFormat::Bc7RgbaUnormSrgb,
            wgpu::TextureFormat::Bc5RgUnorm,
            wgpu::TextureFormat::Bc7RgbaUnorm,
        ];
        let mut views = Vec::new();
        for channel in 0..GROUND_CHANNELS {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("floor-baked"),
                size: wgpu::Extent3d {
                    width: h.resolution,
                    height: h.resolution,
                    depth_or_array_layers: GROUND_LAYERS,
                },
                mip_level_count: h.mip_count,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: formats[channel as usize],
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            for layer in 0..GROUND_LAYERS {
                for level in 0..h.mip_count {
                    let mip = view.mip(layer, channel, level).map_err(err)?;
                    let blocks = mip.width.div_ceil(4);
                    write_level(
                        gpu,
                        &texture,
                        layer,
                        level,
                        mip.bytes,
                        blocks * 4,
                        16 / 4,
                        blocks,
                    );
                }
            }
            views.push(array_view(&texture));
        }
        gpu.queue.submit([]);
        Ok((views, h.tile_size_m))
    }

    fn bind(
        gpu: &Gpu,
        layout: &wgpu::BindGroupLayout,
        views: [&wgpu::TextureView; 3],
        far: Option<[&wgpu::TextureView; 2]>,
        p: Params,
    ) -> Bound {
        // Without far materials the shader never samples bindings 7/8
        // (controls.z = 0); bind a 1x1 four-layer placeholder.
        let placeholder = far.is_none().then(|| {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("far-ground-placeholder"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 4,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            array_view(&texture)
        });
        let far = far.unwrap_or_else(|| {
            let v = placeholder.as_ref().expect("placeholder");
            [v, v]
        });
        let params = gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("forest-floor"),
                contents: bytemuck::bytes_of(&p),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
        let overlay = floor_gen::leaf_overlay();
        let overlay_texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("floor-leaf-overlay"),
            size: wgpu::Extent3d {
                width: floor_gen::SIZE as u32,
                height: floor_gen::SIZE as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: overlay.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (level, bytes) in overlay.iter().enumerate() {
            let size = (floor_gen::SIZE >> level) as u32;
            write_level(gpu, &overlay_texture, 0, level as u32, bytes, size, 1, size);
        }
        let overlay_view = overlay_texture.create_view(&Default::default());
        // Three renderer-local maps in one array: sRGB bytes, normal, AO/roughness/height.
        // Sampled as UNORM; only the colour layer is decoded in WGSL.
        let needle = floor_gen::needle_litter();
        let needle_texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("conifer-litter"),
            size: wgpu::Extent3d {
                width: floor_gen::SIZE as u32,
                height: floor_gen::SIZE as u32,
                depth_or_array_layers: 3,
            },
            mip_level_count: needle.base.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (layer, maps) in [&needle.base, &needle.normal, &needle.arhm]
            .iter()
            .enumerate()
        {
            for (level, bytes) in maps.iter().enumerate() {
                let size = (floor_gen::SIZE >> level) as u32;
                write_level(
                    gpu,
                    &needle_texture,
                    layer as u32,
                    level as u32,
                    bytes,
                    size,
                    1,
                    size,
                );
            }
        }
        let needle_view = array_view(&needle_texture);
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("forest-floor-repeat"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 16,
            ..Default::default()
        });
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("forest-floor"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(views[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(views[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(views[2]),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&needle_view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(far[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(far[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&overlay_view),
                },
            ],
        });
        (group, params, p)
    }

    /// Distance to which open-clearing shrub instances stay drawn; the terrain's
    /// painted shrub clumps take over beyond it (T45).
    pub fn set_open_site_reach(&mut self, gpu: &Gpu, metres: f32) {
        if self.current.controls[3] != metres {
            self.current.controls[3] = metres;
            gpu.queue
                .write_buffer(&self.params, 0, bytemuck::bytes_of(&self.current));
        }
    }

    /// 有 `baked/ground.fground` 且支援 BC 就換成烘焙材質；否則維持程序化備援。
    pub fn load(&mut self, gpu: &Gpu, baked: &Path) -> Result<()> {
        let path = baked.join("ground.fground");
        if !path.exists()
            || !gpu
                .features
                .contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
        {
            eprintln!("forest floor: procedural fallback");
            return Ok(());
        }
        // Far-view terrain materials are optional; same container format.
        let far_path = baked.join("far-ground.fground");
        let far = if far_path.exists() {
            match Self::upload(gpu, &far_path) {
                Ok(far) => {
                    eprintln!("far ground: {}", far_path.display());
                    Some(far)
                }
                Err(e) => {
                    eprintln!("far ground: procedural ({e})");
                    None
                }
            }
        } else {
            None
        };
        match Self::baked(gpu, &self.layout, &path, far.as_ref()) {
            Ok((group, params, mut current)) => {
                current.controls[3] = self.current.controls[3];
                gpu.queue
                    .write_buffer(&params, 0, bytemuck::bytes_of(&current));
                self.group = group;
                self.params = params;
                self.current = current;
                eprintln!("forest floor: {}", path.display());
            }
            Err(e) => eprintln!("forest floor: procedural fallback ({e})"),
        }
        Ok(())
    }
}

/// 覆蓋率量測：30 m 內、小徑以外的地面塗成洋紅，比較有 / 無植被的洋紅像素數。
fn cover_debug() -> f32 {
    // 值是量測半徑（公尺）；不是數字時用 30 m。
    std::env::var("FOREST_COVER_DEBUG").map_or(0.0, |v| v.parse().unwrap_or(30.0))
}

fn array_view(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    })
}

/// 上傳一層一級：`extent` 為實體邊長（BC 為 4 的倍數），每列 `rows` 個區塊列、每單位 `unit_bytes × 4` bytes。
#[allow(clippy::too_many_arguments)]
fn write_level(
    gpu: &Gpu,
    texture: &wgpu::Texture,
    layer: u32,
    level: u32,
    bytes: &[u8],
    extent: u32,
    unit_bytes: u32,
    rows: u32,
) {
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: level,
            origin: wgpu::Origin3d {
                x: 0,
                y: 0,
                z: layer,
            },
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(rows * unit_bytes * 4),
            rows_per_image: Some(rows),
        },
        wgpu::Extent3d {
            width: extent,
            height: extent,
            depth_or_array_layers: 1,
        },
    );
}
