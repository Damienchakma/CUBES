"""Convert the showcase's EXR sky to an equirectangular PNG for CUBES.

    blender --background --python tools/blender_sky_to_png.py -- <source.exr> <target.png> [width]

CUBES decodes PNG/JPEG/WebP/KTX2/HDR but not EXR, and the Poly Haven scene's
sky is an 8K EXR. Blender reads it and saves a bounded-resolution PNG with the
standard view transform, so the sky's colour and brightness survive into the
CUBES environment lighting. CPU only - nothing is rendered.
"""

import sys

import bpy


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :]
    source, target = argv[0], argv[1]
    width = int(argv[2]) if len(argv) > 2 else 4096
    image = bpy.data.images.load(source)
    height = max(1, round(width * image.size[1] / max(1, image.size[0])))
    image.scale(width, height)
    scene = bpy.context.scene
    # The raw colours, not a filmic look: the engine does its own tone map.
    scene.view_settings.view_transform = "Standard"
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGB"
    image.save_render(target, scene=scene)
    print(f"SKY-PNG wrote {target} {width}x{height}")


main()
