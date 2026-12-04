"""Checks the ambient occlusion of the graphics card against the geometry.

The occlusion is the one part of the picture that cannot be checked by reading
the code: the search runs on the graphics card and reads the depth of the
picture. This script does the same search with the real geometry of the scene,
so the numbers the graphics card gave can be compared with the numbers the
geometry says they should be.

The script reads three things:

* the scene file, for the camera and for the boxes and the planes,
* the manifest, for the radius of the search,
* the map that the runtime wrote, for the numbers of the graphics card.

Every place of the map is not computed, because that would take hours in
Python. A grid of places is computed instead, and the difference between the
two numbers is reported: the mean, the biggest difference and the places
where the two disagree the most.

    python tools/ao_replica.py <map.bin> <scene.velascene> [--manifest ...]
"""

from __future__ import annotations

import argparse
import json
import math
import struct
from pathlib import Path

MAGIC = b"VELAAO01"

# The number of points the search takes in the hemisphere above every pixel.
# It has to be the same number as `SAMPLES` of `crates/vela-renderer/src/ao.rs`.
SAMPLES = 16

# The margin of the depth comparison, in metres. It has to be the same number
# as `AO_DEPTH_MARGIN` of `shaders/ao.wgsl`.
DEPTH_MARGIN = 0.01

# The size of the primitives of the engine, in metres. The plane is two metres
# across and the cube is a box of two metres on every side.
PLANE_HALF = 1.0
BOX_HALF = 1.0


