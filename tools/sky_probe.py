"""CPU replica of the sky and the image based lighting of the renderer.

The script mirrors, on the CPU, the shaders of `crates/vela-renderer/src/shaders`:

    sky.wgsl          the atmosphere and the gradient sky
    cube.wgsl         the table of the cube map and the sampling of the roughness
    ibl_sky.wgsl      the sky cube map
    ibl_convolve.wgsl the irradiance map and the prefiltered specular map
    ibl_brdf.wgsl     the lookup table of the environment BRDF
    scene.wgsl        the way the scene shader lights a surface with the environment

It exists so that the sky and the environment light can be checked numerically on a
machine whose GPU may not be used. Every number the script prints is computed with
the same formulas as the shader, so a wrong number here is a wrong number there.

Usage:

    python tools/sky_probe.py              # the sky, the environment and the IBL
    python tools/sky_probe.py --sweep      # the strength of the atmosphere
    python tools/sky_probe.py --scene      # the light on a few surfaces
"""

import argparse
import math

# ---------------------------------------------------------------------------
# The scene of the forest project.
# ---------------------------------------------------------------------------

RAYLEIGH = (0.0464, 0.108, 0.265)
MIE = 0.018
SUN_DIRECTION = (-0.78, 0.454, -0.4306)
LIGHT_COLOR = (5.0, 4.2, 3.1)
SKY_BOTTOM = (0.34, 0.26, 0.28)
SKY_TOP = (0.16, 0.32, 0.62)
SKY_HORIZON = (0.72, 0.78, 0.88)
AMBIENT_COLOR = (0.648, 0.54, 0.468)
CLOUD_BRIGHTNESS = 1.15
CLOUD_COVERAGE = 0.45
MIE_ASYMMETRY = 0.76
EXPOSURE = 1.25

# The sizes of the environment maps, the same as `crates/vela-renderer/src/ibl.rs`.
SKY_CUBE_SIZE = 64
IRRADIANCE_SIZE = 32
PREFILTER_SIZE = 64
PREFILTER_MIPS = 5
BRDF_SIZE = 128
IRRADIANCE_SAMPLES = 64
PREFILTER_SAMPLES = 128


# ---------------------------------------------------------------------------
# Small helpers.
# ---------------------------------------------------------------------------


def mix(a, b, t):
    return tuple(x + (y - x) * t for x, y in zip(a, b))


def normalize(v):
    length = math.sqrt(sum(c * c for c in v))
    if length == 0.0:
        return (0.0, 0.0, 0.0)
    return tuple(c / length for c in v)


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def reflect(incident, normal):
    return tuple(i - 2.0 * dot(normal, incident) * n for i, n in zip(incident, normal))


def smoothstep(edge0, edge1, x):
    # WGSL leaves the result undefined when edge0 is not smaller than edge1.
    if edge0 >= edge1:
        raise ValueError(f"the edges of the smoothstep are in the wrong order: {edge0}, {edge1}")
    t = max(0.0, min(1.0, (x - edge0) / (edge1 - edge0)))
    return t * t * (3 - 2 * t)


def aces(value):
    a, b, c, d, e = 2.51, 0.03, 2.43, 0.59, 0.14
    return max(0.0, min(1.0, (value * (a * value + b)) / (value * (c * value + d) + e)))


def srgb(linear):
    return max(0.0, min(1.0, math.pow(max(linear, 0.0), 1.0 / 2.2)))


# ---------------------------------------------------------------------------
# sky.wgsl
# ---------------------------------------------------------------------------


def air_mass(cosine):
    zenith = math.degrees(math.acos(max(-1.0, min(1.0, cosine))))
    denominator = max(cosine, 0.0) + 0.15 * pow(max(93.885 - zenith, 0.05), -1.253)
    return max(1.0, min(40.0, 1.0 / denominator))


def hash_2d(value):
    x, y = value
    px = (x * 0.1031) % 1.0
    py = (y * 0.1030) % 1.0
    d = px * (py + 33.33) + py * (px + 33.33)
    px = (px + d) % 1.0
    py = (py + d) % 1.0
    return ((px + py) * px) % 1.0


