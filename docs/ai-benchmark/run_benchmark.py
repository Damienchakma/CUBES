#!/usr/bin/env python3
"""CUBES AI/MCP benchmark harness (TASKS 5.1).

Runs 10 scored tasks against the real debug CLI (`vela.exe`, subcommands
`create-world` / `place-village` / `set-mood` / `new-project` / `inspect-project`
/ `export`) and the real MCP stdio server (`vela-mcp`) tools
`vela_create_world` / `vela_place_village` / `vela_set_mood` /
`vela_project_info` / `vela_list_entities`.

Rules honoured here:
  * CPU only. This script never invokes `hardware`, the editor, or the
    runtime; it only copies the runtime *file* for the export task.
  * Every project lives under a fresh temp directory (--workdir). The repo's
    projects/ directory is never touched.
  * Each task records its exact command/tool call, exit/RPC outcome, wall
    time, and evidence (hashes, entity counts, output excerpts) into a
    results JSON that RESULTS.md quotes.

Usage:
    python run_benchmark.py [--repo PATH] [--cli PATH] [--mcp PATH]
                            [--runtime PATH] [--workdir PATH]

Defaults derive from this file's location (docs/ai-benchmark/../../).
Exit code 0 iff all 10 tasks pass, else 1.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

# 4 starter entities (Main Camera, Sun, Player Cube, Ground) -- asserted, not assumed.
STARTER_ENTITIES = 4
HOUSES_T3 = 4
HOUSES_T9 = 5


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def file_info(path: Path) -> dict:
    st = path.stat()
    return {
        "path": str(path),
        "bytes": st.st_size,
        "mtime": datetime.fromtimestamp(st.st_mtime, tz=timezone.utc).isoformat(),
        "sha256": sha256(path),
    }


def load_scene(project: Path) -> dict:
    return json.loads((project / "scenes" / "main.velascene").read_text(encoding="utf-8"))


def scene_entities(scene: dict) -> dict:
    return scene["entities"]


def entity_by_name(scene: dict, name: str):
    for ent in scene_entities(scene).values():
        if ent.get("name") == name:
            return ent
    return None


def mesh_props(entity: dict) -> dict:
    comp = entity.get("components", {}).get("mesh", {})
    return comp.get("properties", comp)


class McpClient:
    """Minimal MCP stdio client mirroring crates/vela-mcp/tests/intent.rs."""

    def __init__(self, exe: Path, workspace: Path):
        self.proc = subprocess.Popen(
            [str(exe), str(workspace)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            encoding="utf-8",
            bufsize=1,
        )
        self.next_id = 0
        self.workspace = workspace
        resp = self.request(
            "initialize",
            {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {"name": "cubes-ai-benchmark", "version": "0.1.0"},
            },
        )
        assert "result" in resp, f"MCP initialize failed: {resp}"
        self.init_result = resp["result"]
        self.notify("notifications/initialized", {})

    def _send(self, msg: dict) -> None:
        self.proc.stdin.write(json.dumps(msg) + "\n")
        self.proc.stdin.flush()

    def notify(self, method: str, params: dict) -> None:
        self._send({"jsonrpc": "2.0", "method": method, "params": params})

    def request(self, method: str, params: dict) -> dict:
        self.next_id += 1
        rid = self.next_id
        self._send({"jsonrpc": "2.0", "id": rid, "method": method, "params": params})
        while True:
            line = self.proc.stdout.readline()
            if not line:
                raise RuntimeError(f"MCP server closed stdout waiting for id {rid}")
            try:
                resp = json.loads(line.strip())
            except json.JSONDecodeError:
                continue
            if resp.get("id") == rid:
                return resp

    def tool(self, name: str, arguments: dict):
        """Return (value_or_error_dict, is_error, seconds)."""
        start = time.perf_counter()
        resp = self.request("tools/call", {"name": name, "arguments": arguments})
        secs = time.perf_counter() - start
        if "error" in resp:
            return resp["error"], True, secs
        text = resp["result"]["content"][0]["text"]
        return json.loads(text), False, secs

    def close(self) -> int:
        try:
            if self.proc.stdin:
                self.proc.stdin.close()
        except Exception:
            pass
        try:
            return self.proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            return self.proc.wait(timeout=10)


class Runner:
    def __init__(self, args):
        script_dir = Path(__file__).resolve().parent
        self.repo = Path(args.repo).resolve() if args.repo else (script_dir / ".." / "..").resolve()
        self.cli = Path(args.cli).resolve() if args.cli else self.repo / "target" / "debug" / "vela.exe"
        self.mcp = Path(args.mcp).resolve() if args.mcp else self.repo / "target" / "debug" / "vela-mcp.exe"
        self.runtime = (
            Path(args.runtime).resolve()
            if args.runtime
            else self.repo / "target" / "release" / "vela-runtime.exe"
        )
        stamp = datetime.now().strftime("%Y%m%d-%H%M%S")
        self.workdir = (
            Path(args.workdir).resolve()
            if args.workdir
            else Path(os.environ.get("TEMP", "/tmp")) / f"cubes-ai-benchmark-{stamp}"
        )
        self.workspace = self.workdir / "workspace"
        self.outside = self.workdir / "outside-workspace"
        self.workspace.mkdir(parents=True, exist_ok=True)
        self.outside.mkdir(parents=True, exist_ok=True)
        self.results = []
        self.mcp_client = None  # one long-lived server for T2/T3/T7/T8/T9

    # -- subprocess helpers -------------------------------------------------
    def cli_run(self, *argv: str):
        start = time.perf_counter()
        proc = subprocess.run(
            [str(self.cli), *argv],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
        secs = time.perf_counter() - start
        return proc, secs

    def new_project(self, project: Path, name: str) -> None:
        proc, _ = self.cli_run("new-project", str(project), name)
        assert proc.returncode == 0, f"new-project failed: {proc.stdout} {proc.stderr}"
        assert (project / "scenes" / "main.velascene").is_file()

    def record(self, task_id, title, transport, command, outcome, wall_s, passed, evidence, note=""):
        rec = {
            "task": task_id,
            "title": title,
            "transport": transport,
            "command": command,
            "outcome": outcome,
            "wallSeconds": round(wall_s, 3),
            "pass": bool(passed),
            "evidence": evidence,
            "note": note,
        }
        self.results.append(rec)
        status = "PASS" if passed else "FAIL"
        print(f"[{task_id}] {status} ({wall_s:.3f}s) {title}", flush=True)
        return rec

    # -- tasks --------------------------------------------------------------
    def t1_cli_create_world(self):
        proj = self.workspace / "T1CliWorld"
        self.new_project(proj, "T1 CLI World")
        scene_path = proj / "scenes" / "main.velascene"
        cmd = (
            f'vela.exe create-world "{proj}" --seed 42 --preset "Emerald Horizons" '
            f"--terrain-size-meters 200 --terrain-resolution 32 --mountain-height-meters 25"
        )
        proc, secs = self.cli_run(
            "create-world", str(proj), "--seed", "42", "--preset", "Emerald Horizons",
            "--terrain-size-meters", "200", "--terrain-resolution", "32",
            "--mountain-height-meters", "25",
        )
        scene = load_scene(proj)
        terr = entity_by_name(scene, "World Terrain")
        props = mesh_props(terr) if terr else {}
        env = scene.get("environment", {})
        evidence = {
            "exitCode": proc.returncode,
            "stdout": proc.stdout.strip().splitlines(),
            "entityCount": len(scene_entities(scene)),
            "terrain": {
                "name": terr.get("name") if terr else None,
                "primitive": props.get("primitive"),
                "terrainSeed": props.get("terrainSeed"),
                "terrainResolution": props.get("terrainResolution"),
                "terrainIsland": props.get("terrainIsland"),
            },
            "environment": {"exposure": env.get("exposure"), "fogDensity": env.get("fogDensity")},
            "sceneSha256": sha256(scene_path),
        }
        ok = (
            proc.returncode == 0
            and terr is not None
            and props.get("primitive") == "terrain"
            and props.get("terrainSeed") == 42
            and props.get("terrainResolution") == 32
            and len(scene_entities(scene)) == STARTER_ENTITIES + 1
        )
        self.record("T1", "Create world from preset+seed via CLI", "CLI", cmd,
                    f"exit {proc.returncode}", secs, ok, evidence)

    def t2_mcp_create_world(self):
        proj = self.workspace / "T2McpWorld"
        self.new_project(proj, "T2 MCP World")
        arguments = {
            "project": str(proj),
            "seed": 42,
            "preset": "Emerald Horizons",
            "terrainSizeMeters": 200,
            "terrainResolution": 32,
            "terrainIsland": True,
            "mountainHeightMeters": 25,
        }
        value, is_err, secs = self.mcp_client.tool("vela_create_world", arguments)
        scene = load_scene(proj)
        terr = entity_by_name(scene, "World Terrain")
        evidence = {
            "toolArguments": arguments,
            "summary": value if not is_err else None,
            "error": value if is_err else None,
            "entityCount": len(scene_entities(scene)),
            "sceneSha256": sha256(proj / "scenes" / "main.velascene"),
        }
        ok = (
            not is_err
            and value.get("saved") is True
            and value.get("details", {}).get("preset") == "Emerald Horizons"
            and terr is not None
            and mesh_props(terr).get("terrainSeed") == 42
        )
        # Determinism cross-check vs T1 (same params, starter scene).
        t1 = next((r for r in self.results if r["task"] == "T1"), None)
        if t1:
            evidence["sceneSha256MatchesT1"] = (
                evidence["sceneSha256"] == t1["evidence"].get("sceneSha256")
            )
        self.record("T2", "Create world from preset+seed via MCP", "MCP stdio",
                    f'tools/call vela_create_world {json.dumps(arguments)}',
                    "rpc-error" if is_err else "result", secs, ok, evidence)

    def t3_mcp_place_village(self):
        proj = self.workspace / "T3McpVillage"
        self.new_project(proj, "T3 MCP Village")
        world_args = {
            "project": str(proj), "seed": 11, "terrainSizeMeters": 200,
            "terrainResolution": 32, "mountainHeightMeters": 20,
        }
        world, is_err, _ = self.mcp_client.tool("vela_create_world", world_args)
        assert not is_err, f"T3 precondition create_world failed: {world}"
        terrain_id = world["details"]["terrainEntityId"]
        village_args = {
            "project": str(proj), "seed": 5, "houseCount": HOUSES_T3,
            "radiusMeters": 40, "terrainEntityId": terrain_id,
        }
        value, is_err, secs = self.mcp_client.tool("vela_place_village", village_args)
        scene = load_scene(proj)
        ents = scene_entities(scene)
        village = entity_by_name(scene, "Village")
        houses = [e for e in ents.values() if e.get("parent") == village["id"]] if village else []
        part_prims, part_assets = set(), set()
        parts_per_house = []
        for house in houses:
            parts = [e for e in ents.values() if e.get("parent") == house["id"]]
            parts_per_house.append(len(parts))
            for part in parts:
                p = mesh_props(part)
                part_prims.add(p.get("primitive"))
                part_assets.add(str(p.get("asset")))
        evidence = {
            "toolArguments": village_args,
            "summaryDetails": value.get("details") if not is_err else None,
            "error": value if is_err else None,
            "entityCountBeforeVillage": STARTER_ENTITIES + 1,
            "entityCount": len(ents),
            "houses": len(houses),
            "partsPerHouse": parts_per_house,
            "partPrimitives": sorted(x for x in part_prims if x),
            "partAssetValues": sorted(part_assets),
        }
        ok = (
            not is_err
            and len(houses) == HOUSES_T3
            and parts_per_house == [7] * HOUSES_T3
            and len(ents) == STARTER_ENTITIES + 1 + 1 + HOUSES_T3 * 8
            and value.get("details", {}).get("terrainEntityId") == terrain_id
        )
        self.record("T3", "Place village on created terrain via MCP", "MCP stdio",
                    f'tools/call vela_place_village {json.dumps(village_args)} '
                    f"(precondition: vela_create_world seed=11)",
                    "rpc-error" if is_err else "result", secs, ok, evidence)

    def t4_cli_set_mood_alias(self):
        proj = self.workspace / "T4CliMood"
        self.new_project(proj, "T4 CLI Mood")
        scene_path = proj / "scenes" / "main.velascene"
        before_env = load_scene(proj).get("environment", {})
        cmd = f'vela.exe set-mood "{proj}" --mood dark-fantasy'
        proc, secs = self.cli_run("set-mood", str(proj), "--mood", "dark-fantasy")
        after_env = load_scene(proj).get("environment", {})
        evidence = {
            "exitCode": proc.returncode,
            "stdout": proc.stdout.strip().splitlines(),
            "environmentBefore": {"exposure": before_env.get("exposure"), "fogDensity": before_env.get("fogDensity")},
            "environmentAfter": {"exposure": after_env.get("exposure"), "fogDensity": after_env.get("fogDensity")},
            "sceneSha256": sha256(scene_path),
        }
        ok = (
            proc.returncode == 0
            and "preset 'Retro Dark Fantasy'" in proc.stdout
            and after_env.get("fogDensity") == 0.005
            and after_env.get("exposure") == 0.9
        )
        self.record("T4", "Set mood by alias via CLI (dark-fantasy)", "CLI", cmd,
                    f"exit {proc.returncode}", secs, ok, evidence)

    def t5_dry_run_no_bytes(self):
        proj = self.workspace / "T5DryRun"
        self.new_project(proj, "T5 Dry Run")
        proc, _ = self.cli_run("create-world", str(proj), "--seed", "1", "--mountain-height-meters", "20")
        assert proc.returncode == 0, proc.stderr
        scene_path = proj / "scenes" / "main.velascene"
        hashes_after = [sha256(scene_path)]
        outputs, total = [], 0.0
        for argv in (
            ["create-world", str(proj), "--seed", "777", "--preset", "Misty Mountains", "--dry-run"],
            ["place-village", str(proj), "--seed", "9", "--house-count", "3", "--dry-run"],
            ["set-mood", str(proj), "--mood", "retro", "--dry-run"],
        ):
            proc, secs = self.cli_run(*argv)
            total += secs
            outputs.append({"argv": argv[0], "exitCode": proc.returncode,
                            "stdout": proc.stdout.strip().splitlines(),
                            "stderr": proc.stderr.strip()})
            hashes_after.append(sha256(scene_path))
        evidence = {
            "sceneSha256BeforeDryRuns": hashes_after[0],
            "sceneSha256AfterEachDryRun": hashes_after[1:],
            "allIdentical": len(set(hashes_after)) == 1,
            "runs": outputs,
        }
        ok = (
            len(set(hashes_after)) == 1
            and all(r["exitCode"] == 0 for r in outputs)
            and all(any("dry-run, no changes saved" in line for line in r["stdout"]) for r in outputs)
        )
        cmd = "; ".join(
            f"vela.exe {r['argv']} \"{proj}\" ... --dry-run" for r in outputs
        )
        self.record("T5", "Dry-run correctness: three intent ops write no bytes", "CLI", cmd,
                    "exit 0 x3", total, ok, evidence)

    def t6_bad_preset_rejected(self):
        proj = self.workspace / "T6BadPreset"
        self.new_project(proj, "T6 Bad Preset")
        scene_path = proj / "scenes" / "main.velascene"
        h_before = sha256(scene_path)
        cmd = f'vela.exe create-world "{proj}" --preset "No Such Place"'
        proc, secs = self.cli_run("create-world", str(proj), "--preset", "No Such Place")
        combined = (proc.stdout + proc.stderr).strip()
        h_after = sha256(scene_path)
        evidence = {
            "exitCode": proc.returncode,
            "combinedOutput": combined.splitlines(),
            "sceneUnchanged": h_before == h_after,
        }
        ok = proc.returncode != 0 and "No Such Place" in combined and h_before == h_after
        self.record("T6", "Invalid param rejection: bad preset (CLI)", "CLI", cmd,
                    f"exit {proc.returncode} (expected non-zero)", secs, ok, evidence)

    def t7_outside_workspace_rejected(self):
        proj = self.outside / "OutsideProj"
        self.new_project(proj, "Outside Proj")
        arguments = {"project": str(proj)}
        value, is_err, secs = self.mcp_client.tool("vela_project_info", arguments)
        msg = json.dumps(value)
        evidence = {
            "workspaceRoot": str(self.workspace),
            "toolArguments": arguments,
            "error": value if is_err else None,
            "messageMentionsOutsideWorkspace": "outside the MCP workspace root" in msg,
        }
        ok = is_err and "outside the MCP workspace root" in msg
        self.record("T7", "Out-of-workspace path rejection (MCP)", "MCP stdio",
                    f"tools/call vela_project_info {json.dumps(arguments)} "
                    f"(server workspace={self.workspace})",
                    "rpc-error" if is_err else "result", secs, ok, evidence)

    def t8_density_rejected(self):
        proj = self.workspace / "T8Density"
        self.new_project(proj, "T8 Density")
        world_args = {"project": str(proj), "seed": 11, "terrainSizeMeters": 200,
                      "terrainResolution": 32, "mountainHeightMeters": 20}
        world, is_err, _ = self.mcp_client.tool("vela_create_world", world_args)
        assert not is_err, f"T8 precondition failed: {world}"
        scene_path = proj / "scenes" / "main.velascene"
        h_before = sha256(scene_path)
        arguments = {"project": str(proj), "seed": 3, "houseCount": 64, "radiusMeters": 10}
        value, is_err, secs = self.mcp_client.tool("vela_place_village", arguments)
        msg = json.dumps(value)
        h_after = sha256(scene_path)
        evidence = {
            "toolArguments": arguments,
            "error": value if is_err else None,
            "messageMentionsTooSmall": "too small" in msg,
            "sceneUnchanged": h_before == h_after,
        }
        ok = is_err and "too small" in msg and h_before == h_after
        self.record("T8", "Density rejection: 64 houses in 10 m radius (MCP)", "MCP stdio",
                    f"tools/call vela_place_village {json.dumps(arguments)}",
                    "rpc-error" if is_err else "result", secs, ok, evidence)

    def t9_full_pipeline(self):
        proj = self.workspace / "T9Pipeline"
        self.new_project(proj, "T9 Pipeline")
        start = time.perf_counter()
        p1, s1 = self.cli_run(
            "create-world", str(proj), "--seed", "99", "--preset", "Emerald Horizons",
            "--terrain-size-meters", "240", "--terrain-resolution", "48",
            "--mountain-height-meters", "35",
        )
        village_args = {"project": str(proj), "seed": 9, "houseCount": HOUSES_T9, "radiusMeters": 50}
        village, verr, s2 = self.mcp_client.tool("vela_place_village", village_args)
        p3, s3 = self.cli_run("set-mood", str(proj), "--mood", "ocean")
        p4, s4 = self.cli_run("inspect-project", str(proj))
        wall = time.perf_counter() - start
        info, ierr, s5 = self.mcp_client.tool("vela_project_info", {"project": str(proj)})
        listed, lerr, s6 = self.mcp_client.tool("vela_list_entities", {"project": str(proj)})
        mcp_names = [e.get("name") for e in listed.get("entities", [])] if not lerr else []
        scene = load_scene(proj)
        expected = STARTER_ENTITIES + 1 + 1 + HOUSES_T9 * 8
        cli_count = None
        for line in p4.stdout.splitlines():
            if "contains" in line and "entities" in line:
                try:
                    cli_count = int(line.split("contains")[1].split("entities")[0].strip())
                except ValueError:
                    pass
        evidence = {
            "steps": [
                {"step": "CLI create-world seed=99 preset='Emerald Horizons'", "exitCode": p1.returncode,
                 "seconds": round(s1, 3), "stdout": p1.stdout.strip().splitlines()},
                {"step": f"MCP vela_place_village houses={HOUSES_T9}", "isError": verr,
                 "seconds": round(s2, 3), "error": village if verr else None,
                 "details": village.get("details") if not verr else None},
                {"step": "CLI set-mood --mood ocean (alias)", "exitCode": p3.returncode,
                 "seconds": round(s3, 3), "stdout": p3.stdout.strip().splitlines()},
                {"step": "inspect counts (CLI inspect-project)", "exitCode": p4.returncode,
                 "seconds": round(s4, 3), "cliEntityCount": cli_count},
                {"step": "inspect counts (MCP vela_project_info)", "isError": ierr,
                 "seconds": round(s5, 3), "entityCount": info.get("entityCount") if not ierr else None},
                {"step": "inspect counts (MCP vela_list_entities)", "isError": lerr,
                 "seconds": round(s6, 3), "listedCount": len(mcp_names),
                 "villageHouseNames": [
                     n for n in mcp_names
                     if n and len(n) == len("Village House 01") and n.startswith("Village House ")
                 ]},
            ],
            "expectedEntityCount": expected,
            "sceneEntityCount": len(scene_entities(scene)),
            "sceneSha256": sha256(proj / "scenes" / "main.velascene"),
        }
        ok = (
            p1.returncode == 0 and not verr and p3.returncode == 0 and p4.returncode == 0
            and not ierr and not lerr
            and cli_count == expected
            and info.get("entityCount") == expected
            and len(mcp_names) == expected
            and len(scene_entities(scene)) == expected
        )
        cmd = (
            f'vela.exe create-world "{proj}" --seed 99 --preset "Emerald Horizons" ...; '
            f"tools/call vela_place_village {json.dumps(village_args)}; "
            f'vela.exe set-mood "{proj}" --mood ocean; '
            f'vela.exe inspect-project "{proj}" + MCP vela_project_info/vela_list_entities'
        )
        self.record("T9", "Full pipeline: create -> village -> mood -> inspect counts", "CLI+MCP",
                    cmd, "all steps completed" if ok else "step failure (see evidence)", wall, ok, evidence)
        # Stash for T10.
        self._t9_project = proj

    def t10_export(self):
        bindir = self.workdir / "bin"
        bindir.mkdir(parents=True, exist_ok=True)
        cli_copy = bindir / "vela.exe"
        shutil.copy2(self.cli, cli_copy)
        proj = self.workspace / "T10ExportSrc"
        self.new_project(proj, "T10 Export")
        out_missing = self.workdir / "export-no-runtime"
        cmd_a = f'"{cli_copy}" export "{proj}" --output "{out_missing}" (no sibling vela-runtime.exe)'
        start = time.perf_counter()
        proc_a = subprocess.run([str(cli_copy), "export", str(proj), "--output", str(out_missing)],
                                 capture_output=True, text=True, encoding="utf-8", errors="replace")
        secs_a = time.perf_counter() - start
        combined_a = (proc_a.stdout + proc_a.stderr).strip()
        # Place the sibling runtime (release build) next to the CLI copy, then export for real.
        runtime_copy = bindir / "vela-runtime.exe"
        shutil.copy2(self.runtime, runtime_copy)
        out_ok = self.workdir / "export-ok"
        cmd_b = f'"{cli_copy}" export "{proj}" --output "{out_ok}" (vela-runtime.exe placed beside CLI copy)'
        start = time.perf_counter()
        proc_b = subprocess.run([str(cli_copy), "export", str(proj), "--output", str(out_ok)],
                                 capture_output=True, text=True, encoding="utf-8", errors="replace")
        secs_b = time.perf_counter() - start
        report = {}
        report_path = out_ok / "export-report.json"
        if report_path.is_file():
            report = json.loads(report_path.read_text(encoding="utf-8"))
        exported_scene_ok = (out_ok / "scenes" / "main.velascene").is_file()
        exported_hash_matches = (
            exported_scene_ok
            and sha256(out_ok / "scenes" / "main.velascene") == sha256(proj / "scenes" / "main.velascene")
        )
        evidence = {
            "cliCopy": file_info(cli_copy),
            "runtimeSource": file_info(self.runtime),
            "runtimeCopySha256MatchesSource": sha256(runtime_copy) == sha256(self.runtime) if runtime_copy.is_file() else False,
            "withoutRuntime": {
                "command": cmd_a, "exitCode": proc_a.returncode, "seconds": round(secs_a, 3),
                "output": combined_a.splitlines(), "outputDirCreated": out_missing.exists(),
                "expectedFailure": proc_a.returncode != 0 and "runtime binary not found" in combined_a,
            },
            "withRuntime": {
                "command": cmd_b, "exitCode": proc_b.returncode, "seconds": round(secs_b, 3),
                "stdout": proc_b.stdout.strip().splitlines(),
                "stderr": proc_b.stderr.strip().splitlines(),
                "exportReport": report,
                "hasManifest": (out_ok / "project.vela.json").is_file(),
                "hasScene": exported_scene_ok,
                "hasRuntime": (out_ok / "vela-runtime.exe").is_file(),
                "exportedSceneSha256MatchesSource": exported_hash_matches,
            },
        }
        ok = (
            proc_a.returncode != 0 and "runtime binary not found" in combined_a and not out_missing.exists()
            and proc_b.returncode == 0
            and (out_ok / "project.vela.json").is_file()
            and exported_scene_ok
            and (out_ok / "vela-runtime.exe").is_file()
            and exported_hash_matches
            and report.get("files", 0) >= 2
        )
        self.record("T10", "Export project via CLI (temp copies, sibling runtime)", "CLI (copied binary)",
                    cmd_b, f"exit {proc_b.returncode} (without-runtime exit {proc_a.returncode})",
                    secs_b, ok, evidence,
                    note="Wall time is the with-runtime export only; the missing-runtime refusal is timed in evidence.")

    # -- driver ---------------------------------------------------------------
    def run(self) -> int:
        assert self.cli.is_file(), f"CLI binary missing: {self.cli}"
        assert self.mcp.is_file(), f"MCP binary missing: {self.mcp}"
        assert self.runtime.is_file(), f"runtime binary missing: {self.runtime}"
        started = datetime.now(timezone.utc)
        commit = subprocess.run(["git", "-C", str(self.repo), "rev-parse", "HEAD"],
                                 capture_output=True, text=True).stdout.strip()
        self.mcp_client = McpClient(self.mcp, self.workspace)
        tasks = [
            self.t1_cli_create_world, self.t2_mcp_create_world, self.t3_mcp_place_village,
            self.t4_cli_set_mood_alias, self.t5_dry_run_no_bytes, self.t6_bad_preset_rejected,
            self.t7_outside_workspace_rejected, self.t8_density_rejected,
            self.t9_full_pipeline, self.t10_export,
        ]
        for fn in tasks:
            try:
                fn()
            except Exception as exc:  # keep the run honest: record, don't abort
                self.record(fn.__name__, fn.__name__, "?", "?", f"exception: {exc!r}", 0.0, False,
                            {"exception": repr(exc)})
        server_exit = self.mcp_client.close()
        passed = sum(1 for r in self.results if r["pass"])
        meta = {
            "startedUtc": started.isoformat(),
            "finishedUtc": datetime.now(timezone.utc).isoformat(),
            "gitCommit": commit,
            "repo": str(self.repo),
            "workdir": str(self.workdir),
            "workspaceRoot": str(self.workspace),
            "outsideWorkspaceDir": str(self.outside),
            "cliBinary": file_info(self.cli),
            "mcpBinary": file_info(self.mcp),
            "runtimeBinaryUsedForExport": file_info(self.runtime),
            "mcpServerExitCodeOnStdinClose": server_exit,
            "machine": {
                "platform": platform.platform(),
                "processorEnv": os.environ.get("PROCESSOR_IDENTIFIER", ""),
                "python": platform.python_version(),
                "computerName": os.environ.get("COMPUTERNAME", ""),
            },
            "passCount": passed,
            "total": len(self.results),
            "passRate": f"{passed}/{len(self.results)}",
        }
        out_path = self.workdir / "benchmark-results.json"
        out_path.write_text(json.dumps({"meta": meta, "tasks": self.results}, indent=2),
                            encoding="utf-8")
        print(f"\nRESULT: {passed}/{len(self.results)} passed. Results JSON: {out_path}")
        print(f"Workdir (temp projects kept for inspection): {self.workdir}")
        return 0 if passed == len(self.results) else 1


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--repo", default=None)
    ap.add_argument("--cli", default=None)
    ap.add_argument("--mcp", default=None)
    ap.add_argument("--runtime", default=None, help="vela-runtime.exe placed beside the CLI copy for T10")
    ap.add_argument("--workdir", default=None)
    args = ap.parse_args()
    sys.exit(Runner(args).run())


if __name__ == "__main__":
    main()
