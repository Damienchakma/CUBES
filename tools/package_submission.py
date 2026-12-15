#!/usr/bin/env python3
"""Assemble the CUBES InnovArt 2027 Windows submission package.

Standard-library only. Builds, from the repository root:

    dist/CUBES-InnovArt-2027/                (staged package tree)
    dist/CUBES-InnovArt2027-Windows.zip      (same tree at the zip root)

Contents: target/release/vela-editor.exe + vela-runtime.exe, the five
showcase project folders under Projects/ (minus editor caches and each
project's docs/reports), RUN-FIRST.txt, README.txt, LICENSES.txt,
VERSION.txt and checksums.txt (SHA256 per file, sorted paths, LF;
checksums.txt cannot hash itself, so it is the one file not listed).

The zip is deterministic-ish for a given input tree: entries are
sorted, every ZipInfo timestamp is fixed at 1980-01-01, and
VERSION.txt takes its build date from SOURCE_DATE_EPOCH when set
(else today's UTC date), so rerunning on the same day / with the
same SOURCE_DATE_EPOCH produces a byte-identical zip.

Fail-loud checks (exit 2, message on stderr):
  * either release binary missing, or <= 1,000,000 bytes;
  * a required project folder or its project.vela.json missing;
  * any included path matching the exclusion asserts below
    (Nature Forest, .git, target/, .vela caches, *.pdb/*.d,
    archive suffixes, or secret-looking names: .env, *key*,
    *credential*).

Usage:  python tools/package_submission.py
"""
from __future__ import annotations

import hashlib
import os
import shutil
import subprocess
import sys
import zipfile
from datetime import datetime, timezone
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
DIST_DIR = REPO / "dist"
STAGE_DIR = DIST_DIR / "CUBES-InnovArt-2027"
ZIP_PATH = DIST_DIR / "CUBES-InnovArt2027-Windows.zip"

REQUIRED_BINARIES = ["vela-editor.exe", "vela-runtime.exe"]
MIN_BINARY_BYTES = 1_000_000

PROJECTS = [
    "Emerald Horizons",
    "Dark Fantasy Village",
    "Coastal Island",
    "Canyon",
    "Alpine",
]

EXCLUDED_COMPONENTS = {".git", ".vela", "target", "__pycache__", "cache"}
ARCHIVE_SUFFIXES = {".zip", ".tar", ".gz", ".tgz", ".bz2", ".xz", ".7z", ".rar"}
FIXED_ZIP_DATE = (1980, 1, 1, 0, 0, 0)


def fail(message: str) -> None:
    print(f"ERROR: {message}", file=sys.stderr)
    raise SystemExit(2)


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def is_secret_name(posix_path: str) -> bool:
    """Secret-looking names per the packaging brief: .env, *key*, *credential*."""
    lowered = posix_path.lower()
    for part in lowered.split("/"):
        base = part
        if (
            base == ".env"
            or base.startswith(".env.")
            or "key" in base
            or "credential" in base
        ):
            return True
    return False


def assert_clean(arcnames: list[str]) -> None:
    """Fail loudly if any path that would ship matches an exclusion."""
    violations: list[str] = []
    for arc in arcnames:
        lowered = arc.lower()
        folded = lowered.replace(" ", "").replace("_", "").replace("-", "")
        parts = lowered.split("/")
        if "natureforest" in folded:
            violations.append(f"Nature Forest path must never ship: {arc}")
        if any(part in EXCLUDED_COMPONENTS for part in parts):
            violations.append(f"excluded directory component in path: {arc}")
        if parts[:2] == ["docs", "reports"] or "/docs/reports/" in lowered:
            violations.append(f"project docs/reports path must not ship: {arc}")
        name = parts[-1]
        if name.endswith(".pdb") or name.endswith(".d"):
            violations.append(f"build artefact suffix in path: {arc}")
        if Path(name).suffix in ARCHIVE_SUFFIXES:
            violations.append(f"archive file must not ship nested: {arc}")
        if is_secret_name(arc):
            violations.append(f"secret-looking name in path: {arc}")
    if violations:
        fail("exclusion asserts failed:\n  " + "\n  ".join(sorted(set(violations))))


