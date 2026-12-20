//! Progressive accumulation for the runtime's path-traced mode.
//!
//! The path tracer is stochastic: one sample per pixel is noise. The
//! accumulator keeps the running average of every pass, in linear HDR, so
//! the image converges while the frame keeps presenting. It also owns the
//! reset rule: averaging passes from different viewpoints smears ghosts
//! instead of cleaning the image, so a change of the inputs (camera,
//! resolution, scene revision) starts the average over.

/// The running average of the path-traced passes of one view.
#[derive(Clone, Debug, Default)]
pub struct PathTraceAccumulator {
    width: u32,
    height: u32,
    samples: u32,
    color: Vec<[f32; 3]>,
    /// The identity of the inputs the accumulated samples belong to.
    revision: Option<u64>,
}

impl PathTraceAccumulator {
    pub fn new() -> Self {
        Self::default()
    }

    /// The resolution of the accumulation, in pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// How many passes are averaged so far.
    pub fn sample_count(&self) -> u32 {
        self.samples
    }

    /// Makes room for a `width` x `height` image belonging to `revision`.
    ///
    /// Clears the average when the resolution or the revision changed and
    /// returns whether it did. A revision is any value the caller derives
    /// from everything a sample depends on (camera, scene epoch, lighting).
    pub fn reset(&mut self, width: u32, height: u32, revision: u64) -> bool {
        let width = width.max(1);
        let height = height.max(1);
        if self.width == width && self.height == height && self.revision == Some(revision) {
            return false;
        }
        self.width = width;
        self.height = height;
        self.color = vec![[0.0; 3]; (width * height) as usize];
        self.samples = 0;
        self.revision = Some(revision);
        true
    }

    /// Averages one sample pass in: row-major linear RGB, one triple per
    /// pixel, the exact resolution of the last [`Self::reset`].
    ///
    /// Returns false (and changes nothing) when the pass has the wrong
    /// size - a mismatched pass would scramble the average.
    pub fn add_sample(&mut self, sample: &[[f32; 3]]) -> bool {
        if self.color.is_empty() || sample.len() != self.color.len() {
            return false;
        }
        self.samples += 1;
        let weight = 1.0 / self.samples as f32;
        for (accumulated, value) in self.color.iter_mut().zip(sample) {
            for channel in 0..3 {
                let value = if value[channel].is_finite() {
                    value[channel]
                } else {
                    0.0
                };
                accumulated[channel] += (value - accumulated[channel]) * weight;
            }
        }
        true
    }

    /// The averaged linear image, or `None` before the first sample.
    pub fn resolved(&self) -> Option<&[[f32; 3]]> {
        (self.samples > 0).then_some(self.color.as_slice())
    }

    /// Whether the target sample count has been reached.
    pub fn is_complete(&self, target: u32) -> bool {
        self.samples >= target.max(1)
    }
}

/// The per-frame plan of the runtime's path-traced mode: what resolution to
/// trace, whether a pass is due, and when the accumulation starts over.
///
/// Kept apart from the display so it can be tested without a GPU: the
/// runtime asks it each frame, runs the CPU trace it asks for, and uploads
/// the resolved image.
#[derive(Clone, Debug, Default)]
pub struct PathTracePlan {
    accumulator: PathTraceAccumulator,
    target_samples: u32,
}

impl PathTracePlan {
    pub fn new(target_samples: u32) -> Self {
        Self {
            accumulator: PathTraceAccumulator::new(),
            target_samples: target_samples.max(1),
        }
    }

    pub fn accumulator(&self) -> &PathTraceAccumulator {
        &self.accumulator
    }

    /// Prepares this frame and returns the trace resolution when a pass is
    /// due, or `None` once the target sample count is reached.
    ///
    /// `scale` is the traced resolution as a fraction of the window; a
    /// change of `revision` (camera, scene, lighting) or of the resolution
    /// clears the average first.
    pub fn begin_frame(
        &mut self,
        revision: u64,
        window: (u32, u32),
        scale: f32,
    ) -> Option<(u32, u32)> {
        let scale = if scale.is_finite() {
            scale.clamp(0.1, 1.0)
        } else {
            1.0
        };
        let width = ((window.0.max(1) as f32) * scale).round().max(1.0) as u32;
        let height = ((window.1.max(1) as f32) * scale).round().max(1.0) as u32;
        self.accumulator.reset(width, height, revision);
        if self.accumulator.is_complete(self.target_samples) {
            return None;
        }
        Some((width, height))
    }

    /// Averages one finished CPU trace pass in. Returns whether it fit.
    pub fn add_pass(&mut self, sample: &[[f32; 3]]) -> bool {
        self.accumulator.add_sample(sample)
    }

    /// The averaged linear image, ready to upload and display.
    pub fn resolved(&self) -> Option<&[[f32; 3]]> {
        self.accumulator.resolved()
    }
}

