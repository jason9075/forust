//! Terrain-bounded water triangles and bridge planks. CPU work occurs only at scene load.
use crate::{
    frame::{DEPTH_FORMAT, FrameCtx, HDR_FORMAT, OPAQUE_TARGETS, Shared, Targets},
    gpu::Gpu,
    shaders,
    terrain::TerrainGpu,
    tuning::WaterTuning,
};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use wgpu::util::DeviceExt;
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 3],
    parent_height: f32,
    flow: [f32; 2],
    foam: f32,
    kind: f32,
    normal: [f32; 3],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    optical: [f32; 4],
    surface: [f32; 4],
}

/// Displayed river level. The routed profile is a pool-and-step staircase on
/// a stepped bed (drops of 1–2 m inside one cell); copied verbatim, the water
/// is a stack of level terraces with sharp risers. Diffuse the level along
/// the wet channel so a pool drains towards its lip and the plunge below
/// fills in, giving one continuous chute. Uniform inclines are left exactly as
/// routed. Lakes stay exactly level and act as
/// fixed boundary values; the surface never drops into the bed, and rises by
/// at most `RISE_M` so it cannot overtop a bank that routing left dry.
fn cascade_surface(t: &forest_terrain::Terrain, w: &forest_terrain::water::Water) -> Vec<f32> {
    const PASSES: usize = 8;
    const RISE_M: f32 = 0.30;
    const FILM_M: f32 = 0.08;
    let n = t.size as usize;
    let mut level = w.surface_m.clone();
    let river: Vec<usize> = (0..n * n)
        .filter(|&i| w.depth_m[i] > 0.0 && w.lake_id[i] == 0)
        .collect();
    let mut next = vec![0.0f32; river.len()];
    for _ in 0..PASSES {
        for (out, &i) in next.iter_mut().zip(&river) {
            let (x, y) = ((i % n) as isize, (i / n) as isize);
            // Only opposite wet pairs: their mean equals the centre on any
            // uniform incline, so a steady reach keeps its exact slope, also
            // along the channel edge. A one-sided average would tilt it.
            let mut sum = level[i] * 4.0;
            let mut weight = 4.0;
            for (dx, dy, k) in [(1, 0, 2.0), (0, 1, 2.0), (1, 1, 1.0), (1, -1, 1.0)] {
                let wet = |sx: isize, sy: isize| {
                    let inside = sx >= 0 && sy >= 0 && sx < n as isize && sy < n as isize;
                    inside
                        .then(|| sy as usize * n + sx as usize)
                        .filter(|&j| w.depth_m[j] > 0.0)
                };
                if let (Some(a), Some(b)) = (wet(x + dx, y + dy), wet(x - dx, y - dy)) {
                    sum += (level[a] + level[b]) * k;
                    weight += 2.0 * k;
                }
            }
            let bed = w.surface_m[i] - w.depth_m[i];
            *out = (sum / weight)
                .min(w.surface_m[i] + RISE_M)
                .max(bed + w.depth_m[i].min(FILM_M));
        }
        for (&i, &value) in river.iter().zip(&next) {
            level[i] = value;
        }
    }
    level
}

