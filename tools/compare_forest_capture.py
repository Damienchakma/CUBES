"""Side-by-side comparison of the Blender reference and a CUBES GPU capture.

    python tools/compare_forest_capture.py <capture.png> <output.png>
"""

import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw


def main():
    capture_path = Path(sys.argv[1])
    output_path = Path(sys.argv[2])
    reference = Path(__file__).resolve().parents[1] / "projects" / "Pine Forest" / "docs" / "reference" / "blender_reference.png"
    ref = Image.open(reference).convert("RGB")
    cap = Image.open(capture_path).convert("RGB").resize(ref.size, Image.LANCZOS)

    canvas = Image.new("RGB", (ref.width * 2 + 8, ref.height + 28), (24, 24, 24))
    canvas.paste(ref, (0, 28))
    canvas.paste(cap, (ref.width + 8, 28))
    draw = ImageDraw.Draw(canvas)
    draw.text((8, 8), "Blender original (.blend, Cycles 16 samples)", fill=(230, 230, 230))
    draw.text((ref.width + 16, 8), f"CUBES GPU ({capture_path.name})", fill=(230, 230, 230))
    canvas.save(output_path)

    for label, image in (("Blender", ref), ("CUBES", cap)):
        pixels = np.asarray(image, dtype=np.float32)
        lum = (pixels * [0.2126, 0.7152, 0.0722]).sum(axis=2)
        print(
            f"{label:8s} mean RGB={pixels.mean(axis=(0,1)).round(1)} "
            f"lum mean={lum.mean():.1f} p10={np.percentile(lum, 10):.1f} "
            f"p50={np.percentile(lum, 50):.1f} p90={np.percentile(lum, 90):.1f}"
        )
    print(f"wrote {output_path}")


main()
