//! Whole-terrain species census for the lod-viewer distribution map.
//!
//! Offline diagnostics only: evaluates the scatter shader's own site rules
//! (`veg_census.wgsl` appended to `veg_scatter.wgsl`) over every tile and
//! counts plants per species in square bins. Nothing here runs per frame.

use crate::gpu::Gpu;
use crate::shaders;
use crate::vegetation::species::TILE_SIZE;

/// Bins per 32 m tile side (16 m bins).
pub const BINS_PER_TILE: u32 = 2;
/// Environment channels per bin, in `veg_census.wgsl` order.
pub const ENV_CHANNELS: [&str; 6] = [
    "height",
    "elevation",
    "moisture",
    "grassland",
    "tree_zone",
    "trail_or_water",
];
/// Tile rows per submission: keeps each dispatch well under a second.
const ROWS_PER_SUBMIT: u32 = 2;

#[derive(Clone, Debug)]
pub struct CensusSpecies {
    pub id: String,
    pub kind: String,
    pub layer: &'static str,
    /// Riparian bank duplicate of an ordinary species (`build_species`).
    pub bank_variant: bool,
}

/// GPU scatter inputs shared with the live scatter (cheap handle clones).
pub(crate) struct CensusSources {
    pub params: wgpu::Buffer,
    pub species: wgpu::Buffer,
    pub height: wgpu::TextureView,
    pub masks: wgpu::TextureView,
    pub aux: wgpu::TextureView,
    pub trail: wgpu::TextureView,
    pub zone: wgpu::TextureView,
    pub banks: wgpu::TextureView,
    pub water_depth: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    pub tiles_per_side: u32,
    pub species_meta: Vec<CensusSpecies>,
}

pub struct SpeciesCensus {
    pub bin_size: f32,
    pub bins_per_side: u32,
    pub species: Vec<CensusSpecies>,
    /// `[species][y][x]` plant counts.
    pub counts: Vec<u32>,
    /// `[channel][y][x]`, see [`ENV_CHANNELS`].
    pub env: Vec<f32>,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CensusParamsGpu {
    row_offset: u32,
    bins_per_side: u32,
    bin_size: f32,
    bins_per_tile: u32,
}

impl CensusSources {
    pub fn run(&self, gpu: &Gpu) -> SpeciesCensus {
        let device = &gpu.device;
        let tiles = self.tiles_per_side;
        let bins = tiles * BINS_PER_TILE;
        let plane = bins as u64 * bins as u64;
        let species_count = self.species_meta.len() as u64;
        let module = shaders::module(device, "veg-census", &shaders::veg_census());
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("veg-census"),
            layout: None,
            module: &module,
            entry_point: Some("census_tiles"),
            compilation_options: Default::default(),
            cache: None,
        });
        let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let view = wgpu::BindingResource::TextureView;
        let inputs = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("veg-census-inputs"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                entry(0, self.params.as_entire_binding()),
                entry(2, self.species.as_entire_binding()),
                entry(4, view(&self.height)),
                entry(5, view(&self.masks)),
                entry(6, view(&self.aux)),
                entry(7, wgpu::BindingResource::Sampler(&self.sampler)),
                entry(9, view(&self.trail)),
                entry(11, view(&self.zone)),
                entry(12, view(&self.banks)),
                entry(13, view(&self.water_depth)),
            ],
        });
        let storage = |label, size: u64| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let counts = storage("veg-census-counts", species_count * plane * 4);
        let env = storage("veg-census-env", ENV_CHANNELS.len() as u64 * plane * 4);
        let params: Vec<wgpu::Buffer> = (0..tiles.div_ceil(ROWS_PER_SUBMIT))
            .map(|batch| {
                let p = CensusParamsGpu {
                    row_offset: batch * ROWS_PER_SUBMIT,
                    bins_per_side: bins,
                    bin_size: TILE_SIZE / BINS_PER_TILE as f32,
                    bins_per_tile: BINS_PER_TILE,
                };
                let b = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("veg-census-params"),
                    size: size_of::<CensusParamsGpu>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                gpu.queue.write_buffer(&b, 0, bytemuck::bytes_of(&p));
                b
            })
            .collect();
        let mut enc = device.create_command_encoder(&Default::default());
        enc.clear_buffer(&counts, 0, None);
        gpu.queue.submit([enc.finish()]);
        for (batch, p) in params.iter().enumerate() {
            let outputs = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("veg-census-outputs"),
                layout: &pipeline.get_bind_group_layout(1),
                entries: &[
                    entry(0, counts.as_entire_binding()),
                    entry(1, env.as_entire_binding()),
                    entry(2, p.as_entire_binding()),
                ],
            });
            let rows = ROWS_PER_SUBMIT.min(tiles - batch as u32 * ROWS_PER_SUBMIT);
            let mut enc = device.create_command_encoder(&Default::default());
            {
                let mut pass = enc.begin_compute_pass(&Default::default());
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &inputs, &[]);
                pass.set_bind_group(1, &outputs, &[]);
                pass.dispatch_workgroups(tiles, rows, 1);
            }
            gpu.queue.submit([enc.finish()]);
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
        }
        SpeciesCensus {
            bin_size: TILE_SIZE / BINS_PER_TILE as f32,
            bins_per_side: bins,
            species: self.species_meta.clone(),
            counts: read_back(gpu, &counts),
            env: read_back(gpu, &env),
        }
    }
}

fn read_back<T: bytemuck::Pod>(gpu: &Gpu, buffer: &wgpu::Buffer) -> Vec<T> {
    let staging = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("veg-census-readback"),
        size: buffer.size(),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    enc.copy_buffer_to_buffer(buffer, 0, &staging, 0, buffer.size());
    gpu.queue.submit([enc.finish()]);
    staging.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let data = staging
        .slice(..)
        .get_mapped_range()
        .expect("census readback mapped");
    let out = bytemuck::cast_slice(&data).to_vec();
    drop(data);
    staging.unmap();
    out
}
