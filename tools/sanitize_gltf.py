"""Drop glTF extensions the CUBES importer does not implement.

    python tools/sanitize_gltf.py <file.gltf> [more.gltf ...]

`KHR_texture_transform` is the common offender: Blender exports it as a
required extension even when every texture uses the default mapping, and
the importer rejects the whole file. Removing it (and its per-texture
blocks) keeps the default 0..1 mapping, which is what the assets use.
"""

import json
import sys

UNSUPPORTED = {"KHR_texture_transform"}


def sanitize(path: str) -> bool:
    with open(path, encoding="utf-8") as handle:
        document = json.load(handle)
    changed = False
    for key in ("extensionsRequired", "extensionsUsed"):
        entries = document.get(key)
        if entries:
            kept = [name for name in entries if name not in UNSUPPORTED]
            if kept != entries:
                document[key] = kept
                changed = True
    for material in document.get("materials", []):
        for slot in material.values():
            if isinstance(slot, dict):
                extension = slot.get("extensions")
                if extension and "KHR_texture_transform" in extension:
                    del extension["KHR_texture_transform"]
                    changed = True
    for texture in document.get("textures", []):
        extension = texture.get("extensions")
        if extension and "KHR_texture_transform" in extension:
            del extension["KHR_texture_transform"]
            changed = True
    if changed:
        with open(path, "w", encoding="utf-8") as handle:
            json.dump(document, handle, indent=2)
            handle.write("\n")
        print(f"sanitized {path}")
    return changed


if __name__ == "__main__":
    for argument in sys.argv[1:]:
        sanitize(argument)