def value_noise(value):
    x, y = value
    cx, cy = math.floor(x), math.floor(y)
    fx, fy = x - cx, y - cy
    ux = fx * fx * fx * (fx * (fx * 6 - 15) + 10)
    uy = fy * fy * fy * (fy * (fy * 6 - 15) + 10)
    a = hash_2d((cx, cy))
    b = hash_2d((cx + 1, cy))
    c = hash_2d((cx, cy + 1))
    d = hash_2d((cx + 1, cy + 1))
    return (a + (b - a) * ux) + ((c + (d - c) * ux) - (a + (b - a) * ux)) * uy


def sky_noise(value):
    amplitude = 0.5
    total = 0.0
    x, y = value
    for _ in range(4):
        total += value_noise((x, y)) * amplitude
        x, y = 0.8 * x - 0.6 * y + 17.1, 0.6 * x + 0.8 * y + 9.2
        x, y = x * 2.03, y * 2.03
        amplitude *= 0.5
    return total


def cloud_coverage(direction):
    if direction[1] <= 0.0:
        return 0.0
    sx = direction[0] / (direction[1] + 0.25) * 1.1 + 4.7
    sy = direction[2] / (direction[1] + 0.25) * 1.1 + 8.3
    return smoothstep(0.52, 0.78, sky_noise((sx, sy)))


def sky_gradient(direction):
    height = direction[1]
    if height >= 0.0:
        blend = pow(max(0.0, min(1.0, height)), 0.55)
        return mix(SKY_HORIZON, SKY_TOP, blend)
    blend = pow(max(0.0, min(1.0, -height)), 0.7)
    return mix(SKY_HORIZON, SKY_BOTTOM, blend)


def atmosphere_sky(direction, strength):
    optical = tuple(r + MIE for r in RAYLEIGH)
    sun_mass = air_mass(SUN_DIRECTION[1])
    view_mass = air_mass(direction[1])
    sky_mass = min(sun_mass * 0.4, 20.0)
    sun_transmittance = tuple(math.exp(-o * sky_mass) for o in optical)
    view_transmittance = tuple(math.exp(-o * view_mass) for o in optical)
    depth = tuple((1.0 - t) / o for t, o in zip(view_transmittance, optical))

    cos_gamma = max(-1.0, min(1.0, dot(direction, SUN_DIRECTION)))
    phase_rayleigh = 0.0596831 * (1.0 + cos_gamma * cos_gamma)
    g = MIE_ASYMMETRY
    denominator = max(1.0 + g * g - 2.0 * g * cos_gamma, 0.0001)
    phase_mie = (1.0 - g * g) / (4.0 * math.pi * denominator ** 1.5)

    brightest = max(LIGHT_COLOR)
    sun_tint = tuple(c / brightest for c in LIGHT_COLOR)
    sky_tint = mix((1.0, 1.0, 1.0), sun_tint, 0.5)

    color = []
    for channel in range(3):
        scattering = RAYLEIGH[channel] * phase_rayleigh + MIE * phase_mie
        color.append(
            scattering
            * sun_transmittance[channel]
            * depth[channel]
            * sky_tint[channel]
            * strength
        )

    # Below the horizon there is no sky, only the ground and the haze over it.
    below = 1.0 - smoothstep(-0.06, 0.02, direction[1])
    # The ground is a surface: its colour is an albedo and it is not scaled with the
    # strength of the atmosphere.
    ground = tuple(c * sky_tint[channel] * 0.25 for channel, c in enumerate(SKY_BOTTOM))
    color = [color[channel] + (ground[channel] - color[channel]) * below for channel in range(3)]

    cloud = cloud_coverage(direction)
    towards_sun = pow(max(cos_gamma, 0.0), 3.0)
    cloud_color = mix((CLOUD_BRIGHTNESS,) * 3, (1.35, 1.24, 1.08), towards_sun)
    cloud_color = tuple(c * sky_tint[channel] for channel, c in enumerate(cloud_color))
    color = [
        color[channel] + (cloud_color[channel] - color[channel]) * cloud * CLOUD_COVERAGE
        for channel in range(3)
    ]
    return tuple(color)


def sky_dome(direction, strength):
    """The sky of the scene without the sun, as `sky_dome` of the shader."""
    return atmosphere_sky(direction, strength)


# ---------------------------------------------------------------------------
# cube.wgsl
# ---------------------------------------------------------------------------


