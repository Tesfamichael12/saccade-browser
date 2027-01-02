#!/usr/bin/env python3
"""Compare Saccade with other browser tools for AI agents, without a model.

Every tool does the same tasks (tasks.json) on the same pages in the same browser. A small fixed
"agent" reads only the text that a tool returned, finds the next item in it and acts. The test
server judges success from the page itself, so no tool can only claim it.

Styles:
  default  the way each project tells an agent to work: look, act, look again
  tuned    documented options that lower its cost: search, goals and change reports
  known    the page is already known, so all steps go in one call

Examples:
  bench/compare.py                         every tool and style
  bench/compare.py --tools saccade --budgets 250,500,1000,2000,0
"""
import argparse
import collections
import concurrent.futures
import http.server
import json
import os
import pathlib
import platform
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import threading
import time

BENCH = pathlib.Path(__file__).resolve().parent
ROOT = BENCH.parent
MAX_CALLS = 40
CALL_LIMIT = 60  # seconds

# Runs in every page and frame. Only real (trusted) clicks count.
JUDGE = """<script>(() => {
  const state = {clicked: []}, near = node => (node.closest("tr,li") || node.ownerDocument.querySelector("#where") || {}).innerText || "";
  const send = () => { state.status = [...document.querySelectorAll("[role=status],#progress")].map(e => e.textContent);
    navigator.sendBeacon("/__judge", JSON.stringify({page: location.pathname + location.search, ...state})); };
  addEventListener("click", e => { if (!e.isTrusted) return; const b = e.target.closest("button");
    if (b) { state.clicked.push([b.textContent, near(b)]); setTimeout(send); } }, true);
  addEventListener("submit", e => { state.form = Object.fromEntries(new FormData(e.target)); setTimeout(send); }, true);
})()</script>"""


class Site:
    """Serves the pages of one run and remembers what the judge saw."""

    def __init__(self):
        self.seen, self.sent = [], 0
        site = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def do_GET(self):
                path = BENCH / "pages" / os.path.basename(self.path.split("?")[0])
                found = path.suffix == ".html" and path.is_file()
                body = path.read_bytes() + JUDGE.encode() if found else b""
                self.send_response(200 if found else 404)
                self.send_header("Content-Type", "text/html; charset=utf-8")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
                site.sent += len(body)

            def do_POST(self):
                data = self.rfile.read(int(self.headers["Content-Length"]))
                if self.path == "/__judge":
                    site.seen.append(json.loads(data))
                self.send_response(204)
                self.end_headers()

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = True
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.address = f"http://localhost:{self.server.server_port}/"

    def success(self, wanted):
        for _ in range(20):
            if self.fits(wanted):
                return True
            time.sleep(0.05)
        return False

    def fits(self, wanted):
        clicks = [click for state in self.final() for click in state["clicked"]]
        for name, near in wanted.get("clicked", []):
            hits = [c for c in clicks if c[0] == name and has_words(c[1], near)]
            if len(hits) != 1:
                return False
        if "clicked" in wanted and len([c for c in clicks if c[0] == wanted["clicked"][0][0]]) != len(wanted["clicked"]):
            return False  # A wrong item was pressed too.
        if "status" in wanted and not any(wanted["status"] in s["status"] for s in self.final()):
            return False
        form = wanted.get("form")
        return not form or any(form.items() <= s.get("form", {}).items() for s in self.final())

    def final(self):
        return {state["page"]: state for state in list(self.seen)}.values()

    def close(self):
        self.server.shutdown()
        self.server.server_close()


def has_words(text, words):
    return re.search(r"(?<!\w)" + re.escape(words) + r"(?!\w)", text or "") is not None


class Failed(Exception):
    """The tool could not finish the task."""


