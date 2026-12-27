# Graphics quality report (Blender reference vs CUBES)

Reference: `projects/Pine Forest/docs/reference/blender_reference.png`
(Cycles CPU, 16 samples, 480×270, original `polyhaven_pine_fir_forest.blend`).
CUBES captures: bounded 40 m instance distance, 1280×720 runtime screenshot,
resized to 480×270 for side-by-side comparison
(`tools/compare_forest_capture.py`).

## Iterations (all with the same original geometry and camera)

| Capture | Changes | Blender mean RGB / lum | CUBES mean RGB / lum | p10 / p50 / p90 |
|---|---|---|---|---|
| `compare_04.png` | pre-UV-fix, unbounded | 105.7/96.3/72.2, 96.5 | 41.9/45.1/49.8, 44.7 | — |
| `compare_06.png` | corrected UVs, bounded 40 m, warm world | same | 76.6/75.9/71.5, 75.8 | 29.6/63.4/148.9 |
| `compare_07.png` | HDRI ×0.5 warm tint, sun 2.2, fog 0.004 | same | 115.4/106.8/90.1, 107.4 | 54.2/101.8/175.5 |
| `compare_08.png` | cutout leaf-transmission gate enabled | same | 115.7/106.9/89.9, 107.6 | 54.4/102.5/176.0 |
| `compare_09.png` | transmission 0.55/1.8 + HDRI sun halo | same | 120.4/111.6/93.6, 112.2 | 54.5/104.6/198.3 |
| `compare_10.png` | darker test (HDRI ×0.35, fog 0.0012) | same | 91.9/84.7/69.1, 85.1 | 30.0/69.4/186.3 |
| **`compare_11.png`** | **midpoint (HDRI ×0.42, sun 2.4, fog 0.0022)** | **same, p10 35.4 / p50 78.7 / p90 203.1** | **103.3/95.6/79.6, 96.0** | **39.6/83.4/191.5** |

## Root causes fixed
1. Curve-based GN prototypes stored `UVMap` as a `FLOAT_VECTOR` corner
   attribute; the exporter now reads it (pine_01: 16,988,889 corners, 57,694
   distinct UVs).
2. Y-up axis conversion was missing on GLB vertices and mishandled on world
   matrices; fixed in `blender_export_forest.py` and in the in-place GLB patch.
3. Leaf translucency was gated on `wind > 0`, but the original scene is static;
   cutout foliage cards now transmit sunlight.
4. LDR HDRI lost solar dynamic range; the HDRI sky now adds a sun halo derived
   from the directional sun.
5. Diagonal leaning foreground trunks were verified as genuine original
   `silver_fir_02..06` instances (0.5–1.03 rad tilt), not an importer bug.

## Honest remaining gaps
- Sky still lacks Blender's bright white-gold sun glow; foliage reads greyer
  and less lush than Cycles' multi-scattering needles; foreground stream/rocks
  are paler than the reference.
- The original compositor's volumetric `fog` view layer is approximated by
  uniform exponential scene fog.
- Bounded 40 m instance distance omits far trees; full fidelity (6.68 B tris)
  is unstable on this GPU under bounded safety rules.