def add(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def scale(a, s):
    return (a[0] * s, a[1] * s, a[2] * s)


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def cross(a, b):
    return (
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    )


def length(a):
    return math.sqrt(dot(a, a))


def normalize(a):
    size = length(a)
    if size < 1e-9:
        return (0.0, 0.0, 0.0)
    return scale(a, 1.0 / size)


def rotate(q, v):
    """Turns a vector by a quaternion of the form (x, y, z, w)."""
    x, y, z, w = q
    axis = (x, y, z)
    # The vector part of the quaternion times the vector, and the quaternion
    # turned twice.
    u = cross(axis, v)
    twice = cross(axis, u)
    return add(add(v, scale(u, 2.0 * w)), scale(twice, 2.0))


class Camera:
    """The camera of the scene, with the same numbers the renderer uses."""

    def __init__(self, position, rotation, fov_degrees, aspect):
        self.position = position
        self.forward = normalize(rotate(rotation, (0.0, 0.0, -1.0)))
        self.right = normalize(rotate(rotation, (1.0, 0.0, 0.0)))
        self.up = normalize(rotate(rotation, (0.0, 1.0, 0.0)))
        self.tan_y = math.tan(math.radians(fov_degrees) * 0.5)
        self.tan_x = aspect * self.tan_y

    def ray_of_pixel(self, px, py, width, height):
        """The direction of the ray through the middle of a pixel."""
        ndc_x = ((px + 0.5) / width) * 2.0 - 1.0
        ndc_y = 1.0 - ((py + 0.5) / height) * 2.0
        direction = add(
            add(scale(self.right, ndc_x * self.tan_x), scale(self.up, ndc_y * self.tan_y)),
            self.forward,
        )
        return normalize(direction)

    def project(self, point, width, height):
        """The place of a point on the picture and how deep it is."""
        relative = sub(point, self.position)
        view_x = dot(relative, self.right)
        view_y = dot(relative, self.up)
        depth = dot(relative, self.forward)
        if depth <= 0.0:
            return None
        ndc_x = (view_x / depth) / self.tan_x
        ndc_y = (view_y / depth) / self.tan_y
        return ((ndc_x * 0.5 + 0.5) * width, (0.5 - ndc_y * 0.5) * height), depth


class Geometry:
    """The planes and the boxes of the scene, in the world."""

    def __init__(self):
        self.planes = []  # (point on the plane, normal)
        self.boxes = []  # (low, high)

    def hit(self, origin, direction):
        """The nearest surface along a ray: the point and its normal."""
        best = None
        best_distance = 1e30
        for point, normal in self.planes:
            if abs(direction[1]) < 1e-9:
                continue
            t = (point[1] - origin[1]) / direction[1]
            if t <= 0.0:
                continue
            place = add(origin, scale(direction, t))
            if length(sub(place, point)) > 30.0:
                continue
            if t < best_distance:
                best_distance = t
                best = (place, normal)
        for low, high in self.boxes:
            place = ray_box(origin, direction, low, high)
            if place is None:
                continue
            distance = length(sub(place, origin))
            if distance < best_distance:
                best_distance = distance
                normal = (0.0, 0.0, 0.0)
                for axis in range(3):
                    for side in (low[axis], high[axis]):
                        if abs(place[axis] - side) < 1e-4:
                            component = [0.0, 0.0, 0.0]
                            component[axis] = 1.0 if side == high[axis] else -1.0
                            normal = tuple(component)
                best = (place, normal)
        return best


def ray_box(origin, direction, low, high):
    """The place where a ray enters a box, if it does."""
    near = 0.0
    far = 1e30
    for axis in range(3):
        if abs(direction[axis]) < 1e-9:
            if origin[axis] < low[axis] or origin[axis] > high[axis]:
                return None
            continue
        first = (low[axis] - origin[axis]) / direction[axis]
        second = (high[axis] - origin[axis]) / direction[axis]
        if first > second:
            first, second = second, first
        near = max(near, first)
        far = min(far, second)
        if near > far:
            return None
    if far < 0.0:
        return None
    return add(origin, scale(direction, near if near > 0.0 else 0.0))


def pixel_noise(x, y):
    """The same number as the shader makes."""
    hash_value = (x * 374761393 + y * 668265263) & 0xFFFFFFFF
    hash_value = ((hash_value ^ (hash_value >> 13)) * 1274126177) & 0xFFFFFFFF
    hash_value = hash_value ^ (hash_value >> 16)
    return (hash_value & 0x00FFFFFF) / 16777216.0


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


def read_scene(path: Path) -> tuple[Camera, Geometry, list[str]]:
    """Reads the camera and the geometry of a scene of primitives."""
    scene = json.loads(path.read_text(encoding="utf-8"))
    entities = scene["entities"]
    warnings: list[str] = []

    camera = None
    geometry = Geometry()
    for identifier, entity in entities.items():
        components = entity.get("components", {})
        transform = components.get("transform", {}).get("properties", {})
        translation = transform.get("translation", [0.0, 0.0, 0.0])
        rotation = transform.get("rotation", [0.0, 0.0, 0.0, 1.0])
        size = transform.get("scale", [1.0, 1.0, 1.0])
        if "camera" in components:
            properties = components["camera"]["properties"]
            fov = properties.get("verticalFovDegrees", 60.0)
            camera = Camera(
                tuple(translation),
                tuple(rotation),
                fov,
                1280.0 / 720.0,
            )
            continue
        mesh = components.get("mesh")
        if mesh is None:
            continue
        primitive = mesh.get("properties", {}).get("primitive")
        if primitive == "plane":
            normal = rotate(tuple(rotation), (0.0, 1.0, 0.0))
            geometry.planes.append((tuple(translation), normalize(normal)))
        elif primitive == "cube":
            low = []
            high = []
            for axis in range(3):
                centre = translation[axis]
                half = BOX_HALF * abs(size[axis])
                low.append(centre - half)
                high.append(centre + half)
            geometry.boxes.append((tuple(low), tuple(high)))
        elif primitive is not None:
            warnings.append(f"entity {identifier} uses the primitive {primitive}, which is skipped")
    if camera is None:
        raise SystemExit(f"{path} holds no camera")
    return camera, geometry, warnings


def occlusion_of_pixel(camera, geometry, px, py, width, height, radius, samples=SAMPLES):
    """The occlusion of one pixel, the way the graphics card finds it.

    The result is the value the search leaves and how deep the place is, so
    that the smoothing can weigh the neighbours.
    """
    direction = camera.ray_of_pixel(px, py, width, height)
    hit = geometry.hit(camera.position, direction)
    if hit is None:
        return 255.0, 1e30
    world, normal = hit
    distance = dot(sub(world, camera.position), camera.forward)
    tangent = cross(normal, (0.0, 1.0, 0.0))
    if length(tangent) < 0.001:
        tangent = cross(normal, (1.0, 0.0, 0.0))
    tangent = normalize(tangent)
    bitangent = cross(normal, tangent)
    angle = pixel_noise(px, py) * 6.28318531
    turn = ((math.cos(angle), -math.sin(angle)), (math.sin(angle), math.cos(angle)))
    hidden = 0
    for index in range(samples):
        share = (index + 0.5) / samples
        ring = math.sqrt(share)
        spiral = index * 2.39996323
        disk_x = ring * math.cos(spiral)
        disk_y = ring * math.sin(spiral)
        turned_x = turn[0][0] * disk_x + turn[0][1] * disk_y
        turned_y = turn[1][0] * disk_x + turn[1][1] * disk_y
        # The height of the point above the surface. It has to keep a name of
        # its own: the picture's height is a different number that the search
        # below still needs.
        rise = math.sqrt(max(1.0 - share, 0.0))
        sample_direction = normalize(
            add(
                add(scale(tangent, turned_x), scale(bitangent, turned_y)),
                scale(normal, rise),
            )
        )
        point = add(world, scale(sample_direction, radius))
        projected = camera.project(point, width, height)
        if projected is None:
            continue
        place, point_depth = projected
        if place[0] < 0.0 or place[0] > width or place[1] < 0.0 or place[1] > height:
            continue
        # The card reads the depth of the pixel the point falls in, and it
        # reads it with the middle of that pixel. The ray below goes through
        # the middle of the pixel as well.
        sample_px = min(max(int(place[0]), 0), width - 1)
        sample_py = min(max(int(place[1]), 0), height - 1)
        sample_ray = camera.ray_of_pixel(sample_px, sample_py, width, height)
        sample_hit = geometry.hit(camera.position, sample_ray)
        if sample_hit is None:
            # The sky is behind the point. The sky does not block the sky.
            continue
        surface = sample_hit[0]
        surface_depth = dot(sub(surface, camera.position), camera.forward)
        if surface_depth >= point_depth - DEPTH_MARGIN:
            continue
        if length(sub(surface, world)) > radius:
            continue
        hidden += 1
    return (1.0 - hidden / samples) * 255.0, distance


def smoothstep(edge0, edge1, x):
    if edge1 <= edge0:
        return 0.0 if x < edge0 else 1.0
    t = min(max((x - edge0) / (edge1 - edge0), 0.0), 1.0)
    return t * t * (3.0 - 2.0 * t)


def blurred_occlusion(cache, camera, geometry, px, py, width, height, radius):
    """The occlusion of one pixel after the smoothing of the graphics card.

    The smoothing averages the nine neighbours around the pixel, but only with
    the neighbours that lie on the same surface. The weight of a neighbour
    falls with the distance between the two surfaces along the line of sight.
    """
    raw = {}

    def value_of(x, y):
        key = (x, y)
        if key not in raw:
            raw[key] = occlusion_of_pixel(camera, geometry, x, y, width, height, radius)
        return raw[key]

    center_value, center_distance = value_of(px, py)
    total = 0.0
    weights = 0.0
    for y in range(py - 1, py + 2):
        for x in range(px - 1, px + 2):
            neighbour_x = min(max(x, 0), width - 1)
            neighbour_y = min(max(y, 0), height - 1)
            neighbour_value, neighbour_distance = value_of(neighbour_x, neighbour_y)
            difference = abs(neighbour_distance - center_distance)
            weight = 1.0 - smoothstep(0.05, 0.5, difference)
            total += neighbour_value * weight
            weights += weight
    return total / max(weights, 0.0001), center_value


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("map", help="the ambient occlusion map the runtime wrote")
    parser.add_argument("scene", help="the scene file of the same project")
    parser.add_argument("--manifest", help="the manifest of the project")
    parser.add_argument("--radius", type=float, default=0.0, help="the radius of the search")
    parser.add_argument("--step", type=int, default=8, help="the distance between the places")
    parser.add_argument(
        "--show",
        type=int,
        default=0,
        help="how many of the worst places to print",
    )
    arguments = parser.parse_args()

    width, height, pixels = read_map(Path(arguments.map))
    camera, geometry, warnings = read_scene(Path(arguments.scene))
    radius = arguments.radius
    if radius <= 0.0:
        manifest = arguments.manifest
        if manifest is None:
            manifest = str(Path(arguments.scene).parent.parent / "project.vela.json")
        data = json.loads(Path(manifest).read_text(encoding="utf-8"))
        radius = float(data.get("render", {}).get("ambientOcclusionRadius", 1.0))

    print(f"the map: {arguments.map}")
    print(f"the scene: {arguments.scene}")
    print(f"the size of the picture: {width} x {height}")
    print(f"the radius of the search: {radius} m, {SAMPLES} points in the hemisphere")
    for warning in warnings:
        print(f"  warning: {warning}")

    cache = {}
    differences = []
    total = 0
    for py in range(0, height, arguments.step):
        for px in range(0, width, arguments.step):
            expected, raw = blurred_occlusion(
                cache, camera, geometry, px, py, width, height, radius
            )
            measured = pixels[py * width + px]
            difference = measured - expected
            differences.append((abs(difference), difference, px, py, measured, expected, raw))
            total += 1

    differences.sort(reverse=True)
    mean = sum(difference for _, difference, *_ in differences) / max(len(differences), 1)
    worst = differences[0] if differences else (0.0, 0.0, 0, 0, 0, 0.0, 0.0)
    exact = sum(1 for _, difference, *_ in differences if abs(difference) < 1.0)
    close = sum(1 for _, difference, *_ in differences if abs(difference) <= 4.0)
    print("")
    print(f"{total} places were computed")
    print(f"  the mean difference {mean:+.2f} of 255")
    print(f"  the biggest difference {worst[0]:.2f} at {worst[2]}, {worst[3]}")
    print(f"  {exact} of {total} places are the same ({100.0 * exact / max(total, 1):.1f} %)")
    print(
        f"  {close} of {total} places are within four units "
        f"({100.0 * close / max(total, 1):.1f} %)"
    )
    if arguments.show:
        print("")
        print("the places where the two disagree the most:")
        for absolute, difference, px, py, measured, expected, raw in differences[: arguments.show]:
            print(
                f"  {px:4d},{py:4d}: the card says {measured:3d}, "
                f"the geometry says {expected:6.1f} ({difference:+.1f}), "
                f"the search alone says {raw:6.1f}"
            )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
