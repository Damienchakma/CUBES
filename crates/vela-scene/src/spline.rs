//! Splines: curves through control points.
//!
//! A spline is authored as a list of points and sampled by parameter (`t`
//! from 0 to 1) or by arc length. Linear keeps the authored polyline exactly;
//! Catmull-Rom bends smoothly through every point (the standard
//! centripetal-free form, good for roads and rivers).
//!
//! Everything here is plain math, testable without a graphics device. The
//! scene stores a [`SplineComponent`] on an entity, the renderer turns a
//! sampled spline into a ribbon mesh, and the terrain tools can carve along
//! the same samples.

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// How a spline bends between its points.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SplineInterpolation {
    /// Straight segments between the points.
    Linear,
    /// A smooth curve through every point.
    #[default]
    CatmullRom,
}

/// A curve through control points.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Spline {
    pub points: Vec<Vec3>,
    /// Whether the last point connects back to the first.
    pub closed: bool,
    pub interpolation: SplineInterpolation,
}

impl Spline {
    /// The number of curve segments: one per gap between points (plus one
    /// for a closed loop).
    pub fn segment_count(&self) -> usize {
        match self.points.len() {
            0 | 1 => 0,
            count if self.closed => count,
            count => count - 1,
        }
    }

    /// The point at parameter `t` in 0..=1. A one-point spline is that
    /// point, an empty one the origin; `t` outside the range clamps.
    pub fn sample(&self, t: f32) -> Vec3 {
        let segments = self.segment_count();
        if segments == 0 {
            return self.points.first().copied().unwrap_or(Vec3::ZERO);
        }
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let scaled = t * segments as f32;
        let segment = (scaled.floor() as usize).min(segments - 1);
        let local = (scaled - segment as f32).clamp(0.0, 1.0);
        match self.interpolation {
            SplineInterpolation::Linear => {
                let from = self.point(segment);
                let to = self.point(segment + 1);
                from.lerp(to, local)
            }
            SplineInterpolation::CatmullRom => {
                let p0 = self.point_clamped(segment as isize - 1);
                let p1 = self.point_clamped(segment as isize);
                let p2 = self.point_clamped(segment as isize + 1);
                let p3 = self.point_clamped(segment as isize + 2);
                catmull_rom(p0, p1, p2, p3, local)
            }
        }
    }

    /// The point at `index`, wrapping around a closed spline (and clamping
    /// at the ends of an open one).
    fn point(&self, index: usize) -> Vec3 {
        let count = self.points.len();
        if count == 0 {
            return Vec3::ZERO;
        }
        if self.closed {
            self.points[index % count]
        } else {
            self.points[index.min(count - 1)]
        }
    }

    /// The point at `index` in the path's own order, clamped for the
    /// tangent lookups of an open spline (never wrapping).
    fn point_clamped(&self, index: isize) -> Vec3 {
        let count = self.points.len() as isize;
        if count == 0 {
            return Vec3::ZERO;
        }
        if self.closed {
            self.points[index.rem_euclid(count) as usize]
        } else {
            self.points[index.clamp(0, count - 1) as usize]
        }
    }

    /// The length of the curve, measured on `samples` straight segments.
    pub fn length(&self, samples: usize) -> f32 {
        let samples = samples.clamp(1, 100_000);
        let mut length = 0.0;
        let mut previous = self.sample(0.0);
        for step in 1..=samples {
            let point = self.sample(step as f32 / samples as f32);
            length += (point - previous).length();
            previous = point;
        }
        length
    }

    /// Points spaced about `spacing` metres apart along the curve, from the
    /// start to the end (inclusive). The first point is always the start.
    pub fn resample(&self, spacing: f32) -> Vec<Vec3> {
        if self.points.is_empty() {
            return Vec::new();
        }
        if !(spacing.is_finite() && spacing > 0.0) {
            return self.points.clone();
        }
        // A fine parameter walk, then a greedy walk along it by length.
        const STEPS: usize = 1024;
        let polyline: Vec<Vec3> = (0..=STEPS)
            .map(|step| self.sample(step as f32 / STEPS as f32))
            .collect();
        let mut result = vec![polyline[0]];
        let mut travelled = 0.0;
        let mut next = spacing;
        for pair in polyline.windows(2) {
            let segment = (pair[1] - pair[0]).length();
            if segment <= 1e-9 {
                continue;
            }
            while travelled + segment >= next {
                let along = (next - travelled) / segment;
                result.push(pair[0].lerp(pair[1], along));
                next += spacing;
            }
            travelled += segment;
        }
        let end = *polyline.last().expect("the walk has samples");
        if result
            .last()
            .is_none_or(|last| (*last - end).length() > spacing * 0.1)
        {
            result.push(end);
        }
        result
    }
}

