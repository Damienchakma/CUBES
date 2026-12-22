"""Fetch curated CC0 assets from Poly Haven into a CUBES project.

Poly Haven (https://polyhaven.com) releases everything under CC0. This
script downloads only the assets listed in MANIFEST, at the requested
resolutions, and writes `assets/imported/polyhaven/MANIFEST.json` with the
source URL of every asset so the credits file can be kept truthful.

    python tools/fetch_polyhaven.py [project]

The project defaults to Emerald Horizons. Re-running skips files that
already exist.
"""

from __future__ import annotations

import json
import sys
import urllib.parse
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PROJECT = ROOT / "projects" / (sys.argv[1] if len(sys.argv) > 1 else "Emerald Horizons")
TARGET = PROJECT / "assets" / "imported" / "polyhaven"
API = "https://api.polyhaven.com"
# dl.polyhaven.org rejects urllib's default agent with a 403.
USER_AGENT = "CUBES-asset-fetch/1.0 (Poly Haven CC0 import)"


def request(url: str) -> urllib.request.Request:
    return urllib.request.Request(url, headers={"User-Agent": USER_AGENT})

# (kind, asset id, resolution)
# Models: the glTF is downloaded with every buffer/image it references.
# Textures: the full PBR set (diffuse, normal, roughness, arm, ao).
# Hdris: the .hdr at the given resolution.
MANIFEST = [
    ("models", "fir_tree_01", "2k"),
    ("models", "fir_sapling", "1k"),
    ("models", "fir_sapling_medium", "1k"),
    ("models", "fern_02", "2k"),
    ("models", "grass_medium_01", "1k"),
    ("models", "boulder_01", "1k"),
    ("models", "dead_tree_trunk", "1k"),
    ("models", "dry_branches_medium_01", "1k"),
    ("models", "jacaranda_tree", "1k"),
    ("models", "island_tree_02", "1k"),
    ("textures", "forest_floor", "2k"),
    ("textures", "forest_leaves_02", "2k"),
    ("textures", "brown_mud_leaves_01", "2k"),
    ("textures", "dirt_floor", "2k"),
    ("textures", "forest_ground_04", "2k"),
    ("hdris", "forest_slope", "2k"),
    ("hdris", "epping_forest_01", "2k"),
]

# Texture maps worth importing; Poly Haven names them per asset.
TEXTURE_MAPS = ["Diffuse", "nor_gl", "Rough", "arm", "AO"]


def get_json(path: str):
    with urllib.request.urlopen(request(API + path)) as response:
        return json.load(response)


def download(url: str, destination: Path) -> None:
    if destination.exists() and destination.stat().st_size > 0:
        print(f"  skip {destination.relative_to(TARGET)}")
        return
    destination.parent.mkdir(parents=True, exist_ok=True)
    print(f"  get  {destination.relative_to(TARGET)}")
    with urllib.request.urlopen(request(url)) as response:
        destination.write_bytes(response.read())


def fetch_model(asset: str, resolution: str, record: dict) -> None:
    folder = TARGET / "models" / asset
    if any(folder.glob("*_lod.gltf")):
        # The raw mesh was decimated (tools/decimate_gltf.py); do not fetch
        # the multi-hundred-megabyte original again.
        print(f"  skip {asset} (decimated LOD present)")
        return
    files = get_json(f"/files/{asset}?t=models")
    gltf = files["gltf"][resolution]["gltf"]["url"]
    download(gltf, folder / f"{asset}_{resolution}.gltf")
    document = json.loads((folder / f"{asset}_{resolution}.gltf").read_text(encoding="utf-8"))
    # Buffers are served next to the glTF; images are not - the CDN keeps
    # them under /Models/{ext}/{res}/{asset}/, so each referenced map is
    # resolved through the files API by its name instead.
    for entry in document.get("buffers", []):
        uri = entry.get("uri")
        if uri and not uri.startswith("data:"):
            download(urllib.parse.urljoin(gltf, uri), folder / uri)
    images = []
    for entry in document.get("images", []):
        uri = entry.get("uri")
        if not uri or uri.startswith("data:"):
            continue
        name = uri.rsplit("/", 1)[-1]
        stem, _, extension = name.rpartition(".")
        map_name = stem.removeprefix(asset + "_").removesuffix("_" + resolution)
        variants = files.get(map_name, {})
        if not variants:
            # The glTF says `diff`, the files API says `Diffuse`.
            matched = next(
                (key for key in files if key.lower().startswith(map_name.lower())), None
            )
            variants = files.get(matched, {}) if matched else {}
        variant = variants.get(resolution, {}).get(extension)
        if not variant:
            print(f"  warn no CDN file for {name}")
            continue
        download(variant["url"], folder / uri)
        images.append(uri)
    record[asset] = {
        "kind": "model",
        "resolution": resolution,
        "gltf": gltf,
        "files": [f"{asset}_{resolution}.gltf", *images],
    }


def fetch_texture(asset: str, resolution: str, record: dict) -> None:
    files = get_json(f"/files/{asset}?t=textures")
    folder = TARGET / "textures" / asset
    saved = []
    for name in TEXTURE_MAPS:
        entry = files.get(name, {}).get(resolution, {})
        if not entry:
            continue
        # JPG where offered: the engine decodes it and a 2k PNG map is
        # twenty times the disk for no visible difference on the ground.
        extension = "jpg" if "jpg" in entry else next(iter(entry))
        url = entry[extension]["url"]
        file_name = f"{asset}_{name}.{extension}"
        download(url, folder / file_name)
        saved.append({"map": name, "file": file_name, "url": url})
    record[asset] = {"kind": "texture", "resolution": resolution, "maps": saved}


def fetch_hdri(asset: str, resolution: str, record: dict) -> None:
    files = get_json(f"/files/{asset}?t=hdris")
    # The API groups HDRI files under "hdri", then resolution, then format.
    entry = files.get("hdri", {}).get(resolution, {})
    if "hdr" not in entry:
        return
    url = entry["hdr"]["url"]
    folder = TARGET / "hdris"
    download(url, folder / f"{asset}_{resolution}.hdr")
    record[asset] = {
        "kind": "hdri",
        "resolution": resolution,
        "hdr": url,
        "file": f"{asset}_{resolution}.hdr",
    }


def main() -> None:
    record = {}
    # Extra assets from the command line: `kind:asset:resolution`, appended
    # to the curated manifest (the project is the first argument).
    extras = []
    for argument in sys.argv[2:]:
        kind, _, rest = argument.partition(":")
        asset, _, resolution = rest.partition(":")
        if kind not in ("models", "textures", "hdris") or not asset or not resolution:
            raise SystemExit(f"expected kind:asset:resolution, got '{argument}'")
        extras.append((kind, asset, resolution))
    for kind, asset, resolution in MANIFEST + extras:
        print(f"{kind}: {asset} ({resolution})")
        if kind == "models":
            fetch_model(asset, resolution, record)
        elif kind == "textures":
            fetch_texture(asset, resolution, record)
        else:
            fetch_hdri(asset, resolution, record)
    TARGET.mkdir(parents=True, exist_ok=True)
    manifest_path = TARGET / "MANIFEST.json"
    existing = {}
    if manifest_path.exists():
        existing = json.loads(manifest_path.read_text(encoding="utf-8"))
    existing.update(record)
    manifest_path.write_text(json.dumps(existing, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {manifest_path}")


if __name__ == "__main__":
    main()
