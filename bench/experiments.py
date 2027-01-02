#!/usr/bin/env python3
"""Experiments for the research questions in docs/research.md.

  languages   Q4: what the same pages cost in English and Amharic
  replay      Q6: record the ten tasks once and replay each several times without a network
  stability   repeat the shop task many times and look for crashes and leftovers
  data        what the data modes save on five public websites (uses the internet)
  background  addresses that the browser contacts by itself while a local page is open

Build first: cargo build --release --examples --bins
"""

import argparse
import collections
import concurrent.futures
import json
import os
import pathlib
import re
import shutil
import statistics
import subprocess
import tempfile
import time

import compare

ROOT = compare.ROOT
SACCADE = str(ROOT / "target/release/saccade")
TASKS = json.loads((compare.BENCH / "tasks.json").read_text())["tasks"]


def saccade(*args, **more):
    return subprocess.run([SACCADE, *map(str, args)], capture_output=True, text=True, timeout=120, **more)


def step_file(task, folder):
    """A benchmark task as a step file, with every expected result."""
    steps = []
    for step in task["steps"]:
        if step["do"] == "scroll":
            steps += [{"scroll": "down"}] * step["times"]
        elif step["do"] != "read":
            target = {"role": step["role"], "name": step["name"]}
            near = step.get("row") or step.get("item") or step.get("frame")
            if near:
                target["in"] = near
            made = {step["do"]: target, **{key: step[key] for key in ("value", "option") if key in step}}
            if step.get("then"):
                made["expect"] = {"contains": step["then"]}
            steps.append(made)
    path = pathlib.Path(folder) / f"{task['id']}.json"
    path.write_text(json.dumps(steps, ensure_ascii=False), "utf-8")
    return path


def languages(_):
    site, rows = compare.Site(), []
    for name in ("shop", "form", "article"):
        views = []
        for language in ("en", "am"):
            address = f"{site.address}{name}-{language}.html"
            views.append(saccade("look", address, "--full").stdout)
            views.append(saccade("look", address, "--max-tokens", 500).stdout)
        rows.append((name, views))
    site.close()
    counter = ROOT / "target/release/examples/count_tokens"
    texts = [view for _, views in rows for view in views]
    counts = json.loads(subprocess.run([counter], input=json.dumps(texts), capture_output=True, text=True, check=True).stdout)
    items = [sum(line[:1] == "e" for line in view.splitlines()) for view in texts]
    result = []
    for index, (name, _) in enumerate(rows):
        full_en, small_en, full_am, small_am = range(index * 4, index * 4 + 4)
        result.append({"page": name, "characters": [len(texts[full_en]), len(texts[full_am])],
                       "cl100k_base": [counts[full_en][0], counts[full_am][0]], "o200k_base": [counts[full_en][1], counts[full_am][1]],
                       "items": [items[full_en], items[full_am]], "items_in_500_tokens": [items[small_en], items[small_am]]})
    print("| Page | Characters en / am | cl100k_base | o200k_base | Items shown in 500 tokens |\n|---|---:|---:|---:|---:|")
    for row in result:
        ratio = lambda key: f"{row[key][0]:,} / {row[key][1]:,} ({row[key][1] / row[key][0]:.2f}x)"
        print(f"| {row['page']} | {ratio('characters')} | {ratio('cl100k_base')} | {ratio('o200k_base')} | "
              f"{row['items_in_500_tokens'][0]} / {row['items_in_500_tokens'][1]} of {row['items'][0]} |")
    return result


def replay(options):
    folder = tempfile.mkdtemp(prefix="saccade-replay-")
    site = compare.Site()

    def record(task):
        trace = f"{folder}/{task['id']}.trace"
        done = saccade("trace", "record", trace, f"{site.address}{task['page']}", step_file(task, folder), "--allow-risky", "--data", "full")
        if done.returncode:
            raise SystemExit(f"{task['id']} was not recorded: {done.stdout}{done.stderr}")
        return task["id"], trace

    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        traces = dict(pool.map(record, TASKS))
        site.close()  # From here on, nothing could answer a request.
        jobs = [name for name in traces for _ in range(options.repeat)]
        runs = list(pool.map(lambda name: (name, json.loads(saccade("trace", "replay", traces[name], "--format", "json").stdout)), jobs))
    levels, causes = collections.defaultdict(collections.Counter), collections.Counter()
    for name, run in runs:
        levels[name][run["level"]] += 1
        causes.update(run["possible_causes"] if run["level"] != "exact" else [])
    print("| Task | Exact | Other |\n|---|---:|---|")
    for name, found in levels.items():
        print(f"| {name} | {found['exact']} of {options.repeat} | {dict((k, v) for k, v in found.items() if k != 'exact') or '-'} |")
    print("causes:", dict(causes) or "none")
    subprocess.run(["rm", "-r", folder], check=True)
    return {"levels": levels, "causes": causes}


