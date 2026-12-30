#!/usr/bin/env python3
"""Build and compare the Rust reference and Blood comparison implementations.

This is an experimental benchmark. It refuses to run unless Clang 16+ is available
for Blood native compilation, and it reports the toolchain versions and commands so
results can be reproduced.
"""

from __future__ import annotations

import argparse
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


def measure(command: list[str], cwd: Path, runs: int) -> tuple[float, str]:
    times: list[float] = []
    output = ""
    for _ in range(runs):
        start = time.perf_counter()
        result = run(command, cwd)
        elapsed_ms = (time.perf_counter() - start) * 1000
        if result.returncode != 0:
            raise SystemExit(
                f"command failed ({result.returncode}): {' '.join(command)}\n"
                f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
            )
        times.append(elapsed_ms)
        output = result.stdout.strip()
    return statistics.median(times), output


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixture", default=str(ROOT / "examples" / "observation.json"))
    parser.add_argument("--iterations", type=int, default=1000)
    parser.add_argument("--max-tokens", type=int, default=120)
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--goal", default="")
    args = parser.parse_args()

    clang, version = clang_version()
    if version < 16:
        print(
            f"error: Blood needs Clang 16+; found {clang} version {version}.\n"
            "Install a newer Clang (or set BLOOD_CC) before running the comparison.",
            file=sys.stderr,
        )
        return 2

    fixture = Path(args.fixture).resolve()
    if not fixture.is_file():
        print(f"error: fixture not found: {fixture}", file=sys.stderr)
        return 2

    blood = find_blood()
    blood_version = run([blood, "--version"], ROOT).stdout.strip()
    rust_version = run(["rustc", "--version"], ROOT).stdout.strip()

    print(f"fixture: {fixture}")
    print(f"iterations: {args.iterations}; max_tokens: {args.max_tokens}; runs: {args.runs}")
    print(f"rustc: {rust_version}")
    print(f"{clang}: {version}")
    print(f"blood: {blood_version}")

    print("building Rust release binary...")
    build_rust = run(["cargo", "build", "--release", "--locked"], ROOT)
    if build_rust.returncode != 0:
        print(build_rust.stderr, file=sys.stderr)
        return 1
    rust_bin = ROOT / "target" / "release" / "saccade"

    with tempfile.TemporaryDirectory(prefix="saccade-blood-") as tmp:
        blood_bin = Path(tmp) / "saccade-blood"
        print("building Blood release binary...")
        build_blood = run(
            [blood, "build", "saccade_blood.main", "-o", str(blood_bin), "--release"],
            ROOT / "blood",
        )
        if build_blood.returncode != 0:
            print(build_blood.stdout, file=sys.stderr)
            print(build_blood.stderr, file=sys.stderr)
            return 1

        rust_cmd = [
            str(rust_bin),
            "bench",
            "--input",
            str(fixture),
            "--iterations",
            str(args.iterations),
            "--max-tokens",
            str(args.max_tokens),
        ]
        blood_cmd = [
            str(blood_bin),
            "bench",
            str(fixture),
            str(args.iterations),
            str(args.max_tokens),
        ]
        if args.goal:
            rust_cmd += ["--goal", args.goal]
            blood_cmd += [args.goal]

        print(f"rust command: {' '.join(rust_cmd)}")
        print(f"blood command: {' '.join(blood_cmd)}")

        rust_ms, rust_out = measure(rust_cmd, ROOT, args.runs)
        blood_ms, blood_out = measure(blood_cmd, ROOT, args.runs)

    print(f"rust:  median {rust_ms:.2f} ms  ({rust_out})")
    print(f"blood: median {blood_ms:.2f} ms  ({blood_out})")
    if rust_out != blood_out:
        print("warning: outputs differ; the implementations may have drifted", file=sys.stderr)
        return 1
    print(f"ratio (blood / rust): {blood_ms / rust_ms:.2f}x")
    print("note: this compares these implementations on this machine, not the languages in general")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
