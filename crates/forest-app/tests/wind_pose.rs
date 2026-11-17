//! Exercise production pose: current/previous time and the rotated shading frame.
use bytemuck::Zeroable;
use forest_render::{
    Gpu, shaders,
    uniforms::FrameUniforms,
    vegetation::{
        gpu_types::*,
        library::{InnerTransform, VegMaterialGpu, VegVertex},
    },
};
use glam::Vec3;
use wgpu::util::DeviceExt;

#[test]
fn animated_pose_keeps_normal_tangent_and_previous_position_consistent() {
    let gpu = Gpu::headless().expect("wind pose regression requires a GPU");
    let d = &gpu.device;
    let source = shaders::veg_draw_with_voxels(1, 1)
        + r#"
@group(3) @binding(0) var<storage,read_write> result:array<vec4<f32>>;
@compute @workgroup_size(1) fn pose_probe() {
 for(var i=0u;i<3u;i++) {
  let p=pose(i,0u,0u);
  result[i*4u]=vec4<f32>(p.world,1.0);
  result[i*4u+1u]=vec4<f32>(p.world_prev,1.0);
  result[i*4u+2u]=vec4<f32>(p.normal,1.0);
  result[i*4u+3u]=p.tangent;
 }
}
"#;
    let source = if let Ok(path) = std::env::var("FOREST_WIND_SOURCE") {
        let production = include_str!("../../forest-render/src/shaders/veg_draw.wgsl")
            .replace("TEXTURE_COUNT", "1");
        assert!(source.contains(&production));
        source.replace(
            &production,
            &std::fs::read_to_string(path)
                .unwrap()
                .replace("TEXTURE_COUNT", "1"),
        )
    } else {
        source
    };
    let module = shaders::module(d, "production-wind-pose", &source);
    let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("pose_probe"),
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
    let mut frame = FrameUniforms::zeroed();
    frame.exposure[2] = 9.0;
    frame.taa[2] = 9.0 - 1.0 / 60.0;
    let uniform = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::bytes_of(&frame),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });
    let vertex = storage(bytemuck::cast_slice(
        &[[0.2, 0.1, 0.7], [0.4, 0.1, 0.7], [0.2, 0.3, 0.7]].map(|position| VegVertex {
            position,
            normal: 0,
            tangent: 32767,
            uv: [0.0; 2],
            misc: 64 << 16,
        }),
    ));
    let instance = storage(bytemuck::bytes_of(&VegInstanceGpu {
        position: [0.0; 3],
        scale: 1.0,
        yaw: 0.4,
        asset: 0,
        tint: 0,
        rank: 0.31,
        terrain_normal: 0,
    }));
    let visible = storage(bytemuck::cast_slice(&[0u32]));
    let material = storage(bytemuck::bytes_of(&VegMaterialGpu {
        flags: 4,
        ..VegMaterialGpu::zeroed()
    }));
    let asset = storage(bytemuck::bytes_of(&VegAssetGpu {
        height: 1.0,
        crown_radius: 1.0,
        layer: 2,
        lod_count: 1,
        voxel_bucket: INVALID,
        ..Default::default()
    }));
    let pass = storage(bytemuck::bytes_of(&DrawPassGpu {
        fade: [0.0; 4],
        wind: [0.8, 0.6, 1.0, 2600.0],
        command_base: [0; 4],
        shadow_fade: [0.0; 4],
    }));
    let info = storage(bytemuck::bytes_of(&DrawInfoGpu {
        visible_first: 0,
        inner_first: 0,
        inner_count: 1,
        bucket: 0,
    }));
    let inner = storage(bytemuck::bytes_of(&InnerTransform::identity()));
    let metadata = storage(bytemuck::cast_slice(&[0u32; 4]));
    let out = d.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 192,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let read = d.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 192,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let bind = |i, entries: Vec<(u32, &wgpu::Buffer)>| {
        d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(i),
            entries: &entries
                .iter()
                .map(|(binding, b)| wgpu::BindGroupEntry {
                    binding: *binding,
                    resource: b.as_entire_binding(),
                })
                .collect::<Vec<_>>(),
        })
    };
    let groups = [
        bind(0, vec![(0, &uniform)]),
        bind(
            1,
            vec![
                (0, &vertex),
                (1, &instance),
                (2, &visible),
                (3, &material),
                (4, &asset),
                (7, &pass),
                (8, &info),
                (9, &inner),
                (12, &metadata),
            ],
        ),
        bind(2, vec![]),
        bind(3, vec![(0, &out)]),
    ];
    let run = || {
        let mut e = d.create_command_encoder(&Default::default());
        {
            let mut c = e.begin_compute_pass(&Default::default());
            c.set_pipeline(&pipeline);
            for (i, g) in groups.iter().enumerate() {
                c.set_bind_group(i as u32, g, &[]);
            }
            c.dispatch_workgroups(1, 1, 1);
        }
        e.copy_buffer_to_buffer(&out, 0, &read, 0, 192);
        gpu.queue.submit([e.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        d.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let values: Vec<[f32; 4]> =
            bytemuck::cast_slice(&read.slice(..).get_mapped_range().unwrap()).to_vec();
        read.unmap();
        values
    };
    let now = run();
    let v = |rows: &[[f32; 4]], i: usize| Vec3::from_slice(&rows[i][..3]);
    let normal = v(&now, 2);
    let tangent = v(&now, 3);
    let edge_a = v(&now, 4) - v(&now, 0);
    let edge_b = v(&now, 8) - v(&now, 0);
    frame.exposure[2] = frame.taa[2];
    gpu.queue
        .write_buffer(&uniform, 0, bytemuck::bytes_of(&frame));
    let previous = run();
    for i in 0..3 {
        assert!(
            v(&now, i * 4 + 1).distance(v(&previous, i * 4)) < 1e-6,
            "motion vector must use the exact previous pose"
        );
    }
    assert!(
        v(&now, 0).distance(v(&previous, 0)) > 1e-5,
        "test must exercise a moving pose"
    );
    println!(
        "normal/edge dot: {}, {}; previous pose matches current pose at the previous time",
        normal.dot(edge_a),
        normal.dot(edge_b)
    );
    assert!(
        normal.dot(edge_a).abs() < 1e-6 && normal.dot(edge_b).abs() < 1e-6,
        "animated normal must follow the card"
    );
    assert!((normal.length() - 1.0).abs() < 1e-5 && (tangent.length() - 1.0).abs() < 1e-5);
    assert!(normal.dot(tangent).abs() < 1e-5);
}
