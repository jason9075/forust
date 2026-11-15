//! Drive the actual vertex pose across a continuous approach on a real GPU.
use super::{
    gpu_types::*,
    library::{InnerTransform, VegMaterialGpu, VegVertex},
};
use crate::{Gpu, shaders, uniforms::FrameUniforms};
use bytemuck::Zeroable;
use wgpu::util::DeviceExt;

#[test]
fn approaching_vegetation_never_grows_from_zero_scale() {
    let Ok(gpu) = Gpu::headless() else {
        return;
    };
    let d = &gpu.device;
    let source = shaders::veg_draw_with_voxels(1, 1)
        + r#"
@group(3) @binding(0) var<storage,read_write> heights:array<f32>;
@compute @workgroup_size(64) fn temporal_probe(@builtin(global_invocation_id) id:vec3<u32>) {
 let p=pose(0u,id.x,0u);heights[id.x]=p.world.z;
}"#;
    let module = shaders::module(d, "actual-vertex-temporal-contract", &source);
    let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("temporal_probe"),
        compilation_options: Default::default(),
        cache: None,
    });
    let storage = |bytes: &[u8]| {
        d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytes,
            usage: wgpu::BufferUsages::STORAGE,
        })
    };
    let frame = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::bytes_of(&FrameUniforms::zeroed()),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let vertices = storage(bytemuck::bytes_of(&VegVertex {
        position: [0.0, 0.0, 1.0],
        normal: 0,
        tangent: 0,
        uv: [0.0; 2],
        misc: 0,
    }));
    let instances: Vec<_> = (0..192)
        .map(|i| {
            let f = (i % 64) as f32 / 63.0;
            let dist = match i / 64 {
                0 => 50.0 - 32.0 * f,
                1 => 28.0 - 18.0 * f,
                _ => 2600.0 - 600.0 * f,
            };
            VegInstanceGpu {
                position: [dist, 0.0, 0.0],
                scale: 1.0,
                yaw: 0.0,
                asset: i / 64,
                tint: 0,
                rank: 0.4,
                terrain_normal: 0,
            }
        })
        .collect();
    let instances = storage(bytemuck::cast_slice(&instances));
    let visible = storage(bytemuck::cast_slice(&(0..192u32).collect::<Vec<_>>()));
    let materials = storage(bytemuck::bytes_of(&VegMaterialGpu::zeroed()));
    let assets = storage(bytemuck::cast_slice(&[1u32, 2, 0].map(|layer| {
        VegAssetGpu {
            height: 1.0,
            crown_radius: 1.0,
            layer,
            voxel_bucket: u32::MAX,
            ..Default::default()
        }
    })));
    let pass = storage(bytemuck::bytes_of(&DrawPassGpu {
        fade: [20.0, 48.0, 12.0, 26.0],
        wind: [0.0, 0.0, 0.0, 2600.0],
        command_base: [0; 4],
        shadow_fade: [0.0; 4],
    }));
    let info = storage(bytemuck::bytes_of(&DrawInfoGpu {
        visible_first: 0,
        inner_first: 0,
        inner_count: 1,
        bucket: 0,
    }));
    let inner = storage(bytemuck::bytes_of(&InnerTransform::zeroed()));
    let output = d.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 768,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let read = d.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 768,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let bind = |group, entries: Vec<(u32, &wgpu::Buffer)>| {
        d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(group),
            entries: &entries
                .into_iter()
                .map(|(binding, b)| wgpu::BindGroupEntry {
                    binding,
                    resource: b.as_entire_binding(),
                })
                .collect::<Vec<_>>(),
        })
    };
    let metadata = storage(bytemuck::cast_slice(&vec![
        [63_u32 | (255 << 22), 0, 0, 0];
        192
    ]));
    let bg0 = bind(0, vec![(0, &frame)]);
    let bg1 = bind(
        1,
        vec![
            (0, &vertices),
            (1, &instances),
            (2, &visible),
            (3, &materials),
            (4, &assets),
            (7, &pass),
            (8, &info),
            (9, &inner),
            (12, &metadata),
        ],
    );
    let bg2 = bind(2, vec![]);
    let bg3 = bind(3, vec![(0, &output)]);
    let mut e = d.create_command_encoder(&Default::default());
    {
        let mut p = e.begin_compute_pass(&Default::default());
        p.set_pipeline(&pipeline);
        for (i, bg) in [&bg0, &bg1, &bg2, &bg3].into_iter().enumerate() {
            p.set_bind_group(i as u32, bg, &[]);
        }
        p.dispatch_workgroups(3, 1, 1);
    }
    e.copy_buffer_to_buffer(&output, 0, &read, 0, 768);
    gpu.queue.submit([e.finish()]);
    read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    d.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let view = read.slice(..).get_mapped_range().unwrap();
    let values: &[f32] = bytemuck::cast_slice(&view);
    for (layer, samples) in values.chunks(64).enumerate() {
        let near = samples[63];
        assert!(near > 0.9);
        assert!(
            samples.iter().all(|s| (*s - near).abs() < 1e-4),
            "layer {layer}: actual posed world height changes while approaching: {samples:?}"
        );
    }
}
