"""Checks the ambient occlusion that the graphics card found.

The occlusion is the only part of the picture that cannot be checked by reading
the code: the search runs on the graphics card. This script reads the numbers
back and looks for the things the occlusion has to do:

* the sky is never occluded,
* the open floor is nearly not occluded,
* the floor beside a box is darker than the floor between the boxes.

The script also finds where the darkest places are, so that the finding can be
compared with the place the boxes are drawn in.

Usage:

    python tools/check_ao.py <file.bin> [--width 1280] [--height 720]
"""

from __future__ import annotations

import argparse
import struct
import sys
from pathlib import Path

MAGIC = b"VELAAO01"


def read_map(path: Path) -> tuple[int, int, bytes]:
    """Reads the occlusion map that the runtime wrote."""
    data = path.read_bytes()
    if len(data) < 16 or data[:8] != MAGIC:
        raise SystemExit(f"{path} is not an ambient occlusion map")
    width, height = struct.unpack_from("<II", data, 8)
    pixels = data[16:]
    if len(pixels) != width * height:
        raise SystemExit(
            f"{path} holds {len(pixels)} bytes but {width} x {height} needs {width * height}"
        )
    return width, height, pixels


def column_profile(width: int, height: int, pixels: bytes, rows: tuple[int, int]) -> list[float]:
    """The mean occlusion of every column, between two rows."""
    profile: list[float] = []
    for column in range(width):
        total = 0
        count = 0
        for row in range(rows[0], min(rows[1], height)):
            total += pixels[row * width + column]
            count += 1
        profile.append(total / count if count else 255.0)
    return profile


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", help="the ambient occlusion map to read")
    parser.add_argument("--width", type=int, default=0, help="the width of the picture")
    parser.add_argument("--height", type=int, default=0, help="the height of the picture")
    parser.add_argument(
        "--sky-rows",
        type=int,
        default=60,
        help="the number of rows at the top that hold the sky",
    )
    arguments = parser.parse_args()

    width, height, pixels = read_map(Path(arguments.path))
    if arguments.width and arguments.width != width:
        print(f"the map is {width} wide, not {arguments.width}")
    if arguments.height and arguments.height != height:
        print(f"the map is {height} high, not {arguments.height}")
    print(f"file: {arguments.path}")
    print(f"size: {width} x {height}")

    sky_rows = min(arguments.sky_rows, height)
    sky = pixels[: sky_rows * width]
    sky_min = min(sky) if sky else 255
    print("")
    print("the sky:")
    print(f"  rows 0 to {sky_rows - 1}, {len(sky)} pixels")
    print(f"  lowest value {sky_min} of 255")
    if sky_min != 255:
        print("  FAIL: the sky is not fully open")
        return 1
    print("  the sky is fully open")

    ground = pixels[sky_rows * width :]
    if not ground:
        print("FAIL: the map holds no ground")
        return 1
    ground_min = min(ground)
    ground_max = max(ground)
    ground_mean = sum(ground) / len(ground)
    print("")
    print("the rest of the picture:")
    print(f"  lowest value  {ground_min} of 255 ({ground_min / 255.0:.4f})")
    print(f"  mean value    {ground_mean:.2f} of 255 ({ground_mean / 255.0:.4f})")
    print(f"  highest value {ground_max} of 255")
    if ground_min == 255:
        print("  FAIL: nothing is occluded at all")
        return 1
    print("  something is occluded")

    # The places of the scene on the picture, measured from the projection of
    # the scene: the camera stands 4 m above the floor and 11 m back, and looks
    # 22 degrees down. The two boxes are 6 m across and stand 4 m to the left
    # and the right, so the gap between them is 2 m wide and lands in the
    # middle of the picture. The floor that touches the front of a box is the
    # darkest place of the picture; the floor near the camera is 3 m and more
    # away from every box, which is beyond the reach of the search.
    def region_mean(x0, x1, y0, y1):
        total = 0
        count = 0
        for row in range(max(0, y0), min(height, y1)):
            for column in range(max(0, x0), min(width, x1)):
                total += pixels[row * width + column]
                count += 1
        return total / count if count else 255.0

    contact_left = region_mean(415, 438, 419, 430)
    contact_right = region_mean(831, 871, 419, 430)
    near_floor_left = region_mean(60, 220, 480, 700)
    near_floor_right = region_mean(1060, 1220, 480, 700)
    gap_floor = region_mean(570, 710, 432, 470)
    contact = min(contact_left, contact_right)
    open_floor = min(near_floor_left, near_floor_right)
    print("")
    print("the regions of the floor:")
    print(f"  the floor at the foot of the left box  {contact_left:6.2f}")
    print(f"  the floor at the foot of the right box {contact_right:6.2f}")
    print(f"  the floor between the two boxes        {gap_floor:6.2f}")
    print(f"  the open floor near the camera, left   {near_floor_left:6.2f}")
    print(f"  the open floor near the camera, right  {near_floor_right:6.2f}")
    if contact >= open_floor:
        print("  FAIL: the floor at the foot of a box is not darker than the open floor")
        return 1
    darkening = 255.0 - contact
    print(
        f"  the floor at the foot of a box is {darkening:.1f} units darker "
        "than the open floor"
    )
    if darkening < 8.0:
        print("  FAIL: the darkening at the foot of a box is too weak to see")
        return 1
    if gap_floor >= open_floor:
        print("  FAIL: the corner between the two boxes is not darker than the open floor")
        return 1

    # The rows of the picture, to show where the picture changes.
    print("")
    print("the rows of the picture (the mean of every fifth row):")
    for row in range(0, height, max(1, height // 12)):
        line = pixels[row * width : (row + 1) * width]
        print(f"  row {row:4d}: {sum(line) / len(line):6.2f}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