fn mesh(
    t: &forest_terrain::Terrain,
    w: &forest_terrain::water::Water,
    trail: &[[f32; 3]],
) -> Vec<Vertex> {
    let n = t.size as usize;
    let cell = t.meters_per_texel;
    // Extend surface heights through a two-cell dry halo before cubic
    // reconstruction; dry bed elevations must never bend a shore upwards.
    let mut surface = cascade_surface(t, w);
    let routed = surface.clone();
    for (i, value) in surface.iter_mut().enumerate() {
        if w.depth_m[i] > 0.0 {
            continue;
        }
        let (x, y) = (i % n, i / n);
        let mut sum = 0.0;
        let mut weight = 0.0;
        for yy in y.saturating_sub(2)..=(y + 2).min(n - 1) {
            for xx in x.saturating_sub(2)..=(x + 2).min(n - 1) {
                let j = yy * n + xx;
                if w.depth_m[j] > 0.0 {
                    let d = (xx as f32 - x as f32).powi(2) + (yy as f32 - y as f32).powi(2);
                    let k = 1.0 / d.max(1.0);
                    sum += routed[j] * k;
                    weight += k;
                }
            }
        }
        if weight > 0.0 {
            *value = sum / weight;
        }
    }
    let mut vertices = Vec::new();
    for y in 0..n - 1 {
        for x in 0..n - 1 {
            let ids = [
                y * n + x,
                y * n + x + 1,
                (y + 1) * n + x + 1,
                (y + 1) * n + x,
            ];
            let wet: Vec<_> = ids.into_iter().filter(|&i| w.depth_m[i] > 0.0).collect();
            if wet.is_empty() {
                continue;
            }
            // Dry bed elevations never enter the surface interpolation. Lake IDs are integer loads.
            let level = wet.iter().map(|&i| routed[i]).sum::<f32>() / wet.len() as f32;
            // Extend wet elevations to a dry grid vertex using its own stencil,
            // never the current quad. Adjacent patches must share the same z.
            let shore_level = |i: usize| {
                let (vx, vy) = (i % n, i / n);
                let mut sum = 0.0;
                let mut weight = 0.0;
                for yy in vy.saturating_sub(1)..=(vy + 1).min(n - 1) {
                    for xx in vx.saturating_sub(1)..=(vx + 1).min(n - 1) {
                        let j = yy * n + xx;
                        if w.depth_m[j] > 0.0 {
                            let d =
                                (xx as f32 - vx as f32).powi(2) + (yy as f32 - vy as f32).powi(2);
                            let k = 1.0 / d.max(1.0);
                            sum += routed[j] * k;
                            weight += k;
                        }
                    }
                }
                sum / weight.max(1e-6)
            };
            let corners = ids.map(|i| {
                let id = w.lake_id[i];
                let z = if id > 0 {
                    w.lakes[id as usize - 1].surface_m
                } else if w.depth_m[i] > 0.0 {
                    routed[i]
                } else {
                    shore_level(i)
                };
                Vertex {
                    position: [(i % n) as f32 * cell, (i / n) as f32 * cell, z + 0.015],
                    parent_height: if id > 0 || w.depth_m[i] > 0.0 {
                        z + 0.015
                    } else {
                        level + 0.015
                    },
                    flow: w.velocity_mps[i],
                    foam: w.banks[i][3] as f32 / 255.0,
                    kind: f32::from(id > 0),
                    normal: [0.0, 0.0, 1.0],
                }
            });
            // Subcell patches interpolate the routed profile rather
            // than repeating a flat 2 m pool. Lake IDs remain nearest integers;
            // dry bank elevations are excluded above, before interpolation.
            let subdivisions = if wet.iter().all(|&i| w.lake_id[i] > 0) {
                1
            } else {
                4
            };
            let sample = |u: f32, v: f32| {
                let weights = if (x + y) % 2 == 0 {
                    if v <= u {
                        [1.0 - u, u - v, v, 0.0]
                    } else {
                        [1.0 - v, 0.0, u, v - u]
                    }
                } else if u + v <= 1.0 {
                    [1.0 - u - v, u, 0.0, v]
                } else {
                    [0.0, 1.0 - v, u + v - 1.0, 1.0 - u]
                };
                let bed = ids
                    .iter()
                    .zip(weights)
                    .map(|(&i, k)| t.heights[i] * k)
                    .sum::<f32>();
                // The old subdivision repeated the parent triangle exactly.
                // Bilinear reconstruction removes its diagonal height kink;
                // retain a thin clearance above the actual triangulated bed
                // in fully wet saddles where a bilinear patch could cut it.
                let nearest = usize::from(u >= 0.5) + 2 * usize::from(v >= 0.5);
                let nearest = [0, 1, 3, 2][nearest];
                let mut out = Vertex::zeroed();
                for (c, weight) in corners.iter().zip(weights) {
                    for axis in 0..3 {
                        out.position[axis] += c.position[axis] * weight;
                    }
                    out.parent_height += c.parent_height * weight;
                }
                // Optical parameters are a continuous grid field too. Keeping
                // the 2 m parent diagonal here imprints it into advected ripple
                // derivatives and whitewater even after heights are rebuilt.
                let smooth_weights = [(1.0 - u) * (1.0 - v), u * (1.0 - v), u * v, (1.0 - u) * v];
                for (corner, k) in corners.iter().zip(smooth_weights) {
                    for (flow, component) in out.flow.iter_mut().zip(corner.flow) {
                        *flow += component * k;
                    }
                    out.foam += corner.foam * k;
                }
                let lake = wet.iter().all(|&i| w.lake_id[i] > 0);
                out.position[2] = if lake {
                    level + 0.015
                } else {
                    forest_terrain::reconstruction::sample_c1(
                        &surface,
                        n,
                        x as f32 + u,
                        y as f32 + v,
                    ) + 0.015
                };
                if wet.len() == 4 && !lake {
                    let resolved_bed = forest_terrain::reconstruction::sample_c1(
                        &t.heights,
                        n,
                        x as f32 + u,
                        y as f32 + v,
                    );
                    out.position[2] = out.position[2].max(resolved_bed + 0.025);
                }
                // Retain the original parent-triangle clearance outside the
                // reconstruction band; distant shoreline tests stay identical.
                if wet.len() == 4 && !lake {
                    out.parent_height = out.parent_height.max(bed + 0.025);
                }
                let gradient = forest_terrain::reconstruction::sample_c1_gradient(
                    &surface,
                    n,
                    x as f32 + u,
                    y as f32 + v,
                );
                out.normal = if lake {
                    [0.0, 0.0, 1.0]
                } else {
                    Vec3::new(-gradient[1] / cell, -gradient[2] / cell, 1.0)
                        .normalize()
                        .to_array()
                };
                out.kind = corners[nearest].kind;
                out
            };
            for sy in 0..subdivisions {
                for sx in 0..subdivisions {
                    let u = sx as f32 / subdivisions as f32;
                    let v = sy as f32 / subdivisions as f32;
                    let d = 1.0 / subdivisions as f32;
                    let q = [
                        sample(u, v),
                        sample(u + d, v),
                        sample(u + d, v + d),
                        sample(u, v + d),
                    ];
                    let triangles = if (x + y) % 2 == 0 {
                        [0, 1, 2, 0, 2, 3]
                    } else {
                        [0, 1, 3, 1, 2, 3]
                    };
                    vertices.extend(triangles.map(|k| q[k]));
                }
            }
        }
    }
    for c in &w.crossings {
        let a = Vec3::from_array(c.endpoints[0]);
        let b = Vec3::from_array(c.endpoints[1]);
        let forward = (b - a).normalize_or_zero();
        let side = Vec3::new(-forward.y, forward.x, 0.0) * 1.1;
        let count = ((b - a).length() / 0.28).ceil() as usize;
        for k in 0..count {
            let p = a.lerp(b, k as f32 / count as f32);
            let q = a.lerp(b, ((k as f32 + 0.92) / count as f32).min(1.0));
            wood_quad(&mut vertices, [p - side, q - side, q + side, p + side]);
            wood_quad(
                &mut vertices,
                [
                    p - side,
                    p - side - Vec3::Z * 0.18,
                    p + side - Vec3::Z * 0.18,
                    p + side,
                ],
            );
        }
        // Rails and vertical supports at both banks; the water bed remains unobstructed.
        for sign in [-1.0, 1.0] {
            let offset = side * sign;
            wood_quad(
                &mut vertices,
                [
                    a + offset + Vec3::Z * 0.85,
                    b + offset + Vec3::Z * 0.85,
                    b + offset + Vec3::Z * 0.98,
                    a + offset + Vec3::Z * 0.98,
                ],
            );
            for p in [a, b] {
                let h = t.height_at(p.x, p.y);
                let q = p + offset;
                let r = forward * 0.08;
                wood_quad(
                    &mut vertices,
                    [
                        q - r + Vec3::Z * (h - p.z),
                        q + r + Vec3::Z * (h - p.z),
                        q + r + Vec3::Z * 1.02,
                        q - r + Vec3::Z * 1.02,
                    ],
                );
            }
        }
    }
    for pair in trail.windows(2) {
        let a = Vec3::from_array(pair[0]);
        let b = Vec3::from_array(pair[1]);
        let mid = (a + b) * 0.5;
        let elevated = mid.z - t.height_at(mid.x, mid.y) > 0.3;
        let approach = w.crossings.iter().any(|c| {
            c.endpoints
                .iter()
                .any(|&p| mid.distance(Vec3::from_array(p)) < 40.0)
        });
        let on_bridge = w.crossings.iter().any(|c| {
            let p = Vec3::from_array(c.endpoints[0]);
            let q = Vec3::from_array(c.endpoints[1]);
            let v = q - p;
            let f = (mid - p).dot(v) / v.length_squared().max(1e-5);
            (0.0..=1.0).contains(&f) && (mid - p - v * f).length() < 2.0
        });
        if elevated && approach && !on_bridge {
            let f = (b - a).normalize_or_zero();
            let side = Vec3::new(-f.y, f.x, 0.0) * 1.1;
            wood_quad(&mut vertices, [a - side, b - side, b + side, a + side]);
            for p in [a, b] {
                let foot = p.with_z(t.height_at(p.x, p.y));
                for sign in [-1.0, 1.0] {
                    let r = side * sign;
                    let d = f * 0.07;
                    wood_quad(
                        &mut vertices,
                        [foot + r - d, foot + r + d, p + r + d, p + r - d],
                    );
                }
            }
        }
    }
    vertices
}
fn wood_quad(v: &mut Vec<Vertex>, q: [Vec3; 4]) {
    for k in [0, 1, 2, 0, 2, 3] {
        v.push(Vertex {
            position: q[k].to_array(),
            parent_height: q[k].z,
            flow: [0.0; 2],
            foam: 0.0,
            kind: 2.0,
            normal: [0.0, 0.0, 1.0],
        });
    }
}

