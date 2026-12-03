"""Compare the environment maps of the GPU with the numbers of the CPU replica.

The image based lighting is the one part of the renderer that cannot be checked by
reading the code: the GPU builds the maps. The runtime can read them back
(`--dump-ibl`), and `tools/sky_probe.py` reproduces the whole chain on the CPU.
This script puts the two side by side, texel by texel.

The file written by the runtime holds:

    magic   "VELAIBL1"
    u32     the number of entries
    then, for every entry:
      u32   the map: 0 sky, 1 irradiance, 2 prefiltered
      u32   the face of the cube
      u32   the mip level
      u32   the size of the face in pixels
      f32   the red, green, blue and alpha of every texel, row by row

Usage:

    python tools/compare_ibl.py <dump.bin> [--strength 26.0] [--maps sky,irradiance,prefiltered]
"""

from __future__ import annotations

import argparse
import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import sky_probe  # noqa: E402

MAP_NAMES = {0: "sky", 1: "irradiance", 2: "prefiltered", 3: "brdf"}


def read_dump(path: Path) -> dict[tuple[int, int, int], list[list[float]]]:
    """Reads the file of the runtime and returns the texels, keyed by map, face and mip."""
    data = path.read_bytes()
    if data[:8] != b"VELAIBL1":
        raise SystemExit(f"{path} is not a dump of the environment maps")
    offset = 8
    (count,) = struct.unpack_from("<I", data, offset)
    offset += 4
    entries: dict[tuple[int, int, int], list[list[float]]] = {}
    for _ in range(count):
        map_id, face, mip, size = struct.unpack_from("<IIII", data, offset)
        offset += 16
        texels = []
        for _ in range(size * size):
            red, green, blue, alpha = struct.unpack_from("<ffff", data, offset)
            offset += 16
            texels.append([red, green, blue, alpha])
        entries[(map_id, face, mip)] = texels
    return entries


def compare(
    label: str,
    gpu: list[list[float]],
    cpu: list[list[float]],
    size: int,
    tolerance: float,
) -> tuple[float, float, int]:
    """Compares one face and returns the worst error, the mean error and the bad count."""
    worst = 0.0
    total = 0.0
    bad = 0
    count = 0
    for row in range(size):
        for column in range(size):
            index = row * size + column
            gpu_texel = gpu[index]
            cpu_texel = cpu[row][column]
            for channel in range(3):
                error = abs(gpu_texel[channel] - cpu_texel[channel])
                # A relative error is fairer than an absolute one: the sun is bright.
                reference = max(abs(cpu_texel[channel]), 0.02)
                relative = error / reference
                total += relative
                count += 1
                if relative > worst:
                    worst = relative
                if relative > tolerance:
                    bad += 1
    mean = total / max(count, 1)
    print(f"  {label:24s} worst {worst * 100:7.2f} %   mean {mean * 100:6.2f} %   "
          f"{bad} texels over {tolerance * 100:.0f} %")
    return worst, mean, bad


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dump", help="the file written by --dump-ibl")
    parser.add_argument("--strength", type=float, default=26.0)
    parser.add_argument(
        "--clouds",
        type=float,
        default=sky_probe.CLOUD_COVERAGE,
        help="the cloud coverage of the replica, as a fraction",
    )
    parser.add_argument(
        "--maps",
        default="sky,irradiance,prefiltered,brdf",
        help="the maps to compare, as a comma separated list",
    )
    parser.add_argument(
        "--tolerance",
        type=float,
        default=0.05,
        help="the relative error that counts as a difference",
    )
    arguments = parser.parse_args()

    wanted = {name.strip() for name in arguments.maps.split(",")}
    entries = read_dump(Path(arguments.dump))

    # The clouds are the one part of the sky that cannot be compared texel by texel:
    # the noise of the clouds is computed in f32 on the GPU and in f64 here, so the
    # pattern differs even when the coverage is the same.
    sky_probe.CLOUD_COVERAGE = arguments.clouds

    print(f"file: {arguments.dump}")
    print(f"entries: {len(entries)}")
    print(f"clouds of the replica: {arguments.clouds}")
    print()

    print("The sky cube map (64 x 64, six faces)")
    if "sky" in wanted:
        cube = sky_probe.build_sky_cube(arguments.strength)
        worst = 0.0
        for face in range(6):
            key = (0, face, 0)
            if key not in entries:
                print(f"  face {face}: missing from the dump")
                continue
            size = sky_probe.SKY_CUBE_SIZE
            face_worst, _, _ = compare(
                f"face {face}",
                entries[key],
                cube[face],
                size,
                arguments.tolerance,
            )
            worst = max(worst, face_worst)
        print(f"  worst over the whole map: {worst * 100:.2f} %")
    print()

    print("The irradiance map (32 x 32, six faces)")
    if "irradiance" in wanted:
        cube = sky_probe.build_sky_cube(arguments.strength)
        irradiance = sky_probe.build_irradiance(cube)
        worst = 0.0
        for face in range(6):
            key = (1, face, 0)
            if key not in entries:
                print(f"  face {face}: missing from the dump")
                continue
            face_worst, _, _ = compare(
                f"face {face}",
                entries[key],
                irradiance[face],
                sky_probe.IRRADIANCE_SIZE,
                arguments.tolerance,
            )
            worst = max(worst, face_worst)
        print(f"  worst over the whole map: {worst * 100:.2f} %")
    print()

    print("The prefiltered specular map (64 x 64 with five levels)")
    if "prefiltered" in wanted:
        cube = sky_probe.build_sky_cube(arguments.strength)
        levels = sky_probe.build_prefiltered(cube)
        worst = 0.0
        for level, (size, faces) in enumerate(levels):
            roughness = level / (sky_probe.PREFILTER_MIPS - 1)
            for face in range(6):
                key = (2, face, level)
                if key not in entries:
                    print(f"  level {level} face {face}: missing from the dump")
                    continue
                face_worst, _, _ = compare(
                    f"level {level} roughness {roughness:.2f}",
                    entries[key],
                    faces[face],
                    size,
                    arguments.tolerance,
                )
                worst = max(worst, face_worst)
        print(f"  worst over the whole map: {worst * 100:.2f} %")
    print()

    print("The lookup table of the environment BRDF (128 x 128)")
    if "brdf" in wanted:
        table = sky_probe.build_brdf_table()
        key = (3, 0, 0)
        if key not in entries:
            print("  the table is missing from the dump")
        else:
            gpu = entries[key]
            size = sky_probe.BRDF_SIZE
            worst = 0.0
            total = 0.0
            count = 0
            for row in range(size):
                for column in range(size):
                    g = gpu[row * size + column]
                    c = table[row][column]
                    for channel in range(2):
                        reference = max(abs(c[channel]), 0.002)
                        error = abs(g[channel] - c[channel]) / reference
                        total += error
                        count += 1
                        worst = max(worst, error)
            print(f"  worst {worst * 100:7.2f} %   mean {total / max(count, 1) * 100:6.2f} %")
            # The table has to stay inside its bounds: the scale is at most one and
            # the bias is small.
            largest = max(
                max(texel[0], texel[1])
                for texel in gpu
            )
            print(f"  the largest number of the table: {largest:.4f}")
    print()

    print(f"the maps of the file: {sorted(set(MAP_NAMES[key[0]] for key in entries))}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
