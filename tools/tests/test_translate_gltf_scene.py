"""Unit tests for the glTF scene translator (no Blender or GPU needed).

Run from the repository root:

    python -m unittest discover -s tools/tests -p "test_*.py"
"""

from __future__ import annotations

import json
import math
import sys
import tempfile
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parents[1]
if str(TOOLS) not in sys.path:
    sys.path.insert(0, str(TOOLS))

import translate_gltf_scene as translator  # noqa: E402


def _normalize(values):
    length = math.sqrt(sum(value * value for value in values)) or 1.0
    return [value / length for value in values]


def _sample_gltf(camera_rotation):
    return {
        "asset": {"version": "2.0"},
        "scene": 0,
        "scenes": [{"nodes": [0, 1]}],
        "nodes": [
            {
                "name": "Camera1",
                "camera": 0,
                "translation": [1.0, 2.0, 3.0],
                "rotation": camera_rotation,
            },
            {
                "name": "Hero",
                "mesh": 0,
                "translation": [5.0, 0.0, 0.0],
            },
        ],
        "meshes": [{"primitives": [{"attributes": {}, "material": 0}]}],
        "materials": [
            {
                "name": "test_material",
                "pbrMetallicRoughness": {
                    "baseColorFactor": [0.5, 0.5, 0.5, 1.0],
                    "roughnessFactor": 0.8,
                    "metallicFactor": 1.0,
                },
            }
        ],
        "cameras": [
            {
                "type": "perspective",
                "perspective": {"yfov": 0.77, "znear": 0.1, "zfar": 100.0},
            }
        ],
    }


def _entities_by_type(scene, component_type):
    found = []
    for entity in scene["entities"].values():
        component = entity.get("components", {}).get(component_type)
        if component is not None:
            found.append(entity)
    return found


class TranslateGltfSceneCameraTests(unittest.TestCase):
    def _translate(self, document, baked_dir=None):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            gltf = root / "sample.gltf"
            gltf.write_text(json.dumps(document), encoding="utf-8")
            return translator.translate(
                gltf,
                root / "project",
                "Test Scene",
                "assets/",
                baked_dir=baked_dir,
            )

    def test_camera_uses_exported_world_transform_and_vertical_fov(self):
        # A rotation with both yaw and roll: reconstructing it from a
        # look-at direction would silently drop the roll.
        rotation = _normalize([0.2, -0.1, 0.35, 0.9])
        scene = self._translate(_sample_gltf(rotation))
        cameras = _entities_by_type(scene, "camera")
        self.assertEqual(len(cameras), 1)
        camera = cameras[0]
        transform = camera["components"]["transform"]["properties"]
        self.assertEqual(transform["translation"], [1.0, 2.0, 3.0])
        for actual, expected in zip(transform["rotation"], rotation):
            self.assertAlmostEqual(actual, expected, places=6)
        self.assertAlmostEqual(
            camera["components"]["camera"]["properties"]["verticalFovDegrees"],
            math.degrees(0.77),
            places=6,
        )

    def test_camera_override_recomputes_a_look_at_rotation(self):
        rotation = _normalize([0.2, -0.1, 0.35, 0.9])
        document = _sample_gltf(rotation)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            gltf = root / "sample.gltf"
            gltf.write_text(json.dumps(document), encoding="utf-8")
            scene = translator.translate(
                gltf,
                root / "project",
                "Test Scene",
                "assets/",
                camera_override=((0.0, 0.0, 10.0), (0.0, 0.0, 0.0)),
            )
        transform = _entities_by_type(scene, "camera")[0]["components"]["transform"]["properties"]
        self.assertEqual(transform["translation"], [0.0, 0.0, 10.0])
        for actual, expected in zip(transform["rotation"], [0.0, 0.0, 0.0, 1.0]):
            self.assertAlmostEqual(actual, expected, places=6)

    def test_baked_maps_replace_the_material_links(self):
        with tempfile.TemporaryDirectory() as temporary:
            baked = Path(temporary) / "baked"
            baked.mkdir()
            for role in ("base", "rough", "normal"):
                (baked / f"test_material-{role}.png").write_bytes(b"")
            scene = self._translate(_sample_gltf([0.0, 0.0, 0.0, 1.0]), baked_dir=str(baked))
        materials = _entities_by_type(scene, "material")
        self.assertEqual(len(materials), 1)
        properties = materials[0]["components"]["material"]["properties"]
        expected_prefix = (baked / "test_material-").as_posix()
        self.assertTrue(properties["baseColorTexture"].startswith(expected_prefix))
        self.assertTrue(properties["baseColorTexture"].endswith("-base.png"))
        self.assertTrue(properties["metallicRoughnessTexture"].endswith("-rough.png"))
        self.assertTrue(properties["normalTexture"].endswith("-normal.png"))
        self.assertEqual(properties["metallic"], 0.0)
        self.assertEqual(properties["baseColor"], [1.0, 1.0, 1.0, 1.0])


if __name__ == "__main__":
    unittest.main()
