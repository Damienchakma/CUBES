"""Generate a tileable forest-floor albedo and normal map for the showcase."""

import sys
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parent.parent
PROJECT = ROOT / "projects" / (sys.argv[1] if len(sys.argv) > 1 else "Emerald Horizons")
GROUND = PROJECT / "assets" / "textures" / "ground"
GROUND.mkdir(parents=True, exist_ok=True)
from PIL import Image

SIZE = 512
rng = np.random.default_rng(7)


def value_noise(size, cells, rng):
    """Tileable smooth value noise: a random lattice, bilinearly upsampled."""
    lattice = rng.random((cells, cells)).astype(np.float32)
    t = np.arange(size, dtype=np.float32) * (cells / size)
    i0 = np.floor(t).astype(int) % cells
    i1 = (i0 + 1) % cells
    f = t - np.floor(t)
    f = f * f * (3.0 - 2.0 * f)
    rows = lattice[i0][:, i0] * (1 - f)[:, None] * (1 - f)[None, :]
    rows += lattice[i1][:, i0] * f[:, None] * (1 - f)[None, :]
    rows += lattice[i0][:, i1] * (1 - f)[:, None] * f[None, :]
    rows += lattice[i1][:, i1] * f[:, None] * f[None, :]
    return rows


def fbm(size, rng, octaves=5, base=4):
    total = np.zeros((size, size), dtype=np.float32)
    amplitude = 1.0
    norm = 0.0
    for octave in range(octaves):
        total += value_noise(size, base * 2**octave, rng) * amplitude
        norm += amplitude
        amplitude *= 0.5
    return total / norm


height = fbm(SIZE, rng, octaves=6, base=3)
detail = fbm(SIZE, rng, octaves=4, base=16)
grain = fbm(SIZE, rng, octaves=3, base=64)

# Leaf litter: soft ellipses of varied tone pressed into the floor.
litter = np.zeros((SIZE, SIZE), dtype=np.float32)
yy, xx = np.mgrid[0:SIZE, 0:SIZE].astype(np.float32)
for _ in range(220):
    cx, cy = rng.random() * SIZE, rng.random() * SIZE
    rx, ry = rng.uniform(3, 9), rng.uniform(1.5, 4)
    angle = rng.random() * np.pi
    dx, dy = xx - cx, yy - cy
    # Wrap distances so the shapes survive the tile edges.
    dx = (dx + SIZE / 2) % SIZE - SIZE / 2
    dy = (dy + SIZE / 2) % SIZE - SIZE / 2
    u = dx * np.cos(angle) + dy * np.sin(angle)
    v = -dx * np.sin(angle) + dy * np.cos(angle)
    inside = (u / rx) ** 2 + (v / ry) ** 2 < 1.0
    litter[inside] += rng.uniform(0.15, 0.5)

# Colours: damp brown earth, moss green, dry leaf tan.
earth = np.array([0.13, 0.10, 0.06], dtype=np.float32)
moss = np.array([0.16, 0.24, 0.09], dtype=np.float32)
leaf = np.array([0.30, 0.24, 0.12], dtype=np.float32)

moss_mix = np.clip(height * 1.4 - 0.15, 0, 1)[..., None]
color = earth * (1 - moss_mix) + moss * moss_mix
litter_mix = np.clip(litter, 0, 1)[..., None] * 0.8
color = color * (1 - litter_mix) + leaf * litter_mix
color *= (0.85 + 0.3 * detail)[..., None]
color *= (0.92 + 0.12 * grain)[..., None]
# The floor sits in canopy shade most of the time, so the albedo is lifted:
# a physically dark texture under a dark forest reads as black.
color *= 2.0

albedo = np.clip(color, 0, 1)
Image.fromarray((albedo * 255).astype(np.uint8), "RGB").save(
    str(GROUND / "floor_albedo.png")
)

# Blended ground layers, sharing the mottle so the splat hides the seams:
# dirt (browner), moss (greener) and dry litter (tan).
dirt = np.clip((earth * 1.7 + leaf * 0.4) * (0.8 + 0.35 * detail)[..., None]
               * (0.9 + 0.15 * grain)[..., None] * 1.3, 0, 1)
moss_layer = np.clip((moss * 1.9) * (0.8 + 0.35 * detail)[..., None]
                     * (0.9 + 0.15 * grain)[..., None] * 1.3, 0, 1)
litter_layer = np.clip((leaf * 1.6 + earth * 0.3) * (0.75 + 0.4 * grain)[..., None]
                       * (0.9 + 0.15 * detail)[..., None] * 1.3, 0, 1)
for name, layer in (("dirt", dirt), ("moss", moss_layer), ("litter", litter_layer)):
    Image.fromarray((layer * 255).astype(np.uint8), "RGB").save(
        str(GROUND / f"layer_{name}.png")
    )

# The splat map: R=dirt, G=moss, B=litter over the implicit base layer.
# Sampled in world space (world.xz / 1000 + 0.5), so the features are broad
# patches, not per-metre detail - the layers themselves carry that.
splat_dirt = fbm(SIZE, rng, octaves=4, base=3)
splat_moss = fbm(SIZE, rng, octaves=4, base=5)
splat_litter = fbm(SIZE, rng, octaves=4, base=7)
weights = np.stack([splat_dirt, splat_moss, splat_litter], axis=-1) ** 3
weights /= np.maximum(weights.sum(axis=-1, keepdims=True), 1e-6)
# Up to 90% of the surface is a layer: the squared weights above blended
# everything into one average tone and the layers never read.
weights *= 0.9
Image.fromarray((np.clip(weights, 0, 1) * 255).astype(np.uint8), "RGB").save(
    str(GROUND / "floor_splat.png")
)

# Normal from the height field (central differences, wrapping at the edges).
strength = 3.0
dx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * strength
dy = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) * strength
length = np.sqrt(dx * dx + dy * dy + 1.0)
normal = np.stack([-dx / length, -dy / length, 1.0 / length], axis=-1)
Image.fromarray(((normal * 0.5 + 0.5) * 255).astype(np.uint8), "RGB").save(
    str(GROUND / "floor_normal.png")
)
print("wrote floor_albedo.png and floor_normal.png")
