"""Find which face and which orientation of the CPU map each GPU face matches.

Used when the numbers of the GPU and of the replica disagree: the cause is often a
convention, not a formula. The script tries every face of the cube and every
orientation of it, and reports the closest match for each face of the GPU.

    python tools/diagnose_ibl.py <dump.bin> [--map sky|irradiance|prefiltered]
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import sky_probe  # noqa: E402
from compare_ibl import read_dump  # noqa: E402


def flip_x(face, size):
    return [[face[row][size - 1 - column] for column in range(size)] for row in range(size)]


def flip_y(face, size):
    return [[face[size - 1 - row][column] for column in range(size)] for row in range(size)]


def transpose(face, size):
    return [[face[column][row] for column in range(size)] for row in range(size)]


def error(gpu, cpu_faces, cpu_size, size):
    """The mean and the worst relative error between one GPU face and one CPU face."""
    total = 0.0
    worst = 0.0
    count = 0
    for row in range(size):
        for column in range(size):
            gpu_texel = gpu[row * size + column]
            cpu_texel = cpu_faces[row][column]
            for channel in range(3):
                difference = abs(gpu_texel[channel] - cpu_texel[channel])
                reference = max(abs(cpu_texel[channel]), 0.02)
                relative = difference / reference
                total += relative
                count += 1
                worst = max(worst, relative)
    return total / max(count, 1), worst


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dump")
    parser.add_argument("--map", default="sky")
    parser.add_argument("--strength", type=float, default=26.0)
    parser.add_argument(
        "--clouds",
        type=float,
        default=sky_probe.CLOUD_COVERAGE,
        help="the cloud coverage of the replica, as a fraction",
    )
    arguments = parser.parse_args()

    sky_probe.CLOUD_COVERAGE = arguments.clouds
    entries = read_dump(Path(arguments.dump))

    if arguments.map == "sky":
        map_id, mip = 0, 0
        cube = sky_probe.build_sky_cube(arguments.strength)
        size = sky_probe.SKY_CUBE_SIZE
    elif arguments.map == "irradiance":
        map_id, mip = 1, 0
        cube = sky_probe.build_irradiance(sky_probe.build_sky_cube(arguments.strength))
        size = sky_probe.IRRADIANCE_SIZE
    else:
        map_id, mip = 2, 0
        levels = sky_probe.build_prefiltered(sky_probe.build_sky_cube(arguments.strength))
        size, cube = levels[mip]

    for face in range(6):
        key = (map_id, face, mip)
        if key not in entries:
            continue
        gpu = entries[key]
        best = None
        for candidate in range(6):
            source = cube[candidate]
            for name, transformed in (
                ("as is", source),
                ("flipped in x", flip_x(source, size)),
                ("flipped in y", flip_y(source, size)),
                ("flipped in both", flip_y(flip_x(source, size), size)),
                ("transposed", transpose(source, size)),
                ("transposed and flipped in x", flip_x(transpose(source, size), size)),
                ("transposed and flipped in y", flip_y(transpose(source, size), size)),
                ("transposed and flipped in both", flip_y(flip_x(transpose(source, size), size), size)),
            ):
                mean, worst = error(gpu, transformed, size, size)
                if best is None or mean < best[0]:
                    best = (mean, worst, candidate, name)
        mean, worst, candidate, name = best
        print(
            f"GPU face {face}: closest is CPU face {candidate} {name:32s} "
            f"mean {mean * 100:6.2f} %  worst {worst * 100:8.2f} %"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
