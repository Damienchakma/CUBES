"""Benchmark the High / Medium / Low quality presets of Emerald Horizons.

    python tools/benchmark_presets.py [--project NAME] [--frames N]

Each preset patches the render settings of the project manifest, runs the
release runtime benchmark, and records the report in
`<project>/docs/reports/benchmark-presets.txt`. The manifest is restored
afterwards (High values), whatever happens.

The GPU is protected: the run refuses to start when nvidia-smi reports a
temperature above MAX_TEMPERATURE_C or the card is already busy, and it
prints the telemetry it saw either way.
"""

from __future__ import annotations

import argparse
import datetime
import json
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RUNTIME = ROOT / "target" / "release" / "vela-runtime.exe"

# The intended showcase settings (High) and the two reduced tiers. Every key
# is a field of RenderSettings (crates/vela-core/src/project.rs).
PRESETS = {
    "High": {
        "msaaSamples": 4,
        "shadowsEnabled": True,
        "shadowResolution": 2048,
        "shadowDistance": 300.0,
        "viewDistance": 2000.0,
        "foliageDistance": 420.0,
        "ambientOcclusion": True,
        "ambientOcclusionRadius": 2.0,
    },
    "Medium": {
        "msaaSamples": 2,
        "shadowsEnabled": True,
        "shadowResolution": 1024,
        "shadowDistance": 180.0,
        "viewDistance": 800.0,
        "foliageDistance": 260.0,
        "ambientOcclusion": True,
        "ambientOcclusionRadius": 1.5,
    },
    "Low": {
        "msaaSamples": 1,
        "shadowsEnabled": True,
        "shadowResolution": 512,
        "shadowDistance": 100.0,
        "viewDistance": 400.0,
        "foliageDistance": 160.0,
        "ambientOcclusion": False,
        "ambientOcclusionRadius": 1.0,
    },
}

MAX_TEMPERATURE_C = 75
MAX_IDLE_UTILISATION = 30


def gpu_telemetry(samples: int = 3) -> tuple[int, int] | None:
    readings = []
    for _ in range(samples):
        try:
            result = subprocess.run(
                [
                    "nvidia-smi",
                    "--query-gpu=temperature.gpu,utilization.gpu",
                    "--format=csv,noheader,nounits",
                ],
                capture_output=True,
                text=True,
                check=True,
            )
        except (OSError, subprocess.CalledProcessError):
            return None
        values = result.stdout.strip().splitlines()[0].split(",")
        readings.append((float(values[0]), float(values[1])))
        time.sleep(0.7)
    # The median, not one sample: the desktop compositor spikes the
    # instantaneous utilisation, a real 3D workload holds it.
    temperatures = sorted(reading[0] for reading in readings)
    utilisations = sorted(reading[1] for reading in readings)
    middle = samples // 2
    return int(temperatures[middle]), int(utilisations[middle])


def guard_gpu() -> bool:
    telemetry = gpu_telemetry()
    if telemetry is None:
        print("gpu telemetry unavailable; continuing carefully")
        return True
    temperature, utilisation = telemetry
    print(f"gpu: {temperature} C, {utilisation}% utilisation")
    if temperature > MAX_TEMPERATURE_C:
        print(
            f"refusing to benchmark: {temperature} C is above {MAX_TEMPERATURE_C} C - "
            "something else is loading the GPU (close it, then rerun)"
        )
        return False
    if utilisation > MAX_IDLE_UTILISATION:
        print(
            f"refusing to benchmark: the GPU is already at {utilisation}% "
            "utilisation - another process is using it, and the numbers "
            "would not be this engine's"
        )
        return False
    return True


def parse_report(output: str) -> list[str]:
    keep = re.compile(
        r"^\s*(config:|frames:|average:|1% low:|worst frame:|cpu per frame:|"
        r"gpu scene pass:|gpu shadow pass:|draw calls:|shadow draw calls:|"
        r"triangles:|instances:)"
    )
    return [line.rstrip() for line in output.splitlines() if keep.match(line)]


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--project", default="Emerald Horizons")
    parser.add_argument("--frames", type=int, default=180)
    arguments = parser.parse_args()

    project = ROOT / "projects" / arguments.project
    manifest_path = project / "project.vela.json"
    if not manifest_path.exists():
        print(f"no manifest at {manifest_path}")
        return 1
    if not guard_gpu():
        return 2

    original = manifest_path.read_text(encoding="utf-8")
    manifest = json.loads(original)
    report_path = project / "docs" / "reports" / "benchmark-presets.txt"
    report_path.parent.mkdir(parents=True, exist_ok=True)
    lines = [f"# Preset benchmarks - {datetime.datetime.now():%Y-%m-%d %H:%M}", ""]
    try:
        for name, values in PRESETS.items():
            manifest["render"].update(values)
            manifest_path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
            print(f"--- {name} ---")
            result = subprocess.run(
                [
                    str(RUNTIME),
                    str(project),
                    "--benchmark-hidden",
                    "--benchmark-frames",
                    str(arguments.frames),
                ],
                capture_output=True,
                text=True,
            )
            report = parse_report(result.stdout + result.stderr)
            print("\n".join(report[-8:]))
            telemetry = gpu_telemetry()
            lines.append(f"## {name}")
            lines.extend(report)
            if telemetry is not None:
                lines.append(f"gpu after: {telemetry[0]} C, {telemetry[1]}%")
            lines.append("")
    finally:
        manifest_path.write_text(original, encoding="utf-8")
    report_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"wrote {report_path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
