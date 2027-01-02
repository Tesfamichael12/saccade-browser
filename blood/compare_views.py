#!/usr/bin/env python3
"""Check that the Rust and Blood versions show the same view of a saved page.

Usage: python3 blood/compare_views.py RUST_PROGRAM BLOOD_PROGRAM [--rounds 1500] [--seed N] [--samples FOLDER]

It takes the saved pages of the shared cases (and *.json of --samples), damages them at random and
runs `view` with random options. A difference prints its seed; repeat it with --seed N --rounds 1.
"""

import argparse
import copy
import json
import os
import random
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ROLES = ["StaticText", "button", "link", "textbox", "combobox", "listbox", "option", "checkbox", "Iframe", "generic", "none",
         "row", "listitem", "cell", "article", "paragraph", "LabelText", "heading", "dialog", "alertdialog", "alert",
         "status", "log", "progressbar", "image", "img", "InlineTextBox", "LineBreak", "Date", "ColorWell", "PopUpButton",
         "main", "RootWebArea", "MenuListPopup", "WebArea Übung-1", "", "DisclosureTriangle", "menuitem", "group"]
NAMES = ["", " ", "Pay", "Pay here", "Add", "50 birr", "ግዛ", "  two   words\n", "•", "…", "a\u00a0b", "\u2003x\u3000", "½",
         "Parts of a page", "long text " * 30, "ሰላም ለዓለም " * 12, '"quoted" \\', "\u0085\u0007", "👍", "e1 button", "\u0301", "1\u00b2", "ⓐ"]
TAGS = ["DIV", "SPAN", "#text", "BUTTON", "INPUT", "CANVAS", "LABEL", "BODY", "SCRIPT", "SELECT", "A", "P", "IFRAME"]
STATES = ["checked", "mixed", "pressed", "selected", "expanded", "collapsed", "disabled", "readonly", "required", "invalid"]
ADDRESSES = ["", "about:blank", "http://u:p@host:80/a?b#c", "https://x?y@z", "https://a@b@c/", "http://ሱቅ.et/", "x://"]


def damage(rng: random.Random, page: dict) -> None:
    for _ in range(rng.choice([0, 1, 2, 5, 20, 80])):
        frame = rng.choice(page["frames"])
        ax, dom = frame.get("ax", []), frame.get("dom", [])
        node = rng.choice(ax) if ax else {}
        place = rng.choice(dom) if dom else {}
        elements = [one["element"] for one in dom] or [1]
        match rng.randrange(22):
            case 0 | 1: node["role"] = rng.choice(ROLES)
            case 2 | 3: node["name"] = rng.choice(NAMES)
            case 4: node["value"] = rng.choice([None, *NAMES])
            case 5: node[rng.choice(["ignored", "focusable", "editable"])] = rng.random() < 0.5
            case 6: node["modal"] = rng.random() < 0.7
            case 7: node["states"] = [rng.choice(STATES) for _ in range(rng.randrange(4))]
            case 8: node["element"] = rng.choice([None, 999999, *elements[:50]])
            case 9: node["children"] = [rng.randrange(len(ax) + 2) for _ in range(rng.randrange(5))]
            case 10: ax and rng.choice(ax).setdefault("children", []).append(rng.randrange(len(ax)))
            case 11: place["text"] = rng.choice(NAMES)
            case 12 | 13: place[rng.choice(["visible", "inline", "clickable", "inert", "required", "sensitive"])] = rng.random() < 0.6
            case 14: place["tag"] = rng.choice(TAGS)
            case 15: place["parent"] = rng.choice([None, 0, rng.randrange(len(dom) + 1)])
            case 16: place and place.update(element=rng.choice(elements))
            case 17: page["title"], page["url"] = rng.choice(NAMES), rng.choice(ADDRESSES) + "x" * rng.choice([0, 0, 300])
            case 18: frame["url"], frame["readable"] = rng.choice(ADDRESSES), rng.random() < 0.8
            case 19: frame["parent"], frame["owner"] = rng.choice([None, *range(len(page["frames"]))]), rng.choice([None, *elements])
            case 20: len(page["frames"]) < 20 and page["frames"].append(copy.deepcopy(rng.choice(page["frames"])))
            case 21:
                if len(ax) > 1:
                    ax.append({"role": "StaticText", "name": rng.choice(NAMES), "element": rng.choice(elements)})
                    rng.choice(ax).setdefault("children", []).append(len(ax) - 1)


def options_of(rng: random.Random) -> list[str]:
    options = [] if rng.random() < 0.5 else ["--tokenizer", "approx"]
    if rng.random() < 0.4:
        options.append("--full")
    else:
        options += ["--max-tokens", str(rng.choice([0, 1, 5, 12, 20, 30, 45, 60, 100, 300, 800]))]
        if rng.random() < 0.5:
            options += ["--goal", rng.choice(["pay", "ግዛ", "Notebook 2", " ", "create account", "to"])]
    if rng.random() < 0.15:
        options += ["--at", rng.choice(["e1", "e3", "e7", "f1/e1", "f1/e2", "e999", "x"])]
    if rng.random() < 0.3:
        options += ["--format", "json"]
    return options


def run(program: str, options: list[str], page: bytes) -> tuple:
    done = subprocess.run([program, "view", *options], input=page, capture_output=True, timeout=30, check=False)
    if done.returncode:
        # Error names are part of the contract, and so is the smallest limit that works.
        text = done.stderr.decode()
        return "error", text.split(": ")[1:2], [word for word in text.split() if word.isdigit()]
    return "ok", json.loads(done.stdout) if "json" in options else done.stdout.decode()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("rust")
    parser.add_argument("blood")
    parser.add_argument("--rounds", type=int, default=1500)
    parser.add_argument("--seed", type=int, default=random.randrange(10 ** 9))
    parser.add_argument("--samples", type=Path)
    settings = parser.parse_args()
    paths = sorted(ROOT.glob("conformance/cases/view/*/input.json"))
    paths += sorted(settings.samples.glob("*.json")) if settings.samples else []
    samples = [json.loads(path.read_text("utf-8")) for path in paths]

    def one(seed: int) -> tuple:
        rng = random.Random(seed)
        page = copy.deepcopy(rng.choice(samples))
        damage(rng, page)
        options, data = options_of(rng), json.dumps(page).encode()
        return seed, options, run(settings.rust, options, data), run(settings.blood, options, data)

    wrong = errors = 0
    with ThreadPoolExecutor(min(6, os.cpu_count() or 1)) as pool:
        for seed, options, rust, blood in pool.map(one, range(settings.seed, settings.seed + settings.rounds)):
            errors += rust[0] == "error"
            if rust != blood:
                wrong += 1
                if wrong <= 5:
                    print(f"seed {seed} {options}\n  Rust:  {str(rust)[:1500]}\n  Blood: {str(blood)[:1500]}")
    total = settings.rounds
    print(f"{total - wrong} of {total} views are the same, {errors} of them errors ({len(samples)} saved pages, first seed {settings.seed})")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