class Mcp:
    """A tool as an MCP server. Keeps everything a model would read or write."""

    def __init__(self, command, env, folder):
        self.process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                        text=True, encoding="utf-8", env={**os.environ, **env}, cwd=folder)
        self.number, self.replies, self.arguments, self.approvals = 0, [], [], 0
        start = self.ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {"elicitation": {}},
                                        "clientInfo": {"name": "bench", "version": "1"}})
        self.write({"method": "notifications/initialized"})
        tools, more = [], {}
        while more is not None:  # A long list comes in parts.
            part = self.ask("tools/list", more)
            tools += part["tools"]
            more = {"cursor": part["nextCursor"]} if part.get("nextCursor") else None
        self.listed, self.instructions = tools, start.get("instructions", "")
        self.tools = json.dumps(tools, ensure_ascii=False, separators=(",", ":"))
        self.tools += self.instructions

    def write(self, message):
        self.process.stdin.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
        self.process.stdin.flush()

    def ask(self, method, params):
        self.number += 1
        self.write({"id": self.number, "method": method, "params": params})
        watchdog = threading.Timer(CALL_LIMIT, self.process.kill)
        watchdog.start()
        try:
            for line in self.process.stdout:
                message = json.loads(line)
                if message.get("method") == "elicitation/create":  # The person says yes.
                    self.approvals += 1
                    self.write({"id": message["id"], "result": {"action": "accept", "content": {"allow": True}}})
                elif message.get("id") == self.number and "method" not in message:
                    if "error" in message:
                        raise Failed(str(message["error"])[:300])
                    return message["result"]
        finally:
            watchdog.cancel()
        raise Failed("the tool stopped or took too long")

    def call(self, tool, /, **arguments):
        if len(self.replies) >= MAX_CALLS:
            raise Failed(f"more than {MAX_CALLS} calls")
        self.arguments.append(json.dumps({"name": tool, "arguments": arguments}, ensure_ascii=False, separators=(",", ":")))
        result = self.ask("tools/call", {"name": tool, "arguments": arguments})
        text = "\n".join(part.get("text", "") for part in result["content"])
        self.replies.append(text)
        return text, not result.get("isError")

    def close(self):
        try:
            self.process.stdin.close()
            self.process.wait(15)
        except (OSError, subprocess.TimeoutExpired):
            self.process.kill()


def near_of(step):
    return step.get("row") or step.get("item") or step.get("frame")


def is_near(text, step):
    """A frame can be recognised by its title or by the text in it. Not every tool shows both."""
    return any(has_words(text, near) for near in (near_of(step), step.get("frame_text")) if near)


def words_of(step):
    return " ".join(filter(None, [near_of(step), step.get("name"), step.get("about")]))


class Tool:
    """The fixed agent. Subclasses only know how one tool is called and how its text looks."""

    def __init__(self, options, style, folder):
        self.style, self.mcp = style, None
        self.start(options, folder)

    def run(self, task, address):
        url = address + task["page"]
        if self.style == "known":
            return self.known(task, url)
        self.goal = task["goal"]
        self.open(url)
        self.scrolling = False
        for step in task["steps"]:
            if step["do"] == "scroll":
                self.scrolling = True
            elif step["do"] == "read":
                self.read(step)
            else:
                self.act(step, self.scrolling)
        if self.style == "tuned" and task["steps"][-1].get("then"):
            self.confirm(task["steps"][-1]["then"])
        return None

    def act(self, step, scrolling):
        """Find the item in text already received, otherwise look for it, then act on it."""
        place = self.find(step)
        for _ in range(0 if place else 12):
            if scrolling:
                self.scroll()
                place = self.find(step)
            if not place:
                self.search(step)
                place = self.find(step)
            if place or not scrolling:
                break
        if not place:
            raise Failed(f"never saw {step['name']}")
        if not self.do(step, place):
            self.view()  # The page changed. Look once more, like the tools advise.
            place = self.find(step)
            if not place or not self.do(step, place):
                raise Failed(f"could not {step['do']} {step['name']}")


