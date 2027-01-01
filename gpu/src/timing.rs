//! Optional timestamp pairs bracket guest submissions only. Resolving the
//! pairs costs a GPU round trip, confined to explicit frame logging.
use super::Engine;
use wgpu::{Buffer, BufferUsages as Usage, QuerySet};
const COUNT: u32 = 256;
pub(super) struct Timing {
    queries: QuerySet,
    resolve: Buffer,
    read: Buffer,
    next: u32,
}
impl Engine {
    pub fn enable_timestamps(&mut self) {
        if !self.device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return;
        }
        let buffer = |usage| {
            self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Zeus timestamps"),
                usage,
                size: COUNT as u64 * 8,
                mapped_at_creation: false,
            })
        };
        self.timing = Some(Timing {
            queries: self.device.create_query_set(&wgpu::QuerySetDescriptor {
                label: None,
                ty: wgpu::QueryType::Timestamp,
                count: COUNT,
            }),
            resolve: buffer(Usage::QUERY_RESOLVE | Usage::COPY_SRC),
            read: buffer(Usage::COPY_DST | Usage::MAP_READ),
            next: 0,
        });
    }
    pub(super) fn submit_timed(&mut self, buffers: Vec<wgpu::CommandBuffer>) {
        if let Some(t) = self.timing.as_mut() {
            let first = t.next;
            t.next = t.next.saturating_add(2);
            if first < COUNT {
                let mark = |index| {
                    let mut encoder = self.device.create_command_encoder(&Default::default());
                    drop(encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: None,
                        timestamp_writes: Some(wgpu::ComputePassTimestampWrites {
                            query_set: &t.queries,
                            beginning_of_pass_write_index: Some(index),
                            end_of_pass_write_index: None,
                        }),
                    }));
                    encoder.finish()
                };
                self.queue
                    .submit(std::iter::once(mark(first)).chain(buffers).chain([mark(first + 1)]));
                return;
            }
        }
        self.queue.submit(buffers);
    }
    pub fn submission_time(&mut self) -> Option<f64> {
        let t = self.timing.as_mut()?;
        let count = std::mem::take(&mut t.next);
        if count == 0 {
            return Some(0.);
        }
        if count > COUNT {
            return None;
        }
        let bytes = u64::from(count) * 8;
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.resolve_query_set(&t.queries, 0..count, &t.resolve, 0);
        encoder.copy_buffer_to_buffer(&t.resolve, 0, &t.read, 0, bytes);
        self.queue.submit([encoder.finish()]);
        let slice = t.read.slice(..bytes);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let data = slice.get_mapped_range().ok()?;
        let mut total = 0.;
        for pair in data.chunks_exact(16) {
            let start = u64::from_le_bytes(pair[..8].try_into().unwrap());
            let end = u64::from_le_bytes(pair[8..].try_into().unwrap());
            total += end.saturating_sub(start) as f64;
        }
        drop(data);
        t.read.unmap();
        Some(total * f64::from(self.queue.get_timestamp_period()) / 1000.)
    }
}
