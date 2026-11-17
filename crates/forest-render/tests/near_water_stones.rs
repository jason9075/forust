//! Small GPU fixture exercising the production scatter on a tilted, wet bed.
use bytemuck::Zeroable;
use forest_render::{Gpu, shaders, vegetation::gpu_types::*};
use wgpu::util::DeviceExt;

#[test]
fn wet_bed_stones_follow_flow_depth_and_support() {
    let gpu = Gpu::headless().expect("stone scatter requires GPU");
    let d = &gpu.device;
    let src = shaders::veg_scatter()
        + r#"
@group(0) @binding(14) var<storage,read_write> output:array<vec4<f32>>;
@compute @workgroup_size(1) fn probe(@builtin(global_invocation_id) id:vec3<u32>) {
 let s=eval_site(LAYER_GROUND,0u,0u,vec2<f32>(0.0),id.x);
 output[id.x*2u]=vec4<f32>(s.p,s.height,s.scale);
 output[id.x*2u+1u]=vec4<f32>(s.ground_normal,select(0.0,1.0,s.ok));
}
"#;
    let module = shaders::module(d, "near-water-scatter-test", &src);
    let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("probe"),
        compilation_options: Default::default(),
        cache: None,
    });
    let buffer = |bytes: &[u8], usage| {
        d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytes,
            usage,
        })
    };
    let mut params = ScatterParamsGpu::zeroed();
    params.layers[2] = LayerInfoGpu {
        species_count: 1,
        cells: 88,
        capacity: 8768,
        target_density: 7.5,
        ..Default::default()
    };
    params.tile_size = 32.0;
    params.extent = 64.0;
    params.m_per_texel = 1.0;
    params.texels = 64.0;
    params.trail = [1000.0, 1000.0, 1.0, 1.0];
    let uniform = buffer(bytemuck::bytes_of(&params), wgpu::BufferUsages::UNIFORM);
    let sp = SpeciesGpu {
        asset: 0,
        layer: 2,
        weight: 1.0,
        clump_scale: 6.0,
        moist_lo: 0.7,
        moist_hi: 1.0,
        elev_lo: -1000.0,
        elev_hi: 1000.0,
        elev_fade: 100.0,
        height: 0.6,
        bank_class: 1,
        ..SpeciesGpu::zeroed()
    };
    let species = buffer(bytemuck::bytes_of(&sp), wgpu::BufferUsages::STORAGE);
    let texture = |f: &dyn Fn(u32, u32) -> [f32; 4]| {
        let t = d.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut data = Vec::new();
        for y in 0..64 {
            for x in 0..64 {
                data.push(f(x, y));
            }
        }
        gpu.queue.write_texture(
            t.as_image_copy(),
            bytemuck::cast_slice(&data),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(64 * 16),
                rows_per_image: None,
            },
            t.size(),
        );
        t
    };
    let height = texture(&|x, _| [1.0 + x as f32 * 0.1, 0.0, 0.0, 0.0]);
    let zero = texture(&|_, _| [0.0; 4]);
    let aux = texture(&|_, _| [1.0, 0.0, 0.0, 0.0]);
    let trail = texture(&|_, _| [20.0, 0.0, 0.0, 0.0]);
    let banks = texture(&|_, _| [1.0, 0.0, 1.0, 0.0]);
    let water = texture(&|_, _| [0.2, 0.1, 0.0, 0.0]);
    let views: Vec<_> = [&height, &zero, &aux, &trail, &zero, &banks, &water]
        .iter()
        .map(|t| t.create_view(&Default::default()))
        .collect();
    let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let size = 88 * 88 * 32;
    let out = d.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let read = d.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut entries = vec![
        wgpu::BindGroupEntry {
            binding: 0,
            resource: uniform.as_entire_binding(),
        },
        wgpu::BindGroupEntry {
            binding: 2,
            resource: species.as_entire_binding(),
        },
        wgpu::BindGroupEntry {
            binding: 7,
            resource: wgpu::BindingResource::Sampler(&sampler),
        },
        wgpu::BindGroupEntry {
            binding: 14,
            resource: out.as_entire_binding(),
        },
    ];
    for (binding, view) in [4, 5, 6, 9, 11, 12, 13].iter().zip(&views) {
        entries.push(wgpu::BindGroupEntry {
            binding: *binding,
            resource: wgpu::BindingResource::TextureView(view),
        });
    }
    let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    });
    let run = |depth: f32, speed: f32, cascade: f32| {
        for (t, v) in [
            (&water, [depth, speed, 0.0, 0.0]),
            (&banks, [1.0, 0.0, 1.0, cascade]),
        ] {
            let data = vec![v; 64 * 64];
            gpu.queue.write_texture(
                t.as_image_copy(),
                bytemuck::cast_slice(&data),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(64 * 16),
                    rows_per_image: None,
                },
                t.size(),
            );
        }
        let mut e = d.create_command_encoder(&Default::default());
        {
            let mut pass = e.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(88 * 88, 1, 1);
        }
        e.copy_buffer_to_buffer(&out, 0, &read, 0, size);
        gpu.queue.submit([e.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        d.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let rows: Vec<[f32; 4]> =
            bytemuck::cast_slice(&read.slice(..).get_mapped_range().unwrap()).to_vec();
        read.unmap();
        rows.as_chunks::<2>()
            .0
            .iter()
            .filter(|p| p[1][3] > 0.5)
            .map(|p| {
                // Plane anchoring remains at/below the bed, never on the water surface.
                assert!(
                    p[0][2] <= 1.0 + p[0][0] * 0.1 + 0.002,
                    "floating root: {:?}",
                    p[0]
                );
                assert!(p[1][2] > 0.99, "stone failed to follow bed slope");
                p[0][3]
            })
            .collect::<Vec<_>>()
    };
    let slow = run(0.2, 0.1, 0.0);
    let fast = run(0.2, 2.0, 0.0);
    let cascade = run(0.2, 0.1, 1.0);
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
    println!(
        "slow {} mean {}, fast {} mean {}, cascade {}",
        slow.len(),
        mean(&slow),
        fast.len(),
        mean(&fast),
        cascade.len()
    );
    assert!(slow.len() > 300 && fast.len() > slow.len());
    assert!(mean(&fast) > mean(&slow) * 1.5 && mean(&cascade) > mean(&slow) * 1.5);
    assert!(
        run(0.61, 2.0, 1.0).is_empty(),
        "deep water must have no near-bed stones"
    );
}
