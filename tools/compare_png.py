"""Compare two screenshots region by region.

Used to show what a change in the renderer did to the image, without putting an
image in the conversation. The tool is numeric on purpose: the numbers are the
evidence, the picture is not.

Usage:

    python tools/compare_png.py <before.png> <after.png> [--grid 8]
"""

from __future__ import annotations

import argparse

from PIL import Image


def mean_of(picture: Image.Image, box: tuple[int, int, int, int]) -> tuple[float, float, float]:
    """The mean colour of one region."""
    crop = picture.crop(box)
    raw = crop.tobytes()
    count = len(raw) // 3
    if count == 0:
        return (0.0, 0.0, 0.0)
    totals = [0.0, 0.0, 0.0]
    for index in range(count):
        totals[0] += raw[index * 3]
        totals[1] += raw[index * 3 + 1]
        totals[2] += raw[index * 3 + 2]
    return tuple(total / count for total in totals)  # type: ignore[return-value]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before")
    parser.add_argument("after")
    parser.add_argument("--grid", type=int, default=8, help="cells across and down")
    arguments = parser.parse_args()

    with Image.open(arguments.before) as image:
        before = image.convert("RGB")
    with Image.open(arguments.after) as image:
        after = image.convert("RGB")

    if before.size != after.size:
        print(f"the images are not the same size: {before.size} and {after.size}")
        return 1

    width, height = before.size
    columns = arguments.grid
    rows = arguments.grid
    cell_width = width // columns
    cell_height = height // rows

    print(f"before: {arguments.before}  {width}x{height}")
    print(f"after:  {arguments.after}  {width}x{height}")
    print()
    print("Each cell shows the mean sRGB before, the mean sRGB after and the change.")
    print()

    total_change = 0.0
    for row in range(rows):
        for column in range(columns):
            box = (
                column * cell_width,
                row * cell_height,
                (column + 1) * cell_width if column + 1 < columns else width,
                (row + 1) * cell_height if row + 1 < rows else height,
            )
            old = mean_of(before, box)
            new = mean_of(after, box)
            change = sum(abs(new[channel] - old[channel]) for channel in range(3)) / 3.0
            total_change += change
            print(
                f"cell {column},{row} ({box[0]:4d},{box[1]:4d})  "
                f"({old[0]:6.1f},{old[1]:6.1f},{old[2]:6.1f}) -> "
                f"({new[0]:6.1f},{new[1]:6.1f},{new[2]:6.1f})  "
                f"change {change:6.1f}"
            )
    print()
    print(f"mean change over the image: {total_change / (rows * columns):.2f}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