def cube_direction(face, sc, tc):
    """The direction of a texel of a cube map, as `cube_direction` of the shader.

    The result is a unit vector. The table of the shader is only a unit vector at
    the centre of a face, so the shader normalises it, and the copy does the same.
    """
    if face == 0:
        direction = (1.0, -tc, -sc)
    elif face == 1:
        direction = (-1.0, -tc, sc)
    elif face == 2:
        direction = (sc, 1.0, tc)
    elif face == 3:
        direction = (sc, -1.0, -tc)
    elif face == 4:
        direction = (sc, -tc, 1.0)
    else:
        direction = (-sc, -tc, -1.0)
    return normalize(direction)


def radical_inverse(bits):
    bits = (bits << 16) | (bits >> 16)
    bits = ((bits & 0x55555555) << 1) | ((bits & 0xAAAAAAAA) >> 1)
    bits = ((bits & 0x33333333) << 2) | ((bits & 0xCCCCCCCC) >> 2)
    bits = ((bits & 0x0F0F0F0F) << 4) | ((bits & 0xF0F0F0F0) >> 4)
    bits = ((bits & 0x00FF00FF) << 8) | ((bits & 0xFF00FF00) >> 8)
    return bits * 2.3283064365386963e-10


def hammersley(index, count):
    return (index / max(count, 1), radical_inverse(index))


def tangent_basis(normal):
    # The same choice as the `select` of the shader.
    up = (0.0, 1.0, 0.0) if abs(normal[1]) < 0.999 else (0.0, 0.0, 1.0)
    tangent = normalize(
        (
            up[1] * normal[2] - up[2] * normal[1],
            up[2] * normal[0] - up[0] * normal[2],
            up[0] * normal[1] - up[1] * normal[0],
        )
    )
    bitangent = (
        normal[1] * tangent[2] - normal[2] * tangent[1],
        normal[2] * tangent[0] - normal[0] * tangent[2],
        normal[0] * tangent[1] - normal[1] * tangent[0],
    )
    return tangent, bitangent, normal


def cosine_direction(normal, xi):
    radius = math.sqrt(xi[0])
    phi = 2.0 * math.pi * xi[1]
    local = (radius * math.cos(phi), radius * math.sin(phi), math.sqrt(max(1.0 - xi[0], 0.0)))
    tangent, bitangent, n = tangent_basis(normal)
    return normalize(
        tuple(tangent[i] * local[0] + bitangent[i] * local[1] + n[i] * local[2] for i in range(3))
    )


def importance_sample_ggx(normal, roughness, xi):
    alpha = roughness * roughness
    phi = 2.0 * math.pi * xi[0]
    cos_theta = math.sqrt((1.0 - xi[1]) / (1.0 + (alpha * alpha - 1.0) * xi[1]))
    sin_theta = math.sqrt(max(1.0 - cos_theta * cos_theta, 0.0))
    tangent, bitangent, n = tangent_basis(normal)
    local = (sin_theta * math.cos(phi), sin_theta * math.sin(phi), cos_theta)
    return normalize(
        tuple(tangent[i] * local[0] + bitangent[i] * local[1] + n[i] * local[2] for i in range(3))
    )


def geometry_schlick_ggx(normal_dot_view, roughness):
    k = roughness * roughness / 2.0
    return normal_dot_view / (normal_dot_view * (1.0 - k) + k)


# ---------------------------------------------------------------------------
# The environment maps.
# ---------------------------------------------------------------------------


def sample_cube(cube, size, direction):
    """Samples a cube map with a direction, the way the hardware does."""
    x, y, z = direction
    ax, ay, az = abs(x), abs(y), abs(z)
    if ax >= ay and ax >= az:
        if x >= 0:
            face, sc, tc = 0, -z / ax, -y / ax
        else:
            face, sc, tc = 1, z / ax, -y / ax
    elif ay >= az:
        if y >= 0:
            face, sc, tc = 2, x / ay, z / ay
        else:
            face, sc, tc = 3, x / ay, -z / ay
    else:
        if z >= 0:
            face, sc, tc = 4, x / az, -y / az
        else:
            face, sc, tc = 5, -x / az, -y / az

    # The texture coordinates of the face: s to the right, t downwards.
    s = (sc + 1.0) * 0.5 * size - 0.5
    t = (tc + 1.0) * 0.5 * size - 0.5
    s0, t0 = math.floor(s), math.floor(t)
    fs, ft = s - s0, t - t0
    total = [0.0, 0.0, 0.0]
    for dy in (0, 1):
        for dx in (0, 1):
            weight = (fs if dx else 1.0 - fs) * (ft if dy else 1.0 - ft)
            if weight == 0.0:
                continue
            px = min(max(int(s0) + dx, 0), size - 1)
            py = min(max(int(t0) + dy, 0), size - 1)
            texel = cube[face][py][px]
            for channel in range(3):
                total[channel] += texel[channel] * weight
    return tuple(total)


