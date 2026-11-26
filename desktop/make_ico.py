from pathlib import Path

from PIL import Image


root = Path(__file__).resolve().parent
source = Image.open(root / "cubes-icon-256.png").convert("RGBA")
frames = []
for size in (16, 32, 48, 64, 128, 256):
    resized = source.resize((size, size), Image.Resampling.LANCZOS)
    frames.append(resized)
frames[-1].save(
    root / "cubes-icon.ico",
    format="ICO",
    sizes=[(size, size) for size in (16, 32, 48, 64, 128, 256)],
)