/// The Catmull-Rom point of one segment.
fn catmull_rom(p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, t: f32) -> Vec3 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

/// What a spline is used for - the renderer and the tools read this.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SplineKind {
    /// A path or road: a flat ribbon on the ground.
    #[default]
    Path,
    /// A river: a ribbon carved into the terrain.
    River,
}

/// A spline in the scene: the curve, its width and what it is for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SplineComponent {
    pub spline: Spline,
    pub kind: SplineKind,
    /// The ribbon width in metres.
    pub width: f32,
    /// How deep a river is carved, in metres.
    pub depth: f32,
    /// Whether the ribbon is drawn.
    pub visible: bool,
}

impl Default for SplineComponent {
    fn default() -> Self {
        Self {
            spline: Spline::default(),
            kind: SplineKind::Path,
            width: 4.0,
            depth: 1.0,
            visible: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line() -> Spline {
        Spline {
            points: vec![
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(10.0, 0.0, 0.0),
                Vec3::new(10.0, 0.0, 10.0),
            ],
            ..Spline::default()
        }
    }

    #[test]
    fn a_linear_spline_is_the_authored_polyline() {
        let spline = Spline {
            interpolation: SplineInterpolation::Linear,
            ..line()
        };
        assert_eq!(spline.sample(0.0), Vec3::ZERO);
        assert_eq!(spline.sample(0.5), Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(spline.sample(1.0), Vec3::new(10.0, 0.0, 10.0));
        // Outside the range clamps, garbage falls back to the start.
        assert_eq!(spline.sample(9.0), Vec3::new(10.0, 0.0, 10.0));
        assert_eq!(spline.sample(f32::NAN), Vec3::ZERO);
        assert!((spline.length(64) - 20.0).abs() < 0.2);
    }

    #[test]
    fn a_catmull_rom_spline_passes_through_its_points_and_curves() {
        let spline = line();
        assert_eq!(spline.sample(0.0), Vec3::ZERO);
        assert_eq!(spline.sample(0.5), Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(spline.sample(1.0), Vec3::new(10.0, 0.0, 10.0));
        // The curve bends: the middle of the second segment is not on the
        // straight chord from the corner to the end.
        let middle = spline.sample(0.75);
        let chord = Vec3::new(10.0, 0.0, 0.0).lerp(Vec3::new(10.0, 0.0, 10.0), 0.5);
        assert!((middle - chord).length() > 0.3, "{middle:?}");
        // And it is continuous: nearby parameters give nearby points.
        for t in [0.1, 0.33, 0.5, 0.66, 0.9] {
            assert!(
                (spline.sample(t + 0.001) - spline.sample(t)).length() < 0.1,
                "a jump at {t}"
            );
        }
    }

    #[test]
    fn a_closed_spline_wraps_and_resamples_by_spacing() {
        let square = Spline {
            points: vec![
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(10.0, 0.0, 0.0),
                Vec3::new(10.0, 0.0, 10.0),
                Vec3::new(0.0, 0.0, 10.0),
            ],
            closed: true,
            interpolation: SplineInterpolation::Linear,
        };
        assert_eq!(square.segment_count(), 4);
        assert_eq!(square.sample(0.0), square.sample(1.0));
        assert!((square.length(256) - 40.0).abs() < 0.3);

        let samples = square.resample(2.0);
        assert!(!samples.is_empty());
        let mut walked = 0.0;
        for pair in samples.windows(2) {
            let step = (pair[1] - pair[0]).length();
            assert!((step - 2.0).abs() < 0.2, "step {step}");
            walked += step;
        }
        assert!(walked > 30.0, "walked {walked}");
    }

    #[test]
    fn degenerate_splines_are_safe() {
        let empty = Spline::default();
        assert_eq!(empty.sample(0.5), Vec3::ZERO);
        assert_eq!(empty.length(16), 0.0);
        assert!(empty.resample(1.0).is_empty());
        let single = Spline {
            points: vec![Vec3::X],
            ..Spline::default()
        };
        assert_eq!(single.sample(0.5), Vec3::X);
        assert_eq!(single.resample(1.0), vec![Vec3::X]);
        assert_eq!(single.resample(f32::NAN), vec![Vec3::X]);
    }

    #[test]
    fn the_component_round_trips() {
        let component = SplineComponent {
            spline: line(),
            kind: SplineKind::River,
            width: 6.5,
            depth: 2.0,
            visible: true,
        };
        let json = serde_json::to_value(&component).unwrap();
        assert_eq!(json["kind"], "river");
        let restored: SplineComponent = serde_json::from_value(json).unwrap();
        assert_eq!(restored, component);
        // A legacy file without the fields gets the defaults.
        let legacy: SplineComponent = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.width, 4.0);
        assert_eq!(legacy.kind, SplineKind::Path);
    }
}
