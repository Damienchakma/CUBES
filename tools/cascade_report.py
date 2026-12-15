"""Work out the cascades of the shadow map of a scene, without touching the GPU.

The renderer builds three shadow maps and splits the view between them. The
numbers of the split — how far each cascade reaches, how big a texel of it is
in metres, and how deep the projection is — say whether the shadows are worth
anything. This tool repeats the arithmetic of
`crates/vela-renderer/src/shadow.rs` on the scene file, so the numbers can be
checked without starting the renderer.

Usage:

    python tools/cascade_report.py "projects/Emerald Horizons/scenes/main.velascene" \
        [--width 1280] [--height 720] [--shadow-map 1024]
"""

from __future__ import annotations

import argparse
import json
import math

# How much of the split is logarithmic and how much is even. The same value as
# SPLIT_BLEND in shadow.rs.
SPLIT_BLEND = 0.5
CASCADE_COUNT = 3


def quaternion_to_matrix(q: list[float]) -> list[list[float]]:
    """The matrix of a quaternion, in the order x, y, z, w."""
    x, y, z, w = q
    return [
        [
            1 - 2 * (y * y + z * z),
            2 * (x * y - z * w),
            2 * (x * z + y * w),
        ],
        [
            2 * (x * y + z * w),
            1 - 2 * (x * x + z * z),
            2 * (y * z - x * w),
        ],
        [
            2 * (x * z - y * w),
            2 * (y * z + x * w),
            1 - 2 * (x * x + y * y),
        ],
    ]


def multiply(matrix: list[list[float]], vector: list[float]) -> list[float]:
    return [
        matrix[row][0] * vector[0]
        + matrix[row][1] * vector[1]
        + matrix[row][2] * vector[2]
        for row in range(3)
    ]


def subtract(a: list[float], b: list[float]) -> list[float]:
    return [a[index] - b[index] for index in range(3)]


def add(a: list[float], b: list[float]) -> list[float]:
    return [a[index] + b[index] for index in range(3)]


def scale(a: list[float], factor: float) -> list[float]:
    return [value * factor for value in a]


def dot(a: list[float], b: list[float]) -> float:
    return sum(a[index] * b[index] for index in range(3))


def length(a: list[float]) -> float:
    return math.sqrt(dot(a, a))


def normalize(a: list[float]) -> list[float]:
    size = length(a)
    if size < 1e-9:
        return [0.0, 0.0, 0.0]
    return scale(a, 1.0 / size)


def cross(a: list[float], b: list[float]) -> list[float]:
    return [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]


def cascade_splits(near: float, far: float, count: int) -> list[float]:
    near = max(near, 0.01)
    far = max(far, near + 0.01)
    log_near = math.log10(near)
    log_far = math.log10(far)
    splits = []
    for step in range(count + 1):
        fraction = step / count
        logarithmic = log_near + (log_far - log_near) * fraction
        even = math.log10(near + (far - near) * fraction)
        splits.append(10 ** (SPLIT_BLEND * logarithmic + (1.0 - SPLIT_BLEND) * even))
    splits[0] = near
    splits[count] = far
    return splits


