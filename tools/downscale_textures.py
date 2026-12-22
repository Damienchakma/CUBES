"""Downscale an asset tree's textures to a maximum dimension.

    python tools/downscale_textures.py <directory> [--max 1024] [--dry-run]

The CPU renderer decodes every texture at full size, so 4K source maps cost
gigabytes of memory for an image that a 320x180 frame can never show. This
walks the directory, and every image larger than --max is resized (aspect
kept) and written back in its own format.

Resumable and safe: a file already within the limit is skipped, --dry-run
prints without writing, and each conversion is reported. The originals stay
in the untouched source download, which is the backup.
"""

from __future__ import annotations

import argparse
from pathlib import Path

from PIL import Image

EXTENSIONS = {".png", ".jpg", ".jpeg", ".webp"}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("directory", type=Path)
    parser.add_argument("--max", type=int, default=1024)
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()

    converted = skipped = 0
    for path in sorted(args.directory.rglob("*")):
        if path.suffix.lower() not in EXTENSIONS or not path.is_file():
            continue
        with Image.open(path) as image:
            width, height = image.size
            if max(width, height) <= args.max:
                skipped += 1
                continue
            if args.dry_run:
                print(f"would resize {path.name}: {width}x{height} -> max {args.max}")
                converted += 1
                continue
            scale = args.max / max(width, height)
            resized = image.convert("RGBA" if image.mode == "RGBA" else "RGB").resize(
                (max(1, round(width * scale)), max(1, round(height * scale))),
                Image.LANCZOS,
            )
        suffix = path.suffix.lower()
        if suffix in (".jpg", ".jpeg"):
            resized.convert("RGB").save(path, quality=90)
        else:
            resized.save(path)
        print(f"resized {path.name}: {width}x{height} -> {resized.width}x{resized.height}")
        converted += 1
    print(f"{converted} converted, {skipped} already within the limit")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