def collect_project_files(project_name: str) -> list[tuple[Path, str]]:
    """(source path, archive name) pairs for one project, minus exclusions."""
    src_root = REPO / "projects" / project_name
    if not src_root.is_dir():
        fail(f"missing required project folder: projects/{project_name} (expected at {src_root})")
    if not (src_root / "project.vela.json").is_file():
        fail(f"missing required project manifest: projects/{project_name}/project.vela.json")

    included: list[tuple[Path, str]] = []
    skipped = 0
    for dirpath, dirnames, filenames in os.walk(src_root):
        dirnames.sort()
        for filename in sorted(filenames):
            src = Path(dirpath) / filename
            rel = src.relative_to(src_root)
            parts = rel.parts
            lowered_parts = [p.lower() for p in parts]
            if any(p in EXCLUDED_COMPONENTS for p in lowered_parts):
                skipped += 1
                continue
            if len(parts) >= 2 and parts[0].lower() == "docs" and parts[1].lower() == "reports":
                skipped += 1
                continue
            suffix = Path(filename).suffix.lower()
            if suffix in ARCHIVE_SUFFIXES or filename.lower().endswith((".pdb", ".d")):
                skipped += 1
                continue
            if src.is_symlink():
                skipped += 1
                continue
            arc = "Projects/" + project_name + "/" + rel.as_posix()
            included.append((src, arc))
    print(f"project {project_name!r}: {len(included)} files included, {skipped} excluded")
    return included


def read_text_normalized(path: Path) -> str:
    if not path.is_file():
        fail(f"missing required licence source: {path.relative_to(REPO).as_posix()}")
    text = path.read_bytes().decode("utf-8-sig")
    return text.replace("\r\n", "\n").replace("\r", "\n")


def git_head() -> str:
    try:
        out = subprocess.run(
            ["git", "rev-parse", "HEAD"],
            cwd=REPO,
            capture_output=True,
            text=True,
            check=True,
        )
        return out.stdout.strip() or "unknown"
    except Exception:
        return "unknown (git unavailable)"


def build_date() -> str:
    epoch = os.environ.get("SOURCE_DATE_EPOCH")
    if epoch:
        try:
            return datetime.fromtimestamp(int(epoch), tz=timezone.utc).date().isoformat()
        except ValueError:
            pass
    override = os.environ.get("CUBES_BUILD_DATE")
    if override:
        return override
    return datetime.now(timezone.utc).date().isoformat()


RUN_FIRST = """\
CUBES - InnovArt 2027 submission package (Windows)
==================================================

1. Unzip this archive into a folder you can write to. Everything
   below is relative to that folder.

2. Requirements: Windows 10/11 (64-bit) and a Vulkan-capable GPU
   with a current driver. This is a Windows-only package; no
   Linux/macOS claim is made for this build (see README.txt).

3. Open the Dark Fantasy Village showcase in the editor:
       vela-editor.exe --project "Projects\\Dark Fantasy Village"
   Press F6 in the editor to enter Play mode (F8 stops).
   Other included projects use the same form, e.g.:
       vela-editor.exe --project "Projects\\Emerald Horizons"

4. Or run a project directly with the standalone runtime:
       vela-runtime.exe "Projects\\Dark Fantasy Village"

Controls (runtime / editor Play): W/A/S/D move, mouse look,
E interact, Esc releases the cursor. Bindings come from each
project's input map and can be rebound in the editor.

Software rendering: there is no --software command-line flag on
vela-editor.exe or vela-runtime.exe. A software/CPU adapter is
only selected when a project's project.vela.json sets
render.backend to "software"; the shipped projects use "auto",
which needs a hardware adapter. Treat a Vulkan GPU as required.

Verify the download with checksums.txt (SHA256SUMS format).
Licence material is in LICENSES.txt; version in VERSION.txt.
"""

