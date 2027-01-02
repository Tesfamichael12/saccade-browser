#!/usr/bin/env python3
"""Run the shared test cases against one or more Saccade programs.

Every program must accept the same command line and give the same output. Usage:

    python3 conformance/run.py target/release/saccade
    python3 conformance/run.py target/release/saccade path/to/saccade-blood

Exits with 0 when every program passes every case, 1 when a case fails and 2 when the cases or
programs cannot be used. A case listed in known-gaps.json for a program of that file name may fail,
but must be removed from the list once it passes. See conformance/README.md for the case format.
"""

from __future__ import annotations

import argparse
import difflib
import json
import os
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

CASES = Path(__file__).resolve().parent / "cases"
KNOWN_GAPS = Path(__file__).resolve().parent / "known-gaps.json"
TIMEOUT_SECONDS = 20


def load_cases(only: str) -> list[tuple[str, dict, Path]]:
    cases = []
    for path in sorted(CASES.glob("*/*/case.json")):
        name = path.parent.relative_to(CASES).as_posix()
        if only not in name:
            continue
        case = json.loads(path.read_text(encoding="utf-8"))
        unknown = set(case) - {"protects", "args", "expect", "never_contains"}
        if unknown or not {"protects", "args", "expect"} <= set(case):
            raise ValueError(f"{name}: case.json has missing or unknown fields {sorted(unknown)}")
        if len(case["expect"]) != 1 or not set(case["expect"]) <= {"json", "text", "error"}:
            raise ValueError(f"{name}: expect needs exactly one of json, text or error")
        cases.append((name, case, path.parent))
    return cases


def pretty(value: object) -> list[str]:
    text = value if isinstance(value, str) else json.dumps(value, indent=2, ensure_ascii=False)
    return text.splitlines()


def check(program: Path, case: dict, folder: Path) -> str | None:
    """Return None when the case passes, or a description of the problem."""
    try:
        done = subprocess.run(
            [str(program), *case["args"]],
            cwd=folder,
            capture_output=True,
            timeout=TIMEOUT_SECONDS,
            check=False,
        )
        stdout, stderr = done.stdout.decode("utf-8"), done.stderr.decode("utf-8")
    except subprocess.TimeoutExpired:
        return f"did not finish within {TIMEOUT_SECONDS} seconds"
    except UnicodeDecodeError:
        return "output is not valid UTF-8"

    # Checked before anything is printed, so a leaked test secret is named, not echoed.
    for number, secret in enumerate(case.get("never_contains", []), start=1):
        if secret in stdout or secret in stderr:
            return f"LEAK: output contains forbidden text number {number}"

    kind, wanted = next(iter(case["expect"].items()))
    if kind == "error":
        if done.returncode == 0:
            return f"expected error {wanted}, but the command succeeded"
        if not stderr.startswith(f"error: {wanted}: "):
            return f"expected error {wanted}, got: {stderr.strip()[:300]}"
        return "an error must not print a result" if stdout.strip() else None

    if done.returncode != 0:
        return f"exit code {done.returncode}: {stderr.strip()[:300]}"
    found: object = stdout.removesuffix("\n")
    if kind == "json":
        try:
            found = json.loads(stdout)
        except ValueError:
            return "output is not valid JSON"
    # Compared as JSON text so that true and 1, or 1 and 1.0, are not treated as equal.
    if json.dumps(found, sort_keys=True) == json.dumps(wanted, sort_keys=True):
        return None
    lines = difflib.unified_diff(pretty(wanted), pretty(found), "expected", "found", lineterm="")
    return "different result\n" + "\n".join(f"      {line}" for line in lines)


def main() -> int:
    parser = argparse.ArgumentParser(description="Run the shared Saccade test cases.")
    parser.add_argument("programs", nargs="+", type=Path)
    parser.add_argument("--only", default="", help="run only cases whose name contains this text")
    options = parser.parse_args()

    programs = [program.resolve() for program in options.programs]
    for program in programs:
        if not (program.is_file() and os.access(program, os.X_OK)):
            print(f"not a program: {program}", file=sys.stderr)
            return 2
    try:
        cases = load_cases(options.only)
        all_gaps = json.loads(KNOWN_GAPS.read_text(encoding="utf-8"))
    except (ValueError, OSError) as error:
        print(f"cannot read the cases: {error}", file=sys.stderr)
        return 2
    if not cases:
        print("no cases found", file=sys.stderr)
        return 2

    failed = False
    for program in programs:
        with ThreadPoolExecutor(max_workers=min(4, os.cpu_count() or 1)) as pool:
            problems = list(pool.map(lambda item: check(program, item[1], item[2]), cases))
        print(f"{program}")
        gaps = all_gaps.get(program.name, {})
        for (name, case, _), problem in zip(cases, problems):
            if name in gaps and problem and not problem.startswith("LEAK"):
                print(f"  known gap {name}: {gaps[name]}")
            elif name in gaps and not problem:
                failed = True
                print(f"  FIXED {name}: remove it from known-gaps.json")
            elif problem:
                failed = True
                print(f"  FAIL {name}: {case['protects']}\n    {problem}")
        print(f"  {problems.count(None)} of {len(cases)} cases passed")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
