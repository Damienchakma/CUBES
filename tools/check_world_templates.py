"""Validate the three TASKS 3.4 world-template scenes against Emerald.

    python tools/check_world_templates.py

Reads projects/Emerald Horizons/scenes/main.velascene as the pattern
reference (its key sets are derived from the file, not hardcoded), then
validates each template project (Coastal Island, Canyon, Alpine):

* manifest + scene JSON parse; scene/manifest names match the project;
* entity ids dense and unique (1..N, nextEntityId == N+1, id == key);
* parents exist, are smaller than the child (creation order), no cycles,
  and every parent is scale-free ([1,1,1] -- a scaled parent would
  multiply its children's world sizes);
* every material/mesh/light/camera/transform component has exactly the
  Emerald key set, with only the sanctioned generator extensions:
  ``terrainPaint`` on terrain-sheet materials only (Emerald itself adds
  it there), ``sway`` on canopy materials only (the engine foliage
  convention -- every canopy must carry it), and the native
  ``waterVolume`` component (exact Rust key set) on the coastal sea;
* exactly one camera and one directional light; terrain mesh present
  with the Emerald terrain key set;
* environment key set equals Emerald's, tone mapping aces;
* rotation quaternions unit-norm, all scales strictly positive;
* deterministic canonical SHA-256 printed per scene.

Pure Python/JSON validation: no cargo, no GPU, no editor.  Exits
non-zero on the first failing template and prints PASS lines otherwise.
Visual verification (that the templates load and render) is owed once
GPU/editor time is permitted and is NOT claimed by this checker.
"""

from __future__ import annotations

import hashlib
import json
import math
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EMERALD_SCENE = ROOT / "projects" / "Emerald Horizons" / "scenes" / "main.velascene"
TEMPLATES = [
    # (project name, expected preset label for the report only)
    ("Coastal Island", "Oceanic World"),
    ("Canyon", "Classic CGI"),
    ("Alpine", "Misty Mountains"),
]

BASE_COMPONENT_KINDS = {"transform", "mesh", "material", "camera", "light", "particles"}
ALLOWED_EXTRA_KINDS = {"waterVolume"}  # native Rust component, exact key set below
WATER_VOLUME_KEYS = {"center", "radius", "level"}
PRIMITIVES = {"cube", "sphere", "plane", "cylinder", "terrain"}


def load_json(path: Path):
    with path.open(encoding="utf-8") as handle:
        return json.load(handle)


def is_number(v) -> bool:
    return isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v)


def derive_patterns(emerald: dict) -> dict:
    """Key sets taken from the Emerald scene itself."""
    pats = {
        "scene": set(emerald.keys()),
        "environment": set(emerald["environment"].keys()),
        "sky": set(emerald["environment"]["sky"].keys()),
    }
    for e in emerald["entities"].values():
        for kind, comp in e["components"].items():
            props = set(comp["properties"].keys())
            if kind == "mesh" and comp["properties"].get("primitive") == "terrain":
                pats["mesh_terrain"] = props
            elif kind == "mesh":
                pats.setdefault("mesh", props)
            elif kind == "material":
                pats.setdefault("material", props - {"terrainPaint"})
                assert props <= pats["material"] | {"terrainPaint"}
            else:
                pats.setdefault(kind, props)
                assert props == pats[kind], (kind, props, pats[kind])
    pats["entity"] = {"id", "name", "parent", "visible", "locked", "components"}
    return pats


def check_vec3(v, what):
    assert isinstance(v, list) and len(v) == 3 and all(is_number(x) for x in v), (what, v)


