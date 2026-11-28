# Third-party notices

CUBES is original Rust code, but its builds use and may embed third-party software, fonts, and
data. This file records the direct dependency set and the material bundled into the application.
It is an engineering inventory, not legal advice.

## Audit scope and source of truth

- Audit date: 2026-11-27.
- Workspace: `C:\Users\damie\CUBES`.
- Resolved graph: 474 packages in `Cargo.lock` (461 registry packages and 13 local workspace
  packages).
- Direct external crates: 24 unique crates.
- The table below covers direct dependencies. Transitive packages remain governed by their own
  licenses and must be reviewed whenever the resolved graph changes.
- Exact versions come from `Cargo.lock`; declared expressions come from the crates.io package
  metadata and the packages in the local Cargo registry.
- Rust dependencies are fetched from crates.io during the build. They are not vendored in the
  CUBES repository.

## Direct Rust dependencies

| Crate | Resolved version | Declared license | CUBES use |
|---|---:|---|---|
| `anyhow` | 1.0.105 | `MIT OR Apache-2.0` | Application error context |
| `bytemuck` | 1.25.2 | `Zlib OR Apache-2.0 OR MIT` | Renderer buffer casting |
| `clap` | 4.6.9 | `MIT OR Apache-2.0` | CLI parsing |
| `egui` | 0.37.0 | `MIT OR Apache-2.0` | Editor user interface |
| `egui-wgpu` | 0.37.0 | `MIT OR Apache-2.0` | egui/wgpu integration |
| `egui-winit` | 0.37.0 | `MIT OR Apache-2.0` | egui/winit integration |
| `env_logger` | 0.11.12 | `MIT OR Apache-2.0` | Runtime logging |
| `glam` | 0.34.3 | `MIT OR Apache-2.0` | Scene and renderer math |
| `gilrs` | 0.11.2 | `Apache-2.0/MIT` | Gamepad input |
| `gltf` | 1.4.1 | `MIT OR Apache-2.0` | glTF import |
| `image` | 0.25.10 | `MIT OR Apache-2.0` | PNG, JPEG, and WebP decoding |
| `log` | 0.4.35 | `MIT OR Apache-2.0` | Logging facade |
| `mlua` | 0.12.3 | `MIT` | Lua 5.4 scripting |
| `pollster` | 1.0.3 | `MIT OR Apache-2.0` | Blocking on GPU initialization |
| `rmcp` | 3.11.0 | `Apache-2.0` with mixed historical MIT/CC-BY-4.0 terms | Model Context Protocol server and client |
| `serde` | 1.0.229 | `MIT OR Apache-2.0` | Serializable project, scene, and editor data |
| `serde_json` | 1.0.154 | `MIT OR Apache-2.0` | JSON serialization and CLI output |
| `sha2` | 0.10.9 | `MIT OR Apache-2.0` | Asset checksums |
| `sysinfo` | 0.40.4 | `MIT` | Portable hardware and storage probing |
| `thiserror` | 2.0.21 | `MIT` | Typed library errors |
| `tokio` | 1.54.1 | `MIT` | MCP async runtime and background sessions |
| `wgpu` | 30.0.2 | `MIT OR Apache-2.0` | Cross-backend graphics |
| `winit` | 0.30.13 | `Apache-2.0` | Window and event loop |
| `winresource` | 0.1.34 | `MIT` | Windows editor icon/resources |

Qualifications:

- A newer `sha2` 0.11.x package exists transitively; the direct requirement above resolves to
  0.10.9.
- `serde_json` is both a normal dependency and a `vela-input` development dependency.
- `winresource` is an editor build dependency.
- `gilrs` describes both Apache-2.0 and MIT terms upstream. Its published crate directory does
  not contain root license files, so a release notice bundle must use the authoritative upstream
  license texts.
- `rmcp` is in a licensing transition. Its package notice states that new code and
  specifications are Apache-2.0, relicensed contributions are Apache-2.0, older contributions
  without relicensing consent remain MIT, and non-specification documentation may be CC-BY-4.0.
  The upstream `LICENSE` is the authoritative combined notice.

## Bundled or embedded material

### Lua 5.4.9

Dependency path:

```text
mlua 0.12.3 -> mlua-sys 0.14.0 -> lua-src 551.1.1
```

The `mlua` `vendored` feature compiles bundled Lua source into the application. `lua-src` is MIT
licensed, copyright 2020 Aleksandr Orlenko. The bundled Lua source is MIT licensed by
Lua.org, PUC-Rio. The generated Lua headers in the resolved package carry the notice
`Copyright (C) 1994-2026 Lua.org, PUC-Rio`; the package's bundled `LICENSE` retains the upstream
Lua notice.

### egui default fonts

The `egui/default_fonts` feature is enabled. The currently compiled font set contains:

| Font | Notice |
|---|---|
| `Hack-Regular.ttf` | MIT for the Hack work, copyright 2018 Source Foundry Authors, plus the Bitstream Vera font terms and trademark notice |
| `Ubuntu-Light.ttf` | Ubuntu Font Licence 1.0 |
| `egui-icons.ttf` | Subset of `emoji-icon-font.ttf`, MIT licensed, copyright 2014 John Slegers |

