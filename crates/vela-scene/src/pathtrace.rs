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

#[cfg(test)]
mod tests {
    use super::*;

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
