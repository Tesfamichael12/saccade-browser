#!/usr/bin/env python3
"""Make brand/demo.mp4 from a real run of examples/demo.sh. Needs Chrome and ffmpeg.

The text and the time of every command are recorded. Only the pauses for reading are added.
"""
import concurrent.futures
import html
import os
import pathlib
import re
import shutil
import subprocess
import tempfile
import time

BRAND = pathlib.Path(__file__).resolve().parent
COLOURS = {"1;33": "#fca311", "1": "#ffffff"}
STYLE = """body{margin:0;background:#14213d;color:#c9d5ea;width:1280px;height:720px;overflow:hidden}
pre{margin:0;padding:34px 44px;font:18px/24px 'Noto Sans Mono','DejaVu Sans Mono',monospace;white-space:pre-wrap;word-break:break-all}"""


def record():
    """Every line of the demo with the second when it appeared."""
    run = subprocess.Popen([BRAND.parent / "examples/demo.sh"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, env={**os.environ, "DEMO_PAUSE": "0"})
    start, lines = time.monotonic(), []
    for line in run.stdout:
        line = re.sub(r"/tmp/tmp\.\w+/", "/tmp/", line.rstrip("\n"))
        lines.append((time.monotonic() - start, line))
    if run.wait():
        raise SystemExit("the demo failed")
    return lines


def paint(line):
    parts = re.split(r"\x1b\[([\d;]+)m", line)
    text = html.escape(parts[0])
    for code, part in zip(parts[1::2], parts[2::2]):
        text += f'<b style="color:{COLOURS[code]}">{html.escape(part)}</b>' if code in COLOURS else html.escape(part)
    return text


def scenes(lines):
    """Screens with their seconds. Every part of the demo starts on an empty screen."""
    screen, result = [], []
    for index, (at, line) in enumerate(lines):
        if "== " in line and "\x1b[1;33m" in line:
            screen = []
        if not screen and not line:
            continue
        screen.append(line)
        last = index + 1 == len(lines)
        wait = 0 if last else lines[index + 1][0] - at
        ends = last or "\x1b[1;33m" in next((text for _, text in lines[index + 1:] if text), "")
        if ends and line or line.startswith("\x1b[1m$") or wait > 0.3:
            words = sum(len(text.split()) for text in screen)
            result.append((list(screen), max(wait, min(8, 2 + words / 18) if ends else 1.0)))
    return result


def main():
    browser = shutil.which("google-chrome-stable") or shutil.which("google-chrome") or shutil.which("chromium")
    parts = scenes(record())
    with tempfile.TemporaryDirectory() as folder:
        def picture(job):
            number, (screen, _) = job
            page = pathlib.Path(folder, f"{number:03}.html")
            page.write_text(f"<!DOCTYPE html><meta charset=utf-8><style>{STYLE}</style><pre>" + "\n".join(map(paint, screen)) + "</pre>", "utf-8")
            subprocess.run([browser, "--headless=new", f"--user-data-dir={folder}/profile-{number}", "--window-size=1280,720", "--hide-scrollbars", f"--screenshot={page.with_suffix('.png')}", page.as_uri()],
                           check=True, capture_output=True, timeout=60)

        with concurrent.futures.ThreadPoolExecutor(4) as pool:
            list(pool.map(picture, enumerate(parts)))
        plan = "".join(f"file '{number:03}.png'\nduration {seconds:.2f}\n" for number, (_, seconds) in enumerate(parts))
        plan += f"file '{len(parts) - 1:03}.png'\n"
        pathlib.Path(folder, "plan.txt").write_text(plan)
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "concat", "-i", f"{folder}/plan.txt", "-vf", "fps=10,crop=1280:720:0:0,format=yuv420p",
                        "-c:v", "libx264", "-crf", "24", "-movflags", "+faststart", BRAND / "demo.mp4"], check=True)
    print(f"saved brand/demo.mp4: {len(parts)} screens, {sum(seconds for _, seconds in parts):.0f} seconds")


if __name__ == "__main__":
    main()
