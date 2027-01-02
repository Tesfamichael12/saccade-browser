#!/usr/bin/env python3
"""Let any AI that can run commands do the ten tasks with Saccade. Free, except for what the AI itself costs.

  bench/any_agent.py start --name "Claude Opus"     keep this running; Ctrl+C ends it and saves the result
  bench/any_agent.py task shop-en                   prints the task and the tools. Give this to the AI
  bench/any_agent.py use shop-en open '{"url": "http://..."}'      what the AI does; '-' reads the JSON from input
  bench/any_agent.py done shop-en "DONE ordered"    what the AI says at the end

The AI gets the same tool descriptions and replies as through MCP. The page decides whether a task succeeded,
not the AI. Use a new chat for each task, and do not let the AI read this folder: it contains the answers.
Steps that need a person's approval are approved automatically, and counted.
"""
import argparse
import http.server
import json
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request

import compare

RULES = ("You use a web browser through tools to do one task for a person. The pages are tests on this computer, so you may "
         "finish orders and forms. Do exactly what is asked and nothing more.")
TASKS = {task["id"]: task for task in json.loads((compare.BENCH / "tasks.json").read_text(encoding="utf-8"))["tasks"]}


class Run:
    """One task: its own pages and its own browser, which starts with the first call."""

    def __init__(self, task, saccade):
        self.task, self.site, self.lock = task, compare.Site(), threading.Lock()
        self.folder = tempfile.mkdtemp(prefix="saccade-agent-")
        self.mcp = compare.Mcp([saccade, "mcp"], {"SACCADE_RUNTIME_DIR": self.folder}, self.folder)
        self.started = self.ended = None
        self.errors, self.answer, self.result = 0, None, None

    def describe(self, program):
        tools = "\n\n".join(f"{tool['name']}: {tool.get('description', '')}\narguments: {json.dumps(tool['inputSchema'], ensure_ascii=False)}"
                            for tool in self.mcp.listed)
        name = self.task["id"]
        return (f"{RULES}\n\n{self.mcp.instructions}\n\n# Tools\n\n{tools}\n\n# How to use a tool\n\n{program} use {name} TOOL 'ARGUMENTS AS JSON'\n\n"
                f"# Task\n\nOpen {self.site.address}{self.task['page']} and do this: {self.task['ask']}\n\n"
                f"When you are finished, or cannot finish:\n{program} done {name} 'DONE or FAILED, and one line about it'")

    def use(self, tool, arguments):
        if self.answer is not None:
            return "error: this task has ended"
        self.started = self.started or time.monotonic()
        before = len(self.mcp.replies)
        try:
            text, good = self.mcp.call(tool, **arguments)
        except (compare.Failed, TypeError, OSError) as problem:
            text, good = f"error: {problem}", False
        if len(self.mcp.replies) == before:
            self.mcp.replies.append(text)
        self.errors += not good
        self.ended = time.monotonic()
        return text or "(no text)"

    def end(self, answer):
        if self.result is None:
            self.answer = answer
            success = self.site.success(self.task["success"])
            self.result = {"task": self.task["id"], "success": success, "answer": answer, "calls": len(self.mcp.replies), "errors": self.errors,
                           "approvals": self.mcp.approvals, "seconds": round(self.ended - self.started, 1) if self.started else 0,
                           "texts": [self.mcp.tools, "\n".join(self.mcp.arguments), *self.mcp.replies]}
            self.mcp.close()
            self.site.close()
            shutil.rmtree(self.folder, ignore_errors=True)
        return "Thank you. The task has ended."


def start(options):
    runs, lock = {}, threading.Lock()

    class Handler(http.server.BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_POST(self):
            ask = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            name = ask["task"]
            with lock:
                if name in TASKS and name not in runs:
                    runs[name] = Run(TASKS[name], options.saccade)
            if name not in runs:
                text = f"error: the tasks are {', '.join(TASKS)}"
            else:
                with runs[name].lock:
                    text = {"task": runs[name].describe, "use": runs[name].use, "done": runs[name].end}[ask["do"]](*ask["with"])
            body = text.encode()
            self.send_response(200)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            if ask["do"] == "done" and name in runs:
                print(f"{name}: {'success' if runs[name].result['success'] else 'FAILED'}", file=sys.stderr)
                if all(task in runs and runs[task].result for task in TASKS):
                    threading.Thread(target=server.shutdown).start()

    server = http.server.ThreadingHTTPServer(("127.0.0.1", options.port), Handler)
    print("ready; Ctrl+C ends the test and saves the result", file=sys.stderr)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    for run in runs.values():
        run.end("(no answer)")
    results = [run.result for run in runs.values()]
    if results:
        save(options, results)


def save(options, results):
    compare.count(options.saccade, results)
    replies = options.output.with_name("replies-" + options.output.name)
    replies.write_text(json.dumps([{"task": r["task"], "arguments": r["texts"][1], "replies": r["texts"][2:]} for r in results], ensure_ascii=False, indent=1), encoding="utf-8")
    for result in results:
        del result["texts"]
    version = subprocess.run([options.saccade, "--version"], capture_output=True, text=True).stdout.strip()
    about = {"agent": options.name, "saccade": version, "date": time.strftime("%Y-%m-%d"), "tokenizer": "o200k_base"}
    options.output.write_text(json.dumps({"about": about, "runs": results}, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print("| Task | Success | Calls | Errors | Reply tokens | Seconds |\n|---|---|---:|---:|---:|---:|")
    for r in results:
        print(f"| {r['task']} | {'yes' if r['success'] else 'NO'} | {r['calls']} | {r['errors']} | {r['tokens']['replies']:,} | {r['seconds']:.0f} |")
    print(f"\n{sum(r['success'] for r in results)} of {len(results)} succeeded. Saved {options.output}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--port", type=int, default=8765)
    parts = parser.add_subparsers(dest="do", required=True)
    part = parts.add_parser("start")
    part.add_argument("--name", required=True, help="which AI and app is tested")
    part.add_argument("--saccade", default=str(compare.ROOT / "target/release/saccade"))
    part.add_argument("--output", type=compare.pathlib.Path, default=compare.BENCH / "results/agent.json")
    parts.add_parser("task").add_argument("task")
    part = parts.add_parser("use")
    part.add_argument("task")
    part.add_argument("tool")
    part.add_argument("arguments", nargs="?", default="{}")
    part = parts.add_parser("done")
    part.add_argument("task")
    part.add_argument("answer")
    options = parser.parse_args()
    if options.do == "start":
        return start(options)
    if options.do == "use":
        try:
            arguments = json.loads(sys.stdin.read() if options.arguments == "-" else options.arguments)
        except ValueError as problem:
            return print(f"error: the arguments are not JSON: {problem}")
        extra = [options.tool, arguments]
    else:
        extra = [f"python3 {sys.argv[0]}"] if options.do == "task" else [options.answer]
    body = json.dumps({"do": options.do, "task": options.task, "with": extra}).encode()
    with urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{options.port}", body), timeout=120) as reply:
        print(reply.read().decode())


if __name__ == "__main__":
    sys.exit(main())