class Saccade(Tool):
    LINE = re.compile(r'^(?:[+~^]\s*)?((?:f\d+/)?e\d+) (\w+) "((?:[^"\\]|\\.)*)"(?: value="(?:[^"\\]|\\.)*")?(?: in "((?:[^"\\]|\\.)*)")?')

    def start(self, options, folder):
        command = [options.saccade, "mcp"]
        self.budget = {} if options.budget is None else {"max_tokens": options.budget or 10**6}
        # Like a search, a goal finds known words without a whole page.
        self.search_budget = {"max_tokens": 200} if self.style == "tuned" and options.budget is None else self.budget
        self.again = options.no_changes
        self.mcp = Mcp(command, {"SACCADE_RUNTIME_DIR": folder}, folder)
        self.items, self.gone = {}, {}

    def learn(self, text):
        for line in text.splitlines():
            found = self.LINE.match(line)
            if found:
                self.items[found[1]] = found.groups()[1:]
            elif part := re.match(r"([-^]) ((?:f\d+/)?)e(\d+)(?:-(?:f\d+/)?e(\d+))?$", line):
                source, goal = (self.items, self.gone) if part[1] == "-" else (self.gone, self.items)
                for number in range(int(part[3]), int(part[4] or part[3]) + 1):
                    if (key := f"{part[2]}e{number}") in source:
                        goal[key] = source.pop(key)
        return text

    def open(self, url):
        goal = {"goal": self.goal} if self.style == "tuned" else {}
        self.learn(self.mcp.call("open", url=url, **goal, **self.search_budget)[0])

    def view(self):
        self.items = {}
        self.learn(self.mcp.call("look", **self.budget)[0])

    def search(self, step):
        self.learn(self.mcp.call("look", goal=words_of(step), **self.search_budget)[0])

    def find(self, step):
        near = near_of(step)
        fits = [key for key, (role, name, context) in self.items.items()
                if role == step["role"] and name == step["name"] and (not near or is_near(context, step))]
        return fits[0] if fits else None

    def do(self, step, place):
        more = {"fill": {"value": step.get("value")}, "select": {"option": step.get("option")}}.get(step["do"], {})
        return self.steps([{step["do"]: place, **more}])

    def steps(self, steps):
        text, done = self.mcp.call("run", steps=steps, **self.search_budget)
        if self.again:  # Experiment: what if there were no change reports?
            self.mcp.replies[-1] = "done" if done else text
            self.view()
        else:
            self.learn(text)
        return done

    def scroll(self):
        self.steps([{"scroll": "down"}])

    def read(self, step):
        text = self.mcp.replies[-1]
        if step["find"] not in text:
            text = self.learn(self.mcp.call("look", goal=step["about"], **self.search_budget)[0])
        while step["find"] not in text:
            part = re.search(r"cursor:? (v1\.\S+)", text)
            if not part:
                raise Failed("never saw the fact")
            text = self.learn(self.mcp.call("look", goal=step["about"], cursor=part[1], **self.search_budget)[0])

    def confirm(self, text):
        pass  # The report of changes already showed it.

    def known(self, task, url):
        steps = []
        for step in task["steps"]:
            if step["do"] == "scroll":
                steps += [{"scroll": "down"}] * step["times"]
            elif step["do"] != "read":
                target = {"role": step["role"], "name": step["name"]}
                if near_of(step):
                    target["in"] = near_of(step)
                else:
                    target = f"{step['role']}:{step['name']}"
                made = {step["do"]: target}
                made.update({key: step[key] for key in ("value", "option") if key in step})
                if step.get("then"):
                    made["expect"] = {"contains": step["then"]}
                steps.append(made)
        read = next((step for step in task["steps"] if step["do"] == "read"), None)
        self.goal = read["about"] if read else None
        # An agent that knows the page needs almost nothing from the first view.
        self.search_budget = {"max_tokens": 200}
        goal = {"goal": self.goal} if read else {}
        text, _ = self.mcp.call("open", url=url, max_tokens=100, **goal)
        if read:
            self.read(read)
        text, done = self.mcp.call("run", steps=steps, **self.search_budget)
        if not done:
            raise Failed(text[:300])