/// Converts one finished RGBA8 pass - what [`crate::render_scene`] emits,
/// already tone mapped - into the accumulator's triples.
///
/// The average of tone-mapped passes is not the tone map of the average
/// (noise converges in display space, not radiance), which is the price of
/// reusing the existing CPU tracer unchanged; it still converges to a clean
/// image.
pub fn rgba8_pass(pixels: &[u8]) -> Vec<[f32; 3]> {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|texel| {
            [
                f32::from(texel[0]) / 255.0,
                f32::from(texel[1]) / 255.0,
                f32::from(texel[2]) / 255.0,
            ]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba8_passes_convert_to_triples() {
        let converted = rgba8_pass(&[255, 128, 0, 255, 0, 0, 64, 255]);
        assert_eq!(converted.len(), 2);
        assert_eq!(converted[0], [1.0, 128.0 / 255.0, 0.0]);
        assert_eq!(converted[1], [0.0, 0.0, 64.0 / 255.0]);
        // A short tail is not a texel.
        assert_eq!(rgba8_pass(&[1, 2, 3]).len(), 0);
    }

    #[test]
    fn the_plan_traces_at_scale_until_the_target_is_reached() {
        let mut plan = PathTracePlan::new(2);
        let (width, height) = plan.begin_frame(7, (1280, 720), 0.5).unwrap();
        assert_eq!((width, height), (640, 360));
        assert!(plan.add_pass(&vec![[1.0, 0.5, 0.0]; (width * height) as usize]));
        // The second pass is still due at the same revision.
        assert_eq!(plan.begin_frame(7, (1280, 720), 0.5), Some((640, 360)));
        assert!(plan.add_pass(&vec![[0.0, 0.5, 1.0]; (width * height) as usize]));
        // The target is reached: nothing more to trace...
        assert_eq!(plan.begin_frame(7, (1280, 720), 0.5), None);
        // ...until the camera or scene changes, which starts it over.
        assert_eq!(plan.begin_frame(8, (1280, 720), 0.5), Some((640, 360)));
        assert_eq!(plan.accumulator().sample_count(), 0);
        assert!(plan.resolved().is_none());
    }

    #[test]
    fn a_scale_change_resets_too() {
        let mut plan = PathTracePlan::new(64);
        assert!(plan.begin_frame(1, (100, 100), 1.0).is_some());
        assert!(plan.add_pass(&vec![[0.5; 3]; 100 * 100]));
        assert!(plan.begin_frame(1, (100, 100), 0.25).is_some());
        assert_eq!(plan.accumulator().sample_count(), 0);
    }

    #[test]
    fn a_reset_clears_only_when_the_inputs_change() {
        let mut accumulator = PathTraceAccumulator::new();
        assert!(accumulator.reset(4, 2, 7));
        assert!(!accumulator.reset(4, 2, 7), "same inputs keep the average");
        assert!(accumulator.reset(4, 2, 8), "a new revision resets");
        assert!(accumulator.reset(2, 2, 8), "a new size resets");
        assert_eq!(accumulator.size(), (2, 2));
    }

    #[test]
    fn samples_average_and_reject_wrong_sizes() {
        let mut accumulator = PathTraceAccumulator::new();
        accumulator.reset(2, 1, 1);
        assert!(accumulator.resolved().is_none());
        assert!(accumulator.add_sample(&[[1.0, 0.0, 0.0], [0.5, 0.5, 0.5]]));
        assert!(accumulator.add_sample(&[[3.0, 2.0, 0.0], [0.5, 0.5, 0.5]]));
        let resolved = accumulator.resolved().unwrap();
        assert_eq!(resolved[0], [2.0, 1.0, 0.0]);
        assert_eq!(resolved[1], [0.5, 0.5, 0.5]);
        assert_eq!(accumulator.sample_count(), 2);
        // A pass of the wrong size is refused without touching the average.
        assert!(!accumulator.add_sample(&[[9.0, 9.0, 9.0]]));
        assert_eq!(accumulator.resolved().unwrap()[0], [2.0, 1.0, 0.0]);
    }

    #[test]
    fn non_finite_samples_do_not_poison_the_average() {
        let mut accumulator = PathTraceAccumulator::new();
        accumulator.reset(1, 1, 1);
        assert!(accumulator.add_sample(&[[f32::NAN, f32::INFINITY, 2.0]]));
        assert_eq!(accumulator.resolved().unwrap()[0], [0.0, 0.0, 2.0]);
    }

    #[test]
    fn completion_follows_the_target() {
        let mut accumulator = PathTraceAccumulator::new();
        accumulator.reset(1, 1, 1);
        assert!(!accumulator.is_complete(2));
        accumulator.add_sample(&[[0.0; 3]]);
        assert!(!accumulator.is_complete(2));
        accumulator.add_sample(&[[0.0; 3]]);
        assert!(accumulator.is_complete(2));
        // A zero target still means one sample.
        assert!(accumulator.is_complete(0));
    }
}
