//! A small deterministic CPU particle simulation.
//!
//! One system per emitter entity. Spawning is rate-accumulated and the
//! random stream is seeded, so a given emitter with a fixed timestep
//! produces the same particles on every run — placement previews in the
//! editor match the runtime. Rendering is deliberately plain: each
//! particle is one instanced primitive through the normal mesh path, so
//! particles need no dedicated pipeline yet.

use std::collections::BTreeMap;

/// Playback parameters of one emitter, detached from the component so the
/// simulation can be tested and shared without a scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleSpec {
    pub enabled: bool,
    pub color: [f32; 3],
    pub rate_per_second: f32,
    pub lifetime_seconds: f32,
    pub speed_mps: f32,
    /// 0 = straight up the emitter's local +Y, 1 = full sphere.
    pub spread: f32,
    /// Multiple of Earth gravity applied to velocity (negative rises).
    pub gravity_scale: f32,
    pub size_m: f32,
}

impl Default for ParticleSpec {
    fn default() -> Self {
        Self {
            enabled: true,
            color: [1.0, 0.7, 0.3],
            rate_per_second: 30.0,
            lifetime_seconds: 1.2,
            speed_mps: 2.0,
            spread: 0.6,
            gravity_scale: 0.35,
            size_m: 0.08,
        }
    }
}

impl ParticleSpec {
    pub fn validated(&self) -> Self {
        let finite = |value: f32, fallback: f32| {
            if value.is_finite() { value } else { fallback }
        };
        Self {
            enabled: self.enabled,
            color: [
                finite(self.color[0], 1.0).clamp(0.0, 8.0),
                finite(self.color[1], 0.7).clamp(0.0, 8.0),
                finite(self.color[2], 0.3).clamp(0.0, 8.0),
            ],
            rate_per_second: finite(self.rate_per_second, 30.0).clamp(0.0, 10_000.0),
            lifetime_seconds: finite(self.lifetime_seconds, 1.2).clamp(0.01, 3600.0),
            speed_mps: finite(self.speed_mps, 2.0).clamp(0.0, 1000.0),
            spread: finite(self.spread, 0.6).clamp(0.0, 1.0),
            gravity_scale: finite(self.gravity_scale, 0.35).clamp(-4.0, 8.0),
            size_m: finite(self.size_m, 0.08).clamp(0.001, 100.0),
        }
    }
}

/// One live particle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub age: f32,
    pub life: f32,
    pub size: f32,
}

/// Hard cap per emitter, so a runaway rate cannot exhaust memory.
pub const MAX_PARTICLES_PER_EMITTER: usize = 4096;

fn splitmix_unit(state: &mut u64) -> f32 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut value = *state;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^= value >> 31;
    ((value >> 11) as f32) * (1.0 / (1_u64 << 53) as f32)
}

/// The simulation state of one emitter.
#[derive(Clone, Debug)]
pub struct ParticleSystem {
    particles: Vec<Particle>,
    accumulator: f32,
    rng_state: u64,
}

impl Default for ParticleSystem {
    fn default() -> Self {
        Self::new(0)
    }
}

impl ParticleSystem {
    pub fn new(seed: u64) -> Self {
        Self {
            particles: Vec::new(),
            accumulator: 0.0,
            rng_state: seed ^ 0x9e37_79b9_u64,
        }
    }

    pub fn particles(&self) -> &[Particle] {
        &self.particles
    }

    pub fn len(&self) -> usize {
        self.particles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.particles.is_empty()
    }

    /// Advances the simulation by `delta` seconds from `origin`.
    ///
    /// Spawned particles integrate in the same step they appear, which
    /// keeps a fixed-timestep run bit-stable: no particle is ever drawn at
    /// age zero for a whole frame.
    pub fn update(&mut self, spec_in: &ParticleSpec, origin: [f32; 3], delta: f32) {
        if !delta.is_finite() || delta <= 0.0 {
            return;
        }
        let spec = spec_in.validated();
        if spec.enabled {
            self.accumulator += spec.rate_per_second * delta;
            while self.accumulator >= 1.0 && self.particles.len() < MAX_PARTICLES_PER_EMITTER {
                self.accumulator -= 1.0;
                self.spawn(&spec, origin);
            }
            if self.particles.len() >= MAX_PARTICLES_PER_EMITTER {
                self.accumulator = 0.0;
            }
        } else {
            self.accumulator = 0.0;
        }
        let gravity = -9.8 * spec.gravity_scale * delta;
        for particle in &mut self.particles {
            particle.age += delta;
            particle.velocity[1] += gravity;
            particle.position[0] += particle.velocity[0] * delta;
            particle.position[1] += particle.velocity[1] * delta;
            particle.position[2] += particle.velocity[2] * delta;
        }
        self.particles
            .retain(|particle| particle.age < particle.life);
    }

