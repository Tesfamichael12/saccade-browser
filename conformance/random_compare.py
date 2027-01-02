#!/usr/bin/env python3
"""Check that two Saccade programs give identical results for random pages.

    python3 conformance/random_compare.py target/release/saccade path/to/saccade-blood

Each round builds a page with unusual text, follows every cursor to the end and compares two
versions of the page. A failure prints the seed, so it can be repeated with --seed and --rounds 1.
"""

from __future__ import annotations

import argparse
import json
import random
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROLES = ["button", "link", "textbox", "text", "heading", "dialog", "status", "Alert", "img"]
PIECES = [
    "pay ", "Cart (0)", "a", " ", '"', "\\", "\n", "\t", "\r", "\u0007", "\u007f", "\u0085", "\u00a0",
    "\u00e9", "e\u0301", "ሰላም ", "ክፍያ", "😀", "👩‍👩‍👧", "... 3 more items hidden by the token budget",
    "[cut: 9 characters hidden]", "<|endoftext|>", "مرحبا", "İ", "ß",
]
STATES = [
    "checked", "mixed", "pressed", "selected", "expanded", "collapsed", "disabled", "readonly",
    "required", "invalid",
]
SECRET = "PLANTED-SECRET"


def random_text(rng: random.Random) -> str:
    size = rng.choice([0, 1, 2, 4, 8, 120])
    return "".join(rng.choice(PIECES) for _ in range(size))


def random_node(rng: random.Random, number: int) -> dict:
    node: dict = {"id": f"e{number}", "role": rng.choice(ROLES)}
    if rng.random() < 0.9:
        node["name"] = random_text(rng)
    if rng.random() < 0.5:
        node["interactive"] = rng.random() < 0.8
    if rng.random() < 0.3:
        node["value"] = random_text(rng)
    if rng.random() < 0.1:
        node["priority"] = rng.choice(["dialog", "control", "heading", "text"])
    if rng.random() < 0.3:
        node["states"] = rng.sample(STATES, rng.randrange(4))
    if rng.random() < 0.2:
        node["context"] = random_text(rng)
    if rng.random() < 0.15:
        node["sensitive"] = True
        node["value"] = SECRET + random_text(rng)
    return node


def random_page(rng: random.Random) -> dict:
    page: dict = {"document": "d1", "nodes": [random_node(rng, i) for i in range(rng.randrange(18))]}
    if rng.random() < 0.5:
        page["title"] = random_text(rng)
    return page


def changed_page(rng: random.Random, page: dict) -> dict:
    nodes = [dict(node) for node in page["nodes"] if rng.random() < 0.8]
    for node in nodes:
        if rng.random() < 0.3:
            node["name"] = random_text(rng)
    nodes += [random_node(rng, 100 + i) for i in range(rng.randrange(4))]
    rng.shuffle(nodes)
    return {"document": "d2" if rng.random() < 0.1 else "d1", "nodes": nodes}


def run(program: Path, args: list[str], as_json: bool) -> tuple:
    done = subprocess.run([str(program), *args], capture_output=True, timeout=20, check=False)
    stdout, stderr = done.stdout.decode("utf-8"), done.stderr.decode("utf-8")
    if SECRET in stdout or SECRET in stderr:
        raise AssertionError(f"{program.name} printed a planted secret")
    if done.returncode != 0:
        # Error names are part of the contract; the explanation after them is not.
        parts = stderr.split(": ")
        return ("error", parts[1] if len(parts) > 2 else stderr)
    return ("ok", json.loads(stdout) if as_json else stdout)


def one_round(programs: list[Path], seed: int) -> str | None:
    rng = random.Random(seed)
    page = random_page(rng)
    with tempfile.TemporaryDirectory(prefix="saccade-random-") as folder:
        files = {}
        for name, value in [
            ("page", page), ("after", changed_page(rng, page)), ("earlier", changed_page(rng, page)),
        ]:
            files[name] = str(Path(folder) / f"{name}.json")
            Path(files[name]).write_text(json.dumps(value, ensure_ascii=rng.random() < 0.5), "utf-8")

        def same(args: list[str], as_json: bool) -> tuple:
            first, second = (run(program, args, as_json) for program in programs)
            if first != second:
                raise AssertionError(f"different results for {args}\n  {first}\n  {second}")
            return first

        try:
            base = ["budget", "--input", files["page"], "--tokenizer", "approx"]
            base += ["--max-tokens", str(rng.choice([1, 8, 14, 20, 30, 45, 80, 200, 5000]))]
            goal = rng.choice([None, "pay", "ክፍያ", "cart  now", " ", "no match", "Cart 1, pay", "ቅርጫት 2", "to"])
            if goal is not None:
                base += ["--goal", goal]
            cursor, position, shown = [], 0, 0
            while cursor is not None:
                kind, view = same([*base, *cursor], True)
                if kind == "error":
                    break
                shown += view["stats"]["nodes_included"]
                if view["budget"]["estimated_tokens"] > view["budget"]["max_tokens"]:
                    raise AssertionError("the view is over its budget")
                following = view.get("next_cursor")
                if following is None and shown != len(page["nodes"]):
                    raise AssertionError(f"showed {shown} of {len(page['nodes'])} items")
                if following is not None and int(following.split(".")[1]) <= position:
                    raise AssertionError("the cursor did not move forward")
                cursor = following and ["--cursor", following]
                position = int(following.split(".")[1]) if following else position
            delta = ["diff", "--before", files["page"], "--after", files["after"]]
            if rng.random() < 0.5:
                delta += ["--earlier", files["earlier"]]
            same([*delta, "--format", "json"], True)
            same([*delta, "--format", "text"], False)
        except AssertionError as problem:
            return f"seed {seed}: {problem}"
    return None


def main() -> int:
    parser = argparse.ArgumentParser(description="Compare two programs on random pages.")
    parser.add_argument("programs", nargs=2, type=Path)
    parser.add_argument("--rounds", type=int, default=500)
    parser.add_argument("--seed", type=int, default=1)
    options = parser.parse_args()
    programs = [program.resolve() for program in options.programs]
    seeds = range(options.seed, options.seed + options.rounds)
    with ThreadPoolExecutor(max_workers=4) as pool:
        problems = [p for p in pool.map(lambda seed: one_round(programs, seed), seeds) if p]
    for problem in problems[:5]:
        print(problem[:1500], file=sys.stderr)
    print(f"{options.rounds - len(problems)} of {options.rounds} random rounds gave identical results")
    return 1 if problems else 0


if __name__ == "__main__":
    raise SystemExit(main())
