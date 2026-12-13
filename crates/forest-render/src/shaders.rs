//! WGSL 原始碼組裝。新 pass 的 shader 前面接上 [`FRAME_PRELUDE`] 即可使用共用 group(0)。

/// 共用型別與數學（無 binding）。
pub const COMMON_TYPES: &str = concat!(
    include_str!("shaders/common_types.wgsl"),
    include_str!("shaders/near_water_stones.wgsl")
);
/// 大氣常數與參數化（無 binding）。
pub const ATMOSPHERE_COMMON: &str = include_str!("shaders/atmosphere_common.wgsl");
/// 共用型別 + `@group(0)` frame bindings + 陰影 / 環境光函式。
pub const FRAME_PRELUDE: &str = concat!(
    include_str!("shaders/common_types.wgsl"),
    include_str!("shaders/near_water_stones.wgsl"),
    include_str!("shaders/atmosphere_common.wgsl"),
    include_str!("shaders/frame_bindings.wgsl"),
    include_str!("shaders/clouds.wgsl"),
    include_str!("shaders/canopy_common.wgsl"),
);

pub fn atmosphere_luts() -> String {
    [
        COMMON_TYPES,
        ATMOSPHERE_COMMON,
        include_str!("shaders/atmosphere_luts.wgsl"),
    ]
    .concat()
}

pub fn sky() -> String {
    [FRAME_PRELUDE, include_str!("shaders/sky.wgsl")].concat()
}

const MICRO_RELIEF: &str = include_str!("shaders/micro_relief.wgsl");

pub fn terrain() -> String {
    [
        FRAME_PRELUDE,
        &format!(
            "const SHADOW_GRID_N:u32={}u;\nconst FAR_CROWN_START:f32={:?};\nconst MICRO_RELIEF_DEBUG:bool={};\n",
            crate::terrain::SHADOW_GRID_N,
            crate::terrain::FAR_CROWN_START,
            std::env::var_os("FOREST_MICRO_RELIEF_DEBUG").is_some()
        ),
        include_str!("shaders/terrain_reconstruction.wgsl"),
        MICRO_RELIEF,
        include_str!("shaders/terrain.wgsl"),
    ]
    .concat()
}

/// 植被共用型別（無 binding）。
pub const VEG_COMMON: &str = include_str!("shaders/veg_common.wgsl");

pub fn veg_scatter() -> String {
    [
        COMMON_TYPES,
        VEG_COMMON,
        include_str!("shaders/terrain_reconstruction.wgsl"),
        MICRO_RELIEF,
        include_str!("shaders/veg_scatter.wgsl"),
    ]
    .concat()
}

/// Offline species census (lod-viewer distribution map): the scatter plus a counting entry point.
pub fn veg_census() -> String {
    veg_scatter() + include_str!("shaders/veg_census.wgsl")
}

pub fn veg_cull() -> String {
    [
        COMMON_TYPES,
        VEG_COMMON,
        MICRO_RELIEF,
        include_str!("shaders/veg_cull.wgsl"),
    ]
    .concat()
}

pub fn veg_hiz() -> String {
    include_str!("shaders/veg_hiz.wgsl").to_owned()
}

/// `texture_count` 為 binding array 長度（至少 1）。
pub fn veg_draw(texture_count: u32) -> String {
    veg_draw_with_voxels(texture_count, 1)
}

pub fn veg_draw_with_voxels(texture_count: u32, voxel_count: u32) -> String {
    [
        "enable wgpu_binding_array;\nenable draw_index;\n",
        &format!(
            "const FLOOR_DETAIL_DEBUG:bool={};\n",
            std::env::var_os("FOREST_DETAIL_DEBUG").is_some()
        ),
        FRAME_PRELUDE,
        VEG_COMMON,
        include_str!("shaders/veg_draw.wgsl"),
        include_str!("shaders/veg_voxel.wgsl"),
    ]
    .concat()
    .replace("TEXTURE_COUNT", &texture_count.max(1).to_string())
    .replace("VOXEL_COUNT", &voxel_count.max(1).to_string())
}

/// M7 visibility buffer rasterization + single-pass deferred vegetation shading.
pub fn veg_vis(texture_count: u32) -> String {
    [
        "enable wgpu_binding_array;\nenable draw_index;\nenable primitive_index;\n",
        &format!(
            "const FLOOR_DETAIL_DEBUG:bool={};\n",
            std::env::var_os("FOREST_DETAIL_DEBUG").is_some()
        ),
        FRAME_PRELUDE,
        VEG_COMMON,
        include_str!("shaders/veg_draw.wgsl"),
        include_str!("shaders/veg_vis.wgsl"),
    ]
    .concat()
    .replace("TEXTURE_COUNT", &texture_count.max(1).to_string())
}