def frustum_corners(
    position: list[float],
    forward: list[float],
    right: list[float],
    up: list[float],
    aspect: float,
    near: float,
    far: float,
    fov_degrees: float,
) -> list[list[float]]:
    tangent = math.tan(math.radians(fov_degrees) * 0.5)
    corners = []
    for distance in (near, far):
        centre = add(position, scale(forward, distance))
        height = far * tangent * distance / far
        width = height * aspect
        for x in (-1.0, 1.0):
            for y in (-1.0, 1.0):
                corners.append(
                    add(centre, add(scale(right, x * width), scale(up, y * height)))
                )
    return corners


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scene")
    parser.add_argument("--width", type=int, default=1280)
    parser.add_argument("--height", type=int, default=720)
    parser.add_argument("--shadow-map", type=int, default=1024)
    arguments = parser.parse_args()

    with open(arguments.scene, "r", encoding="utf-8") as handle:
        scene = json.load(handle)

    entities = scene.get("entities", {})
    camera = None
    light = None
    minimum = [1e30, 1e30, 1e30]
    maximum = [-1e30, -1e30, -1e30]
    for entity in entities.values():
        components = entity.get("components", {})
        transform = components.get("transform")
        if not transform:
            continue
        properties = transform.get("properties", {})
        translation = properties.get("translation")
        if translation:
            for axis in range(3):
                minimum[axis] = min(minimum[axis], translation[axis])
                maximum[axis] = max(maximum[axis], translation[axis])
        if camera is None and "camera" in components:
            camera = (properties, components["camera"].get("properties", {}))
        if light is None and "light" in components:
            light = (properties, components["light"].get("properties", {}))

    if camera is None or light is None:
        print("the scene has no camera or no light")
        return 1

    camera_properties, camera_component = camera
    light_properties, light_component = light

    position = camera_properties.get("translation", [0.0, 0.0, 0.0])
    camera_rotation = quaternion_to_matrix(camera_properties.get("rotation", [0, 0, 0, 1]))
    forward = normalize(multiply(camera_rotation, [0.0, 0.0, -1.0]))
    right = normalize(cross(forward, [0.0, 1.0, 0.0]))
    up = cross(right, forward)

    near = camera_component.get("near", 0.1)
    far = camera_component.get("far", 1000.0)
    fov = camera_component.get("verticalFovDegrees", 60.0)
    aspect = arguments.width / arguments.height

    light_rotation = quaternion_to_matrix(light_properties.get("rotation", [0, 0, 0, 1]))
    direction = normalize(multiply(light_rotation, [0.0, 0.0, -1.0]))

    scene_corners = [
        [x, y, z]
        for x in (minimum[0], maximum[0])
        for y in (minimum[1], maximum[1])
        for z in (minimum[2], maximum[2])
    ]
    scene_center = [
        sum(corner[axis] for corner in scene_corners) / len(scene_corners)
        for axis in range(3)
    ]
    scene_radius = max(length(subtract(corner, scene_center)) for corner in scene_corners)

    splits = cascade_splits(near, far, CASCADE_COUNT)

    print(f"scene: {arguments.scene}")
    print(f"  entities with a transform: {len(entities)}")
    print(
        f"  bounds  {minimum} to {maximum}   radius {scene_radius:.1f} m"
    )
    print(
        f"  camera  position {[round(value, 2) for value in position]}   "
        f"forward {[round(value, 3) for value in forward]}"
    )
    print(f"  light   direction {[round(value, 3) for value in direction]}")
    print(f"  near {near} m   far {far} m   fov {fov} degrees   map {arguments.shadow_map} px")
    print()

    print("the split of the view")
    for index in range(CASCADE_COUNT + 1):
        print(f"  {splits[index]:10.2f} m")
    print()

    print("the cascades")
    for index in range(CASCADE_COUNT):
        corners = frustum_corners(
            position,
            forward,
            right,
            up,
            aspect,
            splits[index],
            splits[index + 1],
            fov,
        )
        center = [
            sum(corner[axis] for corner in corners) / len(corners) for axis in range(3)
        ]
        slice_radius = max(length(subtract(corner, center)) for corner in corners)
        distance = max(scene_radius, slice_radius) * 2.0 + 1.0
        eye = subtract(center, scale(direction, distance))
        light_forward = normalize(subtract(center, eye))
        light_right = normalize(cross(light_forward, [0.0, 1.0, 0.0]))
        light_up = cross(light_right, light_forward)

        low = [1e30, 1e30, 1e30]
        high = [-1e30, -1e30, -1e30]
        for corner in corners:
            relative = subtract(corner, eye)
            light_space = [
                dot(relative, light_right),
                dot(relative, light_up),
                dot(relative, light_forward),
            ]
            for axis in range(3):
                low[axis] = min(low[axis], light_space[axis])
                high[axis] = max(high[axis], light_space[axis])
        extent = [high[axis] - low[axis] for axis in range(3)]
        size = max(extent[0], extent[1], 0.01)
        texel = size / arguments.shadow_map

        depth_min = 1e30
        depth_max = -1e30
        for corner in corners + scene_corners:
            relative = subtract(corner, eye)
            depth = dot(relative, light_forward)
            depth_min = min(depth_min, depth)
            depth_max = max(depth_max, depth)
        # The depth of a point in front of the light is positive here, while the
        # matrix of the renderer puts it in front of the camera as a negative
        # number. The two are turned the same way round here.
        near_plane = max(depth_min - 1.0, 0.01)
        far_plane = max(depth_max + 1.0, near_plane + 0.01)

        print(
            f"  cascade {index}: {splits[index]:8.2f} m to {splits[index + 1]:8.2f} m   "
            f"map {size:8.1f} m wide   texel {texel:6.3f} m   "
            f"depth {near_plane:8.1f} to {far_plane:8.1f} m ({far_plane - near_plane:.1f} m)"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