class Tree(Tool):
    """Tools that show the page as an indented tree."""

    LINE = re.compile(r'^(\s*)- ([\w-]+)(?: "((?:[^"\\]|\\.)*)")?(.*)$')

    def learn(self, text):
        """A new view replaces the old one. A part of a page only adds to it."""
        self.lines = [(len(m[1]), m[2], m[3] or "", m[4], line) for line in text.splitlines() if (m := self.LINE.match(line))]
        return text

    def find(self, step):
        """Choose the matching item whose closest part of the page also contains the nearby text."""
        near, best = near_of(step), None
        for index, (depth, role, name, rest, _) in enumerate(self.lines):
            ref = re.search(r"\bref=(\w+)", rest)
            if role != step["role"] or name != step["name"] or not ref:
                continue
            distance = self.distance(index, step) if near else 0
            if distance is not None and (best is None or distance < best[0]):
                best = (distance, ref[1])
        return best[1] if best else None

    def distance(self, index, step):
        if is_near(self.lines[index][3], step):
            return 0
        depth, up = self.lines[index][0], 0
        row = "row" in step or "item" in step
        for start in range(index - 1, -1, -1):
            if self.lines[start][0] < depth:
                depth, up = self.lines[start][0], up + 1
                end = start + 1
                while end < len(self.lines) and self.lines[end][0] > depth:
                    end += 1
                if any(is_near(line[4], step) for line in self.lines[start:end]):
                    return up
                if row and self.lines[start][1] in ("row", "listitem"):
                    return None  # Another row.
        return None


class Playwright(Tree):
    def start(self, options, folder):
        command = ["node", str(options.tools_folder / "node_modules/@playwright/mcp/cli.js"), "--headless", "--isolated",
                   "--executable-path", options.browser]
        if self.style == "tuned":
            command += ["--codegen", "none", "--snapshot-mode", "none"]
        self.mcp = Mcp(command, {}, folder)
        self.lines = []

    def open(self, url):
        self.mcp.call("browser_navigate", url=url)
        if self.style == "default":
            self.view()

    def view(self):
        self.learn(self.mcp.call("browser_snapshot")[0])

    def search(self, step):
        if self.style == "default":
            self.view()
        else:
            self.look_for(near_of(step) if step.get("row") or step.get("item") else step["name"], step)

    def look_for(self, text, step):
        """A search result can leave out the button of the matching row, so check before pressing."""
        self.learn(self.mcp.call("browser_find", text=text)[0])
        if not self.find(step):
            part = [line for line in self.lines if line[1] in ("row", "listitem")]
            inside = [line for line in part if self.holds(line, step)]
            if inside:
                ref = re.search(r"\bref=(\w+)", inside[-1][3])[1]
                self.learn(self.mcp.call("browser_snapshot", target=ref)[0])
            elif not self.scrolling:
                self.view()

    def holds(self, line, step):
        start = end = self.lines.index(line)
        while end + 1 < len(self.lines) and self.lines[end + 1][0] > line[0]:
            end += 1
        return any(is_near(other[4], step) for other in self.lines[start:end + 1])

    def do(self, step, place):
        who = {"element": step["name"], "target": place}
        if step["do"] == "click":
            done = self.mcp.call("browser_click", **who)[1]
        elif step["do"] == "fill":
            done = self.mcp.call("browser_type", text=step["value"], **who)[1]
        else:
            done = self.mcp.call("browser_select_option", values=[step["option"]], **who)[1]
        if done and self.style == "default":
            self.view()
        return done

    def scroll(self):
        self.mcp.call("browser_press_key", key="End")
        time.sleep(0.3)  # The time a model needs is always longer than this.

    def read(self, step):
        if self.style == "default":
            text = self.mcp.replies[-1]
        else:
            text = self.mcp.call("browser_find", text=step["about"].split()[0])[0]
        if step["find"] not in text:
            raise Failed("never saw the fact")

    def confirm(self, text):
        self.mcp.call("browser_wait_for", text=text)

    def known(self, task, url):
        quote = lambda text: json.dumps(text, ensure_ascii=False)
        code = []
        for step in task["steps"]:
            if step["do"] == "read":
                code.append(f"const text = await page.getByText({quote(step['about'].split()[0])}).first().innerText();")
                continue
            if step["do"] == "scroll":
                code.append(f"for (let i = 0; i < {step['times']}; i++) {{ await page.keyboard.press('End'); await page.waitForTimeout(200); }}")
                continue
            scope = "page"
            if "row" in step:
                scope += f".getByRole('row', {{name: /^{re.escape(step['row'])} |^{re.escape(step['row'])}$/}})"
            if "item" in step:
                scope += f".getByRole('listitem').filter({{hasText: {quote(step['item'] + ' ')}}})"
            if "frame" in step:
                scope += f".frameLocator({quote('iframe[title=' + chr(39) + step['frame'] + chr(39) + ']')})"
            item = f"{scope}.getByRole('{step['role']}', {{name: {quote(step['name'])}, exact: true}})"
            act = {"click": "click()", "fill": f"fill({quote(step.get('value'))})", "select": f"selectOption({quote(step.get('option'))})"}
            code.append(f"await {item}.{act[step['do']]};")
            if step.get("then"):
                code.append(f"await page.getByText({quote(step['then'])}, {{exact: true}}).first().waitFor();")
        reads = any(step["do"] == "read" for step in task["steps"])
        self.mcp.call("browser_navigate", url=url)
        text, done = self.mcp.call("browser_run_code_unsafe", code="async (page) => {\n" + "\n".join(code) + f"\nreturn {'text' if reads else repr('done')}; }}")
        if not done:
            raise Failed(text[:300])