README = """\
CUBES - a small original Rust game engine + editor (InnovArt 2027)
====================================================================

CUBES is a small, original Rust engine and editor for artists and
programmers: build 3D worlds in a lightweight egui editor on a wgpu
renderer, script behaviour in Lua, and drive the same project from a
CLI and an MCP stdio server - without a heavyweight engine toolchain.

What is in this package
-----------------------
vela-editor.exe / vela-runtime.exe (Windows release builds), five
showcase projects under Projects/ (Dark Fantasy Village, Emerald
Horizons, Coastal Island, Canyon, Alpine), RUN-FIRST.txt,
LICENSES.txt, VERSION.txt and checksums.txt. See RUN-FIRST.txt to run.

Features (verified-only list)
-----------------------------
From docs/competition/PLAN.md "Features to prove" (docs/STATUS.md
baseline, 2026-11-28, Windows). Where PLAN.md itself flags a proof as
still owed, that is stated here rather than claimed as proven:

* Editor + runtime launch on Vulkan.
* Scene tree: multi-select, F2 rename, drag-reparent, visibility/lock.
* Inspector: typed properties, filtering, per-property revert,
  multi-node edit.
* W/E/R gizmos and F6/F8 play shortcuts. (Ctrl/Cmd+K command palette
  is implemented; its acceptance pass is still owed per PLAN.md, so
  it is not claimed as proven here.)
* World inspector: sky, ambient, exposure, tone mapping, fog;
  shadow on/off.
* Runtime first-person camera: WASD + mouse look, cursor release
  on Esc.
* Input Map editor, including deliberate-conflict rejection.
* Project create/inspect CLI (vela-cli / vela.exe inspect-project)
  and atomic project writes.
* glTF geometry + base-colour texture import.
* Lua on_start/on_update hook in the runtime (script-facing API
  limits apply; see the project scripts).
* MCP stdio server (tools/resources/prompts, sandbox); protocol
  evidence is the existing integration-test record in docs/MCP.md.
* Offscreen Vulkan benchmark, 512 instances: 2624.83 FPS recorded
  in docs/benchmarks/ (2026-11-28 baseline; not re-run for this
  package, which was assembled CPU-only).

Known limitations
-----------------
* Editor post-parity: the editor viewport has no bloom/post-
  processing today (docs/TASKS.md task 2.6; docs/audit/RENDERER.md),
  so the editor look differs from the runtime look. Judge stills
  from the runtime, not the editor.
* Editor crash investigation is still open (docs/KNOWN_ISSUES.md):
  vela-editor.exe fast-failed with 0xc0000409 on 2026-12-02 (five
  crashes that day) and was later seen exiting silently after
  ~25 s; undiagnosed. Do not leave the editor unattended on a demo
  machine; capture any recurrence with stdout/stderr redirected.
* Not yet human-verified on screen (implemented/unit-tested in
  places): Frutiger Aero editor redesign, editor MSAA viewport
  path (first GPU launch pending), terrain sculpt/rock scatter/
  particles visuals, Emerald Horizons composition, and audio
  actually sounding through an output device.
* Deferred / not claimed: character-controller physics (free-fly
  camera only), physical gamepad/touch/gyro (implemented/compiled,
  not hardware-verified), Linux/macOS/Raspberry Pi current-tree
  builds (Windows-only claim here), skeletal/glTF animation,
  signed installer / game-export workflow, floating docks,
  script debugger. Lua scripts run in the editor only in Play mode.
* Software rendering: there is no --software flag on the editor or
  runtime binaries. A CPU/software adapter is selected only via a
  project's render.backend setting ("software"); the shipped
  projects use "auto" and require Vulkan-capable hardware.

Licences: see LICENSES.txt (submission licence ledger plus the full
THIRD_PARTY_NOTICES.md crate inventory). Nature Forest content was
removed 2026-12-15 and is not in this package.

Built for InnovArt 2027. Windows only.
"""


def version_text() -> str:
    toolchain_path = REPO / "rust-toolchain.toml"
    if not toolchain_path.is_file():
        toolchain_path = REPO / "rust-toolchain"
    toolchain = (
        read_text_normalized(toolchain_path).strip() if toolchain_path.is_file() else "(not present)"
    )
    return (
        "CUBES - InnovArt 2027 submission package\n"
        f"Git commit: {git_head()}\n"
        f"Build date (UTC): {build_date()}\n"
        "Platform: Windows (x86_64)\n"
        "\n"
        f"Toolchain file ({toolchain_path.name}):\n"
        f"{toolchain}\n"
    )