pub struct Water {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    group: wgpu::BindGroup,
    scene: wgpu::Texture,
    depth: wgpu::Texture,
}
impl Water {
    pub fn new(
        gpu: &Gpu,
        shared: &Shared,
        targets: &Targets,
        terrain: &TerrainGpu,
        t: &forest_terrain::Terrain,
        w: &forest_terrain::water::Water,
    ) -> Self {
        let d = &gpu.device;
        let data = mesh(t, w, &terrain.trail.source.points);
        let count = data.len() as u32;
        // Reuse patch vertices: subcell refinement must not run the vertex
        // shader six times at each shared water sample.
        let mut unique = Vec::new();
        let mut lookup = std::collections::HashMap::<[u32; 11], u32>::new();
        let indices: Vec<u32> = data
            .iter()
            .map(|v| {
                let key = bytemuck::cast::<Vertex, [u32; 11]>(*v);
                *lookup.entry(key).or_insert_with(|| {
                    let index = unique.len() as u32;
                    unique.push(*v);
                    index
                })
            })
            .collect();
        drop((data, lookup));
        eprintln!(
            "water: {} triangles, {} lakes, {} crossings",
            count / 3,
            w.lakes.len(),
            w.crossings.len()
        );
        let fallback = [Vertex::zeroed()];
        let vertices = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("water-mesh"),
            contents: bytemuck::cast_slice(if unique.is_empty() {
                &fallback
            } else {
                &unique
            }),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let indices = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("water-indices"),
            contents: bytemuck::cast_slice(if indices.is_empty() { &[0] } else { &indices }),
            usage: wgpu::BufferUsages::INDEX,
        });
        let texture = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("water"),
            entries: &[
                texture(0, wgpu::TextureSampleType::Float { filterable: true }),
                texture(1, wgpu::TextureSampleType::Depth),
                texture(2, wgpu::TextureSampleType::Float { filterable: true }),
                texture(4, wgpu::TextureSampleType::Float { filterable: true }),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let params = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("water-params"),
            contents: bytemuck::bytes_of(&Params::zeroed()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let (scene, depth, group) = Self::targets(gpu, targets, terrain, &layout, &params);
        let module = shaders::module(d, "water", &shaders::water());
        let pipeline_layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("water"),
            bind_group_layouts: &[Some(&shared.frame_layout), Some(&layout)],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![0=>Float32x3,1=>Float32,2=>Float32x2,3=>Float32,4=>Float32,5=>Float32x3];
        let pipeline = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("water"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                })],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(shared.opaque_depth_state()),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &OPAQUE_TARGETS,
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            vertices,
            indices,
            count,
            pipeline,
            layout,
            params,
            group,
            scene,
            depth,
        }
    }
    fn targets(
        gpu: &Gpu,
        targets: &Targets,
        terrain: &TerrainGpu,
        layout: &wgpu::BindGroupLayout,
        params: &wgpu::Buffer,
    ) -> (wgpu::Texture, wgpu::Texture, wgpu::BindGroup) {
        let tex = |format, label| {
            gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: targets.size.0,
                    height: targets.size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        let scene = tex(HDR_FORMAT, "water-scene");
        let depth = tex(DEPTH_FORMAT, "water-depth");
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("water"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &scene.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &depth.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&terrain.height_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&terrain.water_depth_view),
                },
            ],
        });
        (scene, depth, group)
    }
    pub fn resize(&mut self, gpu: &Gpu, targets: &Targets, terrain: &TerrainGpu) {
        (self.scene, self.depth, self.group) =
            Self::targets(gpu, targets, terrain, &self.layout, &self.params);
    }
    pub fn record(&self, ctx: &mut FrameCtx, t: &WaterTuning) {
        if !t.enabled || self.count == 0 {
            return;
        }
        ctx.gpu.queue.write_buffer(
            &self.params,
            0,
            bytemuck::bytes_of(&Params {
                optical: [t.absorption, t.reflection, t.foam, t.shore_m],
                surface: [
                    t.wave_strength,
                    t.flow_speed,
                    f32::from(t.ssr),
                    f32::from(t.coverage_debug),
                ],
            }),
        );
        {
            let ts = if ctx
                .gpu
                .features
                .contains(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS)
            {
                ctx.timer.render_writes("water:copy")
            } else {
                None
            };
            if let Some(t) = &ts {
                ctx.encoder
                    .write_timestamp(t.query_set, t.beginning_of_pass_write_index.unwrap());
            }
            ctx.encoder.copy_texture_to_texture(
                ctx.targets.hdr.as_image_copy(),
                self.scene.as_image_copy(),
                self.scene.size(),
            );
            ctx.encoder.copy_texture_to_texture(
                ctx.targets.depth.as_image_copy(),
                self.depth.as_image_copy(),
                self.depth.size(),
            );
            if let Some(t) = &ts {
                ctx.encoder
                    .write_timestamp(t.query_set, t.end_of_pass_write_index.unwrap());
            }
        }
        let shared = ctx.shared;
        let mut pass = ctx.begin_opaque("water");
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &shared.frame_bind_group, &[]);
        pass.set_bind_group(1, &self.group, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.count, 0, 0..1);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn surface_ignores_dry_bank_heights_and_keeps_lakes_level() {
        let mut t = forest_terrain::generate(&forest_terrain::TerrainParams {
            size: 2,
            relief_m: 0.0,
            ..Default::default()
        });
        t.heights = vec![0.0, 900.0, 900.0, 900.0];
        let mut w = forest_terrain::water::Water {
            surface_m: vec![2.0, 900.0, 900.0, 900.0],
            depth_m: vec![2.0, 0.0, 0.0, 0.0],
            velocity_mps: vec![[0.0; 2]; 4],
            banks: vec![[0; 4]; 4],
            lake_id: vec![1, 0, 0, 0],
            lakes: vec![forest_terrain::water::Lake {
                surface_m: 2.0,
                area_m2: 4.0,
                center: [0.0; 3],
                outlet: [0.0; 3],
            }],
            crossings: vec![],
            river_camera: None,
            lake_camera: None,
        };
        let v = mesh(&t, &w, &[]);
        assert_eq!(v.len(), 6);
        assert!(v.iter().all(|v| (v.position[2] - 2.015).abs() < 1e-5));
        t.heights.fill(1.999);
        w.surface_m.fill(2.0);
        w.depth_m.fill(0.001);
        w.lake_id.fill(1);
        assert!(
            mesh(&t, &w, &[])
                .iter()
                .all(|v| (v.position[2] - 2.015).abs() < 1e-5),
            "thin lake water must stay horizontal, without a river clearance lift"
        );
    }
    #[test]
    fn sloping_water_clears_the_bed_between_wet_vertices() {
        let mut t = forest_terrain::generate(&forest_terrain::TerrainParams {
            size: 3,
            meters_per_texel: 1.0,
            relief_m: 0.0,
            ..Default::default()
        });
        // Saddle in the odd cell: using the opposite diagonal would interpolate
        // water at 0 m through a bed at 4.8 m, despite positive corner depths.
        let surface = vec![0.0, 0.0, 10.0, 0.0, 10.0, 0.0, 0.0, 0.0, 0.0];
        t.heights = surface.iter().map(|h| h - 0.2).collect();
        let w = forest_terrain::water::Water {
            surface_m: surface,
            depth_m: vec![0.2; 9],
            velocity_mps: vec![[0.0; 2]; 9],
            banks: vec![[0; 4]; 9],
            lake_id: vec![0; 9],
            lakes: vec![],
            crossings: vec![],
            river_camera: None,
            lake_camera: None,
        };
        let vertices = mesh(&t, &w, &[]);
        let p = glam::Vec2::new(1.5, 0.5);
        let mut samples = 0;
        for triangle in vertices.as_chunks::<3>().0 {
            let a = Vec3::from_array(triangle[0].position);
            let b = Vec3::from_array(triangle[1].position);
            let c = Vec3::from_array(triangle[2].position);
            let e = b.truncate() - a.truncate();
            let f = c.truncate() - a.truncate();
            let q = p - a.truncate();
            let u = q.perp_dot(f) / e.perp_dot(f);
            let v = e.perp_dot(q) / e.perp_dot(f);
            if u >= 0.0 && v >= 0.0 && u + v <= 1.0 {
                let z = a.z + (b.z - a.z) * u + (c.z - a.z) * v;
                assert!(
                    z > forest_terrain::reconstruction::sample_c1(
                        &t.heights,
                        t.size as usize,
                        p.x,
                        p.y
                    ), // ADR 0006 reconstructed near bed.
                    "water intersects the bed between wet vertices"
                );
                let far_z = triangle[0].parent_height
                    + (triangle[1].parent_height - triangle[0].parent_height) * u
                    + (triangle[2].parent_height - triangle[0].parent_height) * v;
                assert!(
                    far_z > 9.8,
                    "far water must still clear the original parent triangle"
                );
                samples += 1;
            }
        }
        assert!(samples > 0);
    }
    #[test]
    fn stream_patch_has_submetre_edges_and_continuous_height() {
        let t = forest_terrain::generate(&forest_terrain::TerrainParams {
            size: 2,
            meters_per_texel: 2.0,
            relief_m: 0.0,
            ..Default::default()
        });
        let w = forest_terrain::water::Water {
            surface_m: vec![1.0, 1.0, 0.7, 0.7],
            depth_m: vec![0.3; 4],
            velocity_mps: vec![[0.0, -0.4]; 4],
            banks: vec![[0; 4]; 4],
            lake_id: vec![0; 4],
            lakes: vec![],
            crossings: vec![],
            river_camera: None,
            lake_camera: None,
        };
        let vertices = mesh(&t, &w, &[]);
        for triangle in vertices.as_chunks::<3>().0 {
            for k in 0..3 {
                let a = Vec3::from_array(triangle[k].position);
                let b = Vec3::from_array(triangle[(k + 1) % 3].position);
                assert!(
                    a.distance(b) < 0.72,
                    "stream still uses terrain-sized facets"
                );
                assert!((a.z - (1.015 - 0.15 * a.y)).abs() < 1e-5);
            }
        }
    }
    #[test]
    fn dry_shore_vertices_have_one_surface_height_across_patches() {
        let t = forest_terrain::generate(&forest_terrain::TerrainParams {
            size: 3,
            meters_per_texel: 2.0,
            relief_m: 0.0,
            ..Default::default()
        });
        // Two wet samples share a dry bank. A per-quad wet average gives
        // the common dry vertex different heights, opening a shoreline crack.
        let w = forest_terrain::water::Water {
            surface_m: vec![2.0, 1.0, 0.0, 900.0, 900.0, 900.0, 900.0, 900.0, 900.0],
            depth_m: vec![0.5, 0.5, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            velocity_mps: vec![[0.0; 2]; 9],
            banks: vec![[0; 4]; 9],
            lake_id: vec![0; 9],
            lakes: vec![],
            crossings: vec![],
            river_camera: None,
            lake_camera: None,
        };
        let mut heights = std::collections::HashMap::<[u32; 2], f32>::new();
        for v in mesh(&t, &w, &[]) {
            let xy = [v.position[0].to_bits(), v.position[1].to_bits()];
            if let Some(z) = heights.insert(xy, v.position[2]) {
                assert!(
                    (z - v.position[2]).abs() < 1e-5,
                    "shared shore vertex {:?} has heights {z} and {}",
                    v.position,
                    v.position[2]
                );
            }
        }
    }

    #[test]
    fn sloping_stream_normals_follow_the_continuous_surface() {
        let t = forest_terrain::generate(&forest_terrain::TerrainParams {
            size: 2,
            meters_per_texel: 2.0,
            relief_m: 0.0,
            ..Default::default()
        });
        let w = forest_terrain::water::Water {
            surface_m: vec![2.0, 1.0, 2.0, 1.0],
            depth_m: vec![1.0; 4],
            velocity_mps: vec![[1.0, 0.0]; 4],
            banks: vec![[255, 0, 0, 255]; 4],
            lake_id: vec![0; 4],
            lakes: vec![],
            crossings: vec![],
            river_camera: None,
            lake_camera: None,
        };
        let expected = Vec3::new(0.5, 0.0, 1.0).normalize();
        for v in mesh(&t, &w, &[]) {
            assert!(
                (Vec3::from_array(v.normal) - expected).length() < 1e-5,
                "sloping water still reflects as a horizontal plane"
            );
        }
    }

    #[test]
    fn subdivided_stream_reconstructs_the_interior_instead_of_the_parent_diagonal() {
        let t = forest_terrain::generate(&forest_terrain::TerrainParams {
            size: 2,
            meters_per_texel: 2.0,
            relief_m: 0.0,
            ..Default::default()
        });
        let w = forest_terrain::water::Water {
            surface_m: vec![1.0, 2.0, 2.0, 1.0],
            depth_m: vec![1.0, 2.0, 2.0, 1.0],
            velocity_mps: vec![[1.0, 0.0], [0.0, 1.0], [0.0, 1.0], [1.0, 0.0]],
            banks: vec![[0, 0, 0, 0], [0, 0, 0, 255], [0, 0, 0, 255], [0, 0, 0, 0]],
            lake_id: vec![0; 4],
            lakes: vec![],
            crossings: vec![],
            river_camera: None,
            lake_camera: None,
        };
        let vertices = mesh(&t, &w, &[]);
        let middle: Vec<_> = vertices
            .iter()
            .filter(|v| v.position[..2] == [1.0, 1.0])
            .collect();
        assert!(!middle.is_empty());
        for v in &middle {
            assert!(
                (v.flow[0] - 0.5).abs() < 1e-5 && (v.flow[1] - 0.5).abs() < 1e-5,
                "flow retained the coarse parent diagonal: {:?}",
                v.flow
            );
            assert!(
                (v.foam - 0.5).abs() < 1e-5,
                "foam retained the coarse parent diagonal"
            );
        }
        assert!(
            middle.iter().all(|v| (v.position[2] - 1.515).abs() < 1e-5),
            "subdivision still lies on the 2 m parent triangle"
        );
    }

    /// T31 canyon profile: level pools separated by 1.8 m drops in one cell.
    #[test]
    fn pool_and_step_levels_become_one_chute_without_leaving_the_channel() {
        let n = 16;
        let t = forest_terrain::generate(&forest_terrain::TerrainParams {
            size: n as u32,
            meters_per_texel: 2.0,
            relief_m: 0.0,
            ..Default::default()
        });
        let wet = |i: usize| (6..9).contains(&(i % n));
        let routed = |i: usize| 20.0 - 1.8 * ((i / n) / 4) as f32;
        let w = forest_terrain::water::Water {
            surface_m: (0..n * n).map(routed).collect(),
            depth_m: (0..n * n).map(|i| if wet(i) { 0.5 } else { 0.0 }).collect(),
            velocity_mps: vec![[0.0, 1.0]; n * n],
            banks: vec![[0; 4]; n * n],
            lake_id: vec![0; n * n],
            lakes: vec![],
            crossings: vec![],
            river_camera: None,
            lake_camera: None,
        };
        let level = cascade_surface(&t, &w);
        let mut largest_drop = 0.0f32;
        for i in (0..n * n).filter(|&i| wet(i)) {
            let bed = routed(i) - 0.5;
            assert!(level[i] >= bed + 0.08 - 1e-5, "water sank into its bed");
            assert!(level[i] <= routed(i) + 0.30 + 1e-5, "water overtops a bank");
            if i >= n {
                largest_drop = largest_drop.max(level[i - n] - level[i]);
            }
        }
        assert!(
            largest_drop < 1.25,
            "a terrace riser survives: {largest_drop} m"
        );
        for (i, value) in level.iter().enumerate().filter(|(i, _)| !wet(*i)) {
            assert_eq!(*value, routed(i), "dry cells must keep their value");
        }
    }

    #[test]
    fn params_match_shader() {
        let (size, _) = shaders::wgsl_struct_layout(&shaders::water(), "WaterParams");
        assert_eq!(size as usize, size_of::<Params>());
    }
}
