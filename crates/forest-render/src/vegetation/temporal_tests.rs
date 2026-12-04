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

/// `view_lod` of one asset on the production WGSL, sampled every 5 cm from 0.1 m:
/// (level, coverage, level it fades from, distance).
fn lod_ladder(asset: &str, budget: f32) -> Option<Vec<[f32; 4]>> {
    let gpu = Gpu::headless().ok()?;
    let d = &gpu.device;
    const SAMPLES: u64 = 2048;
    let source = shaders::veg_draw_with_voxels(1, 1)
        + &format!(
            r#"
@group(3) @binding(0) var<storage,read_write> ladder:array<vec4<f32>>;
@compute @workgroup_size(64) fn ladder_probe(@builtin(global_invocation_id) id:vec3<u32>) {{
 var a:VegAsset;
 {asset}
 var inst:VegInstance;inst.scale=1.0;
 let dist=0.1+f32(id.x)*0.05;
 // Camera far outside the crown: the leaf-only fine level of a canopy tree stays off.
 ladder[id.x]=vec4<f32>(view_lod(a,inst,vec3<f32>(500.0,0.0,0.0),1247.0,dist,{budget:.1}),dist);
}}"#
        );
    let module = shaders::module(d, "lod-ladder", &source);
    let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("ladder_probe"),
        compilation_options: Default::default(),
        cache: None,
    });
    let buffer = |usage| {
        d.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: SAMPLES * 16,
            usage,
            mapped_at_creation: false,
        })
    };
    let output = buffer(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
    let read = buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ);
    let groups: Vec<_> = (0..4)
        .map(|group| {
            d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(group),
                entries: &if group == 3 {
                    vec![wgpu::BindGroupEntry {
                        binding: 0,
                        resource: output.as_entire_binding(),
                    }]
                } else {
                    vec![]
                },
            })
        })
        .collect();
    let mut e = d.create_command_encoder(&Default::default());
    {
        let mut p = e.begin_compute_pass(&Default::default());
        p.set_pipeline(&pipeline);
        for (i, bg) in groups.iter().enumerate() {
            p.set_bind_group(i as u32, bg, &[]);
        }
        p.dispatch_workgroups(SAMPLES as u32 / 64, 1, 1);
    }
    e.copy_buffer_to_buffer(&output, 0, &read, 0, SAMPLES * 16);
    gpu.queue.submit([e.finish()]);
    read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    d.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let view = read.slice(..).get_mapped_range().unwrap();
    Some(bytemuck::cast_slice::<u8, [f32; 4]>(&view).to_vec())
}

/// Every level change starts from zero coverage against the fully shown
/// previous level; returns the levels in order and where each first appears.
fn assert_continuous(states: &[[f32; 4]]) -> Vec<(u32, f32)> {
    let mut first = vec![(states[0][0] as u32, states[0][3])];
    for pair in states.windows(2) {
        let (before, after) = (pair[0], pair[1]);
        if before[0] == after[0] {
            assert!(
                (after[1] - before[1]).abs() < 0.08,
                "coverage jumps inside a level: {before:?} -> {after:?}"
            );
        } else {
            assert!(
                before[1] > 0.99 && after[1] < 0.01 && after[2] == before[0],
                "level change is not a fade from the shown level: {before:?} -> {after:?}"
            );
            first.push((after[0] as u32, after[3]));
        }
    }
    first
}

/// The camera LOD ladder of a v2 canopy tree (taiwan_dominant_02).
#[test]
fn tree_lod_ladder_cross_fades_continuously_and_skips_transitional_levels() {
    let Some(states) = lod_ladder(
        "a.lod_error_a=vec4<f32>(0.0113,0.0566,0.0575,0.7062);a.lod_error_b=vec4<f32>(1.0990,2.0,4.0381,0.0);
 a.lod_count=7u;a.layer=LAYER_TREE;a.flags=3u;a.height=20.0;a.crown_radius=6.0;",
        96.0,
    ) else {
        return;
    };
    let first = assert_continuous(&states);
    // Levels 2 and 3 (the shadow silhouette) are never drawn by the camera, and the
    // whole-tree levels keep the sequenced distances: 18 m = two reserved 6 m fades after the first.
    // Each later level is held until the distance has doubled (LOD_HOLD_RATIO), although
    // levels 5 and 6 are within budget at 26 m and 52 m.
    let levels: Vec<u32> = first.iter().map(|f| f.0).collect();
    assert_eq!(levels, [1, 4, 5, 6]);
    for (found, expected) in first[1..].iter().zip([18.0, 36.0, 72.0]) {
        assert!((found.1 - expected).abs() < 0.06, "{first:?}");
    }
}

/// Understorey whole-plant assets (taiwan_shade_tree_01; same budget as trees).
/// Their levels used to change within 2-7 m over 10% projected-error windows.
#[test]
fn understorey_plant_lod_ladder_fades_over_world_metres() {
    let Some(states) = lod_ladder(
        "a.lod_error_a=vec4<f32>(0.0026,0.0416,0.0552,0.3366);a.lod_error_b=vec4<f32>(0.4733,0.7492,1.0971,0.0);
 a.lod_count=7u;a.layer=LAYER_UNDERSTORY;a.flags=3u;a.height=4.8;a.crown_radius=2.4;",
        96.0,
    ) else {
        return;
    };
    let first = assert_continuous(&states);
    let levels: Vec<u32> = first.iter().map(|f| f.0).collect();
    assert_eq!(levels, [1, 4, 5, 6]);
    // The finest pair is done by 2.5 m; each later fade then takes at least 1.5 m.
    assert!(
        states
            .iter()
            .all(|s| s[3] < 2.5 || s[0] > 1.0 || s[1] > 0.999)
    );
    // Level 4 starts where the skipped silhouette level is within budget (4.37 m);
    // level 5 is due at 9.73 m (later than twice 4.4 m) and level 6 is held to twice that.
    for (found, expected) in first[1..].iter().zip([4.4, 9.75, 19.5]) {
        assert!((found.1 - expected).abs() < 0.06, "{first:?}");
    }
    for &(level, start) in &first[1..] {
        let full = states
            .iter()
            .find(|s| s[0] as u32 == level && s[1] > 0.999)
            .unwrap()[3];
        assert!(
            full - start >= 1.4,
            "level {level} fades in over {} m",
            full - start
        );
    }
}
