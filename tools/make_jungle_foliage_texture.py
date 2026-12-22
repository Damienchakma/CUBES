"""Generate the Tropical Jungle's foliage card textures.

    python tools/make_jungle_foliage_texture.py

Writes alpha-cutout leaf cards into projects/Tropical Jungle. Every card is
drawn from the measured tropical palette (red close to green, blue low - the
same lesson the Emerald understory learned): a saturated dark green reads
black in shade.
"""

from __future__ import annotations

import math
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
FOLIAGE = ROOT / "projects" / "Tropical Jungle" / "assets" / "textures" / "foliage"
FOLIAGE.mkdir(parents=True, exist_ok=True)
rng = np.random.default_rng(7)


def leaf_color(light=1.0):
    """A tropical leaf green: yellow-green, red close to green."""
    green = 0.38 * light + rng.uniform(-0.05, 0.05)
    return (
        int(255 * rng.uniform(0.26, 0.38) * light),
        int(255 * max(0.10, min(1.0, green))),
        int(255 * rng.uniform(0.10, 0.18)),
        int(255 * rng.uniform(0.85, 1.0)),
    )


def save(image, name):
    image.save(str(FOLIAGE / name))
    print("wrote", name)


# -- Monstera: a broad heart-shaped leaf with the signature splits/holes ------
monstera = Image.new("RGBA", (256, 256), (0, 0, 0, 0))
draw = ImageDraw.Draw(monstera)
outline = []
for step in range(64):
    t = step / 63.0
    angle = math.pi * (0.15 + 0.7 * t)
    radius = 118 * math.sin(math.pi * t) ** 0.7
    outline.append((128 + math.cos(angle) * radius * 0.85,
                    30 + t * 190 + math.sin(angle) * radius * 0.12))
draw.polygon(outline, fill=leaf_color(0.95))
# Holes and edge splits: darker cut-outs punched with transparent fill.
for _ in range(6):
    x = rng.uniform(70, 190)
    y = rng.uniform(70, 210)
    r = rng.uniform(4, 11)
    draw.ellipse([x - r, y - r * 0.6, x + r, y + r * 0.6], fill=(0, 0, 0, 0))
for _ in range(4):
    y = rng.uniform(60, 200)
    draw.polygon([(128, y), (30, y + rng.uniform(-12, 12)), (30, y + 14)], fill=(0, 0, 0, 0))
# Midrib and side veins.
draw.line([(128, 226), (128, 34)], fill=(60, 84, 30, 255), width=3)
for step in range(9):
    y = 50 + step * 19
    spread = 60 * math.sin(math.pi * (step + 1) / 11)
    draw.line([(128, y), (128 - spread, y + 16)], fill=(60, 84, 30, 220), width=2)
    draw.line([(128, y), (128 + spread, y + 16)], fill=(60, 84, 30, 220), width=2)
save(monstera, "monstera_leaf.png")

# -- Banana: a long leaf with a thick rib and parallel side veins ------------
banana = Image.new("RGBA", (128, 256), (0, 0, 0, 0))
draw = ImageDraw.Draw(banana)
for step in range(60):
    t = step / 59.0
    half = 46 * math.sin(math.pi * t) ** 0.6
    y = 6 + t * 244
    draw.line([(64 - half, y), (64 + half, y)], fill=leaf_color(0.9), width=5)
draw.line([(64, 250), (64, 6)], fill=(74, 96, 40, 255), width=4)
for step in range(7):
    y = 30 + step * 32
    draw.line([(24, y), (104, y - 18)], fill=(70, 92, 38, 160), width=1)
save(banana, "banana_leaf.png")

# -- Palm frond: a rachis with many narrow pinnae, tapering to the tip --------
palm = Image.new("RGBA", (256, 128), (0, 0, 0, 0))
draw = ImageDraw.Draw(palm)
draw.line([(6, 64), (250, 64)], fill=(86, 96, 40, 255), width=3)
for step in range(40):
    t = step / 39.0
    x = 14 + t * 226
    length = (1.0 - t) * 50 + 8
    droop = 10 + t * 16
    for side in (-1, 1):
        draw.line(
            [(x, 64), (x + length * 0.35, 64 + side * droop)],
            fill=leaf_color(0.85),
            width=3,
        )
save(palm, "palm_frond.png")

# -- Tropical leaf cluster: broad leaves fanned from one stem ---------------
cluster = Image.new("RGBA", (256, 256), (0, 0, 0, 0))
draw = ImageDraw.Draw(cluster)
for index in range(14):
    angle = -math.pi / 2 + rng.uniform(-1.5, 1.5)
    length = rng.uniform(70, 120)
    width = length * rng.uniform(0.18, 0.3)
    root = (128 + rng.uniform(-12, 12), 236)
    tip = (root[0] + math.cos(angle) * length, root[1] + math.sin(angle) * length)
    normal = (-math.sin(angle) * width, math.cos(angle) * width)
    draw.polygon(
        [root, (tip[0] + normal[0], tip[1] + normal[1]), tip, (tip[0] - normal[0], tip[1] - normal[1])],
        fill=leaf_color(rng.uniform(0.8, 1.1)),
    )
save(cluster, "tropical_leaf_cluster.png")

# -- Ground splat: where each imported ground set shows ----------------------
# R/G/B weight the three layers of the terrain material; the base set takes
# the rest. Blurred value noise, scaled so the weights never exceed one.
SPLAT = 512
coarse = rng.random((SPLAT // 8, SPLAT // 8, 3)).astype(np.float32)
splat = np.zeros((SPLAT, SPLAT, 4), dtype=np.uint8)
for channel in range(3):
    field = Image.fromarray((coarse[:, :, channel] * 255).astype(np.uint8))
    field = field.resize((SPLAT, SPLAT), Image.BICUBIC)
    splat[:, :, channel] = np.asarray(field)
total = splat[:, :, :3].astype(np.int32).sum(axis=2)
scale = np.minimum(1.0, 200.0 / np.maximum(1, total))
for channel in range(3):
    splat[:, :, channel] = (splat[:, :, channel] * scale).astype(np.uint8)
GROUND_DIR = FOLIAGE.parent
GROUND_DIR.mkdir(parents=True, exist_ok=True)
Image.fromarray(splat, "RGBA").save(str(GROUND_DIR / "ground_splat.png"))
print("wrote ground_splat.png")