pub fn water() -> String {
    [
        FRAME_PRELUDE,
        include_str!("shaders/terrain_reconstruction.wgsl"),
        include_str!("shaders/water.wgsl"),
    ]
    .concat()
}

pub fn air() -> String {
    [FRAME_PRELUDE, include_str!("shaders/air.wgsl")].concat()
}

pub fn gi() -> String {
    [FRAME_PRELUDE, include_str!("shaders/gi.wgsl")].concat()
}

pub fn gi_canopy(voxel_count: u32) -> String {
    [
        "enable wgpu_binding_array;\n",
        FRAME_PRELUDE,
        VEG_COMMON,
        include_str!("shaders/gi_canopy.wgsl"),
    ]
    .concat()
    .replace("VOXEL_COUNT", &voxel_count.max(1).to_string())
}

pub fn exposure() -> String {
    include_str!("shaders/exposure.wgsl").to_owned()
}

/// Copies the opaque targets into the vegetation MSAA targets.
pub fn veg_msaa_load() -> String {
    include_str!("shaders/veg_msaa_load.wgsl").to_string()
}

/// Resolves the vegetation MSAA targets back to the opaque targets.
pub fn veg_msaa_resolve() -> String {
    include_str!("shaders/veg_msaa_resolve.wgsl").to_string()
}

pub fn voxel_resolve() -> String {
    [
        COMMON_TYPES,
        include_str!("shaders/canopy_common.wgsl"),
        include_str!("shaders/voxel_resolve.wgsl"),
    ]
    .concat()
}

pub fn taa() -> String {
    include_str!("shaders/taa.wgsl").to_owned()
}

pub fn tonemap() -> String {
    include_str!("shaders/tonemap.wgsl").to_owned()
}

/// 以 `prelude + body` 建立 shader module。
pub fn module(device: &wgpu::Device, label: &str, source: &str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    })
}

/// 測試用：以 naga 計算 WGSL struct 的大小與各欄位 (名稱, offset)。
#[cfg(test)]
pub(crate) fn wgsl_struct_layout(src: &str, name: &str) -> (u32, Vec<(String, u32)>) {
    use wgpu::naga;
    let module = naga::front::wgsl::parse_str(src).expect("WGSL 解析失敗");
    let mut layouter = naga::proc::Layouter::default();
    layouter.update(module.to_ctx()).unwrap();
    for (h, ty) in module.types.iter() {
        if ty.name.as_deref() == Some(name)
            && let naga::TypeInner::Struct { members, span } = &ty.inner
        {
            let m = members
                .iter()
                .map(|m| (m.name.clone().unwrap_or_default(), m.offset))
                .collect();
            assert_eq!(layouter[h].size, *span);
            return (*span, m);
        }
    }
    panic!("找不到 WGSL struct {name}");
}

#[cfg(test)]
mod tests {
    use wgpu::naga;

