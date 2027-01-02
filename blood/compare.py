#!/usr/bin/env python3
"""Build and compare the Rust reference and Blood comparison implementations.

This is an experimental benchmark. It refuses to run unless Clang 16+ is available
for Blood native compilation, and it reports the toolchain versions and commands so
results can be reproduced.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def run(command: list[str], cwd: Path, capture: bool = True) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        command,
        cwd=str(cwd),
        check=False,
        text=True,
        capture_output=capture,
    )


def find_blood() -> str:
    candidate = shutil.which("blood")
    if candidate:
        return candidate
    local = Path.home() / ".blood" / "bin" / "blood"
    if local.exists():
        return str(local)
    raise SystemExit("blood compiler not found; install it and adjust PATH")


def clang_version() -> tuple[str, int]:
    clang = os.environ.get("BLOOD_CC", "clang")
    result = run([clang, "--version"], ROOT)
    if result.returncode != 0:
        raise SystemExit(f"cannot run {clang}: {result.stderr.strip()}")
    match = re.search(r"version\s+(\d+)", result.stdout)
    if not match:
        raise SystemExit(f"cannot parse version from {clang} --version")
    return clang, int(match.group(1))


def timed(command: list[str]) -> tuple[float, str]:
    start = time.perf_counter()
    result = run(command, ROOT)
    elapsed_ms = (time.perf_counter() - start) * 1000
    if result.returncode != 0:
        raise SystemExit(f"command failed: {' '.join(command)}\n{result.stderr}")
    return elapsed_ms, result.stdout


def make_page(items: int, folder: Path) -> Path:
    """Write a page that looks like a product list: one heading and button for every two texts."""
    nodes = []
    for i in range(items):
        role = ["heading", "text", "button", "text"][i % 4]
        nodes.append(
            {
                "id": f"e{i}",
                "role": role,
                "name": f"Product {i // 4} " + "with a short description " * (role == "text"),
                "interactive": role == "button",
            }
        )
    path = folder / f"page-{items}.json"
    path.write_text(json.dumps({"document": "d1", "nodes": nodes}), encoding="utf-8")
    return path


def compare_page(
    label: str, page: Path, max_tokens: int, goal: str, programs: dict[str, Path], runs: int
) -> None:
    options = ["--input", str(page), "--max-tokens", str(max_tokens), "--tokenizer", "approx"]
    if goal:
        options += ["--goal", goal]

    # Never time two programs that disagree. Compare the complete result, not a checksum.
    views = [json.loads(timed([str(p), "budget", *options])[1]) for p in programs.values()]
    if any(view != views[0] for view in views):
        raise SystemExit(f"{label}: the programs give different results; fix that before timing")

    def bench(program: Path, iterations: int) -> float:
        return timed([str(program), "bench", *options, "--iterations", str(iterations)])[0]

    # Choose enough iterations for about 200 ms of work, so start-up time matters little.
    iterations = 1
    while bench(next(iter(programs.values())), iterations) < 100:
        iterations *= 2
    iterations *= 2

    times: dict[str, list[float]] = {name: [] for name in programs}
    for number in range(runs):
        order = list(programs.items())
        # Alternate the order, so heat or other programs do not always affect the same one.
        for name, program in order if number % 2 == 0 else reversed(order):
            one, two = bench(program, 1), bench(program, iterations + 1)
            # Removing a one-iteration run removes start-up and reading the page.
            times[name].append((two - one) * 1000 / iterations)

    middle = {name: statistics.median(values) for name, values in times.items()}
    cells = []
    for name, values in times.items():
        low, _, high = statistics.quantiles(values, n=4)
        cells.append(f"{name} {middle[name]:>9.1f} us ({low:.1f}-{high:.1f})")
    ratio = middle["blood"] / middle["rust"]
    print(f"{label:<24} {'   '.join(cells)}   blood/rust {ratio:.2f}x", flush=True)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", type=int, default=15)
    parser.add_argument("--goal", default="checkout")
    args = parser.parse_args()
    if args.runs < 3:
        parser.error("--runs must be at least 3")

    clang, version = clang_version()
    if version < 16:
        print(f"error: Blood needs Clang 16+; found {clang} version {version}", file=sys.stderr)
        return 2
    blood = find_blood()
    print(f"rustc: {run(['rustc', '--version'], ROOT).stdout.strip()}")
    print(f"blood: {run([blood, '--version'], ROOT).stdout.strip()}; {clang} {version}")

    with tempfile.TemporaryDirectory(prefix="saccade-blood-") as tmp:
        folder = Path(tmp)
        programs = {
            "rust": ROOT / "target" / "release" / "saccade",
            "blood": folder / "saccade-blood",
        }
        builds = [
            ([sys.executable, str(ROOT / "blood" / "make_vocabulary.py")], ROOT),
            (["cargo", "build", "--release", "--locked"], ROOT),
            (
                [blood, "build", "saccade_blood.main", "-o", str(programs["blood"]), "--release"],
                ROOT / "blood",
            ),
        ]
        for command, cwd in builds:
            built = run(command, cwd)
            if built.returncode != 0:
                print(built.stdout + built.stderr, file=sys.stderr)
                return 1

        print(f"runs: {args.runs}, alternating; median (middle half) per call")
        example = ROOT / "examples" / "observation.json"
        compare_page("6 items, 120 tokens", example, 120, args.goal, programs, args.runs)
        for items in (100, 1000, 3000):
            page = make_page(items, folder)
            for limit, name in ((800, "800 tokens"), (10_000_000, "all fits")):
                label = f"{items} items, {name}"
                compare_page(label, page, limit, args.goal, programs, args.runs)
    print("note: this compares these two programs on this computer, not the languages in general")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
