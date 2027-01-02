#!/usr/bin/env python3
"""Let a real AI model do the ten tasks with each browser tool. THIS COSTS MONEY when it runs.

  bench/model.py                     what it would cost, from saved results. Free, no network
  bench/model.py --run --limit 1 --tasks shop-en --repeat 1      try one task first
  bench/model.py --run --limit 20    all tasks, three times for each tool

It stops before a request that could pass the limit (in dollars). Needs 'pip install anthropic' and a
sign-in: 'ant auth login', or ANTHROPIC_API_KEY.

Every tool has its default settings, the same model, the same instructions and the same questions. The
page decides whether a task succeeded, not the model. A refused request counts as a failed run: another
model does not take over, because then the results would mix two models.
"""
import argparse
import collections
import json
import math
import pathlib
import shutil
import sys
import tempfile
import time

import compare

# Dollars for a million tokens, December 2026. 'write' and 'read' are for the prompt cache.
PRICES = {"claude-opus-5-6": {"input": 4.0, "write": 5.0, "read": 0.20, "output": 20.0}}
MODEL = "claude-opus-5-6"
MAX_OUTPUT = 8000
SYSTEM = ("You use a web browser through tools to do one task for a person. The pages are tests on this computer, so you may "
          "finish orders and forms. Do exactly what is asked and nothing more. When you are finished, or cannot finish, "
          "answer with one line that starts with DONE or FAILED.")


def cost(usage, prices):
    return sum(usage[kind] * prices[kind] for kind in prices) / 1e6


class Budget:
    """Refuses a request when even its highest possible price does not fit."""

    def __init__(self, limit, prices):
        self.limit, self.prices, self.spent = limit, prices, 0.0

    def allows(self, known_tokens, new_text):
        # A token has at least one byte, so the number of bytes is never too low.
        most = (known_tokens + len(new_text.encode())) * self.prices["write"] + MAX_OUTPUT * self.prices["output"]
        return self.spent + most / 1e6 <= self.limit


class LimitReached(Exception):
    """The next request could cost more than what is left."""


def ask_model(client, mcp, task, address, options, budget, run):
    """The usual loop: the model asks for tools until it is finished."""
    tools = [{"name": tool["name"], "description": tool.get("description", ""), "input_schema": tool["inputSchema"]} for tool in mcp.listed]
    system = SYSTEM + ("\n\n" + mcp.instructions if mcp.instructions else "")
    messages = [{"role": "user", "content": f"Open {address}{task['page']} and do this: {task['ask']}"}]
    known, new = 0, json.dumps([tools, system, messages], ensure_ascii=False)
    while True:
        if not budget.allows(known, new):
            raise LimitReached
        answer = client.messages.create(model=options.model, max_tokens=MAX_OUTPUT, system=system, tools=tools, messages=messages,
                                        cache_control={"type": "ephemeral"}, output_config={"effort": options.effort})
        used = {"input": answer.usage.input_tokens, "write": answer.usage.cache_creation_input_tokens or 0,
                "read": answer.usage.cache_read_input_tokens or 0, "output": answer.usage.output_tokens}
        for kind, number in used.items():
            run["usage"][kind] += number
        budget.spent += cost(used, budget.prices)
        run["requests"] += 1
        messages.append({"role": "assistant", "content": answer.content})
        run["stop"] = answer.stop_reason
        if answer.stop_reason != "tool_use":
            run["answer"] = "".join(block.text for block in answer.content if block.type == "text").strip()
            return
        results = []
        for block in answer.content:
            if block.type != "tool_use":
                continue
            if len(mcp.replies) >= compare.MAX_CALLS:
                run["stop"] = "too many calls"
                return
            before = len(mcp.replies)
            try:
                text, good = mcp.call(block.name, **block.input)
            except compare.Failed as problem:
                if mcp.process.poll() is not None:
                    raise
                text, good = f"error: {problem}", False  # Such as a wrong argument. The model can correct it.
            if len(mcp.replies) == before:
                mcp.replies.append(text)
            results.append({"type": "tool_result", "tool_use_id": block.id, "content": text or "(no text)", "is_error": not good})
        messages.append({"role": "user", "content": results})
        known, new = sum(used.values()), json.dumps(results, ensure_ascii=False)