def licenses_text() -> str:
    ledger = read_text_normalized(REPO / "docs" / "competition" / "LICENSES.md")
    notices = read_text_normalized(REPO / "THIRD_PARTY_NOTICES.md")
    return (
        "===== docs/competition/LICENSES.md =====\n"
        f"{ledger.strip()}\n"
        "\n"
        "===== THIRD_PARTY_NOTICES.md =====\n"
        f"{notices.strip()}\n"
    )


def write_stage_text(arcname: str, text: str) -> None:
    target = STAGE_DIR / arcname
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(text.encode("utf-8"))


def main() -> int:
    if len(RUN_FIRST.splitlines()) > 40:
        fail(f"RUN-FIRST.txt would be {len(RUN_FIRST.splitlines())} lines (limit 40)")

    # 1. Release binaries: presence + size sanity, failing loudly.
    binaries: list[tuple[Path, str]] = []
    for name in REQUIRED_BINARIES:
        path = REPO / "target" / "release" / name
        rel = f"target/release/{name}"
        if not path.is_file():
            fail(
                f"missing required binary: {rel} (expected at {path}) - "
                "build release binaries first, e.g.: "
                "cargo build --release -p vela-editor -p vela-runtime"
            )
        size = path.stat().st_size
        if size <= MIN_BINARY_BYTES:
            fail(
                f"binary too small (sanity check >{MIN_BINARY_BYTES} bytes, got {size}): {rel}"
            )
        binaries.append((path, name))

    # 2. Project files (exclusions applied during collection).
    project_files: list[tuple[Path, str]] = []
    for project_name in PROJECTS:
        project_files.extend(collect_project_files(project_name))

    generated_root = ["RUN-FIRST.txt", "README.txt", "LICENSES.txt", "VERSION.txt"]
    assert_clean([arc for _, arc in binaries + project_files] + generated_root)

    # 3. Stage the package tree (recreated cleanly each run).
    if STAGE_DIR.exists():
        resolved = STAGE_DIR.resolve()
        if resolved.parent != DIST_DIR.resolve() or resolved.name != "CUBES-InnovArt-2027":
            fail(f"refusing to clear unexpected staging path: {resolved}")
        shutil.rmtree(STAGE_DIR)
    STAGE_DIR.mkdir(parents=True)

    for src, arc in binaries + project_files:
        target = STAGE_DIR / arc
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(src, target)

    write_stage_text("RUN-FIRST.txt", RUN_FIRST)
    write_stage_text("README.txt", README)
    write_stage_text("LICENSES.txt", licenses_text())
    write_stage_text("VERSION.txt", version_text())

    staged = sorted(
        (p.relative_to(STAGE_DIR).as_posix(), p)
        for p in STAGE_DIR.rglob("*")
        if p.is_file()
    )
    assert_clean([arc for arc, _ in staged])

    # 4. Checksums (every staged file except checksums.txt itself).
    checksum_lines = "".join(
        f"{sha256_file(path)}  {arc}\n" for arc, path in staged
    )
    write_stage_text("checksums.txt", checksum_lines)

    staged = sorted(
        (p.relative_to(STAGE_DIR).as_posix(), p)
        for p in STAGE_DIR.rglob("*")
        if p.is_file()
    )
    assert_clean([arc for arc, _ in staged])

    # 5. Deterministic zip: sorted entries, fixed 1980-01-01 timestamps.
    with zipfile.ZipFile(ZIP_PATH, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        for arc, path in staged:
            info = zipfile.ZipInfo(arc, date_time=FIXED_ZIP_DATE)
            info.create_system = 0
            info.external_attr = 0o644 << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            archive.writestr(info, path.read_bytes(), compresslevel=9)

    with zipfile.ZipFile(ZIP_PATH) as archive:
        names = archive.namelist()
        assert_clean(names)
        if names != sorted(arc for arc, _ in staged):
            fail("zip entry list does not match the staged tree")
        bad = archive.testzip()
        if bad is not None:
            fail(f"zip integrity check failed at entry: {bad}")

    print(f"staged package: {STAGE_DIR}")
    print(f"zip:            {ZIP_PATH}")
    print(f"files in zip:   {len(staged)}")
    print(f"zip size:       {ZIP_PATH.stat().st_size} bytes")
    print(f"zip sha256:     {sha256_file(ZIP_PATH)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
