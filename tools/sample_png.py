"""Sample the pixels of a screenshot numerically.

The image budget of the assistant is small and the rule of this project is that a
capture is read with numbers, not with an image in the conversation. This script
prints the mean, the minimum, the maximum and the share of the pixels that are
black, white or clipped for a set of named regions.

Usage:

    python tools/sample_png.py <file.png> [--region name:x0:y0:x1:y1 ...]

With no region the whole image is sampled. The regions are given in pixels, with
the origin in the top left corner.
"""

from __future__ import annotations

import argparse
import sys

try:
    from PIL import Image
except ImportError:  # pragma: no cover - the script is a tool, not a library
    print("Pillow is needed: pip install Pillow", file=sys.stderr)
    raise SystemExit(2)


def srgb_to_linear(value: int) -> float:
    """Turn one 8-bit sRGB value into a linear one."""
    channel = value / 255.0
    if channel <= 0.04045:
        return channel / 12.92
    return ((channel + 0.055) / 1.055) ** 2.4


def pixels_of(crop: Image.Image) -> list[tuple[int, int, int]]:
    """The pixels of a region, as a list of red, green and blue triples."""
    raw = crop.tobytes()
    return [
        (raw[index], raw[index + 1], raw[index + 2])
        for index in range(0, len(raw), 3)
    ]


def describe(pixels, label: str) -> None:
    """Print the statistics of one region."""
    count = len(pixels)
    if count == 0:
        print(f"{label}: empty")
        return
    channels = list(zip(*pixels))
    means = [sum(channel) / count for channel in channels]
    minimums = [min(channel) for channel in channels]
    maximums = [max(channel) for channel in channels]
    black = sum(1 for pixel in pixels if max(pixel) <= 2) / count
    white = sum(1 for pixel in pixels if min(pixel) >= 253) / count
    clipped = sum(1 for pixel in pixels if max(pixel) >= 254) / count
    linear = [srgb_to_linear(value) for value in means]
    print(f"{label}:")
    print(f"  pixels        {count}")
    print(f"  mean sRGB     ({means[0]:.1f}, {means[1]:.1f}, {means[2]:.1f})")
    print(f"  mean linear   ({linear[0]:.4f}, {linear[1]:.4f}, {linear[2]:.4f})")
    print(f"  min sRGB      ({minimums[0]}, {minimums[1]}, {minimums[2]})")
    print(f"  max sRGB      ({maximums[0]}, {maximums[1]}, {maximums[2]})")
    print(f"  pure black    {black * 100:.2f} %")
    print(f"  pure white    {white * 100:.2f} %")
    print(f"  clipped high  {clipped * 100:.2f} %")


def parse_region(text: str) -> tuple[str, tuple[int, int, int, int]]:
    """Read one region argument: name:x0:y0:x1:y1."""
    parts = text.split(":")
    if len(parts) != 5:
        raise argparse.ArgumentTypeError(
            f"a region is name:x0:y0:x1:y1, not {text!r}"
        )
    name = parts[0]
    try:
        box = tuple(int(value) for value in parts[1:])
    except ValueError as error:
        raise argparse.ArgumentTypeError(f"the region {text!r} is not a number") from error
    return name, box  # type: ignore[return-value]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", help="the screenshot to read")
    parser.add_argument(
        "--region",
        action="append",
        type=parse_region,
        default=[],
        help="a region to sample, as name:x0:y0:x1:y1",
    )
    arguments = parser.parse_args()

    with Image.open(arguments.path) as image:
        picture = image.convert("RGB")
        width, height = picture.size
        print(f"file: {arguments.path}")
        print(f"size: {width} x {height}")
        regions = arguments.region or [
            ("whole image", (0, 0, width, height)),
        ]
        for name, box in regions:
            x0, y0, x1, y1 = box
            x0 = max(0, min(x0, width))
            x1 = max(x0, min(x1, width))
            y0 = max(0, min(y0, height))
            y1 = max(y0, min(y1, height))
            crop = picture.crop((x0, y0, x1, y1))
            describe(pixels_of(crop), name)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