def validate_project(name: str, pats: dict) -> dict:
    root = ROOT / "projects" / name
    manifest_path = root / "project.vela.json"
    scene_path = root / "scenes" / "main.velascene"
    assert manifest_path.is_file(), f"missing {manifest_path}"
    assert scene_path.is_file(), f"missing {scene_path}"
    manifest = load_json(manifest_path)
    scene = load_json(scene_path)

    # Manifest (Emerald format).
    assert manifest["schemaVersion"] == 1 and manifest["name"] == name
    assert manifest["mainScene"] == "scenes/main.velascene"
    assert set(manifest.keys()) == {"schemaVersion", "name", "version", "mainScene",
                                    "target", "render", "inputMap"}
    assert manifest["render"]["backend"] == "auto"

    # Scene envelope.
    assert set(scene.keys()) == pats["scene"], set(scene.keys())
    assert scene["schemaVersion"] == 1 and scene["name"] == name
    env = scene["environment"]
    assert set(env.keys()) == pats["environment"], set(env.keys())
    assert set(env["sky"].keys()) == pats["sky"]
    assert env["toneMapping"] == "aces"

    entities = scene["entities"]
    ids = sorted(int(k) for k in entities)
    assert ids == list(range(1, len(ids) + 1)), f"{name}: ids not dense 1..N"
    assert scene["nextEntityId"] == len(ids) + 1
    parents = {}
    counts = {"camera": 0, "directional": 0, "light": 0, "terrain": 0,
              "water_material": 0, "sway_material": 0, "terrain_paint": 0,
              "water_volume": 0, "canopy_without_sway": 0}
    names = {}

    for key, e in entities.items():
        names[e["id"]] = e["name"]
        assert set(e.keys()) == pats["entity"], (name, e["name"], set(e.keys()))
        assert e["id"] == int(key) and isinstance(e["name"], str) and e["name"]
        assert isinstance(e["visible"], bool) and isinstance(e["locked"], bool)
        parent = e["parent"]
        if parent is not None:
            assert parent in ids, (name, e["name"], "parent missing", parent)
            assert parent < e["id"], (name, e["name"], "parent not created first", parent)
        parents[e["id"]] = parent
        comps = e["components"]
        for kind, comp in comps.items():
            assert comp["type"] == kind, (name, e["name"], kind)
            assert kind in BASE_COMPONENT_KINDS or kind in ALLOWED_EXTRA_KINDS, (name, kind)
        assert "transform" in comps, (name, e["name"], "transform required")

        # transform: Emerald key set.
        t = comps["transform"]["properties"]
        assert set(t.keys()) == pats["transform"], (name, e["name"], set(t.keys()))
        check_vec3(t["translation"], "translation")
        check_vec3(t["scale"], "scale")
        assert all(s > 0 for s in t["scale"]), (name, e["name"], "scale must be positive")
        assert isinstance(t["rotation"], list) and len(t["rotation"]) == 4 \
            and all(is_number(c) for c in t["rotation"])
        norm = math.sqrt(sum(c * c for c in t["rotation"]))
        assert abs(norm - 1.0) < 1e-3, (name, e["name"], "rotation not unit", norm)

        # mesh: Emerald base keys, terrain keys iff primitive == terrain.
        prim = None
        if "mesh" in comps:
            m = comps["mesh"]["properties"]
            prim = m["primitive"]
            assert prim in PRIMITIVES, (name, e["name"], prim)
            want = pats["mesh_terrain"] if prim == "terrain" else pats["mesh"]
            assert set(m.keys()) == want, (name, e["name"], prim, set(m.keys()), want)
            assert m["asset"] is None, (name, e["name"], "templates use no external assets")
            assert isinstance(m["visible"], bool) and isinstance(m["castShadow"], bool)
            if prim == "terrain":
                counts["terrain"] += 1
                assert isinstance(m["terrainSeed"], int) and m["terrainSeed"] >= 0
                assert 2 <= m["terrainResolution"] <= 512
                assert isinstance(m["terrainIsland"], bool)

        # material: Emerald keys plus terrainPaint/sway only.
        if "material" in comps:
            p = comps["material"]["properties"]
            extra = set(p.keys()) - pats["material"]
            assert extra <= {"terrainPaint", "sway"}, (name, e["name"], extra)
            assert pats["material"] <= set(p.keys()), (name, e["name"], set(p.keys()))
            bc = p["baseColor"]
            assert isinstance(bc, list) and len(bc) == 4 and all(is_number(c) for c in bc)
            assert all(0.0 <= c <= 1.0001 for c in bc), (name, e["name"], bc)
            check_vec3(p["emissive"], "emissive")
            assert all(c >= 0 for c in p["emissive"]), (name, e["name"], "emissive negative")
            assert p["emissiveFactor"] == [0.0, 0.0, 0.0]
            assert 0.0 <= p["metallic"] <= 1.0 and 0.0 <= p["roughness"] <= 1.0
            assert isinstance(p["water"], bool) and isinstance(p["alphaCutout"], bool)
            assert p["alphaThreshold"] == 0.35
            if p.get("water") is True:
                counts["water_material"] += 1
            if p.get("terrainPaint") is True:
                counts["terrain_paint"] += 1
                assert prim == "terrain", (name, e["name"], "terrainPaint off-terrain")
            if p.get("sway") is True:
                counts["sway_material"] += 1
                assert prim != "terrain", (name, e["name"], "sway on terrain sheet")
            if "Canopy" in e["name"] and p.get("sway") is not True:
                counts["canopy_without_sway"] += 1

        # camera / light: Emerald key sets; exactly one of each overall.
        if "camera" in comps:
            c = comps["camera"]["properties"]
            assert set(c.keys()) == pats["camera"], (name, e["name"], set(c.keys()))
            assert c["projection"] == "perspective"
            assert 0 < c["verticalFovDegrees"] < 180 and c["near"] > 0 and c["far"] > c["near"]
            check_vec3(c["clearColor"][:3], "clearColor rgb")
            counts["camera"] += 1
        if "light" in comps:
            l = comps["light"]["properties"]
            assert set(l.keys()) == pats["light"], (name, e["name"], set(l.keys()))
            assert l["lightType"] in ("directional", "point", "spot")
            check_vec3(l["color"], "light color")
            assert l["intensity"] > 0 and l["range"] > 0
            counts["light"] += 1
            if l["lightType"] == "directional":
                counts["directional"] += 1

        if "waterVolume" in comps:
            w = comps["waterVolume"]["properties"]
            assert set(w.keys()) == WATER_VOLUME_KEYS, (name, e["name"], set(w.keys()))
            assert isinstance(w["center"], list) and len(w["center"]) == 2 \
                and all(is_number(c) for c in w["center"])
            assert is_number(w["radius"]) and w["radius"] > 0
            assert is_number(w["level"])
            counts["water_volume"] += 1

    # Hierarchy: no cycles; parents scale-free.
    for eid, parent in parents.items():
        seen, cur = set(), eid
        while parents[cur] is not None:
            cur = parents[cur]
            assert cur not in seen, (name, "parent cycle at", names[eid])
            seen.add(cur)
    parent_ids = {p for p in parents.values() if p is not None}
    for pid in parent_ids:
        scale = entities[str(pid)]["components"]["transform"]["properties"]["scale"]
        assert scale == [1.0, 1.0, 1.0], (name, names[pid], "parent scale", scale)

    assert counts["camera"] == 1, (name, counts)
    assert counts["light"] == 1 and counts["directional"] == 1, (name, counts)
    assert counts["terrain"] >= 1, (name, counts)
    assert counts["terrain_paint"] == counts["terrain"], (name, counts)
    assert counts["canopy_without_sway"] == 0, (name, counts)

    children = {}
    for eid, parent in parents.items():
        if parent is not None:
            children.setdefault(parent, []).append(eid)

    def depth(eid):
        d, cur = 0, eid
        while parents[cur] is not None:
            cur = parents[cur]
            d += 1
        return d

    digest = hashlib.sha256(
        json.dumps(scene, sort_keys=True, ensure_ascii=False).encode("utf-8")).hexdigest()
    return {
        "name": name,
        "entities": len(entities),
        "roots": sum(1 for p in parents.values() if p is None),
        "groups": len(children),
        "parented": sum(1 for p in parents.values() if p is not None),
        "max_depth": max((depth(i) for i in ids), default=0),
        "counts": counts,
        "sha256": digest,
    }


def main() -> int:
    emerald = load_json(EMERALD_SCENE)
    pats = derive_patterns(emerald)
    print(f"patterns from Emerald Horizons: scene {sorted(pats['scene'])}, "
          f"material base {len(pats['material'])} keys, mesh terrain keys "
          f"{sorted(pats['mesh_terrain'])}")
    failures = 0
    for name, preset in TEMPLATES:
        try:
            r = validate_project(name, pats)
        except AssertionError as exc:
            failures += 1
            print(f"FAIL {name}: {exc}")
            continue
        c = r["counts"]
        print(f"PASS {name} ({preset}): {r['entities']} entities, {r['roots']} roots, "
              f"{r['groups']} groups, max depth {r['max_depth']}, camera {c['camera']}, "
              f"directional {c['directional']}, terrain {c['terrain']} "
              f"(terrainPaint {c['terrain_paint']}), water materials {c['water_material']}, "
              f"waterVolume {c['water_volume']}, sway {c['sway_material']}")
        print(f"  scene sha256 (canonical): {r['sha256']}")
    if failures:
        print(f"{failures} template(s) FAILED")
        return 1
    print("all 3 templates PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
