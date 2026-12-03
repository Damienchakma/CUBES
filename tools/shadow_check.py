"""Look for the faults of a shadow map in a screenshot, without showing the picture.

The three faults that a cascaded shadow map brings with it are:

* **acne** — the surface shadows itself. It shows up as a fine stripe pattern
  that changes from one row to the next, so the energy between neighbouring rows
  rises.
* **peter-panning** — the shadow is detached from the object that casts it.
  It shows up as a dark rim that follows the object a little too far.
* **seams** — the line where one cascade ends and the next one begins shows up
  as a horizontal band in which everything changes at once.

The tool measures all three numerically:

* the change against the picture before the shadows changed, as a mean over
  every row, so that a seam shows up as a row that changes much more than its
  neighbours,
* the energy between neighbouring rows, which is the stripe pattern of acne,
* the depth of the dark areas next to bright ones, which is how far a shadow
  reaches past the object that casts it.

Usage:

    python tools/shadow_check.py <after.png> [--before before.png] [--rows 36]
"""

from __future__ import annotations

import argparse

from PIL import Image


def load(path: str) -> Image.Image:
    with Image.open(path) as image:
        return image.convert("RGB")


def pixels(image: Image.Image) -> list[tuple[int, int, int]]:
    raw = image.tobytes()
    return [
        (raw[index * 3], raw[index * 3 + 1], raw[index * 3 + 2])
        for index in range(len(raw) // 3)
    ]


def mean_change(before: Image.Image, after: Image.Image) -> list[float]:
    """The mean change of every row of the picture."""
    width, height = before.size
    old = pixels(before)
    new = pixels(after)
    rows = []
    for y in range(height):
        total = 0.0
        for x in range(width):
            index = y * width + x
            a = old[index]
            b = new[index]
            total += (
                abs(b[0] - a[0]) + abs(b[1] - a[1]) + abs(b[2] - a[2])
            ) / 3.0
        rows.append(total / width)
    return rows


def row_energy(image: Image.Image) -> tuple[float, float, int]:
    """The energy between neighbouring rows of the picture.

    The first number is the mean, the second the ninety-ninth percentile and
    the third the number of pairs of rows that differ by more than eight units.
    A surface with acne on it has a lot of them.
    """
    width, height = image.size
    data = pixels(image)
    differences = []
    for y in range(height - 1):
        for x in range(width):
            index = y * width + x
            a = data[index]
            b = data[index + width]
            differences.append(
                (abs(b[0] - a[0]) + abs(b[1] - a[1]) + abs(b[2] - a[2])) / 3.0
            )
    if not differences:
        return 0.0, 0.0, 0
    ordered = sorted(differences)
    mean = sum(differences) / len(differences)
    percentile = ordered[min(len(ordered) - 1, int(len(ordered) * 0.99))]
    strong = sum(1 for value in differences if value > 8.0)
    return mean, percentile, strong


def dark_rim(image: Image.Image) -> tuple[float, int]:
    """How far the shadow reaches past a bright edge.

    For every pixel that is much darker than the pixel above it, the distance
    to the nearest bright pixel above is measured. A shadow that is attached
    to its object has a small distance, a shadow that has detached has a large
    one.
    """
    width, height = image.size
    data = pixels(image)
    distances = []
    for y in range(1, height):
        for x in range(width):
            index = y * width + x
            here = data[index]
            above = data[index - width]
            brightness = (here[0] + here[1] + here[2]) / 3.0
            other = (above[0] + above[1] + above[2]) / 3.0
            if brightness > other - 40.0:
                continue
            # Walk up until the picture is bright again.
            distance = 0
            for step in range(1, min(y, 64) + 1):
                row = y - step
                pixel = data[row * width + x]
                light = (pixel[0] + pixel[1] + pixel[2]) / 3.0
                if light > brightness + 40.0:
                    break
                distance = step
            if distance > 0:
                distances.append(distance)
    if not distances:
        return 0.0, 0
    return sum(distances) / len(distances), len(distances)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("after")
    parser.add_argument("--before", default=None)
    parser.add_argument("--rows", type=int, default=36, help="bands of the row profile")
    arguments = parser.parse_args()

    after = load(arguments.after)
    print(f"after: {arguments.after}  {after.size[0]}x{after.size[1]}")
    print()

    mean, percentile, strong = row_energy(after)
    print("the energy between neighbouring rows")
    print(f"  mean {mean:.3f}   ninety-ninth percentile {percentile:.1f}   rows over 8 units {strong}")
    rim, rim_count = dark_rim(after)
    print(f"the reach of a shadow past a bright edge: mean {rim:.2} rows over {rim_count} pixels")
    print()

    if arguments.before:
        before = load(arguments.before)
        if before.size != after.size:
            print("the pictures are not the same size")
            return 1
        print(f"before: {arguments.before}")
        rows = mean_change(before, after)
        mean_energy, mean_percentile, mean_strong = row_energy(before)
        print(
            f"  the energy between neighbouring rows before: mean {mean_energy:.3f}   "
            f"ninety-ninth percentile {mean_percentile:.1f}   rows over 8 units {mean_strong}"
        )
        print()
        band = max(1, len(rows) // arguments.rows)
        print("the change of every band of rows, to show where a seam would be")
        for start in range(0, len(rows), band):
            chunk = rows[start : start + band]
            average = sum(chunk) / len(chunk)
            peak = max(chunk)
            marker = ""
            if average > 1.0:
                marker = "  <- the change is here"
            print(
                f"  rows {start:4d} to {start + len(chunk) - 1:4d}   mean {average:6.2f}   "
                f"peak {peak:6.2f}{marker}"
            )
        print()
        print(f"the mean change over the whole picture: {sum(rows) / len(rows):.2f}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
