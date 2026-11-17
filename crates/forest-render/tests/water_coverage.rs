//! Exercise the production water-depth/shore call site with opaque stone edges.
use forest_render::{Gpu, shaders};

#[test]
fn opaque_edges_do_not_erase_the_water_sheet() {
    let gpu = Gpu::headless().unwrap();
    let d = &gpu.device;
    let source = std::env::var("FOREST_WATER_SOURCE")
        .map(|p| std::fs::read_to_string(p).unwrap())
        .unwrap_or_else(|_| include_str!("../src/shaders/water.wgsl").to_owned());
    let start = source
        .find("    let depth=in.world.z")
        .or_else(|| source.find("    var depth=in.world.z"))
        .unwrap();
    let end = source[start..].find("    let normal_dx").unwrap() + start;
    // R32 fixture replaces the sampled depth attachment; identical scalar values.
    let block = source[start..end].replace(
        "textureLoad(scene_depth,vec2<i32>(in.clip.xy),0)",
        "textureLoad(scene_depth,vec2<i32>(in.clip.xy),0).r",
    );
    let src = format!(
        r#"
struct Frame {{ camera_pos:vec4<f32>, inv_view_proj:mat4x4<f32> }};
struct WaterVertex {{ @builtin(position) clip:vec4<f32>, @location(0) world:vec3<f32> }};
@group(0) @binding(0) var scene_depth:texture_2d<f32>;
@vertex fn vs(@builtin(vertex_index) i:u32)->WaterVertex {{
 let p=array<vec2<f32>,3>(vec2(-1.0,-1.0),vec2(3.0,-1.0),vec2(-1.0,3.0));
 var o:WaterVertex;o.clip=vec4(p[i],0.5,1.0);o.world=vec3(0.0,0.0,1.0);return o;
}}
@fragment fn fs(in:WaterVertex)->@location(0) vec4<f32> {{
 let frame=Frame(vec4(0.0,0.0,2.0,1.0),mat4x4<f32>(vec4(1.0,0.0,0.0,0.0),vec4(0.0,1.0,0.0,0.0),vec4(0.0,0.0,1.0,0.0),vec4(0.0,0.0,0.0,1.0)));
 let uv=in.clip.xy/8.0; let bed=0.4;
 {block}
 if depth<=0.001 {{discard;}}
 let shore_width=max(0.35,depth_footprint*2.0);
 return vec4(smoothstep(0.0,shore_width,depth),0.0,0.0,1.0);
}}
"#
    );
    let shader = shaders::module(d, "water-shore-regression", &src);
    let tex = |format, usage| {
        d.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 8,
                height: 8,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let depth = tex(
        wgpu::TextureFormat::R32Float,
        wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
    );
    let values: Vec<f32> = (0..64)
        .map(|i| if (i + i / 8) % 2 == 0 { 0.1 } else { 0.999 })
        .collect();
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &depth,
            mip_level: 0,
            origin: Default::default(),
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(&values),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(32),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width: 8,
            height: 8,
            depth_or_array_layers: 1,
        },
    );
    let target = tex(
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );
    let pipeline = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(&depth.create_view(&Default::default())),
        }],
    });
    let read = d.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 256 * 8,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = d.create_command_encoder(&Default::default());
    {
        let view = target.create_view(&Default::default());
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: Default::default(),
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &read,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width: 8,
            height: 8,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([enc.finish()]);
    read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    d.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let data = read.slice(..).get_mapped_range().unwrap();
    for y in 0..8 {
        for x in 0..8 {
            assert_eq!(
                data[y * 256 + x * 4],
                255,
                "opaque silhouette erased water at {x},{y}"
            );
        }
    }
}
