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
    /// The mean absolute change of the last pass (see
    /// [`Self::last_change`]).
    last_change: f32,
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
        self.last_change = 0.0;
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
        let mut change = 0.0_f32;
        for (accumulated, value) in self.color.iter_mut().zip(sample) {
            for channel in 0..3 {
                let value = if value[channel].is_finite() {
                    value[channel]
                } else {
                    0.0
                };
                change += (value - accumulated[channel]).abs();
                accumulated[channel] += (value - accumulated[channel]) * weight;
            }
        }
        self.last_change = change / (self.color.len() * 3) as f32;
        true
    }

    /// The mean absolute change the last pass made to the average, per
    /// channel - the convergence signal adaptive sampling reads. Large while
    /// the image is still noisy, near zero once passes agree.
    pub fn last_change(&self) -> f32 {
        self.last_change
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
    /// When set, accumulation also stops once a pass changes the average by
    /// less than this (adaptive sampling).
    noise_floor: Option<f32>,
}

impl PathTracePlan {
    pub fn new(target_samples: u32) -> Self {
        Self {
            accumulator: PathTraceAccumulator::new(),
            target_samples: target_samples.max(1),
            noise_floor: None,
        }
    }

    /// Stops early once a pass changes the average by less than
    /// `noise_floor` (per channel, mean absolute). The target sample count
    /// stays the ceiling; a non-finite or non-positive floor disables it.
    pub fn with_adaptive(mut self, noise_floor: f32) -> Self {
        self.noise_floor = (noise_floor.is_finite() && noise_floor > 0.0).then_some(noise_floor);
        self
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
        // Adaptive sampling: two agreeing passes are enough evidence that
        // more passes would not change the picture.
        if let Some(floor) = self.noise_floor
            && self.accumulator.sample_count() >= 2
            && self.accumulator.last_change() < floor
        {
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

    /// The averaged image with `iterations` of edge-aware denoising applied,
    /// or `None` before the first pass.
    pub fn resolved_denoised(&self, iterations: u32) -> Option<Vec<[f32; 3]>> {
        let resolved = self.resolved()?;
        let (width, height) = self.accumulator.size();
        Some(denoise(resolved, width, height, iterations))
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

/// Edge-aware denoising of an accumulated path-traced image.
///
/// An iterative à-trous (hole) wavelet filter: each pass convolves with the
/// five-tap B3-spline kernel, spacing the taps `2^pass` pixels apart, and
/// weights every tap by how close its colour is to the centre pixel. Flat
/// noisy regions average together, while a tap across a colour edge is
/// rejected, so edges survive the blur. `iterations` is clamped to 8 - each
/// pass doubles the reach and the cost is linear in it.
///
/// Returns the input unchanged when it does not match `width` x `height`.
pub fn denoise(image: &[[f32; 3]], width: u32, height: u32, iterations: u32) -> Vec<[f32; 3]> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || image.len() != w * h {
        return image.to_vec();
    }
    // The edge-stopping scale: colour distances are in display range, and
    // this is roughly the distance of one quantum of visible noise.
    const SIGMA: f32 = 0.05;
    const KERNEL: [f32; 5] = [1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0];
    let mut current = image.to_vec();
    for pass in 0..iterations.min(8) {
        let step = 1usize << pass;
        let mut next = current.clone();
        for y in 0..h {
            for x in 0..w {
                let center = current[y * w + x];
                let mut sum = [0.0f32; 3];
                let mut weight_sum = 0.0f32;
                for (dy, kernel_y) in KERNEL.iter().enumerate() {
                    let sy = y as i64 + (dy as i64 - 2) * step as i64;
                    if sy < 0 || sy >= h as i64 {
                        continue;
                    }
                    for (dx, kernel_x) in KERNEL.iter().enumerate() {
                        let sx = x as i64 + (dx as i64 - 2) * step as i64;
                        if sx < 0 || sx >= w as i64 {
                            continue;
                        }
                        let sample = current[sy as usize * w + sx as usize];
                        let distance = (sample[0] - center[0]).abs()
                            + (sample[1] - center[1]).abs()
                            + (sample[2] - center[2]).abs();
                        let edge = 1.0 / (1.0 + (distance / SIGMA).powi(2));
                        let weight = kernel_x * kernel_y * edge;
                        for channel in 0..3 {
                            sum[channel] += sample[channel] * weight;
                        }
                        weight_sum += weight;
                    }
                }
                if weight_sum > 0.0 {
                    for channel in 0..3 {
                        next[y * w + x][channel] = sum[channel] / weight_sum;
                    }
                }
            }
        }
        current = next;
    }
    current
}

/// Peak signal-to-noise ratio of `image` against `reference`, in dB.
///
/// Pixels are in display range (0..1). Identical images report 99 dB
/// (a finite stand-in for infinity); a size mismatch or an empty input
/// is `None`.
pub fn psnr(reference: &[[f32; 3]], image: &[[f32; 3]]) -> Option<f32> {
    if reference.is_empty() || reference.len() != image.len() {
        return None;
    }
    let mut squared_error = 0.0f64;
    for (expected, actual) in reference.iter().zip(image) {
        for channel in 0..3 {
            let difference = f64::from(expected[channel]) - f64::from(actual[channel]);
            squared_error += difference * difference;
        }
    }
    let mean = squared_error / (reference.len() * 3) as f64;
    if mean <= f64::from(f32::EPSILON) {
        return Some(99.0);
    }
    Some((10.0 * (1.0 / mean).log10()) as f32)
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
    fn denoise_leaves_a_mismatched_image_alone() {
        assert!(denoise(&[], 0, 0, 3).is_empty());
        let image = [[0.2, 0.4, 0.6]; 3];
        assert_eq!(denoise(&image, 4, 4, 3), image, "no resize on a bad size");
    }

    #[test]
    fn denoise_smooths_noise_on_a_flat_field() {
        let (width, height) = (16u32, 16u32);
        // A flat mid-grey with small pseudo-random noise, the amplitude left
        // after a few accumulated passes.
        let mut seed = 0x2545_f491u32;
        let noisy: Vec<[f32; 3]> = (0..(width * height) as usize)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let jitter = (seed >> 16) as f32 / 65535.0 - 0.5;
                [0.5 + 0.04 * jitter; 3]
            })
            .collect();
        let variance = |image: &[[f32; 3]]| {
            let mean: f32 = image.iter().map(|p| p[0]).sum::<f32>() / image.len() as f32;
            image.iter().map(|p| (p[0] - mean).powi(2)).sum::<f32>() / image.len() as f32
        };
        let cleaned = denoise(&noisy, width, height, 3);
        assert_eq!(cleaned.len(), noisy.len());
        assert!(
            variance(&cleaned) < variance(&noisy) * 0.5,
            "noise should average out: {:?} vs {:?}",
            variance(&cleaned),
            variance(&noisy)
        );
        // The average level is preserved.
        let mean: f32 = cleaned.iter().map(|p| p[0]).sum::<f32>() / cleaned.len() as f32;
        assert!((mean - 0.5).abs() < 0.02, "mean drifted to {mean}");
    }

    #[test]
    fn denoise_keeps_a_sharp_edge() {
        let (width, height) = (16u32, 16u32);
        let image: Vec<[f32; 3]> = (0..(width * height) as usize)
            .map(|index| {
                let x = index % width as usize;
                if x < 8 { [0.1; 3] } else { [0.9; 3] }
            })
            .collect();
        let cleaned = denoise(&image, width, height, 3);
        let at = |x: usize, y: usize| cleaned[y * width as usize + x][0];
        assert!(at(7, 8) < 0.2, "dark side stayed dark: {}", at(7, 8));
        assert!(at(8, 8) > 0.8, "bright side stayed bright: {}", at(8, 8));
    }

    #[test]
    fn the_plan_denoises_the_resolved_image() {
        let mut plan = PathTracePlan::new(1);
        assert_eq!(plan.resolved_denoised(2), None);
        assert!(plan.begin_frame(1, (8, 8), 1.0).is_some());
        assert!(plan.add_pass(&vec![[0.5; 3]; 64]));
        let denoised = plan.resolved_denoised(2).unwrap();
        assert_eq!(denoised.len(), 64);
        assert!(denoised[0][0] > 0.45 && denoised[0][0] < 0.55);
    }

    #[test]
    fn psnr_measures_the_error() {
        let reference = [[0.5; 3], [0.25; 3]];
        assert_eq!(psnr(&reference, &reference), Some(99.0));
        // A uniform error of 0.1 is an MSE of 0.01, which is 20 dB.
        let off = reference.map(|pixel| pixel.map(|channel| channel + 0.1));
        let measured = psnr(&reference, &off).unwrap();
        assert!((measured - 20.0).abs() < 1e-3, "{measured}");
        assert_eq!(psnr(&reference, &[[0.0; 3]]), None, "size mismatch");
        assert_eq!(psnr(&[], &[]), None, "empty");
    }

    #[test]
    fn denoising_raises_the_psnr_of_a_noisy_pass() {
        // A synthetic edge image with deterministic noise: the denoised
        // image must be measurably closer to the clean reference, and more
        // accumulated passes must keep improving both forms.
        let (width, height) = (24u32, 24u32);
        let clean: Vec<[f32; 3]> = (0..(width * height) as usize)
            .map(|index| {
                let x = (index % width as usize) as f32 / width as f32;
                let y = (index / width as usize) as f32 / height as f32;
                let value = if x < 0.5 { 0.15 } else { 0.8 };
                [value + y * 0.1; 3]
            })
            .collect();
        let mut seed = 0x1234_5678u32;
        let mut noisy_pass = || {
            clean
                .iter()
                .map(|pixel| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let jitter = (seed >> 16) as f32 / 65535.0 - 0.5;
                    pixel.map(|channel| (channel + 0.12 * jitter).clamp(0.0, 1.0))
                })
                .collect::<Vec<_>>()
        };
        let mut plan = PathTracePlan::new(8);
        assert_eq!(
            plan.begin_frame(1, (width, height), 1.0),
            Some((width, height))
        );
        let mut raw = Vec::new();
        let mut denoised = Vec::new();
        for _ in 0..4 {
            assert!(plan.add_pass(&noisy_pass()));
            raw.push(psnr(&clean, plan.resolved().unwrap()).unwrap());
            let filtered = plan.resolved_denoised(2).unwrap();
            denoised.push(psnr(&clean, &filtered).unwrap());
        }
        assert!(
            denoised[0] > raw[0] + 1.0,
            "denoise at one pass: raw {} denoised {}",
            raw[0],
            denoised[0]
        );
        assert!(denoised[3] > denoised[0], "more passes help: {denoised:?}");
        assert!(raw[3] > raw[0], "raw accumulation converges: {raw:?}");
    }

