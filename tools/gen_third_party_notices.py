#!/usr/bin/env python3
"""Generate THIRD_PARTY_NOTICES.md from `cargo metadata`.

Reproducible inventory of Cargo dependencies for the CUBES submission.

Rules (deliberately mechanical -- no licence interpretation):
  * Licence strings are reproduced VERBATIM as reported by
    `cargo metadata --format-version 1` (the package `license` field).
    Nothing is looked up from memory and no licence is upgraded,
    normalised, or paraphrased.
  * Packages are deduplicated by (name, version).
  * Workspace members are excluded from the third-party table and
    listed separately as original work.
  * Registry crates, git dependencies, and non-workspace path
    dependencies are classified from the metadata `source` field.
  * Any licence string containing GPL / AGPL / LGPL is flagged
    prominently for lead review. The script makes NO determination
    about which alternative of an OR expression applies.
  * Dependency kind (normal / build-only / dev-only) is derived from
    reachability in the `resolve` graph (`dep_kinds`): a package
    reachable from a workspace member via normal edges only is
    "Normal"; reachable only when build edges are also followed is
    "Build-only"; reachable only when dev edges are also followed is
    "Dev-only"; anything else (including a missing resolve graph) is
    "Unknown". Target-restricted normal edges count as normal.

Output is deterministic (sorted, LF line endings, UTF-8, no
timestamps except the generated-date line) and is written atomically:
temp file in the destination directory, then rename. On any failure
the script exits non-zero and writes nothing (a pre-existing output
file is left untouched).

Usage (from repo root):
    python tools/gen_third_party_notices.py
    python tools/gen_third_party_notices.py --date 2026-12-16

Exit codes: 0 = success, 2 = cargo metadata failure, 1 = other error.
"""

from __future__ import annotations

import argparse
import collections
import datetime
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

CRATES_IO_SOURCE = "registry+https://github.com/rust-lang/crates.io-index"
COPYLEFT_TOKENS = ("GPL", "AGPL", "LGPL")  # substring match, case-insensitive


def default_cargo() -> str:
    """Prefer ~/.cargo/bin/cargo.exe, then cargo on PATH."""
    home_cargo = Path.home() / ".cargo" / "bin" / "cargo.exe"
    if home_cargo.is_file():
        return str(home_cargo)
    found = shutil.which("cargo")
    if found:
        return found
    return str(home_cargo)  # let subprocess fail with a clear message


def run_metadata(cargo: str, manifest: Path) -> dict:
    """Run cargo metadata; raise RuntimeError on any failure."""
    cmd = [cargo, "metadata", "--format-version", "1",
           "--manifest-path", str(manifest)]
    try:
        proc = subprocess.run(cmd, capture_output=True, text=True,
                              encoding="utf-8", timeout=300)
    except (OSError, subprocess.TimeoutExpired) as exc:
        raise RuntimeError(f"failed to run {' '.join(cmd)!r}: {exc}") from exc
    if proc.returncode != 0:
        raise RuntimeError(
            f"cargo metadata exited {proc.returncode}: "
            f"{(proc.stderr or '').strip()[:2000]}")
    try:
        return json.loads(proc.stdout)
    except (json.JSONDecodeError, TypeError) as exc:
        raise RuntimeError(f"could not parse cargo metadata JSON: {exc}") from exc


def cell(value: str) -> str:
    """Escape a markdown table cell (single line, pipes escaped)."""
    return value.replace("\r", " ").replace("\n", " ").replace("|", "\\|")


def is_copyleft_looking(pkg: dict) -> bool:
    text = " ".join(str(pkg.get(k) or "") for k in ("license", "license_file"))
    upper = text.upper()
    return any(tok in upper for tok in COPYLEFT_TOKENS)


def licence_display(pkg: dict) -> str:
    """Verbatim licence string; fall back to license_file if no string."""
    lic = pkg.get("license")
    if lic:
        return str(lic)
    lic_file = pkg.get("license_file")
    if lic_file:
        return f"(license_file: {lic_file})"
    return "(none reported)"