class AgentBrowser(Tree):
    def start(self, options, folder):
        program = next((options.tools_folder / "node_modules/@agent-browser").glob("*/bin/agent-browser*"))
        # It starts this program itself, and keeps its files away from the user's own.
        env = {"HOME": folder, "XDG_RUNTIME_DIR": folder, "AGENT_BROWSER_EXECUTABLE_PATH": options.browser}
        batch = ["--tools", "core,debug"] if self.style == "known" else []
        self.mcp = Mcp([str(program), "mcp", *batch], env, folder)
        self.lines = []

    def call(self, tool, **arguments):
        return self.mcp.call("agent_browser_" + tool, **arguments)

    def open(self, url):
        if self.style == "tuned":  # The reply has the page, and later replies only what changed.
            self.learn(self.call("open", url=url, observe=True)[0])
        else:
            self.call("open", url=url)
            self.view()

    def view(self):
        self.learn(self.call("snapshot")[0])

    def search(self, step):
        self.view()

    def learn(self, text):
        if self.style == "default" or not self.lines:
            return super().learn(text)
        # A change report: keep what is known and add the new items.
        known = {re.search(r"\bref=(\w+)", line[3])[1]: line for line in self.lines if "ref=" in line[3]}
        super().learn(re.sub(r"^(\s*)[+~] ", r"\1", text, flags=re.M))
        for line in self.lines:
            if ref := re.search(r"\bref=(\w+)", line[3]):
                known[ref[1]] = line
        self.lines = list(known.values())
        return text

    def do(self, step, place):
        observe = {"observe": True} if self.style == "tuned" else {}
        if step["do"] == "click":
            text, done = self.call("click", selector="@" + place, **observe)
        elif step["do"] == "fill":
            text, done = self.call("fill", selector="@" + place, text=step["value"], **observe)
        else:
            text, done = self.call("select", selector="@" + place, values=[step["option"]], **observe)
        if done and observe:
            self.learn(text)
        elif done:
            self.view()
        return done

    def scroll(self):
        self.call("scroll", amount=5000)
        time.sleep(0.3)

    def read(self, step):
        filters = {"filter": step["about"].split()[0]} if self.style == "tuned" else {}
        text = self.call("read", **filters)[0]
        if step["find"] not in text and filters:
            text = self.call("read")[0]
        if step["find"] not in text:
            raise Failed("never saw the fact")

    def confirm(self, text):
        self.call("wait_for_text", text=text, waitTimeoutMs=10000)

    def known(self, task, url):
        commands = []
        for step in task["steps"]:
            if step["do"] == "read":
                commands.append(["read", "--filter", step["about"].split()[0]])
                continue
            if step["do"] == "scroll":
                commands += [["scroll", "down", "5000"], ["wait", "200"]] * step["times"]
                continue
            if "frame" in step:
                commands.append(["frame", f"iframe[title='{step['frame']}']"])
            verb = [step["do"]] if step["do"] != "select" else ["select"]
            value = [step[key] for key in ("value", "option") if key in step]
            if near := step.get("row") or step.get("item"):
                inside = f"//tr[td[normalize-space(.)='{near}']]" if "row" in step else f"//li[contains(.,'{near} ')]"
                commands.append([*verb, f"xpath={inside}//button", *value])
            elif step["do"] == "select":
                commands.append(["select", f"select[name=city]", *value])
            elif step["do"] == "fill":
                commands.append(["find", "label", step["name"], "fill", *value])
            else:
                commands.append(["find", "role", step["role"], "click", "--name", step["name"], "--exact"])
            if step.get("then"):
                commands.append(["wait", "--text", step["then"]])
        self.call("open", url=url)
        text, done = self.call("batch", commands=commands, bail=True)
        if not done:
            raise Failed(text[:300])

    def close(self):
        self.mcp.process.poll() is None and self.mcp.ask("tools/call", {"name": "agent_browser_close", "arguments": {}})