def run_once(client, name, task, repeat, options, budget):
    folder = tempfile.mkdtemp(prefix="saccade-model-")
    site, tool = compare.Site(), None
    run = {"tool": name, "task": task["id"], "repeat": repeat, "requests": 0, "usage": collections.Counter(), "stop": None, "answer": "", "error": None}
    start = time.monotonic()
    try:
        tool = compare.TOOLS[name](options, "default", folder)
        ask_model(client, tool.mcp, task, site.address, options, budget, run)
    except compare.Failed as problem:
        run["error"] = str(problem)[:400]
    finally:
        run["seconds"] = round(time.monotonic() - start, 1)
        run["success"] = site.success(task["success"])
        if tool:
            run["calls"], run["replies"] = len(tool.mcp.replies), tool.mcp.replies
            try:
                hasattr(tool, "close") and tool.close()
            except compare.Failed:
                pass
            tool.mcp.close()
        site.close()
        shutil.rmtree(folder, ignore_errors=True)
    run["false_success"] = not run["success"] and run["answer"].upper().startswith("DONE")
    run["cost"] = round(cost(run["usage"], budget.prices), 5)
    return run


def wilson(good, total):
    """The range in which the real success rate probably is (95%)."""
    if not total:
        return 0.0, 1.0
    z, rate = 1.96, good / total
    middle, half = rate + z * z / (2 * total), z * math.sqrt(rate * (1 - rate) / total + z * z / (4 * total * total))
    return (middle - half) / (1 + z * z / total), (middle + half) / (1 + z * z / total)