def family_of(licence_text: str) -> str:
    """Mechanical family bucket, priority order -- see NOTICES header."""
    upper = licence_text.upper()
    if any(tok in upper for tok in COPYLEFT_TOKENS):
        return "copyleft-looking (flagged for lead review)"
    if "OFL" in upper or "UBUNTU-FONT" in upper:
        return "contains a font licence (OFL/Ubuntu-font)"
    if licence_text.startswith("(none reported)") or \
            licence_text.startswith("(license_file"):
        return "no licence string reported (license_file / none)"
    return "other reported licence strings (see exact-string table)"


def classify_source(pkg: dict, workspace_ids: set) -> str:
    source = pkg.get("source")
    if pkg["id"] in workspace_ids:
        return "workspace"
    if source is None:
        return "path (non-workspace)"
    if str(source).startswith("git+"):
        return "git"
    if str(source) == CRATES_IO_SOURCE:
        return "registry"
    return "other"


def source_display(pkg: dict) -> str:
    source = pkg.get("source")
    if source is None:
        return "path (workspace or path dependency)"
    if str(source) == CRATES_IO_SOURCE:
        return "crates.io registry"
    return str(source)


def edge_kinds(dep: dict) -> set:
    """dep_kinds kinds for a resolve dep; empty/missing means normal."""
    kinds = set()
    for dk in dep.get("dep_kinds") or []:
        kinds.add(dk.get("kind"))
    return kinds or {None}


def reachability(metadata: dict) -> dict:
    """Map package id -> dependency kind via BFS over the resolve graph."""
    workspace = set(metadata.get("workspace_members") or [])
    nodes = {n["id"]: n for n in (metadata.get("resolve") or {}).get("nodes") or []}
    if not nodes:
        return {p["id"]: "Unknown (no resolve graph)" for p in metadata["packages"]}

    def bfs(mode: str) -> set:
        seen = set(workspace)
        stack = list(workspace)
        while stack:
            cur = stack.pop()
            for dep in nodes.get(cur, {}).get("deps") or []:
                kinds = edge_kinds(dep)
                if mode == "normal" and None not in kinds:
                    continue
                if mode == "buildreach" and not kinds & {None, "build"}:
                    continue
                if dep["pkg"] not in seen:
                    seen.add(dep["pkg"])
                    stack.append(dep["pkg"])
        return seen

    normal = bfs("normal")
    buildreach = bfs("buildreach")
    allreach = bfs("all")
    kinds = {}
    for pkg in metadata["packages"]:
        pid = pkg["id"]
        if pid in normal:
            kinds[pid] = "Normal"
        elif pid in buildreach:
            kinds[pid] = "Build-only"
        elif pid in allreach:
            kinds[pid] = "Dev-only"
        else:
            kinds[pid] = "Unknown (no resolve path)"
    return kinds


def direct_build_edges(metadata: dict, by_id: dict) -> list:
    """(from-name, to-name, kinds) for build edges out of workspace members."""
    workspace = set(metadata.get("workspace_members") or [])
    nodes = {n["id"]: n for n in (metadata.get("resolve") or {}).get("nodes") or []}
    rows = []
    for wid in workspace:
        for dep in nodes.get(wid, {}).get("deps") or []:
            kinds = edge_kinds(dep)
            if "build" in kinds:
                label = ", ".join(
                    "normal" if k is None else str(k) for k in sorted(kinds, key=str))
                rows.append((by_id[wid]["name"], dep.get("name") or "?", label))
    return sorted(rows)