TOOLS = {"saccade": Saccade, "playwright": Playwright, "agent-browser": AgentBrowser}


def run_once(job, options):
    name, style, task, repeat = job
    folder = tempfile.mkdtemp(prefix="saccade-bench-")
    site, tool, error = Site(), None, None
    seconds = 0
    try:
        tool = TOOLS[name](options, style, folder)
        start = time.monotonic()
        try:
            tool.run(task, site.address)
        finally:
            seconds = time.monotonic() - start
    except (Failed, OSError, ValueError) as problem:
        error = str(problem)[:400]
    success = site.success(task["success"])
    mcp = tool and tool.mcp
    if mcp:
        try:
            hasattr(tool, "close") and tool.close()
        except Failed:
            pass
        mcp.close()
    site.close()
    shutil.rmtree(folder, ignore_errors=True)
    return {"tool": name, "style": style, "task": task["id"], "repeat": repeat, "success": success, "error": error,
            "calls": len(mcp.replies) if mcp else 0, "approvals": mcp.approvals if mcp else 0, "seconds": round(seconds, 2),
            "page_bytes": site.sent, "texts": [mcp.tools, "\n".join(mcp.arguments), *mcp.replies] if mcp else ["", ""]}


def count(saccade, runs):
    """Count every text with one tokenizer, in one go."""
    texts = [text for run in runs for text in run["texts"]]
    done = subprocess.run([saccade, "count"], input=json.dumps(texts), capture_output=True, text=True, check=True)
    counts = iter(json.loads(done.stdout))
    for run in runs:
        numbers = [next(counts) for _ in run["texts"]]
        run["tokens"] = {"descriptions": numbers[0], "arguments": numbers[1], "replies": sum(numbers[2:])}


def machine(options):
    def version(*command):
        return subprocess.run(command, capture_output=True, text=True).stdout.strip()
    packages = options.tools_folder / "node_modules"
    package = lambda name: json.loads((packages / name / "package.json").read_text())["version"] if (packages / name).exists() else None
    power = [p.read_text().strip() for p in pathlib.Path("/sys/class/power_supply").glob("*/online")]
    return {"saccade": version(options.saccade, "--version"), "playwright": package("@playwright/mcp"), "agent-browser": package("agent-browser"),
            "browser": version(options.browser, "--version"), "system": platform.platform(), "processors": os.cpu_count(),
            "plugged_in": "1" in power if power else None, "load": os.getloadavg()[0], "jobs": options.jobs, "tokenizer": "o200k_base"}


def summary(runs, timed):
    groups = collections.defaultdict(list)
    for run in runs:
        groups[run["tool"], run["style"], run.get("budget")].append(run)
    lines = ["| Tool | Style | Success | Description tokens | Reply tokens | Written by agent | Calls |" + (" Seconds |" if timed else ""),
             "|---|---|---:|---:|---:|---:|---:|" + ("---:|" if timed else "")]
    for (tool, style, budget), group in groups.items():
        # The middle value of each task's repeats, then the sum over the tasks.
        def total(value):
            tasks = collections.defaultdict(list)
            for run in group:
                tasks[run["task"]].append(value(run))
            return sum(statistics.median(numbers) for numbers in tasks.values())
        label = style if budget is None else f"{style}, budget {budget or 'none'}"
        row = [tool, label, f"{sum(r['success'] for r in group)}/{len(group)}", f"{group[0]['tokens']['descriptions']:,}",
               f"{total(lambda r: r['tokens']['replies']):,.0f}", f"{total(lambda r: r['tokens']['arguments']):,.0f}", f"{total(lambda r: r['calls']):,.0f}"]
        lines.append("| " + " | ".join(row + ([f"{total(lambda r: r['seconds']):.1f}"] if timed else [])) + " |")
    return "\n".join(lines)


