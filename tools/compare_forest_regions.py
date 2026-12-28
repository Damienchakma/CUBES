"""Measure fixed Pine Forest regions in a CUBES capture vs the Blender reference.

    python tools/compare_forest_regions.py <capture.png>

Regions are given in the 480x270 coordinate space of
`projects/Pine Forest/docs/reference/blender_reference.png`; the capture is
resized to that size with Lanczos filtering before measuring. The boxes were
chosen on the reference composition to isolate the foreground stream, a gap
of visible sky and the upper-left needle canopy.
"""

import sys
from pathlib import Path

import numpy as np
from PIL import Image

REGIONS = {
    "whole": (0, 0, 480, 270),
    "water": (56, 212, 248, 232),
    "sky gap": (348, 36, 444, 96),
    "canopy": (0, 48, 176, 108),
}


def mean_rgb(image, box):
    x0, y0, x1, y1 = box
    return image[y0:y1, x0:x1].mean(axis=(0, 1))


def main():
    root = Path(__file__).resolve().parents[1]
    reference = root / "projects/Pine Forest/docs/reference/blender_reference.png"
    ref = np.asarray(Image.open(reference).convert("RGB"), dtype=np.float64)
    cap = np.asarray(
        Image.open(sys.argv[1]).convert("RGB").resize((ref.shape[1], ref.shape[0]), Image.LANCZOS),
        dtype=np.float64,
    )
    print(f"{'region':8s} {'Blender RGB':>22s} {'CUBES RGB':>22s} {'delta (C - B)':>22s}")
    for name, box in REGIONS.items():
        a = mean_rgb(ref, box)
        b = mean_rgb(cap, box)
        print(
            f"{name:8s} {str(a.round(1)):>22s} {str(b.round(1)):>22s} "
            f"{str((b - a).round(1)):>22s}"
        )
    for label, image in (("Blender", ref), ("CUBES", cap)):
        lum = (image * [0.2126, 0.7152, 0.0722]).sum(axis=2)
        print(f"{label:8s} lum mean={lum.mean():.1f} p10={np.percentile(lum,10):.1f} "
              f"p50={np.percentile(lum,50):.1f} p90={np.percentile(lum,90):.1f}")


if __name__ == "__main__":
    main()
