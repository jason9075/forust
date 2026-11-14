//! 每個 pass 的 GPU timestamp。
//!
//! 每幀由 [`GpuTimer::begin_frame`] 開始；pass 透過 `render_writes` / `compute_writes`
//! 取得一對 timestamp（同一標籤可出現多次，該幀內加總）。幀尾 `resolve` 把結果拷貝到
//! readback ring，`collect` 讀回完成的幀。結果以毫秒累積成平均。

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

const MAX_SCOPES: u32 = 128;
const RING: usize = 3;

const SLOT_FREE: u8 = 0;
const SLOT_PENDING: u8 = 1;
const SLOT_MAPPED: u8 = 2;
const SLOT_MAP_REQUESTED: u8 = 3;

struct Slot {
    buffer: wgpu::Buffer,
    state: Arc<AtomicU8>,
    labels: Vec<String>,
}

/// 單幀的量測結果（毫秒）。
#[derive(Clone, Debug, Default)]
pub struct FrameTimings {
    /// 依首次出現順序排列的 (標籤, 毫秒)。
    pub passes: Vec<(String, f64)>,
    /// 第一個 pass 開始到最後一個 pass 結束。
    pub total_ms: f64,
}

pub struct GpuTimer {
    query_set: Option<wgpu::QuerySet>,
    resolve_buffer: Option<wgpu::Buffer>,
    slots: Vec<Slot>,
    labels: Vec<String>,
    period_ns: f64,
    last: FrameTimings,
    sums: BTreeMap<String, (f64, u64)>,
    order: Vec<String>,
    total_sum: (f64, u64),
}