def stability(options):
    site, temp = compare.Site(), tempfile.mkdtemp(prefix="saccade-stability-")
    task = next(task for task in TASKS if task["id"] == "shop-en")
    steps_folder = tempfile.mkdtemp(prefix="saccade-steps-")
    steps = step_file(task, steps_folder)
    env = {**os.environ, "TMPDIR": temp, "SACCADE_RUNTIME_DIR": f"{temp}/run"}
    os.mkdir(f"{temp}/run", 0o700)
    settings = pathlib.Path(temp, "saccade.toml")
    settings.write_text("confirm = []\n")

    def once(number):
        name, start = f"run-{number}", time.monotonic()
        for args in (["open", f"{site.address}{task['page']}", "--config", settings], ["run", steps], ["close"]):
            done = saccade(*args, "--session", name, env=env)
            if done.returncode:
                return f"{args[0]}: {done.stdout}{done.stderr}", 0
        return None, time.monotonic() - start

    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        runs = list(pool.map(once, range(options.repeat)))
    site.close()
    problems = [problem for problem, _ in runs if problem]
    left = [path.name for path in pathlib.Path(temp).iterdir() if path.name not in ("run", "saccade.toml")]
    # An empty lock file stays for each name, so that two programs never lock different files.
    left += [name for name in os.listdir(f"{temp}/run") if not name.endswith(".lock")]
    processes = subprocess.run(["pgrep", "-f", temp], capture_output=True, text=True).stdout.split()
    if not processes:
        shutil.rmtree(temp)
    shutil.rmtree(steps_folder)
    times = sorted(seconds for problem, seconds in runs if not problem)
    print(f"{len(times)} of {len(runs)} runs passed; files left: {left or 'none'}; processes left: {processes or 'none'}")
    print(f"seconds for one run, four at a time: median {statistics.median(times):.2f}, from {times[0]:.2f} to {times[-1]:.2f}")
    for problem in problems[:5]:
        print(problem)
    return {"passed": len(times), "runs": len(runs), "files_left": left, "processes_left": len(processes), "seconds": times}


WEBSITES = ["en.wikipedia.org/wiki/Addis_Ababa", "am.wikipedia.org", "www.bbc.com/amharic", "github.com/rust-lang/rust", "www.python.org"]


def loaded(run):
    """A page that stopped loading halfway must not look like saved data."""
    used = run["receipt"] and run["receipt"]["network"]
    return bool(used) and used["requests_open"] == 0 and used["requests_failed"] <= used["requests_started"] * 0.2


def data(options):
    def visit(job):
        number, (address, mode) = job
        name = f"data-{number}"
        opened = saccade("open", address, "--data", mode, "--session", name, "--timeout", 110)
        receipt = json.loads(saccade("receipt", "--format", "json", "--session", name).stdout) if not opened.returncode else None
        items = len(saccade("look", "--full", "--session", name).stdout.splitlines()) if receipt else 0
        saccade("close", "--session", name)
        return {"address": address, "mode": mode, "receipt": receipt, "items": items, "error": opened.stderr if opened.returncode else None}

    jobs = [(address, mode) for mode in ("full", "lite", "text") for address in WEBSITES for _ in range(options.repeat)]
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        runs = list(pool.map(visit, enumerate(jobs)))
    output_data(runs)
    return runs


def output_data(runs):
    print("| Website | full | lite | text | Items full / lite / text |\n|---|---:|---:|---:|---:|")
    for address in WEBSITES:
        cells, items = [], []
        for mode in ("full", "lite", "text"):
            good = [run for run in runs if run["address"] == address and run["mode"] == mode and loaded(run)]
            size = statistics.median(run["receipt"]["network"]["bytes_used"] for run in good) if good else None
            full = full if mode != "full" else size
            cells.append("incomplete" if size is None else f"{size / 1000:,.0f} kB" + (f" (-{100 - size / full * 100:.0f}%)" if mode != "full" and full else ""))
            items.append(f"{statistics.median(run['items'] for run in good):.0f}" if good else "-")
        print(f"| {address} | " + " | ".join(cells) + f" | {' / '.join(items)} |")
    for run in runs:
        if run["error"]:
            print(run["address"], run["mode"], run["error"].strip()[:200])


def background(_):
    folder, site = pathlib.Path(tempfile.mkdtemp(prefix="saccade-background-")), compare.Site()
    browser = shutil.which("google-chrome-stable") or shutil.which("google-chrome") or shutil.which("chromium")
    log, wrapper = folder / "net.json", folder / "browser"
    wrapper.write_text(f"#!/bin/sh\nexec '{browser}' '--log-net-log={log}' \"$@\"\n")
    wrapper.chmod(0o755)
    saccade("open", f"{site.address}shop-en.html", "--browser", wrapper, "--session", "background")
    saccade("open", f"{site.address}form-en.html", "--session", "background")
    form = next(task for task in TASKS if task["id"] == "form-en")
    done = saccade("run", step_file(form, folder), "--session", "background")
    if done.returncode:
        raise SystemExit(done.stdout + done.stderr)
    time.sleep(20)
    saccade("close", "--session", "background")
    site.close()
    text = log.read_text()
    found = sorted({address.split("?")[0] for address in re.findall(r'"url":"(https?://[^"]+)"', text)
                    if not re.match(r"https?://(localhost|127\.0\.0\.1)[:/]", address)})
    shutil.rmtree(folder)
    if "shop-en.html" not in text:
        raise SystemExit("the log does not even have our own page, so it proves nothing")
    print("contacted outside this computer:", ", ".join(found) or "nothing")
    return {"browser": subprocess.run([browser, "--version"], capture_output=True, text=True).stdout.strip(), "seconds": 20, "contacted": found}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("name", choices=["background", "data", "languages", "replay", "stability"])
    parser.add_argument("--repeat", type=int, default=10)
    options = parser.parse_args()
    result = globals()[options.name](options)
    output = compare.BENCH / f"results/{options.name}.json"
    output.parent.mkdir(exist_ok=True)
    output.write_text(json.dumps(result, ensure_ascii=False, indent=1) + "\n")
    print(f"saved {output.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
