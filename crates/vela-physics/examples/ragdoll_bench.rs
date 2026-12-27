use glam::Vec3;
use std::time::Instant;
use vela_physics::{ArticulatedRagdoll, RagdollMode};

fn run(label: &str, count: usize, mode: RagdollMode, substeps: u32) {
    let mut ragdolls: Vec<ArticulatedRagdoll> = (0..count)
        .map(|i| {
            let mut r = ArticulatedRagdoll::humanoid(1.8, 0.0);
            r.config_mut().substeps = substeps;
            r.set_mode(mode);
            // Stagger the ragdolls so they do not overlap.
            r.translate(Vec3::new(i as f32 * 1.2, 0.0, 0.0));
            r.apply_impulse(2, Vec3::new(6.0, 1.0, 0.0));
            r
        })
        .collect();
    let frames = 240; // 4 seconds at 60 Hz
    let start = Instant::now();
    for _ in 0..frames {
        for r in ragdolls.iter_mut() {
            r.step(1.0 / 60.0);
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    let per_frame_ms = elapsed * 1000.0 / frames as f64;
    let total_mass: f32 = ragdolls.iter().map(|r| r.total_mass()).sum();
    let bodies = ragdolls.iter().map(|r| r.bodies().len()).sum::<usize>();
    let finite = ragdolls.iter().all(|r| {
        r.bodies()
            .iter()
            .all(|b| b.position.is_finite() && b.rotation.is_finite())
    });
    println!(
        "{label:28} substeps={substeps} | {per_frame_ms:7.3} ms/frame | bodies={bodies} mass={total_mass:.0} kg finite={finite}"
    );
}

fn main() {
    for substeps in [1, 2, 4] {
        run("1 passive ragdoll", 1, RagdollMode::Passive, substeps);
        run("1 active ragdoll", 1, RagdollMode::Active, substeps);
        run("4 simultaneous ragdolls", 4, RagdollMode::Active, substeps);
        run("4 passive ragdolls", 4, RagdollMode::Passive, substeps);
    }
}