    fn validate(name: &str, src: &str) {
        let module = naga::front::wgsl::parse_str(src)
            .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(src)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(src)));
    }

    #[test]
    fn bark_recolour_preserves_dark_fissures_and_never_lifts_calibrated_luminance() {
        let Ok(gpu) = crate::gpu::Gpu::headless() else {
            return;
        };
        // Execute the actual production helper in isolation. Asset BC7 audits
        // cannot catch a renderer reintroducing a gain or a dark-texel floor.
        let draw = include_str!("shaders/veg_draw.wgsl");
        let start = draw.find("fn bark_reflectance(").unwrap();
        let end = start + draw[start..].find("\n}").unwrap() + 2;
        let source = format!(
            "{}\n{}\n{}",
            super::COMMON_TYPES,
            &draw[start..end],
            r#"
@group(0) @binding(0) var<storage, read_write> result:array<vec4<f32>>;
@compute @workgroup_size(64)
fn audit_bark(@builtin(local_invocation_index) i:u32) {
    let colours=array<vec3<f32>,4>(vec3<f32>(0.126,0.078,0.030),
        vec3<f32>(0.075),vec3<f32>(0.001,0.002,0.003),vec3<f32>(0.0));
    let c=bark_reflectance(colours[i/16u],f32(i%16u)/15.0);
    result[i]=vec4<f32>(c,luminance(c));
}
"#
        );
        let d = &gpu.device;
        let module = super::module(d, "bark-reflectance-audit", &source);
        let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: None,
            module: &module,
            entry_point: Some("audit_bark"),
            compilation_options: Default::default(),
            cache: None,
        });
        let output = d.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 1024,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback = d.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 1024,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: output.as_entire_binding(),
            }],
        });
        let mut encoder = d.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &readback, 0, 1024);
        gpu.queue.submit([encoder.finish()]);
        readback.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        d.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let bytes = readback.slice(..).get_mapped_range().unwrap();
        let rows: &[[f32; 4]] = bytemuck::cast_slice(&bytes);
        let source_y = [
            0.126 * 0.2126 + 0.078 * 0.7152 + 0.030 * 0.0722,
            0.075,
            0.001 * 0.2126 + 0.002 * 0.7152 + 0.003 * 0.0722,
            0.0,
        ];
        for (i, row) in rows.iter().enumerate() {
            assert!(row.iter().all(|x| x.is_finite() && *x >= 0.0));
            assert!(
                row[3] <= source_y[i / 16] * 0.86 + 1e-7,
                "bark gain/floor: {row:?}"
            );
        }
        assert!(rows[15][3] > rows[0][3] * 1.5, "mottling lost its contrast");
        assert!(
            rows[15][0] / rows[15][2] < 2.0,
            "bark remains yellow/orange"
        );
        assert!(rows[48..].iter().all(|row| *row == [0.0; 4]));
    }

    #[test]
    fn terrain_height_and_derivatives_match_cpu_reconstruction() {
        let Ok(gpu) = crate::gpu::Gpu::headless() else {
            return;
        };
        let source = format!(
            "{}\n{}\n{}\n{}",
            super::COMMON_TYPES,
            super::MICRO_RELIEF,
            include_str!("shaders/terrain_reconstruction.wgsl"),
            r#"
@group(0) @binding(0) var heights:texture_2d<f32>;
@group(0) @binding(1) var<storage,read_write> result:array<vec4<f32>>;
@compute @workgroup_size(8)
fn audit(@builtin(local_invocation_index) i:u32) {
    let p=array<vec2<f32>,8>(vec2<f32>(0.0),vec2<f32>(0.25,0.75),
        vec2<f32>(1.0,1.0),vec2<f32>(1.999,1.4),vec2<f32>(2.001,1.4),
        vec2<f32>(2.8,2.2),vec2<f32>(3.0),vec2<f32>(1.5,0.0));
    result[i]=vec4<f32>(c1_reconstruct(heights,p[i]),terrain_parent_height(heights,p[i]));
    let moisture=f32(i)*0.11;
    let wet=select(0.0,0.03, i==6u);
    let world = p[i]*1439.0 - vec2<f32>(11.1,2.5);
    let tread = array<f32, 8>(0.0,0.55,0.80,1.05,1.55,2.20,2.55,2.85);
    let distances = array<f32, 8>(13.0,15.0,17.0,14.0,18.0,16.0,19.0,27.25);
    let cfg=MicroRelief(vec4<f32>(0.42,0.17,0.04,0.24),
        vec4<f32>(1.7,2.25,0.48,mix(0.05f,0.012f,0.65f)));
    let band=micro_height(world,tread[i],moisture,wet,cfg);
    let peak=micro_peak(cfg);
    let packed=pack4x8snorm(vec4<f32>(band/peak,0.0));
    result[i+8u]=vec4<f32>(band,micro_root_offset(vec3<f32>(0.0),packed,vec3<f32>(distances[i],0.0,0.0),
        vec2<f32>(peak*cfg.shape.x,cfg.shape.y/3.0)));
}
"#
        );
        let d = &gpu.device;
        let tex = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("c1-test"),
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let values = [
            0.0f32, 3.0, -1.0, 7.0, 2.0, 2.5, 4.0, 9.0, 1.0, 6.0, 8.0, 10.0, -2.0, 0.0, 4.0, 12.0,
        ];
        gpu.queue.write_texture(
            tex.as_image_copy(),
            bytemuck::cast_slice(&values),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(16),
                rows_per_image: Some(4),
            },
            tex.size(),
        );
        let module = super::module(d, "c1-contract", &source);
        let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: None,
            module: &module,
            entry_point: Some("audit"),
            compilation_options: Default::default(),
            cache: None,
        });
        let output = d.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 256,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback = d.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 256,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let view = tex.create_view(&Default::default());
        let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: output.as_entire_binding(),
                },
            ],
        });
        let mut encoder = d.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &readback, 0, 256);
        gpu.queue.submit([encoder.finish()]);
        readback.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        d.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let bytes = readback.slice(..).get_mapped_range().unwrap();
        let rows: &[[f32; 4]] = bytemuck::cast_slice(&bytes);
        assert!(
            (rows[1][3] - 1.625).abs() < 0.0001,
            "fine patch failed to return to its exact parent triangle"
        );
        for (row, (x, y)) in rows.iter().zip([
            (0.0, 0.0),
            (0.25, 0.75),
            (1.0, 1.0),
            (1.999, 1.4),
            (2.001, 1.4),
            (2.8, 2.2),
            (3.0, 3.0),
            (1.5, 0.0),
        ]) {
            let expected = forest_terrain::reconstruction::sample_c1_gradient(&values, 4, x, y);
            for j in 0..3 {
                assert!(
                    (row[j] - expected[j]).abs() < 0.0001,
                    "CPU/GPU C1 mismatch at {x},{y}: {row:?} vs {expected:?}"
                );
            }
        }
        for (i, (row, p)) in rows[8..]
            .iter()
            .zip([
                (0.0, 0.0),
                (0.25, 0.75),
                (1.0, 1.0),
                (1.999, 1.4),
                (2.001, 1.4),
                (2.8, 2.2),
                (3.0, 3.0),
                (1.5, 0.0),
            ])
            .enumerate()
        {
            let p = glam::Vec2::new(p.0, p.1) * 1439.0 - glam::Vec2::new(11.1, 2.5);
            let f = i as f32;
            let wet = if i == 6 { 0.03 } else { 0.0 };
            let cfg = crate::micro_relief::MicroReliefGpu::new(crate::tuning::MicroReliefTuning {
                litter_m: 0.42,
                moss_m: 0.17,
                trail_m: 0.04,
                shoulder_m: 0.24,
                gain: 1.7,
                wavelength_m: 2.25,
                persistence: 0.48,
                bank_buffer: 0.65,
            });
            let tread = [0.0, 0.55, 0.80, 1.05, 1.55, 2.20, 2.55, 2.85][i];
            let heights = crate::micro_relief::micro_height(p, tread, f * 0.11, wet, cfg);
            for (wgsl, rust) in row.iter().zip(heights.to_array()) {
                assert!(
                    (wgsl - rust).abs() < 0.00015,
                    "micro band at {p}: {wgsl} != {rust}"
                );
            }
            let mut packed = [0; 4];
            for (slot, h) in packed.iter_mut().zip(heights.to_array()) {
                *slot = (h / cfg.peak() * 127.0).round() as i8 as u8;
            }
            let distance = [13.0, 15.0, 17.0, 14.0, 18.0, 16.0, 19.0, 27.25][i];
            let eye = glam::Vec3::X * distance;
            let rust = crate::micro_relief::root_offset(
                glam::Vec3::ZERO,
                u32::from_le_bytes(packed),
                eye,
                cfg,
            );
            assert!(
                (row[3] - rust).abs() < 0.00001,
                "root offset at {p}: {} != {rust}",
                row[3]
            );
        }
    }

    #[test]
    fn shaders_validate() {
        validate("atmosphere_luts", &super::atmosphere_luts());
        validate("sky", &super::sky());
        validate("water", &super::water());
        validate("terrain", &super::terrain());
        validate("veg-msaa-load", &super::veg_msaa_load());
        validate("veg-msaa-resolve", &super::veg_msaa_resolve());
        validate("tonemap", &super::tonemap());
        validate("exposure", &super::exposure());
        validate("taa", &super::taa());
        validate("voxel_resolve", &super::voxel_resolve());
        validate("gi", &super::gi());
        validate("gi_canopy", &super::gi_canopy(56));
        validate("veg_scatter", &super::veg_scatter());
        validate("veg_census", &super::veg_census());
        validate("veg_cull", &super::veg_cull());
        validate("veg_hiz", &super::veg_hiz());
        validate("veg_draw", &super::veg_draw(58));
        validate("veg_vis", &super::veg_vis(58));
    }

    /// The terrain main pass tests `Equal` against the depth prepass; every
    /// pipeline built from `vs_main` must therefore emit an invariant position.
    #[test]
    fn terrain_prepass_position_is_invariant() {
        let src = super::terrain();
        let module = naga::front::wgsl::parse_str(&src).unwrap();
        let entry = module
            .entry_points
            .iter()
            .find(|e| e.name == "vs_main")
            .expect("terrain vs_main");
        let result = entry.function.result.as_ref().expect("vs_main result");
        let naga::TypeInner::Struct { members, .. } = &module.types[result.ty].inner else {
            panic!("vs_main must return a struct");
        };
        assert!(
            members.iter().any(|m| matches!(
                m.binding,
                Some(naga::Binding::BuiltIn(naga::BuiltIn::Position {
                    invariant: true
                }))
            )),
            "terrain vs_main position lost @invariant: Equal depth can drop pixels"
        );
    }
}