def summary(runs):
    lines = ["| Tool | Success | Likely range | Says done, but is not | Calls | Tokens read | Tokens written | Seconds | Dollars | Dollars for each success |",
             "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for name in dict.fromkeys(run["tool"] for run in runs):
        mine = [run for run in runs if run["tool"] == name]
        good, spent = sum(run["success"] for run in mine), sum(run["cost"] for run in mine)
        low, high = wilson(good, len(mine))
        reads = sum(run["usage"][kind] for run in mine for kind in ("input", "write", "read"))
        lines.append(f"| {name} | {good}/{len(mine)} | {low:.0%} to {high:.0%} | {sum(run['false_success'] for run in mine)} | {sum(run['calls'] for run in mine)} "
                     f"| {reads:,} | {sum(run['usage']['output'] for run in mine):,} | {sum(run['seconds'] for run in mine):.0f} | {spent:.2f} | {spent / good if good else math.inf:.3f} |")
    return "\n".join(lines)


def estimate(options, tasks, prices):
    """A rough price. The fixed script of compare.py shows how much text and how many calls each tool needs."""
    saved = json.loads((compare.BENCH / "results/comparison.json").read_text())["runs"]
    print(f"Estimate for {options.model}: {len(tasks)} tasks, {options.repeat} times for each tool\n")
    print("| Tool | Low, dollars | High, dollars |\n|---|---:|---:|")
    sums = [0.0, 0.0]
    for name in options.tools.split(","):
        pair = []
        # Claude's tokens are not the ones we counted, and a model needs more calls than a script.
        for factor, more_calls, written in ((1.2, 1.0, 150), (2.0, 1.6, 600)):
            total = 0.0
            for task in tasks:
                run = next(r for r in saved if (r["tool"], r["style"], r["task"]) == (name, "default", task["id"]))
                requests = run["calls"] * more_calls + 1
                start = (run["tokens"]["descriptions"] + 250) * factor
                grows = run["tokens"]["replies"] * factor * more_calls + requests * written
                used = {"input": 0, "write": start + grows, "read": (requests - 1) * (start + grows / 2), "output": requests * written}
                total += cost(used, prices)
            pair.append(total * options.repeat)
        sums = [old + new for old, new in zip(sums, pair)]
        print(f"| {name} | {pair[0]:.2f} | {pair[1]:.2f} |")
    print(f"| **Together** | **{sums[0]:.2f}** | **{sums[1]:.2f}** |\n\nNothing was sent. Start with one task to check this: --run --limit 1 --tasks shop-en --repeat 1")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--run", action="store_true", help="really ask the model. This costs money")
    parser.add_argument("--limit", type=float, help="most dollars to spend; needed with --run")
    parser.add_argument("--model", default=MODEL)
    parser.add_argument("--prices", help="input,cache write,cache read,output in dollars for a million tokens; needed for other models")
    parser.add_argument("--effort", default="medium", choices=["low", "medium", "high", "xhigh", "max"])
    parser.add_argument("--tools", default=",".join(compare.TOOLS))
    parser.add_argument("--tasks", help="only these, separated by commas")
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("--saccade", default=str(compare.ROOT / "target/release/saccade"))
    parser.add_argument("--tools-folder", type=pathlib.Path, default=compare.BENCH / "tools", help="folder with node_modules")
    parser.add_argument("--browser", default=shutil.which("google-chrome-stable") or shutil.which("google-chrome") or shutil.which("chromium"))
    parser.add_argument("--output", type=pathlib.Path, default=compare.BENCH / "results/model.json")
    options = parser.parse_args()
    options.budget, options.no_changes, options.jobs = None, False, 1
    options.saccade, options.tools_folder = str(pathlib.Path(options.saccade).resolve()), options.tools_folder.resolve()
    if options.prices:
        prices = dict(zip(("input", "write", "read", "output"), map(float, options.prices.split(",")), strict=True))
    elif options.model in PRICES:
        prices = PRICES[options.model]
    else:
        parser.error("give --prices for this model")
    tasks = json.loads((compare.BENCH / "tasks.json").read_text())["tasks"]
    if options.tasks:
        tasks = [task for task in tasks if task["id"] in options.tasks.split(",")]
    if not options.run:
        return estimate(options, tasks, prices)
    if options.limit is None:
        parser.error("--run costs money, so give --limit too")

    import anthropic
    client, budget, runs, finished = anthropic.Anthropic(), Budget(options.limit, prices), [], True
    # The tools take turns, so that a change in the model or the computer meets all of them.
    jobs = [(name, task, repeat) for repeat in range(options.repeat) for task in tasks for name in options.tools.split(",")]
    try:
        for name, task, repeat in jobs:
            run = run_once(client, name, task, repeat, options, budget)
            runs.append(run)
            print(f"{name} {task['id']} {repeat + 1}: {'success' if run['success'] else 'FAILED'}, {run['calls']} calls, ${run['cost']:.3f}; "
                  f"${budget.spent:.2f} of ${options.limit:.2f} {run['error'] or ''}", file=sys.stderr)
    except LimitReached:
        finished = False
        print("stopped: the next request could pass the limit. The run that was going on is not in the table.", file=sys.stderr)
    except anthropic.APIError as problem:
        finished = False
        print(f"stopped: {type(problem).__name__}: {problem}", file=sys.stderr)
    finally:
        options.output.parent.mkdir(exist_ok=True)
        replies = options.output.with_name("replies-" + options.output.name)
        replies.write_text(json.dumps([{key: run[key] for key in ("tool", "task", "repeat", "replies")} for run in runs if "replies" in run], ensure_ascii=False, indent=1))
        about = {"model": options.model, "effort": options.effort, "prices": prices, "limit": options.limit, "spent": round(budget.spent, 4),
                 "complete": finished and len(runs) == len(jobs), "machine": compare.machine(options)}
        options.output.write_text(json.dumps({"about": about, "runs": [{k: v for k, v in run.items() if k != "replies"} for run in runs]}, ensure_ascii=False, indent=1) + "\n")
    print(summary(runs) if runs else "no run finished", f"\nSpent ${budget.spent:.2f}. Saved {options.output} and {replies.name}", sep="\n")
    return None if finished else 1


if __name__ == "__main__":
    sys.exit(main())
