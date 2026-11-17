//! Execute production WGSL on a card and an oblique branch, before raster/TAA.
//! Run with tools/capped -- cargo test -p forest-app --test wind_geometry -- --nocapture.
use forest_render::{Gpu, shaders, vegetation::gpu_types::DrawPassGpu};
use glam::Vec3;
use wgpu::util::DeviceExt;

fn samples(mode: &str, layer: u32) -> Vec<[f32; 4]> {
    let gpu = Gpu::headless().expect("wind geometry regression requires a GPU");
    let d = &gpu.device;
    let mut source = shaders::veg_draw_with_voxels(1, 1);
    if let Ok(path) = std::env::var("FOREST_WIND_SOURCE") {
        let production = include_str!("../../forest-render/src/shaders/veg_draw.wgsl");
        let production = production.replace("TEXTURE_COUNT", "1");
        assert!(
            source.contains(&production),
            "production shader replacement failed"
        );
        source = source.replace(
            &production,
            &std::fs::read_to_string(path)
                .unwrap()
                .replace("TEXTURE_COUNT", "1"),
        );
    }
    if mode == "no-bend" {
        // Diagnostic variants affect the production function, never a CPU replica.
        source = source.replace("let bend =", "let bend = 0.0 *");
        source = source.replace("let theta =", "let theta = 0.0 *");
    }
    if mode == "no-flutter" {
        source = source
            .replace("if wr > 0.0", "if false")
            .replace("if leaf {", "if false {");
    }
    let call = if source.contains("fn wind_rotation(") {
        "wind_pose(p,1.0,PROBE_LAYER,inst,vec3<f32>(123.0,456.0,0.0),true,f32(sample)/60.0)"
    } else {
        "wind_pose(p,n,p.z,1.0,PROBE_LAYER,inst,vec3<f32>(123.0,456.0,0.0),0.6+f32(corner)*0.1,f32(sample)/60.0)"
    };
    source += &format!("const PROBE_LAYER:u32={layer}u;\n");
    source += r#"
@group(3) @binding(0) var<storage,read_write> points:array<vec4<f32>>;
@compute @workgroup_size(64) fn wind_probe(@builtin(global_invocation_id) id:vec3<u32>) {
 if id.x>=2400u {return;}
 let corner=id.x%4u;
 let sample=id.x/4u;
 let p=array<vec3<f32>,4>(vec3<f32>(0.2,0.1,0.6),vec3<f32>(0.4,0.1,0.8),
                         vec3<f32>(0.2,0.1,0.8),vec3<f32>(0.4,0.1,0.6))[corner];
 // A thin diagonal leaf/branch: normals deliberately face opposite sides.
 let n=normalize(vec3<f32>(select(-0.7,0.7,corner%2u==0u),0.7,0.0));
 var inst:VegInstance;inst.rank=0.31;inst.yaw=0.4;inst.scale=1.0;
 let q=WIND_PROBE_CALL;
 points[id.x]=vec4<f32>(q,1.0);
}"#;
    let source = source.replace("WIND_PROBE_CALL", call);
    let module = shaders::module(d, "actual-wind-geometry", &source);
    let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("wind-geometry"),
        layout: None,
        module: &module,
        entry_point: Some("wind_probe"),
        compilation_options: Default::default(),
        cache: None,
    });
    let pass = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::bytes_of(&DrawPassGpu {
            fade: [0.0; 4],
            wind: [0.8, 0.6, if mode == "no-wind" { 0.0 } else { 1.0 }, 2600.0],
            command_base: [0; 4],
            shadow_fade: [0.0; 4],
        }),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let output = d.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 2400 * 16,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let read = d.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 2400 * 16,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let groups: Vec<_> = (0..4)
        .map(|i| {
            let entries = match i {
                1 => vec![wgpu::BindGroupEntry {
                    binding: 7,
                    resource: pass.as_entire_binding(),
                }],
                3 => vec![wgpu::BindGroupEntry {
                    binding: 0,
                    resource: output.as_entire_binding(),
                }],
                _ => vec![],
            };
            d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(i),
                entries: &entries,
            })
        })
        .collect();
    let mut encoder = d.create_command_encoder(&Default::default());
    {
        let mut compute = encoder.begin_compute_pass(&Default::default());
        compute.set_pipeline(&pipeline);
        for (i, g) in groups.iter().enumerate() {
            compute.set_bind_group(i as u32, g, &[]);
        }
        compute.dispatch_workgroups(38, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&output, 0, &read, 0, 2400 * 16);
    gpu.queue.submit([encoder.finish()]);
    read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    d.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    bytemuck::cast_slice(&read.slice(..).get_mapped_range().unwrap()).to_vec()
}

#[test]
fn wind_moves_foliage_without_changing_leaf_or_branch_size() {
    let mut reports = Vec::new();
    for layer in 0..3 {
        for mode in ["all", "no-bend", "no-flutter", "no-wind"] {
            let values = samples(mode, layer);
            let mut max_strain = 0.0_f32;
            let mut centers = Vec::new();
            let mut areas = Vec::new();
            let mut edge_series = Vec::new();
            for frame in values.as_chunks::<4>().0 {
                let p: Vec<Vec3> = frame.iter().map(|v| Vec3::from_slice(&v[..3])).collect();
                let mut frame_strain = 0.0_f32;
                for (a, b, rest) in [
                    (0, 1, 0.08_f32.sqrt()),
                    (0, 2, 0.2),
                    (0, 3, 0.2),
                    (2, 3, 0.08_f32.sqrt()),
                ] {
                    frame_strain = frame_strain.max((p[a].distance(p[b]) / rest - 1.0).abs());
                }
                max_strain = max_strain.max(frame_strain);
                edge_series.push(frame_strain);
                centers.push(p.iter().copied().sum::<Vec3>() * 0.25);
                areas.push((p[2] - p[0]).cross(p[3] - p[0]).length() / 0.04);
            }
            let travel = centers
                .iter()
                .map(|p| p.distance(centers[0]))
                .fold(0.0_f32, f32::max);
            reports.push(serde_json::json!({"mode":mode,"layer":layer,"max_edge_strain":max_strain,"travel_m":travel,"edge_series":edge_series,"area_ratio":areas,"centers":centers.iter().map(|p|p.to_array()).collect::<Vec<_>>()}));
        }
    }
    for r in &reports {
        println!(
            "{} strain={} travel={}",
            r["mode"], r["max_edge_strain"], r["travel_m"]
        );
    }
    if let Ok(path) = std::env::var("FOREST_WIND_REPORT") {
        std::fs::write(path, serde_json::to_vec_pretty(&reports).unwrap()).unwrap();
    }
    for report in reports {
        assert!(
            report["max_edge_strain"].as_f64().unwrap() < 0.001,
            "wind stretches geometry: {report}"
        );
        if report["mode"] == "no-wind" {
            assert_eq!(report["travel_m"], 0.0);
            continue;
        }
        assert!(
            report["travel_m"].as_f64().unwrap() > 0.005,
            "wind must still move: {report}"
        );
    }
}
