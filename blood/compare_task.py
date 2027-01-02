#!/usr/bin/env python3
"""Time one complete job in both programs, and how much of it is our own code.

Usage: python3 blood/compare_task.py RUST BLOOD [--runs 20] [--output FILE]

The job is `look`: start Chrome, load a page from this computer, read it and print a short view.
The programs take turns, and every output is compared first. `view` does the same work on a saved
page without Chrome, so it shows the part that the language can change. Blood cannot click or
replay, so no longer task can be compared.
"""

import argparse
import functools
import http.server
import json
import os
import pathlib
import statistics
import subprocess
import tempfile
import threading
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent


class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass


def measure(command):
    """Seconds, peak memory of this program in kB, and its output."""
    with tempfile.TemporaryFile() as output:
        started = time.perf_counter()
        child = subprocess.Popen(command, stdout=output, stderr=subprocess.DEVNULL)
        _, status, used = os.wait4(child.pid, 0)
        seconds = time.perf_counter() - started
        child.returncode = os.waitstatus_to_exitcode(status)
        if child.returncode:
            raise SystemExit(f"{command} failed")
        output.seek(0)
        return seconds, used.ru_maxrss, output.read()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("rust")
    parser.add_argument("blood")
    parser.add_argument("--runs", type=int, default=20)
    parser.add_argument("--output")
    options = parser.parse_args()
    programs = {"rust": os.path.abspath(options.rust), "blood": os.path.abspath(options.blood)}

    handler = functools.partial(Quiet, directory=str(ROOT / "bench" / "pages"))
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()

    results = {"load_before": os.getloadavg(), "runs": options.runs, "pages": {}}
    with tempfile.TemporaryDirectory() as folder:
        for page in ["shop-en.html", "article-am.html"]:
            address = f"http://127.0.0.1:{server.server_port}/{page}"
            sample = os.path.join(folder, page + ".json")
            subprocess.run([programs["rust"], "look", address, "--save-sample", sample],
                           check=True, stdout=subprocess.DEVNULL)
            jobs = {
                "look": lambda program: [program, "look", address],
                "view": lambda program: [program, "view", "--input", sample],
                "start": lambda program: [program, "--version" if program == programs["rust"] else "version"],
            }
            times = {job: {name: [] for name in programs} for job in jobs}
            memory = {name: 0 for name in programs}
            for number in range(options.runs + 1):
                for job, command in jobs.items():
                    order = list(programs) if number % 2 else list(programs)[::-1]
                    outputs = {}
                    for name in order:
                        seconds, peak, outputs[name] = measure(command(programs[name]))
                        if number:  # the first round only warms up
                            times[job][name].append(seconds * 1000)
                            if job == "view":
                                memory[name] = max(memory[name], peak)
                    if job != "start" and outputs["rust"] != outputs["blood"]:
                        raise SystemExit(f"{job} {page}: the outputs differ")
            results["pages"][page] = {"milliseconds": times, "peak_memory_kb_of_view": memory}
            print(page)
            for job in jobs:
                for name in programs:
                    low, middle, high = statistics.quantiles(times[job][name], n=4)
                    print(f"  {job:6} {name:6} median {middle:8.1f} ms   middle half {low:.1f} to {high:.1f}")
            print(f"  peak memory of view: {memory} kB")
    results["load_after"] = os.getloadavg()
    results["program_bytes"] = {name: os.path.getsize(path) for name, path in programs.items()}
    print("program size:", results["program_bytes"], "  load:", results["load_before"], results["load_after"])
    if options.output:
        pathlib.Path(options.output).write_text(json.dumps(results, indent=1) + "\n")


if __name__ == "__main__":
    main()
