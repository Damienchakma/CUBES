# ADR 0001 - Reconcile the Qwen research handbook with the existing CUBES architecture

Date: 2026-12-17. Status: accepted (lead decision, reversible where noted).

## Context

The handbook recommends rebuilding the core around Bevy ECS, Rapier and a
deferred renderer. CUBES already ships a working custom Rust engine
(`vela-scene` scene model, wgpu forward+ renderer, own physics solver, egui
editor) with a 140-row capability audit, GPU-verified rendering and hundreds
of tests. The governing directives also say to preserve working systems and
not to rewrite the architecture without an evidence-based decision.

## Decisions

1. **ECS**: do not migrate to Bevy. CUBES' scene model is a fat-enum
   component store with a transform hierarchy; the renderer consumes a
   data-oriented snapshot each frame. `vela-ecs` is dead code and must be
   deleted or wired, not extended. Revisit only if profiling shows the scene
   layer is a bottleneck (no such evidence today).
2. **Physics**: do not replace the solver by default. Evaluate Rapier (and
   the current solver) on correctness, determinism, features, serialization,
   licence and integration with an ADR and benchmark scene before any
   replacement. The current solver is tested and integrated with the
   character controller.
3. **Rendering**: keep wgpu + the forward+ renderer. The tiered-backend idea
   already exists as explicit backend policies; the OpenGL 2.1 tier is a
   documented post-competition spike because that hardware cannot run the
   current wgpu path.
4. **Terrain/Forest**: adopt the handbook's direction (chunked/LOD terrain,
   material layers, splines, procedural species, ecosystem rules,
   instancing/LOD/impostors) as roadmap items; these are additive, not
   replacements.
5. **AI**: keep the deterministic intent/operation layer as the actor
   interface; the VLM critique is an optional bounded layer on top, never the
   authority on whether work is good.

## Consequences

- No multi-month rewrite; the competition deadline stays achievable.
- The roadmap now explicitly lists the handbook's missing systems.
- Every later adoption must update `docs/architecture/RESEARCH_TRACEABILITY.md`
  and this record.