def build_sky_cube(strength, size=SKY_CUBE_SIZE):
    """The sky cube map of `ibl_sky.wgsl`."""
    cube = []
    for face in range(6):
        rows = []
        for py in range(size):
            row = []
            for px in range(size):
                uv_x = (px + 0.5) / size * 2.0 - 1.0
                uv_y = (py + 0.5) / size * 2.0 - 1.0
                direction = cube_direction(face, uv_x, uv_y)
                row.append(sky_dome(direction, strength))
            rows.append(row)
        cube.append(rows)
    return cube


def build_irradiance(cube, size=IRRADIANCE_SIZE, samples=IRRADIANCE_SAMPLES):
    """The irradiance map of `ibl_convolve.wgsl`."""
    result = []
    for face in range(6):
        rows = []
        for py in range(size):
            row = []
            for px in range(size):
                uv_x = (px + 0.5) / size * 2.0 - 1.0
                uv_y = (py + 0.5) / size * 2.0 - 1.0
                normal = cube_direction(face, uv_x, uv_y)
                total = [0.0, 0.0, 0.0]
                for index in range(samples):
                    direction = cosine_direction(normal, hammersley(index, samples))
                    color = sample_cube(cube, SKY_CUBE_SIZE, direction)
                    for channel in range(3):
                        total[channel] += color[channel]
                row.append(tuple(c / samples for c in total))
            rows.append(row)
        result.append(rows)
    return result


def build_prefiltered(cube, samples=PREFILTER_SAMPLES):
    """The prefiltered specular map of `ibl_convolve.wgsl`, one roughness per level."""
    levels = []
    for level in range(PREFILTER_MIPS):
        size = PREFILTER_SIZE >> level
        roughness = level / (PREFILTER_MIPS - 1)
        faces = []
        for face in range(6):
            rows = []
            for py in range(size):
                row = []
                for px in range(size):
                    uv_x = (px + 0.5) / size * 2.0 - 1.0
                    uv_y = (py + 0.5) / size * 2.0 - 1.0
                    normal = cube_direction(face, uv_x, uv_y)
                    total = [0.0, 0.0, 0.0]
                    weight = 0.0
                    for index in range(samples):
                        half = importance_sample_ggx(normal, roughness, hammersley(index, samples))
                        direction = reflect((-normal[0], -normal[1], -normal[2]), half)
                        normal_dot_direction = dot(normal, direction)
                        if normal_dot_direction > 0.0:
                            color = sample_cube(cube, SKY_CUBE_SIZE, direction)
                            for channel in range(3):
                                total[channel] += color[channel] * normal_dot_direction
                            weight += normal_dot_direction
                    if weight <= 0.0:
                        row.append((0.0, 0.0, 0.0))
                    else:
                        row.append(tuple(c / weight for c in total))
                rows.append(row)
            faces.append(rows)
        levels.append((size, faces))
    return levels


