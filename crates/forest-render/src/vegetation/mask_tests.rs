//! Actual shared WGSL contract: clearances remain empty beside a clearing fringe.
use crate::{Gpu, shaders};

#[test]
fn forest_edge_never_refills_zero_root_masks() {
    let Ok(gpu) = Gpu::headless() else { return };
    let d = &gpu.device;
    let source = shaders::COMMON_TYPES.to_owned()
        + r#"
@group(0) @binding(0) var<storage,read_write> result:array<f32>;
@compute @workgroup_size(16) fn probe(@builtin(local_invocation_index) id:u32) {
    let mask=select(0.0,1.0,id>=8u);
    result[id]=forest_edge_cover(mask,f32(id%8u)*0.1,vec2<f32>(10.0,20.0));
}"#;
    let module = shaders::module(d, "root-mask-clearance-contract", &source);
    let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("probe"),
        compilation_options: Default::default(),
        cache: None,
    });
    let output = d.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let read = d.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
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
        pass.set_bind_group(0, &bind, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&output, 0, &read, 0, 64);
    gpu.queue.submit([encoder.finish()]);
    read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    d.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let bytes = read.slice(..).get_mapped_range().unwrap();
    let values: &[f32] = bytemuck::cast_slice(&bytes);
    assert!(values[..8].iter().all(|&v| v == 0.0), "{values:?}");
    assert_eq!(values[8], 1.0, "ordinary full forest must survive");
    assert!(
        values
            .iter()
            .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
    );
}
