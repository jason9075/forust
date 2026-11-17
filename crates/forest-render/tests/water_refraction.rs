//! Run the production refraction coordinates on the GPU, including all borders.
use forest_render::{Gpu, shaders};
use wgpu::util::DeviceExt;

#[test]
fn refraction_preserves_border_pixels_without_clamped_streaks() {
    let gpu = Gpu::headless().expect("refraction regression requires a GPU");
    let source = std::env::var("FOREST_WATER_SOURCE")
        .map(|p| std::fs::read_to_string(p).unwrap())
        .unwrap_or_else(|_| include_str!("../src/shaders/water.wgsl").to_owned());
    let start = source.find("fn refraction_sample_uv(").unwrap();
    let end = start + source[start..].find("\n}").unwrap() + 2;
    let source = source[start..end].to_owned()
        + r#"
@group(0) @binding(0) var<storage,read> input:array<vec4<f32>>;
@group(0) @binding(1) var<storage,read_write> output:array<vec2<f32>>;
@compute @workgroup_size(1) fn probe(@builtin(global_invocation_id) id:vec3<u32>) {
 let p=input[id.x];
 output[id.x]=refraction_sample_uv(p.xy,p.zw,vec2<f32>(1.0/2560.0,1.0/1440.0));
}
"#;
    let mut inputs = Vec::new();
    for axis in 0..2 {
        for high in [false, true] {
            // Consecutive pixels must sample consecutive bed pixels at the edge,
            // even when refraction would push the bed outside the screen.
            for pixel in 0..4 {
                let mut p = [0.5, 0.5, 0.0, 0.0];
                let coord = (pixel as f32 + 0.5) / [2560.0, 1440.0][axis];
                p[axis] = if high { 1.0 - coord } else { coord };
                p[axis + 2] = if high { 0.012 } else { -0.012 };
                inputs.push(p);
            }
        }
    }
    inputs.push([0.5, 0.5, 0.009, -0.008]);
    let d = &gpu.device;
    let module = shaders::module(d, "water-refraction-regression", &source);
    let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("probe"),
        compilation_options: Default::default(),
        cache: None,
    });
    let input = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(&inputs),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let size = (inputs.len() * 8) as u64;
    let output = d.create_buffer(&wgpu::BufferDescriptor {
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
    let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: input.as_entire_binding(),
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
        pass.dispatch_workgroups(inputs.len() as u32, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&output, 0, &read, 0, size);
    gpu.queue.submit([encoder.finish()]);
    read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    d.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let values: Vec<[f32; 2]> =
        bytemuck::cast_slice(&read.slice(..).get_mapped_range().unwrap()).to_vec();
    read.unmap();
    for (i, (p, uv)) in inputs.iter().zip(&values).enumerate() {
        for axis in 0..2 {
            let dim = [2560.0, 1440.0][axis];
            assert!(
                uv[axis] >= 0.5 / dim && uv[axis] <= 1.0 - 0.5 / dim,
                "out of image: {i}: {uv:?}"
            );
            if i < 16 {
                assert!(
                    (uv[axis] - p[axis]).abs() * dim < 0.5,
                    "border bed stretched by refraction: {i}: {p:?} -> {uv:?}"
                );
            } else {
                assert!(
                    (uv[axis] - p[axis] - p[axis + 2]).abs() < 1e-6,
                    "interior refraction lost"
                );
            }
        }
    }
}