def build_brdf_table(size=BRDF_SIZE):
    """The lookup table of the environment BRDF of `ibl_brdf.wgsl`."""
    table = []
    for py in range(size):
        row = []
        for px in range(size):
            uv_x = (px + 0.5) / size
            uv_y = (py + 0.5) / size
            normal_dot_view = max(uv_x, 0.002)
            roughness = max(uv_y, 0.002)
            normal = (0.0, 0.0, 1.0)
            view = (math.sqrt(max(1.0 - normal_dot_view * normal_dot_view, 0.0)), 0.0, normal_dot_view)
            count = 128
            scale = 0.0
            bias = 0.0
            for index in range(count):
                half = importance_sample_ggx(normal, roughness, hammersley(index, count))
                direction = reflect((-view[0], -view[1], -view[2]), half)
                normal_dot_direction = max(direction[2], 0.0)
                if normal_dot_direction > 0.0:
                    normal_dot_half = max(half[2], 0.0)
                    view_dot_half = max(dot(view, half), 0.0)
                    geometry = geometry_schlick_ggx(normal_dot_view, roughness)
                    visibility = geometry * view_dot_half / max(normal_dot_half * normal_dot_view, 0.0001)
                    fresnel = pow(1.0 - view_dot_half, 5.0)
                    scale += (1.0 - fresnel) * visibility
                    bias += fresnel * visibility
            row.append((scale / count, bias / count))
        table.append(row)
    return table


def sample_irradiance(irradiance, size, direction):
    return sample_cube(irradiance, size, direction)


def sample_prefiltered(levels, direction, roughness):
    """Samples the prefiltered map with a roughness, with the mips in between."""
    level = roughness * (PREFILTER_MIPS - 1)
    low = min(int(math.floor(level)), PREFILTER_MIPS - 1)
    high = min(low + 1, PREFILTER_MIPS - 1)
    blend = level - low
    low_size, low_faces = levels[low]
    high_size, high_faces = levels[high]
    low_color = sample_cube(low_faces, low_size, direction)
    high_color = sample_cube(high_faces, high_size, direction)
    return tuple(low_color[c] * (1.0 - blend) + high_color[c] * blend for c in range(3))


def sample_brdf(table, size, normal_dot_view, roughness):
    x = max(0.0, min(1.0, normal_dot_view)) * size - 0.5
    y = max(0.0, min(1.0, roughness)) * size - 0.5
    x0, y0 = math.floor(x), math.floor(y)
    fx, fy = x - x0, y - y0
    total = [0.0, 0.0]
    for dy in (0, 1):
        for dx in (0, 1):
            weight = (fx if dx else 1.0 - fx) * (fy if dy else 1.0 - fy)
            if weight == 0.0:
                continue
            px = min(max(int(x0) + dx, 0), size - 1)
            py = min(max(int(y0) + dy, 0), size - 1)
            texel = table[py][px]
            for channel in range(2):
                total[channel] += texel[channel] * weight
    return tuple(total)


# ---------------------------------------------------------------------------
# scene.wgsl
# ---------------------------------------------------------------------------


def ibl_light(albedo, roughness, metallic, normal, view, irradiance, levels, brdf_table, strength):
    """The light of the environment on a surface, as the scene shader computes it."""
    normal_dot_view = max(dot(normal, view), 0.0)
    f0 = mix((0.04, 0.04, 0.04), albedo, metallic)
    irradiance_color = sample_irradiance(irradiance, IRRADIANCE_SIZE, normal)
    reflection = reflect((-view[0], -view[1], -view[2]), normal)
    prefiltered = sample_prefiltered(levels, reflection, roughness)
    environment_brdf = sample_brdf(brdf_table, BRDF_SIZE, normal_dot_view, roughness)

    # The flat ambient of the scene, with the strength of the environment light.
    ambient = tuple(albedo[c] * AMBIENT_COLOR[c] for c in range(3))
    sky_light = tuple(albedo[c] * irradiance_color[c] for c in range(3))
    combined = tuple(
        ambient[c] * (1.0 - strength) + sky_light[c] * strength + ambient[c] * strength * 0.5
        for c in range(3)
    )
    specular = tuple(
        prefiltered[c] * (f0[c] * environment_brdf[0] + environment_brdf[1]) * strength
        for c in range(3)
    )
    return combined, specular, irradiance_color, prefiltered, environment_brdf


# ---------------------------------------------------------------------------
# The reports.
# ---------------------------------------------------------------------------


def direction_of(elevation_degrees, azimuth_degrees):
    e = math.radians(elevation_degrees)
    a = math.radians(azimuth_degrees)
    return (math.cos(e) * math.cos(a), math.sin(e), math.cos(e) * math.sin(a))


