#!/usr/bin/env python3
"""Check that both programs read real pages in Chrome alike, and that failures end cleanly.

Usage: python3 blood/compare_look.py RUST BLOOD

It serves bench/pages and some awkward pages on this computer only. Each program gets its own
folder for temporary files, so a browser or profile that is left behind is noticed.
"""

import argparse
import http.server
import json
import os
import pathlib
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time

PAGES = pathlib.Path(__file__).resolve().parent.parent / "bench" / "pages"

AWKWARD = {
    "/empty": "<title>Nothing</title>",
    "/login": """<title>Login</title><form><label>Name <input value="Abebe"></label>
        <label>Password <input type="password" value="secret-1"></label>
        <label>Code <input autocomplete="one-time-code" value="secret-2"></label>
        <label>Card <input autocomplete="cc-number" value="secret-3"></label>
        <label>Hidden letters <input style="-webkit-text-security:disc" value="secret-4"></label>
        <div><textarea autocomplete="current-password">secret-5</textarea></div>
        <button>Sign in</button></form>""",
    "/states": """<title>States</title><input type="checkbox" checked aria-label="A">
        <button aria-pressed="mixed">B</button><button aria-expanded="false">C</button>
        <button disabled>D</button><input required aria-label="E"><input readonly value="5" aria-label="F">
        <select aria-label="G"><option>one<option selected>two</select><input type="range" value="7" aria-label="H">
        <div contenteditable>write here</div><div onclick="1" style="cursor:pointer">I <span>J</span></div>
        <input aria-invalid="true" aria-label="K"><details><summary>L</summary>M</details>""",
    "/hidden": """<title>Hidden</title><p style="display:none">a</p><p style="visibility:hidden">b</p>
        <p aria-hidden="true">c</p><div inert><button>d</button></div><p style="opacity:0">e</p>
        <canvas width="200" height="100"></canvas><img width="50" height="50" alt="picture"><p>f</p>""",
    "/late": """<title>Late</title><p>first</p><script>
        setTimeout(() => document.body.append(Object.assign(document.createElement('button'), {textContent: 'late'})), 300)
        fetch('/slow').then(r => r.text()).then(t => document.body.append(t))</script>""",
    "/slow": "answer after one second",
    "/moves": "<title>Old</title><script>location.replace('/empty')</script>",
    "/dialog": "<title>Dialog</title><script>alert('stop')</script><p>after the dialog</p>",
    "/modal": "<title>Modal</title><button>behind</button><dialog id=d>Accept? <button>Yes</button></dialog><script>d.showModal()</script>",
    "/frames": """<title>Frames</title><h1>Outside</h1><iframe src="/states"></iframe>
        <iframe src="http://localhost:PORT/login"></iframe><iframe srcdoc="<button>inside</button>"></iframe>""",
    "/restless": "<title>Restless</title><p id=p>x</p><script>setInterval(() => p.append('.'), 2000); setInterval(() => p.title = Math.random(), 50)</script>",
    "/shadow": """<title>Shadow</title><div id=h></div><script>
        h.attachShadow({mode: 'open'}).innerHTML = '<button>in shadow</button>'</script>""",
}


class Handler(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *args):
        super().__init__(*args, directory=str(PAGES))

    def do_GET(self):
        if self.path == "/hang":
            STOP.wait(60)
            return
        if self.path not in AWKWARD:
            return super().do_GET()
        if self.path == "/slow":
            time.sleep(1)
        body = AWKWARD[self.path].replace("PORT", str(self.server.server_port)).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


STOP = threading.Event()


def browsers(folder):
    """Processes whose command names this folder. Only ours do."""
    found = []
    for entry in pathlib.Path("/proc").iterdir():
        if entry.name.isdigit() and int(entry.name) != os.getpid():
            try:
                if folder.encode() in (entry / "cmdline").read_bytes():
                    found.append(int(entry.name))
            except OSError:
                pass
    return found


def start(program, folder, *args):
    return subprocess.Popen([program, "look", *args], stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                            text=True, env={**os.environ, "TMPDIR": folder})


def finish(process, folder):
    """Output of a program, and what it left behind."""
    try:
        out, err = process.communicate(timeout=50)
    except subprocess.TimeoutExpired:
        process.kill()
        process.communicate()
        return None, "hung", "hung"
    for _ in range(40):
        left = browsers(folder) + os.listdir(folder)
        if not left:
            break
        time.sleep(0.05)
    return process.returncode, out, err + (f"LEFT BEHIND: {left}" if left else "")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("rust")
    parser.add_argument("blood")
    args = parser.parse_args()
    programs = {"rust": os.path.abspath(args.rust), "blood": os.path.abspath(args.blood)}

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{server.server_port}"
    with tempfile.TemporaryDirectory() as folder:
        folders = {name: os.path.join(folder, name) for name in programs}
        for path in folders.values():
            os.mkdir(path)

        def run_both(options):
            running = {name: start(programs[name], folders[name], *options) for name in programs}
            results = []
            for name, process in running.items():
                code, out, err = finish(process, folders[name])
                # The programs lay out JSON differently. Only its content has to be the same.
                results.append((code, json.loads(out) if out.startswith("{") else out, err))
            return results

        different = count = 0
        cases = [[f"{base}/{page.name}"] for page in sorted(PAGES.glob("*.html"))]
        cases += [[base + path] for path in AWKWARD if path != "/slow"]
        cases += [case + ["--full", "--format", "json"] for case in cases]
        cases += [[f"{base}/shop-en.html", "--goal", "Notebook 7", "--max-tokens", "60"]]
        cases += [
            [f"{base}/missing"],
            [f"{base}/hang", "--timeout", "2"],
            ["http://127.0.0.1:9/"],
            ["http://name.invalid/"],
            ["http://"],
            ["file:///does/not/exist"],
            [base, "--browser", "/does/not/exist"],
            [base, "--browser", "/bin/true"],
        ]
        for case in cases:
            rust, blood = run_both(case)
            count += 1
            clean = "LEFT BEHIND" not in rust[2] + blood[2] and None not in (rust[0], blood[0])
            leak = any(f"secret-{n}" in str(text) for result in (rust, blood) for text in result[1:] for n in range(1, 6))
            if rust != blood or not clean or leak:
                different += 1
                print(f"DIFFERENT {' '.join(case)}\n  rust:  {rust}\n  blood: {blood}"[:3000])
        print(f"{count - different} of {count} pages and errors are the same")

        for what in ("the browser is killed", "Ctrl+C", "terminate"):
            for name in programs:
                process = start(programs[name], folders[name], f"{base}/hang")
                time.sleep(1.5)
                started = time.monotonic()
                pids = browsers(folders[name])
                if what == "the browser is killed":
                    main_process = [pid for pid in pids
                                    if pid != process.pid and b"--type=" not in pathlib.Path(f"/proc/{pid}/cmdline").read_bytes()]
                    for pid in main_process:
                        os.kill(pid, signal.SIGKILL)
                else:
                    process.send_signal(signal.SIGINT if what == "Ctrl+C" else signal.SIGTERM)
                code, _, err = finish(process, folders[name])
                for left in pathlib.Path(folders[name]).iterdir():
                    shutil.rmtree(left)
                seconds = time.monotonic() - started
                good = code not in (None, 0) and "LEFT BEHIND" not in err and seconds < 10
                different += not good
                print(f"{what}, {name}: {'ok' if good else 'WRONG'} after {seconds:.1f} s, exit {code}, {err.strip()}")
    STOP.set()
    server.shutdown()
    sys.exit(different > 0)


if __name__ == "__main__":
    main()