The upstream font package also contains `NotoEmoji-Regular.ttf` under the SIL Open Font
License 1.1 and the complete `emoji-icon-font.ttf` under MIT. Those two files are not selected by
the current resolved `default_fonts` feature graph; the `monochrome_emoji_fonts` feature is not
enabled.

The authoritative notices are the upstream `fonts/Hack-Regular.txt`, `fonts/UFL.txt`,
`fonts/OFL.txt`, and `fonts/emoji-icon-font-mit-license.txt` files in
`epaint_default_fonts` 0.37.0. A release that distributes the font files must preserve the
applicable notices and font metadata.

### SDL controller mapping database

`gilrs` 0.11.2 bundles `SDL_GameControllerDB/gamecontrollerdb.txt` and embeds it in the
application. The database is covered by the SDL Zlib notice, copyright (C) 1997-2025 Sam
Lantinga. Altered source versions must be marked, the notice must not be removed or altered from
a source distribution, and acknowledgement in product documentation is appreciated but not
required.

## Godot reference

Godot Engine `4.7.2-stable`, commit
`ed1daf0bf001b61586d9930840f2f1394092c079`, is a technical reference. Verified reuse, modification,
adaptation and Rust translation of eligible Godot source is permitted, subject to the conditions
below. Every reused, modified or translated file is recorded in
[UPSTREAM_CODE_TRACKING.md](UPSTREAM_CODE_TRACKING.md) with its exact upstream path and licence
verification. No Godot image, font, audio, sample project or theme asset has been copied into CUBES.

The Godot root licence is MIT/Expat (`LICENSE.txt`, `COPYRIGHT.txt` catch-all `Files: *`). The
required notice, which must accompany all copies or substantial portions of Godot-derived code, is:

```text
Copyright (c) 2014-present Godot Engine contributors (see AUTHORS.md).
Copyright (c) 2007-2014 Juan Linietsky, Ariel Manzur.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

Godot's SVG editor icons fall under the same MIT catch-all. Bundled fonts do **not**:
`thirdparty/fonts/Inter*.woff2`, `JetBrainsMono_Regular.woff2`, `NotoSans*.woff2`,
`OpenSans*.woff2` and `Vazirmatn*.woff2` are OFL-1.1 with per-font notices;
`DroidSans*.woff2` is Apache-2.0. Each requires its own copyright line and full licence text if
bundled. Third-party C libraries under `thirdparty/` (ThorVG, FreeType, HarfBuzz, ICU, zlib, zstd,
Brotli, libpng, libjpeg-turbo, libwebp, ENet, Wslay, PCRE2, msdfgen) carry their individual
licences and are not covered by Godot's MIT grant.

The Godot logo is separately licensed under CC-BY-4.0, copyright 2017 Andrea Calabró. It is not
used in CUBES. Any future logo use must include the applicable attribution, licence
identification, modification statement, and licence link.

## Common MIT notice

The MIT-licensed material identified above is provided under these terms:

```text
Permission is hereby granted, free of charge, to any person obtaining a copy of this software
and associated documentation files (the "Software"), to deal in the Software without
restriction, including without limitation the rights to use, copy, modify, merge, publish,
distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the
Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or
substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING
BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## SDL database Zlib notice

```text
Copyright (C) 1997-2025 Sam Lantinga <slouken@libsdl.org>

This software is provided 'as-is', without any express or implied warranty. In no event will
the authors be held liable for any damages arising from the use of this software.

Permission is granted to anyone to use this software for any purpose, including commercial
applications, and to alter it and redistribute it freely, subject to the following restrictions:

1. The origin of this software must not be misrepresented; you must not claim that you wrote the
   original software. If you use this software in a product, an acknowledgment in the product
   documentation would be appreciated but is not required.
2. Altered source versions must be plainly marked as such, and must not be misrepresented as
   being the original software.
3. This notice may not be removed or altered from any source distribution.
```

## Distribution checklist

Before publishing a binary or source archive:

1. Include this notice file and the Apache License, Version 2.0 text in the release materials.
2. Include the canonical upstream license files for every direct and resolved transitive crate,
   retaining each copyright and attribution line.
3. Include the upstream egui font notices and the Lua 5.4 notice with any distributed font copies
   or Lua source.
4. Preserve the SDL database notice if the database or a modified source distribution is
   distributed.
5. Run a fresh resolved-graph license audit after changing any dependency, feature set, or
   vendored source; update this document and `Cargo.lock` together.
6. Re-audit any imported third-party art, audio, models, fonts, or documentation and record its
   source, checksum, license, modifications, and attribution in
   [UPSTREAM_CODE_TRACKING.md](UPSTREAM_CODE_TRACKING.md).

## Current limitations

- This document inventories direct dependencies and bundled material; it is not a generated
  full-text license bundle for all 461 transitive registry packages.
- The release packaging pipeline does not yet generate and attach a complete per-crate license
  archive. That is a release-readiness task, not evidence that transitive packages are
  public-domain or permissively licensed.
- The exact legacy target machine and non-Windows package builds remain unverified; notices must
  be reviewed again when those distributions are added.