    fn spawn(&mut self, spec: &ParticleSpec, origin: [f32; 3]) {
        let theta = splitmix_unit(&mut self.rng_state) * std::f32::consts::TAU;
        let cos_phi = splitmix_unit(&mut self.rng_state) * 2.0 - 1.0;
        let sin_phi = (1.0 - cos_phi * cos_phi).max(0.0).sqrt();
        let random_dir = [sin_phi * theta.cos(), cos_phi, sin_phi * theta.sin()];
        let up = [0.0, 1.0, 0.0];
        let spread = spec.spread;
        let mut direction = [
            up[0] + (random_dir[0] - up[0]) * spread,
            up[1] + (random_dir[1] - up[1]) * spread,
            up[2] + (random_dir[2] - up[2]) * spread,
        ];
        let length = (direction[0] * direction[0]
            + direction[1] * direction[1]
            + direction[2] * direction[2])
            .sqrt()
            .max(1e-6);
        for component in &mut direction {
            *component /= length;
        }
        let speed = spec.speed_mps * (0.4 + 0.6 * splitmix_unit(&mut self.rng_state));
        let size_jitter = 0.6 + 0.8 * splitmix_unit(&mut self.rng_state);
        self.particles.push(Particle {
            position: origin,
            velocity: [
                direction[0] * speed,
                direction[1] * speed,
                direction[2] * speed,
            ],
            age: 0.0,
            life: spec.lifetime_seconds * (0.7 + 0.6 * splitmix_unit(&mut self.rng_state)),
            size: spec.size_m * size_jitter,
        });
    }
}

/// The emitter systems of a scene, keyed by entity id.
#[derive(Default)]
pub struct ParticleWorld {
    systems: BTreeMap<u64, ParticleSystem>,
}

impl ParticleWorld {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn system_mut(&mut self, entity: u64, seed: u64) -> &mut ParticleSystem {
        self.systems
            .entry(entity)
            .or_insert_with(|| ParticleSystem::new(seed))
    }

    pub fn get(&self, entity: u64) -> Option<&ParticleSystem> {
        self.systems.get(&entity)
    }

    pub fn retain(&mut self, alive: impl Fn(u64) -> bool) {
        self.systems.retain(|entity, _| alive(*entity));
    }

    pub fn clear(&mut self) {
        self.systems.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawning_is_rate_accumulated_and_capped_by_lifetime() {
        let spec = ParticleSpec {
            rate_per_second: 10.0,
            lifetime_seconds: 0.5,
            ..Default::default()
        };
        let mut system = ParticleSystem::new(7);
        for _ in 0..10 {
            system.update(&spec, [0.0; 3], 0.1);
        }
        // One second at 10/s with 0.35-0.65 s effective lifetimes: roughly
        // the last half-second of spawns is still alive.
        assert!(
            (3..=8).contains(&system.len()),
            "alive after 1 s: {}",
            system.len()
        );
        for particle in system.particles() {
            assert!(particle.age < particle.life);
            assert!(particle.size > 0.0);
        }
    }

    #[test]
    fn the_same_seed_replays_the_same_particles() {
        let spec = ParticleSpec::default();
        let mut first = ParticleSystem::new(99);
        let mut second = ParticleSystem::new(99);
        for _ in 0..20 {
            first.update(&spec, [1.0, 2.0, 3.0], 0.05);
            second.update(&spec, [1.0, 2.0, 3.0], 0.05);
        }
        assert_eq!(first.particles(), second.particles());
        let mut other = ParticleSystem::new(100);
        for _ in 0..20 {
            other.update(&spec, [1.0, 2.0, 3.0], 0.05);
        }
        assert_ne!(first.particles(), other.particles());
    }

    #[test]
    fn gravity_pulls_particles_down_and_a_negative_scale_rises() {
        let spec = ParticleSpec {
            rate_per_second: 10.0,
            lifetime_seconds: 10.0,
            speed_mps: 0.0,
            spread: 0.0,
            gravity_scale: 1.0,
            ..Default::default()
        };
        let mut system = ParticleSystem::new(1);
        system.update(&spec, [0.0, 10.0, 0.0], 0.5);
        let falling = system.particles()[0];
        assert!(falling.velocity[1] < 0.0, "gravity must pull down");
        assert!(falling.position[1] < 10.0);

        let rising_spec = ParticleSpec {
            gravity_scale: -1.0,
            ..spec
        };
        let mut rising = ParticleSystem::new(1);
        rising.update(&rising_spec, [0.0, 10.0, 0.0], 0.5);
        assert!(rising.particles()[0].velocity[1] > 0.0);
    }

    #[test]
    fn a_disabled_emitter_spawns_nothing_and_the_cap_holds() {
        let mut system = ParticleSystem::new(3);
        let off = ParticleSpec {
            enabled: false,
            ..Default::default()
        };
        system.update(&off, [0.0; 3], 1.0);
        assert!(system.is_empty());

        let flood = ParticleSpec {
            rate_per_second: 100_000.0,
            lifetime_seconds: 10.0,
            ..Default::default()
        };
        system.update(&flood, [0.0; 3], 1.0);
        assert_eq!(system.len(), MAX_PARTICLES_PER_EMITTER);
    }
}
