"""Generate cutout foliage textures for the forest showcase canopies.

A leaf cluster drawn as overlapping ellipse leaves on a transparent
background: the canopy cards are alpha-cutout quads, so the silhouette is
ragged leaves instead of a smooth sphere.
"""

import math

import sys
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parent.parent
PROJECT = ROOT / "projects" / (sys.argv[1] if len(sys.argv) > 1 else "Emerald Horizons")
FOLIAGE = PROJECT / "assets" / "textures" / "foliage"
FOLIAGE.mkdir(parents=True, exist_ok=True)
from PIL import Image, ImageDraw

SIZE = 256
rng = np.random.default_rng(11)
image = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
draw = ImageDraw.Draw(image)
center = SIZE / 2


def leaf_color(depth):
    # Lighter at the rim, darker towards the middle of the cluster. The
    # palette follows the measured mean of the real fern asset (86, 98,
    # 42): a yellow-green with red close to green, not a saturated
    # poster green that reads black in shade.
    green = 0.36 + 0.34 * depth + rng.uniform(-0.06, 0.06)
    return (
        int(255 * rng.uniform(0.26, 0.40)),
        int(255 * max(0.10, min(1.0, green))),
        int(255 * rng.uniform(0.12, 0.22)),
        int(255 * rng.uniform(0.85, 1.0)),
    )


count = 950
for _ in range(count):
    angle = rng.uniform(0.0, math.tau)
    # Denser in the middle, thinning towards the edge of the cluster.
    radius = SIZE * 0.46 * rng.random() ** 0.55
    x = center + math.cos(angle) * radius
    y = center + math.sin(angle) * radius * 0.88
    depth = 1.0 - radius / (SIZE * 0.46)
    length = rng.uniform(8.0, 19.0) * (0.7 + 0.5 * depth)
    width = length * rng.uniform(0.32, 0.5)
    heading = angle + rng.uniform(-0.9, 0.9)
    dx, dy = math.cos(heading) * length / 2, math.sin(heading) * length / 2
    nx, ny = -math.sin(heading) * width / 2, math.cos(heading) * width / 2
    draw.polygon(
        [
            (x + dx, y + dy),
            (x + nx, y + ny),
            (x - dx, y - dy),
            (x - nx, y - ny),
        ],
        fill=leaf_color(depth),
    )

image.save(str(FOLIAGE / "leaf_cluster.png"))
print("wrote leaf_cluster.png")

# A fern frond: a midrib with paired pinnae, tapering to the tip, drawn
# upright so the card's height axis is the frond's length.
frond = Image.new("RGBA", (128, 256), (0, 0, 0, 0))
draw = ImageDraw.Draw(frond)
midrib = 64
draw.line([(midrib, 250), (midrib, 20)], fill=(74, 96, 46, 255), width=3)
pairs = 26
for index in range(pairs):
    t = index / (pairs - 1)
    y = 240 - t * 215
    span = (1.0 - t) ** 0.8 * 54 + 6
    droop = 6 + t * 10
    leaf = (
        int(255 * (0.24 + 0.12 * rng.random())),
        int(255 * (0.34 + 0.10 * rng.random())),
        int(255 * (0.14 + 0.06 * rng.random())),
        255,
    )
    for side in (-1, 1):
        tip_x = midrib + side * span
        # A quad, not a hairline triangle: thicker pinnae keep their alpha
        # coverage in the mip chain, so the card does not dissolve into
        # white specks at distance.
        draw.polygon(
            [
                (midrib, y - 3),
                (tip_x, y + droop),
                (tip_x, y + droop + 4),
                (midrib, y + 4),
            ],
            fill=leaf,
        )
frond.save(str(FOLIAGE / "fern_frond.png"))
print("wrote fern_frond.png")

# A grass tuft: blades fanning up from a common root, for the upright cards.
tuft = Image.new("RGBA", (128, 128), (0, 0, 0, 0))
draw = ImageDraw.Draw(tuft)
# Dense blades: a sparse tuft averages to a pale blob at mip level, which
# the MSAA edge resolves against the sky into a white shell at distance.
for _ in range(42):
    root_x = 64 + rng.uniform(-10, 10)
    lean = rng.uniform(-34, 34)
    height = rng.uniform(60, 126)
    width = rng.uniform(2.0, 4.0)
    green = (
        int(255 * rng.uniform(0.22, 0.32)),
        int(255 * rng.uniform(0.34, 0.48)),
        int(255 * rng.uniform(0.12, 0.20)),
        255,
    )
    draw.polygon(
        [
            (root_x - width, 127),
            (root_x + width, 127),
            (root_x + lean, 127 - height),
        ],
        fill=green,
    )
tuft.save(str(FOLIAGE / "grass_tuft.png"))
print("wrote grass_tuft.png")