def per_task(runs):
    columns = list(dict.fromkeys((r["tool"], r["style"], r.get("budget")) for r in runs))
    lines = ["| Task | " + " | ".join(f"{t} {s}" + ("" if b is None else f" {b or 'no limit'}") for t, s, b in columns) + " |", "|---|" + "---:|" * len(columns)]
    for task in dict.fromkeys(r["task"] for r in runs):
        cells = []
        for column in columns:
            mine = [r for r in runs if r["task"] == task and (r["tool"], r["style"], r.get("budget")) == column]
            mark = "" if all(r["success"] for r in mine) else " ✗"
            cells.append(f"{statistics.median(r['tokens']['replies'] for r in mine):,.0f}{mark}" if mine else "")
        lines.append(f"| {task} | " + " | ".join(cells) + " |")
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--saccade", default=str(ROOT / "target/release/saccade"))
    parser.add_argument("--tools-folder", type=pathlib.Path, default=BENCH / "tools", help="folder with node_modules")
    parser.add_argument("--browser", default=shutil.which("google-chrome-stable") or shutil.which("google-chrome") or shutil.which("chromium"))
    parser.add_argument("--tools", default=",".join(TOOLS))
    parser.add_argument("--styles", default="default,tuned,known")
    parser.add_argument("--tasks", help="only these, separated by commas")
    parser.add_argument("--repeat", type=int, default=1, help="tokens do not change between repeats, but times do")
    parser.add_argument("--jobs", type=int, default=1, help="runs at the same time; times are only shown for 1")
    parser.add_argument("--budgets", help="run Saccade with these token budgets; 0 is no limit")
    parser.add_argument("--no-changes", action="store_true", help="Saccade looks again instead of using change reports")
    parser.add_argument("--output", type=pathlib.Path, default=BENCH / "results/compare.json")
    options = parser.parse_args()
    options.saccade, options.tools_folder = str(pathlib.Path(options.saccade).resolve()), options.tools_folder.resolve()
    options.budget = None

    tasks = json.loads((BENCH / "tasks.json").read_text())["tasks"]
    if options.tasks:
        tasks = [task for task in tasks if task["id"] in options.tasks.split(",")]
    budgets = [int(number) for number in options.budgets.split(",")] if options.budgets else [None]
    about, runs = machine(options), []
    for budget in budgets:
        options.budget = budget
        jobs = [(tool, style, task, repeat) for repeat in range(options.repeat) for task in tasks
                for style in options.styles.split(",") for tool in options.tools.split(",")]
        with concurrent.futures.ThreadPoolExecutor(options.jobs) as pool:
            for run in pool.map(lambda job: run_once(job, options), jobs):
                if budget is not None:
                    run["budget"] = budget
                runs.append(run)
                if not run["success"] or run["error"]:
                    print(f"{run['tool']} {run['style']} {run['task']}: {'worked' if run['success'] else 'FAILED'} {run['error'] or ''}", file=sys.stderr)
    count(options.saccade, runs)
    order = list(TOOLS)
    runs.sort(key=lambda r: (order.index(r["tool"]), options.styles.split(",").index(r["style"]), budgets.index(r.get("budget"))))
    options.output.parent.mkdir(exist_ok=True)
    replies = options.output.with_name("replies-" + options.output.name)
    replies.write_text(json.dumps([{k: r[k] for k in ("tool", "style", "task", "repeat", "texts")} for r in runs], ensure_ascii=False, indent=1))
    for run in runs:
        del run["texts"]
    options.output.write_text(json.dumps({"machine": about, "runs": runs}, ensure_ascii=False, indent=1) + "\n")
    print(summary(runs, options.jobs == 1), "\n\nReply tokens for each task:\n", per_task(runs), f"\n\nSaved {options.output} and {replies.name}", sep="\n")


if __name__ == "__main__":
    main()
