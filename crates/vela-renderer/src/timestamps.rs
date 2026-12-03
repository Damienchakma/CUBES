//! Hardware timestamps for the GPU frame time.
//!
//! The CPU frame time only measures how long the processor spends preparing a frame.
//! The GPU may still be busy long after the command buffer was submitted, so the honest
//! frame time needs a timestamp written by the GPU itself.
//!
//! A query set holds four timestamps: the start and the end of the shadow pass, and the
//! start and the end of the scene pass. The query set is resolved into a buffer after the
//! passes have ended, copied into a mapped buffer and read back on a later frame, because
//! a buffer cannot be read while the GPU is still writing it.

use std::sync::{Arc, Mutex};

/// The number of timestamps in the query set.
pub const TIMESTAMP_COUNT: u32 = 4;

/// The query index of the start of the shadow pass.
pub const SHADOW_START: u32 = 0;
/// The query index of the end of the shadow pass.
pub const SHADOW_END: u32 = 1;
/// The query index of the start of the scene pass.
pub const SCENE_START: u32 = 2;
/// The query index of the end of the scene pass.
pub const SCENE_END: u32 = 3;

/// The measured GPU times, in milliseconds.
#[derive(Clone, Copy, Debug, Default)]
pub struct GpuTimestamps {
    /// The time the GPU spent in the shadow pass.
    pub shadow_ms: f32,
    /// The time the GPU spent in the scene pass.
    pub scene_ms: f32,
    /// The number of frames the measurement is based on.
    pub samples: u32,
}

/// Where the readback is in its life cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReadbackState {
    /// Nothing is in flight: the next frame can encode a resolve and a copy.
    Idle,
    /// The copy is encoded but not yet submitted.
    CopyEncoded,
    /// The copy is submitted and the map is waiting for it.
    Mapping,
    /// The buffer is mapped and holds the timestamps.
    Mapped,
}

/// The slot the mapping callback writes its result into.
type MapSlot = Arc<Mutex<Option<Result<(), wgpu::BufferAsyncError>>>>;

/// Owns the query set and the buffers that carry the results back to the processor.
pub struct TimestampQueries {
    query_set: wgpu::QuerySet,
    resolve_buffer: wgpu::Buffer,
    read_buffer: wgpu::Buffer,
    /// Nanoseconds per timestamp tick.
    period: f32,
    state: ReadbackState,
    /// The slot the mapping callback writes its result into.
    map_slot: Option<MapSlot>,
    /// The last measured frame time, in milliseconds.
    shadow_ms: f32,
    scene_ms: f32,
    /// The number of samples the last measurement is based on.
    samples: u32,
}

