"""Builds the small test project of the image based lighting.

The project is a copy of the environment of the Emerald Horizons showcase with the clouds turned off,
so the numbers of the GPU can be compared with the numbers of the replica in
`tools/sky_probe.py` without the noise of the clouds in the way.

The script writes the files with `json.dump` and a newline of `\n`, so the files
stay readable and the format of the engine is not broken.

    python tools/make_ibl_test_project.py
"""

from __future__ import annotations

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SHOWCASE_SCENE = ROOT / "projects" / "Emerald Horizons" / "scenes" / "main.velascene"
TARGET = ROOT / "projects" / "IBL Test"

# The quaternion of the light of the showcase, so the sun is in the same place.
LIGHT_ROTATION = [-0.42542792516361105, -0.7309685073542773, -0.0, 0.533569228636027]


def showcase_environment() -> dict:
    """The environment block of the showcase scene, read from the tail of the file."""
    with SHOWCASE_SCENE.open("r", encoding="utf-8") as handle:
        handle.seek(0, 2)
        size = handle.tell()
        handle.seek(max(0, size - 8192))
        tail = handle.read()
    marker = tail.index('"environment"')
    # The block is the last key of the file. Its braces are counted, so the closing
    # brace of the file itself is not taken for the closing brace of the block.
    start = tail.index("{", marker)
    depth = 0
    end = start
    for position in range(start, len(tail)):
        character = tail[position]
        if character == "{":
            depth += 1
        elif character == "}":
            depth -= 1
            if depth == 0:
                end = position + 1
                break
    return json.loads(tail[start:end])


def entity(identifier: int, name: str, components: dict) -> dict:
    """One entity of the scene."""
    return {
        "id": identifier,
        "name": name,
        "parent": None,
        "visible": True,
        "locked": False,
        "components": components,
    }


def transform(translation, scale=None, rotation=None) -> dict:
    """The transform component of an entity."""
    return {
        "type": "transform",
        "properties": {
            "translation": list(translation),
            "rotation": list(rotation if rotation is not None else [0.0, 0.0, 0.0, 1.0]),
            "scale": list(scale if scale is not None else [1.0, 1.0, 1.0]),
        },
    }


def material(base_color, metallic=0.0, roughness=0.6) -> dict:
    """The material component of an entity."""
    return {
        "type": "material",
        "properties": {
            "baseColor": list(base_color),
            "metallic": metallic,
            "roughness": roughness,
            "emissive": [0.0, 0.0, 0.0],
            # The factor of the emissive map. The map is missing here, so a
            # factor above zero would make every surface of the scene give off
            # white light and hide the light of the sky in the glare.
            "emissiveFactor": [0.0, 0.0, 0.0],
            "water": False,
            "alphaCutout": False,
        },
    }


def mesh(primitive: str, visible=True) -> dict:
    """The mesh component of an entity."""
    return {
        "type": "mesh",
        "properties": {
            "asset": None,
            "primitive": primitive,
            "visible": visible,
            "castShadow": True,
        },
    }


def main() -> int:
    environment = showcase_environment()
    # The clouds are the one part of the sky that cannot be compared texel by texel:
    # the noise of the clouds is computed in f32 on the GPU and in f64 in the
    # replica, so the pattern differs. With the coverage at zero the rest of the
    # sky can be compared exactly.
    environment["sky"]["cloudCoverage"] = 0.0

    entities = {
        "1": entity(
            1,
            "Main Camera",
            {
                "transform": transform([0.0, 2.2, 7.0]),
                "camera": {
                    "type": "camera",
                    "properties": {
                        "projection": "perspective",
                        "verticalFovDegrees": 55.0,
                        "near": 0.05,
                        "far": 500.0,
                        "clearColor": [0.035, 0.047, 0.065, 1.0],
                        "controller": "fixed",
                    },
                },
            },
        ),
        "2": entity(
            2,
            "Directional Light",
            {
                "transform": transform([0.0, 0.0, 0.0], rotation=LIGHT_ROTATION),
                "light": {
                    "type": "light",
                    "properties": {
                        "lightType": "directional",
                        "color": [1.0, 0.84, 0.62],
                        # The intensity of the sun does not change the sky: the sky only
                        # uses the direction of the sun and the colour of the light. It
                        # is lower here so that the environment light is visible next to
                        # the direct light instead of being washed out by it.
                        "intensity": 1.5,
                        "range": 20.0,
                        "castShadow": True,
                    },
                },
            },
        ),
        "3": entity(
            3,
            "Ground",
            {
                "transform": transform([0.0, 0.0, 0.0], scale=[20.0, 1.0, 20.0]),
                "mesh": mesh("plane"),
                "material": material([0.42, 0.40, 0.36, 1.0], metallic=0.0, roughness=0.85),
            },
        ),
        "4": entity(
            4,
            "Diffuse Sphere",
            {
                "transform": transform([-1.6, 1.0, 0.0]),
                "mesh": mesh("sphere"),
                "material": material([0.82, 0.80, 0.76, 1.0], metallic=0.0, roughness=0.55),
            },
        ),
        "5": entity(
            5,
            "Metal Cube",
            {
                "transform": transform([0.0, 1.0, 0.0]),
                "mesh": mesh("cube"),
                "material": material([0.92, 0.92, 0.92, 1.0], metallic=1.0, roughness=0.18),
            },
        ),
        "6": entity(
            6,
            "Rough Sphere",
            {
                "transform": transform([1.6, 1.0, 0.0]),
                "mesh": mesh("sphere"),
                "material": material([0.72, 0.68, 0.62, 1.0], metallic=0.0, roughness=0.95),
            },
        ),
    }

    scene = {
        "schemaVersion": 1,
        "name": "IBL Test",
        "entities": entities,
        "nextEntityId": 7,
        "environment": environment,
    }

    manifest = {
        "schemaVersion": 1,
        "name": "IBL Test",
        "version": "0.1.0",
        "mainScene": "scenes/main.velascene",
        "target": "windows-x86_64",
        "render": {
            "backend": "auto",
            "preset": "custom",
            "width": 1280,
            "height": 720,
            "windowWidth": 1280,
            "windowHeight": 720,
            "internalRenderScale": 1.0,
            "uiScale": 1.0,
            "targetFps": 60,
            "vsync": False,
            "msaaSamples": 1,
            "shadowsEnabled": True,
            "shadowResolution": 1024,
            "dynamicResolutionScale": 1.0,
            "exposure": 1.25,
            "bloom": False,
            "bloom_threshold": 0.8,
            "bloom_intensity": 0.6,
        },
        "inputMap": {"version": 1, "actions": []},
    }

    (TARGET / "scenes").mkdir(parents=True, exist_ok=True)
    with (TARGET / "scenes" / "main.velascene").open("w", encoding="utf-8", newline="\n") as handle:
        json.dump(scene, handle, indent=2, ensure_ascii=False)
        handle.write("\n")
    with (TARGET / "project.vela.json").open("w", encoding="utf-8", newline="\n") as handle:
        json.dump(manifest, handle, indent=2, ensure_ascii=False)
        handle.write("\n")
    print(f"the test project was written to {TARGET}")
    print(f"  clouds: {environment['sky']['cloudCoverage']}")
    print(f"  strength: {environment['sky']['atmosphereStrength']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