impl GpuTimer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let enabled = device.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        let count = MAX_SCOPES * 2;
        let bytes = count as u64 * 8;
        let (query_set, resolve_buffer, slots) = if enabled {
            let qs = device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("gpu-timer"),
                ty: wgpu::QueryType::Timestamp,
                count,
            });
            let resolve = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gpu-timer-resolve"),
                size: bytes,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            let slots = (0..RING)
                .map(|i| Slot {
                    buffer: device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some(&format!("gpu-timer-readback-{i}")),
                        size: bytes,
                        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    }),
                    state: Arc::new(AtomicU8::new(SLOT_FREE)),
                    labels: Vec::new(),
                })
                .collect();
            (Some(qs), Some(resolve), slots)
        } else {
            (None, None, Vec::new())
        };
        Self {
            query_set,
            resolve_buffer,
            slots,
            labels: Vec::new(),
            period_ns: queue.get_timestamp_period() as f64,
            last: FrameTimings::default(),
            sums: BTreeMap::new(),
            order: Vec::new(),
            total_sum: (0.0, 0),
        }
    }

    pub fn enabled(&self) -> bool {
        self.query_set.is_some()
    }

    pub fn begin_frame(&mut self) {
        self.labels.clear();
    }

    fn alloc(&mut self, label: &str) -> Option<(&wgpu::QuerySet, u32)> {
        let qs = self.query_set.as_ref()?;
        if self.labels.len() as u32 >= MAX_SCOPES {
            return None;
        }
        let i = self.labels.len() as u32;
        self.labels.push(label.to_owned());
        Some((qs, i * 2))
    }

    pub fn render_writes(&mut self, label: &str) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        self.alloc(label)
            .map(|(qs, i)| wgpu::RenderPassTimestampWrites {
                query_set: qs,
                beginning_of_pass_write_index: Some(i),
                end_of_pass_write_index: Some(i + 1),
            })
    }

    pub fn compute_writes(&mut self, label: &str) -> Option<wgpu::ComputePassTimestampWrites<'_>> {
        self.alloc(label)
            .map(|(qs, i)| wgpu::ComputePassTimestampWrites {
                query_set: qs,
                beginning_of_pass_write_index: Some(i),
                end_of_pass_write_index: Some(i + 1),
            })
    }

    /// 在幀尾（同一個 encoder）呼叫。找不到空的 readback slot 時本幀不量測。
    pub fn resolve(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let (Some(qs), Some(resolve)) = (&self.query_set, &self.resolve_buffer) else {
            return;
        };
        if self.labels.is_empty() {
            return;
        }
        let Some(slot) = self
            .slots
            .iter_mut()
            .find(|s| s.state.load(Ordering::Acquire) == SLOT_FREE)
        else {
            return;
        };
        let n = self.labels.len() as u32 * 2;
        encoder.resolve_query_set(qs, 0..n, resolve, 0);
        encoder.copy_buffer_to_buffer(resolve, 0, &slot.buffer, 0, n as u64 * 8);
        slot.labels = std::mem::take(&mut self.labels);
        slot.state.store(SLOT_PENDING, Ordering::Release);
    }

    /// submit 之後呼叫：對剛 resolve 的 slot 發出 map 要求。
    pub fn after_submit(&mut self) {
        for slot in &mut self.slots {
            if slot.state.load(Ordering::Acquire) == SLOT_PENDING && !slot.labels.is_empty() {
                // 先標成「已送出 map」(3) 避免重複 map_async；回呼把它改成 MAPPED。
                slot.state.store(SLOT_MAP_REQUESTED, Ordering::Release);
                let state = slot.state.clone();
                let bytes = slot.labels.len() as u64 * 16;
                slot.buffer
                    .slice(0..bytes)
                    .map_async(wgpu::MapMode::Read, move |r| {
                        if r.is_ok() {
                            state.store(SLOT_MAPPED, Ordering::Release);
                        }
                    });
            }
        }
    }

    /// 讀回已完成的幀（呼叫前需 `device.poll`）。回傳是否有新結果。
    pub fn collect(&mut self) -> bool {
        let mut got = false;
        for slot in &mut self.slots {
            if slot.state.load(Ordering::Acquire) != SLOT_MAPPED {
                continue;
            }
            let bytes = slot.labels.len() as u64 * 16;
            let stamps: Vec<u64> = {
                let Ok(view) = slot.buffer.slice(0..bytes).get_mapped_range() else {
                    continue;
                };
                bytemuck::cast_slice(&view).to_vec()
            };
            slot.buffer.unmap();
            let labels = std::mem::take(&mut slot.labels);
            slot.state.store(SLOT_FREE, Ordering::Release);

            let to_ms = self.period_ns / 1.0e6;
            let mut frame = FrameTimings::default();
            let (mut first, mut last) = (u64::MAX, 0u64);
            for (i, label) in labels.iter().enumerate() {
                let (b, e) = (stamps[i * 2], stamps[i * 2 + 1]);
                first = first.min(b);
                last = last.max(e);
                let ms = e.saturating_sub(b) as f64 * to_ms;
                match frame.passes.iter_mut().find(|(l, _)| l == label) {
                    Some((_, v)) => *v += ms,
                    None => frame.passes.push((label.clone(), ms)),
                }
            }
            frame.total_ms = last.saturating_sub(first) as f64 * to_ms;
            for (label, ms) in &frame.passes {
                let e = self.sums.entry(label.clone()).or_insert_with(|| {
                    self.order.push(label.clone());
                    (0.0, 0)
                });
                e.0 += ms;
                e.1 += 1;
            }
            self.total_sum.0 += frame.total_ms;
            self.total_sum.1 += 1;
            self.last = frame;
            got = true;
        }
        got
    }

    pub fn last(&self) -> &FrameTimings {
        &self.last
    }

    /// 清除累積平均（例如 warm-up 結束時）。
    pub fn reset_averages(&mut self) {
        self.sums.clear();
        self.order.clear();
        self.total_sum = (0.0, 0);
    }

    /// 自上次 reset 以來的平均。
    pub fn averages(&self) -> FrameTimings {
        let passes = self
            .order
            .iter()
            .map(|l| {
                let (s, n) = self.sums[l];
                (l.clone(), s / n.max(1) as f64)
            })
            .collect();
        FrameTimings {
            passes,
            total_ms: self.total_sum.0 / self.total_sum.1.max(1) as f64,
        }
    }

    pub fn averaged_frames(&self) -> u64 {
        self.total_sum.1
    }
}