impl TimestampQueries {
    /// Creates the query set and its buffers. The device must have the timestamp feature.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let query_set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("vela-timestamps"),
            ty: wgpu::QueryType::Timestamp,
            count: TIMESTAMP_COUNT,
        });
        let size = TIMESTAMP_COUNT as u64 * 8;
        let resolve_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vela-timestamp-resolve"),
            size,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vela-timestamp-read"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Self {
            query_set,
            resolve_buffer,
            read_buffer,
            period: queue.get_timestamp_period(),
            state: ReadbackState::Idle,
            map_slot: None,
            shadow_ms: 0.0,
            scene_ms: 0.0,
            samples: 0,
        }
    }

    /// The query set that holds the timestamps.
    ///
    /// The shadow pass is drawn in several passes now, one per cascade, so the
    /// caller has to say where the clock starts and where it stops.
    pub fn query_set(&self) -> &wgpu::QuerySet {
        &self.query_set
    }

    /// The timestamp writes for the shadow pass.
    pub fn shadow_writes(&self) -> wgpu::RenderPassTimestampWrites<'_> {
        wgpu::RenderPassTimestampWrites {
            query_set: &self.query_set,
            beginning_of_pass_write_index: Some(SHADOW_START),
            end_of_pass_write_index: Some(SHADOW_END),
        }
    }

    /// The timestamp writes for the scene pass.
    pub fn scene_writes(&self) -> wgpu::RenderPassTimestampWrites<'_> {
        wgpu::RenderPassTimestampWrites {
            query_set: &self.query_set,
            beginning_of_pass_write_index: Some(SCENE_START),
            end_of_pass_write_index: Some(SCENE_END),
        }
    }

    /// Resolves the query set and copies the result into the read buffer.
    ///
    /// The encoder must already have finished the measured passes. The copy is only
    /// encoded when no other copy is in flight, so the read buffer is never written twice.
    pub fn resolve(&mut self, encoder: &mut wgpu::CommandEncoder) {
        if self.state != ReadbackState::Idle {
            return;
        }
        encoder.resolve_query_set(&self.query_set, 0..TIMESTAMP_COUNT, &self.resolve_buffer, 0);
        encoder.copy_buffer_to_buffer(
            &self.resolve_buffer,
            0,
            &self.read_buffer,
            0,
            TIMESTAMP_COUNT as u64 * 8,
        );
        self.state = ReadbackState::CopyEncoded;
    }

    /// Advances the readback. Call this after the command buffer has been submitted.
    ///
    /// The first call starts the map of the buffer, later calls check whether the copy has
    /// finished. The measured value therefore belongs to an earlier frame, which is
    /// exactly what is wanted: the GPU is always a frame behind the processor.
    pub fn poll(&mut self, device: &wgpu::Device) -> Option<GpuTimestamps> {
        match self.state {
            ReadbackState::CopyEncoded => {
                let slot = Arc::new(Mutex::new(None));
                let sink = Arc::clone(&slot);
                self.read_buffer
                    .slice(..)
                    .map_async(wgpu::MapMode::Read, move |result| {
                        if let Ok(mut guard) = sink.lock() {
                            *guard = Some(result);
                        }
                    });
                self.map_slot = Some(slot);
                self.state = ReadbackState::Mapping;
                None
            }
            ReadbackState::Mapping => {
                // A single non-blocking poll: the callback runs when the copy is done.
                let _ = device.poll(wgpu::PollType::Poll);
                let slot = self.map_slot.clone()?;
                let finished = slot.lock().ok()?.clone();
                let result = finished?;
                if result.is_err() {
                    self.state = ReadbackState::Idle;
                    self.map_slot = None;
                    return None;
                }
                self.state = ReadbackState::Mapped;
                self.read()
            }
            ReadbackState::Mapped => self.read(),
            ReadbackState::Idle => None,
        }
    }

    /// Reads the timestamps out of the mapped buffer.
    fn read(&mut self) -> Option<GpuTimestamps> {
        let view = self.read_buffer.get_mapped_range(..).ok()?;
        let stamp = |index: usize| -> Option<u64> {
            let offset = index * 8;
            Some(u64::from_le_bytes(
                view[offset..offset + 8].try_into().ok()?,
            ))
        };
        let shadow = stamp(SHADOW_START as usize)?..stamp(SHADOW_END as usize)?;
        let scene = stamp(SCENE_START as usize)?..stamp(SCENE_END as usize)?;
        drop(view);
        self.read_buffer.unmap();
        self.state = ReadbackState::Idle;
        self.map_slot = None;
        // The timestamps are meaningless when the device did not write them.
        if shadow.end < shadow.start || scene.end < scene.start {
            return None;
        }
        self.shadow_ms = (shadow.end - shadow.start) as f32 * self.period / 1_000_000.0;
        self.scene_ms = (scene.end - scene.start) as f32 * self.period / 1_000_000.0;
        self.samples += 1;
        Some(GpuTimestamps {
            shadow_ms: self.shadow_ms,
            scene_ms: self.scene_ms,
            samples: self.samples,
        })
    }

    /// The last measured shadow pass time, in milliseconds.
    pub fn shadow_ms(&self) -> f32 {
        self.shadow_ms
    }

    /// The last measured scene pass time, in milliseconds.
    pub fn scene_ms(&self) -> f32 {
        self.scene_ms
    }
}
