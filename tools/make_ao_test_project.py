"""Builds the small test project of the ambient occlusion.

The scene is made so that the finding of the occlusion can be checked by
reading numbers and not by looking at a picture:

* the sky has to be exactly unoccluded,
* the open floor in the middle of the picture has to be nearly unoccluded,
* the floor beside the two boxes has to be darker than the floor between them.

The script writes the files with `json.dump` and a newline of `\n`, so the files
stay readable and the format of the engine is not broken.

    python tools/make_ao_test_project.py
"""

from __future__ import annotations

import json
import math
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGET = ROOT / "projects" / "AO Test"

# The camera looks at the floor between the two boxes.
CAMERA_POSITION = [0.0, 4.0, 11.0]
CAMERA_PITCH_DEGREES = 22.0

# The two boxes. Their faces are at x = -2.5 and x = 2.5.
BOX_HALF_SIZE = 1.5
BOX_POSITIONS = [[-4.0, 1.5, 0.0], [4.0, 1.5, 0.0]]

# How far the search of the occlusion reaches, in metres.
AO_RADIUS = 2.0


def camera_rotation(pitch_degrees: float) -> list[float]:
    """The quaternion of a camera that looks down by the given angle.

    The camera looks along the negative Z axis of its own frame, so a turn
    around the X axis points it at the floor.
    """
    half = math.radians(pitch_degrees) * 0.5
    # A turn of -pitch around X sends (0, 0, -1) to (0, -sin(pitch), -cos(pitch)).
    return [math.sin(-half), 0.0, 0.0, math.cos(-half)]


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
            # white light and hide the occlusion in the glare.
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
    entities = {
        "1": entity(
            1,
            "Main Camera",
            {
                "transform": transform(
                    CAMERA_POSITION, rotation=camera_rotation(CAMERA_PITCH_DEGREES)
                ),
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
                # The sun is high and behind the camera, so the boxes do not
                # shadow the floor that is checked. The occlusion and the
                # shadow are two different things and are checked apart.
                "transform": transform([0.0, 0.0, 0.0], rotation=[-0.2, 0.0, 0.0, 0.9797959]),
                "light": {
                    "type": "light",
                    "properties": {
                        "lightType": "directional",
                        "color": [1.0, 0.95, 0.88],
                        "intensity": 2.0,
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
            "Left Box",
            {
                "transform": transform(
                    BOX_POSITIONS[0], scale=[BOX_HALF_SIZE * 2.0] * 3
                ),
                "mesh": mesh("cube"),
                "material": material([0.80, 0.78, 0.74, 1.0], metallic=0.0, roughness=0.70),
            },
        ),
        "5": entity(
            5,
            "Right Box",
            {
                "transform": transform(
                    BOX_POSITIONS[1], scale=[BOX_HALF_SIZE * 2.0] * 3
                ),
                "mesh": mesh("cube"),
                "material": material([0.80, 0.78, 0.74, 1.0], metallic=0.0, roughness=0.70),
            },
        ),
    }

    scene = {
        "schemaVersion": 1,
        "name": "AO Test",
        "entities": entities,
        "nextEntityId": 6,
        "environment": {
            "mode": "gradient",
            "sky": {
                "mode": "gradient",
                "solidColor": [0.35, 0.47, 0.68],
                "topColor": [0.30, 0.45, 0.72],
                "horizonColor": [0.62, 0.70, 0.80],
                "bottomColor": [0.24, 0.26, 0.30],
                "cloudCoverage": 0.0,
                "atmosphereStrength": 12.0,
                "mieAsymmetry": 0.76,
                "cloudBrightness": 1.0,
                "sunDiscIntensity": 1.0,
                "iblIntensity": 1.0,
            },
            "ambientColor": [0.72, 0.72, 0.76],
            "ambientIntensity": 0.9,
            "exposure": 1.0,
            "toneMapping": "aces",
            "fogColor": [0.62, 0.70, 0.80],
            "fogDensity": 0.0,
            "fogSkyBlend": 1.0,
            "fogHeightFalloff": 0.02,
            "fogBaseHeight": 0.0,
        },
    }

    manifest = {
        "schemaVersion": 1,
        "name": "AO Test",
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
            "exposure": 1.0,
            "bloom": False,
            "bloomThreshold": 0.8,
            "bloomIntensity": 0.6,
            "ambientOcclusion": True,
            "ambientOcclusionRadius": AO_RADIUS,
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
    print(f"  camera: {CAMERA_POSITION}, pitch {CAMERA_PITCH_DEGREES} degrees")
    print(f"  boxes at x = {BOX_POSITIONS[0][0]} and {BOX_POSITIONS[1][0]}")
    print(f"  radius of the search: {AO_RADIUS} m")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