    #[test]
    fn adaptive_accumulation_stops_once_passes_agree() {
        // Two identical passes change nothing: with a noise floor the plan
        // stops well before its target.
        let mut plan = PathTracePlan::new(64).with_adaptive(0.01);
        assert!(plan.begin_frame(1, (4, 2), 1.0).is_some());
        assert!(plan.add_pass(&[[0.5; 3]; 8]));
        assert!(plan.begin_frame(1, (4, 2), 1.0).is_some());
        assert!(plan.add_pass(&[[0.5; 3]; 8]));
        assert_eq!(plan.begin_frame(1, (4, 2), 1.0), None);
        assert!(plan.accumulator().sample_count() < 64, "stopped early");

        // Disagreeing passes keep it going.
        let mut noisy = PathTracePlan::new(64).with_adaptive(0.01);
        assert!(noisy.begin_frame(2, (4, 2), 1.0).is_some());
        assert!(noisy.add_pass(&[[0.0; 3]; 8]));
        assert!(noisy.begin_frame(2, (4, 2), 1.0).is_some());
        assert!(noisy.add_pass(&[[1.0; 3]; 8]));
        assert!(noisy.begin_frame(2, (4, 2), 1.0).is_some());

        // A camera move starts over, so the convergence signal does too.
        assert!(plan.begin_frame(9, (4, 2), 1.0).is_some());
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