def build_document(metadata: dict, gen_date: str, script_rel: str) -> tuple:
    packages = metadata["packages"]
    workspace_ids = set(metadata.get("workspace_members") or [])
    by_id = {p["id"]: p for p in packages}

    # Deduplicate by (name, version); deterministic pick = smallest id.
    deduped: dict = {}
    for pkg in sorted(packages, key=lambda p: p["id"]):
        deduped.setdefault((pkg["name"], pkg["version"]), pkg)
    duplicates_removed = len(packages) - len(deduped)

    third_party = [p for p in deduped.values() if p["id"] not in workspace_ids]
    workspace_pkgs = sorted(
        (by_id[i] for i in workspace_ids if i in by_id),
        key=lambda p: (p["name"].lower(), p["name"], p["version"]))

    kind_of = reachability(metadata)
    for pkg in third_party:
        pkg["_kind"] = kind_of.get(pkg["id"], "Unknown (no resolve path)")
        pkg["_source_class"] = classify_source(pkg, workspace_ids)

    counts = collections.Counter(p["_source_class"] for p in third_party)
    kind_counts = collections.Counter(p["_kind"] for p in third_party)
    flagged = sorted((p for p in third_party if is_copyleft_looking(p)),
                     key=lambda p: (p["name"].lower(), p["name"], p["version"]))
    git_pkgs = sorted((p for p in third_party if p["_source_class"] == "git"),
                      key=lambda p: (p["name"].lower(), p["name"], p["version"]))
    path_pkgs = sorted(
        (p for p in third_party if p["_source_class"] == "path (non-workspace)"),
        key=lambda p: (p["name"].lower(), p["name"], p["version"]))

    # Exact licence-string counts (third-party only), verbatim strings.
    exact = collections.Counter(licence_display(p) for p in third_party)
    family = collections.Counter(family_of(licence_display(p)) for p in third_party)

    third_party_sorted = sorted(
        third_party, key=lambda p: (p["name"].lower(), p["name"], p["version"]))
    build_edges = direct_build_edges(metadata, by_id)

    lines = []
    add = lines.append
    add("# Third-party notices — CUBES")
    add("")
    add(f"Generated by `{script_rel}` on {gen_date} from "
        "`cargo metadata --format-version 1`. Licence strings are reproduced "
        "exactly as reported by cargo metadata — never edited by hand; "
        "rerun the script after any dependency change:")
    add("")
    add("```")
    add(f"python {script_rel}")
    add("```")
    add("")
    add("Scope: Cargo packages only. Font assets (Fira Sans / Fira Mono) are "
        "not Cargo packages and are recorded in `docs/competition/LICENSES.md`.")
    add("")
    add("## Summary")
    add("")
    add(f"- Packages in cargo metadata: {len(packages)}")
    add(f"- Workspace members (original work, excluded below): "
        f"{len(workspace_pkgs)}")
    add(f"- Third-party packages listed: {len(third_party_sorted)} "
        f"(duplicates by name+version removed: {duplicates_removed})")
    add(f"- By source: registry {counts.get('registry', 0)}, "
        f"git {counts.get('git', 0)}, "
        f"path (non-workspace) {counts.get('path (non-workspace)', 0)}, "
        f"other {counts.get('other', 0)}")
    add(f"- By dependency kind: "
        f"Normal {kind_counts.get('Normal', 0)}, "
        f"Build-only {kind_counts.get('Build-only', 0)}, "
        f"Dev-only {kind_counts.get('Dev-only', 0)}, "
        f"Unknown {sum(v for k, v in kind_counts.items() if k.startswith('Unknown'))}")
    add(f"- Copyleft-looking licence strings flagged for lead review: "
        f"{len(flagged)}")
    add("")
    add("Licence-family rollup (mechanical substring scan of the reported "
        "strings, priority order: copyleft-looking > font-licence-containing "
        "> no-string-reported > other). This is a counting aid only, not a "
        "licence interpretation:")
    add("")
    add("| Family | Packages |")
    add("|---|---|")
    for fam in ("copyleft-looking (flagged for lead review)",
                "contains a font licence (OFL/Ubuntu-font)",
                "no licence string reported (license_file / none)",
                "other reported licence strings (see exact-string table)"):
        add(f"| {cell(fam)} | {family.get(fam, 0)} |")
    add("")
    add("Exact licence strings as reported (third-party packages only):")
    add("")
    add("| Licence string (verbatim) | Packages |")
    add("|---|---|")
    for lic, n in sorted(exact.items(), key=lambda kv: (-kv[1], kv[0])):
        add(f"| {cell(lic)} | {n} |")
    add("")
    add("## ⚠ Copyleft-looking flags — lead review required")
    add("")
    if flagged:
        add("The following packages have a reported licence string containing "
            "GPL, AGPL, or LGPL. **Do not ship until the lead has reviewed "
            "which licence alternative applies.** Note that an `OR` "
            "expression offers a choice of licences; this inventory takes "
            "no position on which alternative is used in shipped binaries:")
        add("")
        add("| Package | Version | Licence (verbatim) | Source |")
        add("|---|---|---|---|")
        for p in flagged:
            add(f"| {cell(p['name'])} | {cell(p['version'])} | "
                f"{cell(licence_display(p))} | {cell(source_display(p))} |")
    else:
        add("None. No reported licence string contains GPL, AGPL, or LGPL.")
    add("")
    add("## Non-registry dependencies")
    add("")
    if git_pkgs or path_pkgs:
        for p in git_pkgs:
            add(f"- git: {p['name']} {p['version']} — {source_display(p)}")
        for p in path_pkgs:
            add(f"- path (non-workspace): {p['name']} {p['version']} — "
                f"manifest: {p.get('manifest_path', '')}")
    else:
        add("None. All third-party packages come from the crates.io registry.")
    add("")
    add("## Dependency kinds")
    add("")
    add("Kind is derived from reachability in the cargo resolve graph "
        "(`dep_kinds`): **Normal** = reachable from a workspace member via "
        "normal edges (a package that is also a build dependency somewhere "
        "still counts as Normal if any normal path reaches it); "
        "**Build-only** = reachable only when build edges are followed; "
        "**Dev-only** = reachable only when dev edges are also followed; "
        "**Unknown** = no resolve path (or no resolve graph). "
        "Target-restricted normal edges count as normal.")
    add("")
    if build_edges:
        add("Direct build-dependency edges from workspace members "
            "(from the resolve graph):")
        add("")
        add("| From (workspace member) | Dependency | Edge kinds |")
        add("|---|---|---|")
        for frm, to, label in build_edges:
            add(f"| {cell(frm)} | {cell(to)} | {cell(label)} |")
        add("")
    else:
        add("No direct build-dependency edges from workspace members.")
        add("")
    add("## Workspace members (original work — excluded from the table below)")
    add("")
    for p in workspace_pkgs:
        add(f"- {p['name']} {p['version']}")
    add("")
    add("## Third-party packages")
    add("")
    add("Sorted by name, then version. `Licence` is the verbatim `license` "
        "string reported by cargo metadata. `Source` shows "
        "`crates.io registry` for "
        "`registry+https://github.com/rust-lang/crates.io-index`, otherwise "
        "the verbatim metadata source.")
    add("")
    add("| Name | Version | Licence (as reported) | Repository | Source | Kind |")
    add("|---|---|---|---|---|---|")
    for p in third_party_sorted:
        repo = p.get("repository") or "(none reported)"
        add(f"| {cell(p['name'])} | {cell(p['version'])} | "
            f"{cell(licence_display(p))} | {cell(str(repo))} | "
            f"{cell(source_display(p))} | {cell(p['_kind'])} |")
    add("")
    text = "\n".join(lines) + "\n"

    summary = {
        "packages_total": len(packages),
        "workspace_members": len(workspace_pkgs),
        "third_party_packages": len(third_party_sorted),
        "registry": counts.get("registry", 0),
        "git": counts.get("git", 0),
        "path_non_workspace": counts.get("path (non-workspace)", 0),
        "other_source": counts.get("other", 0),
        "duplicates_removed": duplicates_removed,
        "copyleft_flagged": len(flagged),
        "flagged": [(p["name"], p["version"], licence_display(p)) for p in flagged],
        "kind_normal": kind_counts.get("Normal", 0),
        "kind_build_only": kind_counts.get("Build-only", 0),
        "kind_dev_only": kind_counts.get("Dev-only", 0),
        "kind_unknown": sum(v for k, v in kind_counts.items()
                             if k.startswith("Unknown")),
        "build_only_names": sorted(f"{p['name']} {p['version']}"
                                    for p in third_party
                                    if p["_kind"] == "Build-only"),
    }
    return text, summary


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(
        description="Generate THIRD_PARTY_NOTICES.md from cargo metadata.")
    parser.add_argument("--cargo", default=None,
                        help="cargo executable (default: ~/.cargo/bin/cargo.exe, "
                             "else cargo on PATH)")
    parser.add_argument("--manifest-path", default=None,
                        help="workspace Cargo.toml (default: <repo>/Cargo.toml)")
    parser.add_argument("--out", default=None,
                        help="output file (default: <repo>/THIRD_PARTY_NOTICES.md)")
    parser.add_argument("--date", default=None,
                        help="generation date YYYY-MM-DD (default: today, local)")
    args = parser.parse_args(argv)

    # Resolve defaults relative to this script: tools/ -> repo root.
    script_path = Path(__file__).resolve()
    repo_root = script_path.parent.parent
    try:
        script_rel = str(script_path.relative_to(repo_root)).replace("\\", "/")
    except ValueError:
        script_rel = script_path.name
    manifest = Path(args.manifest_path) if args.manifest_path \
        else repo_root / "Cargo.toml"
    out = Path(args.out) if args.out else repo_root / "THIRD_PARTY_NOTICES.md"
    cargo = args.cargo or default_cargo()
    gen_date = args.date or datetime.date.today().isoformat()
    try:
        datetime.date.fromisoformat(gen_date)
    except ValueError:
        print(f"error: --date must be YYYY-MM-DD, got {gen_date!r}",
              file=sys.stderr)
        return 1

    tmp = out.parent / (out.name + ".tmp")
    try:
        metadata = run_metadata(cargo, manifest)
        if not isinstance(metadata, dict) or "packages" not in metadata:
            raise RuntimeError("cargo metadata output missing 'packages'")
        text, summary = build_document(metadata, gen_date, script_rel)
        out.parent.mkdir(parents=True, exist_ok=True)
        tmp.write_text(text, encoding="utf-8", newline="\n")
        os.replace(tmp, out)
    except RuntimeError as exc:
        print(f"error: {exc}", file=sys.stderr)
        tmp.unlink(missing_ok=True)
        return 2
    except (OSError, KeyError, TypeError, ValueError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        tmp.unlink(missing_ok=True)
        return 1

    print(f"packages_total={summary['packages_total']}")
    print(f"workspace_members={summary['workspace_members']}")
    print(f"third_party_packages={summary['third_party_packages']}")
    print(f"registry={summary['registry']} git={summary['git']} "
          f"path_non_workspace={summary['path_non_workspace']} "
          f"other_source={summary['other_source']}")
    print(f"duplicates_removed={summary['duplicates_removed']}")
    print(f"copyleft_flagged={summary['copyleft_flagged']}")
    for name, version, lic in summary["flagged"]:
        print(f"  FLAG {name} {version} license={lic!r}")
    print(f"kind_normal={summary['kind_normal']} "
          f"kind_build_only={summary['kind_build_only']} "
          f"kind_dev_only={summary['kind_dev_only']} "
          f"kind_unknown={summary['kind_unknown']}")
    if summary["build_only_names"]:
        print("build_only: " + ", ".join(summary["build_only_names"]))
    print(f"wrote={out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