def report_sky(strength, exposure=EXPOSURE):
    print(f"--- the sky at the strength {strength}, the exposure {exposure}")
    for name, d in (
        ("zenith     ", direction_of(90, 0)),
        ("sky 45     ", direction_of(45, 0)),
        ("horizon    ", direction_of(0, 0)),
        ("horizon/sun", direction_of(0, 34)),
        ("towards sun", normalize(SUN_DIRECTION)),
        ("ground     ", direction_of(-30, 0)),
        ("nadir      ", direction_of(-90, 0)),
    ):
        color = atmosphere_sky(d, strength)
        mapped = tuple(aces(c * exposure) for c in color)
        print(
            f"  {name} linear=({color[0]:7.3f},{color[1]:7.3f},{color[2]:7.3f})"
            f"  srgb=({srgb(mapped[0])*255:5.0f},{srgb(mapped[1])*255:5.0f},{srgb(mapped[2])*255:5.0f})"
        )


def report_environment(strength):
    print(f"--- the environment maps at the strength {strength}")
    cube = build_sky_cube(strength)
    irradiance = build_irradiance(cube)
    levels = build_prefiltered(cube)
    brdf_table = build_brdf_table()

    up = sample_irradiance(irradiance, IRRADIANCE_SIZE, (0.0, 1.0, 0.0))
    side = sample_irradiance(irradiance, IRRADIANCE_SIZE, (1.0, 0.0, 0.0))
    down = sample_irradiance(irradiance, IRRADIANCE_SIZE, (0.0, -1.0, 0.0))
    print(f"  irradiance up   = ({up[0]:.4f},{up[1]:.4f},{up[2]:.4f})")
    print(f"  irradiance side = ({side[0]:.4f},{side[1]:.4f},{side[2]:.4f})")
    print(f"  irradiance down = ({down[0]:.4f},{down[1]:.4f},{down[2]:.4f})")

    # The reflection of the horizon in a smooth surface.
    smooth = sample_prefiltered(levels, (0.0, 0.0, 1.0), 0.02)
    rough = sample_prefiltered(levels, (0.0, 0.0, 1.0), 0.8)
    print(f"  prefiltered smooth = ({smooth[0]:.4f},{smooth[1]:.4f},{smooth[2]:.4f})")
    print(f"  prefiltered rough  = ({rough[0]:.4f},{rough[1]:.4f},{rough[2]:.4f})")

    for roughness in (0.05, 0.5, 1.0):
        scale, bias = sample_brdf(brdf_table, BRDF_SIZE, 1.0, roughness)
        print(f"  brdf at the normal, roughness {roughness:4.2f}: scale={scale:.4f} bias={bias:.4f}")

    # The light on a few surfaces, the way the scene shader lights them.
    for name, albedo, roughness, metallic, normal in (
        ("ground ", (0.34, 0.28, 0.20), 0.85, 0.0, (0.0, 1.0, 0.0)),
        ("bark   ", (0.22, 0.16, 0.12), 0.80, 0.0, (0.0, 1.0, 0.0)),
        ("grass  ", (0.20, 0.34, 0.12), 0.70, 0.0, (0.0, 1.0, 0.0)),
        ("metal  ", (0.80, 0.80, 0.82), 0.25, 1.0, (0.0, 1.0, 0.0)),
    ):
        ambient, specular, irradiance_color, prefiltered, environment_brdf = ibl_light(
            albedo,
            roughness,
            metallic,
            normal,
            (0.0, 0.0, 1.0),
            irradiance,
            levels,
            brdf_table,
            1.0,
        )
        total = tuple(ambient[c] + specular[c] for c in range(3))
        print(
            f"  {name} ambient=({ambient[0]:.4f},{ambient[1]:.4f},{ambient[2]:.4f})"
            f"  specular=({specular[0]:.4f},{specular[1]:.4f},{specular[2]:.4f})"
            f"  total=({total[0]:.4f},{total[1]:.4f},{total[2]:.4f})"
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--strength", type=float, default=26.0)
    parser.add_argument("--sweep", action="store_true", help="the sky at several strengths")
    parser.add_argument("--scene", action="store_true", help="the light on a few surfaces")
    arguments = parser.parse_args()

    if arguments.sweep:
        for strength in (26.0, 12.0, 6.0, 3.0, 1.5):
            report_sky(strength)
        return
    report_sky(arguments.strength)
    if arguments.scene:
        report_environment(arguments.strength)


if __name__ == "__main__":
    main()
