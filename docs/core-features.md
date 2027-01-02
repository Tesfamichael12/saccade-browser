# Saccade — Core Features and Positioning

Status: product positioning and core feature list
Updated: 30 December 2026

**This page describes the product we aim for, written before it was built.** Some parts do not exist, such as
automatic choice of the view and saved logins, and some commands are now different. The
[feature list](phases/features.md) shows what works, and the [user guide](guide.md) how to use it.

## Tagline

> **See less. Do more. Prove it.**

Supporting line:

> **Budgeted observations. Checked actions. Receipts for every run.**

## One-sentence pitch

Saccade is an open-source observation and action layer that helps browser agents complete more tasks per token, per megabyte and per dollar—while checking their actions and producing evidence for every run.

## Project summary

Saccade is an open-source observation and action layer for browser agents. It gives each task the smallest sufficient page view, reports partial observations explicitly, executes checked action batches, and emits a receipt for tokens, bandwidth, latency and task success. Its benchmark measures cost per successful task against default and tuned alternatives, including paired English and Amharic workloads.

Saccade is not a browser engine or an autonomous agent. It is a Rust reference implementation of an open observation, action and evidence protocol. The agent decides what to do; Saccade provides the browser tooling, observation protocol, action execution, budgets and evidence.

## The problem

Browser agents commonly receive far more page state than they need. Large observations and tool schemas consume context, every model round-trip adds cost and latency, and failed steps may go unnoticed while the agent continues on the wrong page. Developers then struggle to determine what a run cost, why it failed, or whether the application or the automation was at fault.

The problem is not simply that browsers are slow. The problem is that browser automation for agents lacks budgets, checked execution and useful evidence.

## Core promise

> **Complete more browser tasks per token, per megabyte and per dollar—with evidence.**

## Primary selling points

### 1. The smallest sufficient observation

Saccade gives the agent only the page information needed for the current task. It supports compact accessibility-tree observations, ranked text, screenshots, HTML or layout representations when appropriate, and delta observations when little has changed.

The goal is not the shortest possible snapshot. It is the cheapest observation that can still support successful action.

### 2. No silent reference loss

Saccade separates page content from actionable references and reports exactly what was included or omitted. If everything cannot fit within the budget, it returns an explicitly partial observation with counts and a continuation cursor.

It does not pretend that a truncated observation is complete.

> **Saccade never silently loses a reference.**

This is intentionally stronger and more accurate than claiming that every reference always fits in every budget.

### 3. Progressive disclosure instead of blind truncation

An agent can begin with a small observation and zoom into only the relevant region:

```bash
saccade look --budget 1200 --goal "checkout"
saccade look --at e41 --depth 3
saccade look --cursor obs_01J...
saccade look --full
```

This preserves context while retaining a path to the complete page state.

### 4. Cost-aware representation selection

With `look --auto`, Saccade selects an observation representation based on the page, task and estimated cost:

| Situation | Candidate representation |
|---|---|
| Forms and ordinary controls | Interactive accessibility tree |
| Dense visual dashboard | Screenshot plus compact control index |
| Long article or documentation | Ranked text |
| Repeated action with little change | Delta observation |
| Canvas, charts or layout debugging | Screenshot |
| Task needing layout reasoning | HTML or layout-aware representation |

Saccade reports which representation it selected and why. The initial policy is deterministic and benchmark-driven; later versions may learn from measured task outcomes.

### 5. Checked actions instead of silent wrong-page execution

A Saccade action batch can include an expectation for every step. Execution stops at the first unmet expectation rather than continuing blindly.

```text
stopped at step 2 of 7
expected: heading "Payment"
found: heading "Sign in"
action not attempted: click "Pay now"
```

Read-only waits may be retried safely. Payments, submissions, messages, deletes and other side-effecting actions are not retried automatically.

### 6. A receipt for every run

Every run can report:

- task success;
- completed and failed steps;
- model/tool calls;
- estimated observation and tool-schema tokens;
- bytes used and blocked;
- wall time;
- estimated cost where a model price is configured.

Accounting is explicit:

- bytes and duration are measured;
- output tokens are estimates using a named tokenizer;
- complete model input cost is reported only when supplied by the provider or agent harness.

### 7. Cost per successful task

A cheap run that fails is not cheap. Saccade therefore emphasizes:

> **cost per successful task = total estimated cost / successful tasks**

The benchmark compares success, observation tokens, tool calls, bytes, latency and cost together—not token reduction alone.

### 8. Hard budget guardrails

Runs can be limited by observation tokens, bandwidth, duration or estimated cost. Limits stop the run before uncontrolled spending or runaway loops.

```bash
saccade run examples/shop.json \
  --max-observation-tokens 12000 \
  --max-bytes 2000000 \
  --max-cost-usd 0.05
```

### 9. CI budget gates for agent workflows

Saccade can act as a regression gate for browser-agent workflows:

```bash
saccade budget check traces/shop.json \
  --max-observation-tokens 12000 \
  --max-bytes 2000000 \
  --max-duration-ms 45000 \
  --max-cost-usd 0.05
```

Example use cases:

- fail CI when a UI change doubles observation size;
- detect a new third-party resource increasing bandwidth;
- catch a workflow becoming slower or less reliable;
- compare releases by cost per successful task.

This is a performance-budget system for browser agents.

### 10. Shareable, redacted failure evidence

A run can produce an evidence pack containing the action steps, observations, network summary, console messages, environment details and failure-checkpoint screenshots.

Evidence packs help answer:

- What did the agent see?
- What did it click?
- What changed?
- Which expectation failed?
- Was the failure caused by the application, a stale reference, timing or a bad assumption?

Full screenshots are captured when visual evidence is needed or at failure checkpoints—not automatically after every action.

### 11. Best-effort offline replay with honest constraints

A trace can support offline replay when the page and responses permit it. The trace explicitly records constraints such as live APIs, current time, authenticated state and randomized responses.

Saccade does not claim that every website can be replayed deterministically. It explains what prevents faithful replay.

### 12. Low-bandwidth automation

Data modes such as `full`, `lite` and `text` reduce unnecessary downloads while retaining required CSS and application data. Receipts show both bytes consumed and bytes blocked.

This supports automation on metered, slow or expensive connections and makes bandwidth a first-class budget rather than an invisible cost.

### 13. English–Amharic and non-Latin-script measurement

Saccade includes a benchmark track using paired English and Amharic pages with equivalent layouts, controls and tasks. It measures observation tokens, task success, bytes, calls and cost per successful task.

Saccade does not claim to eliminate tokenizer premiums. It reduces how much page content a model must process and measures the result using the tokenizer appropriate to the model.

This creates a distinctive benchmark for an underserved global workload.

### 14. Small agent-facing tool surface

Saccade exposes a small set of composable tools rather than dozens of overlapping browser commands. This reduces tool-schema overhead and makes agent selection simpler.

The same core operations are available through:

- the command line;
- MCP;
- a local IPC interface;
- thin language libraries such as Python.

### 15. Open protocol, Rust reference implementation

Versioned schemas define:

- the Observation Envelope;
- the Action Batch;
- the Run Receipt;
- the Evidence Pack.

Other tools can implement the same formats, compare results and build compatible clients.

> **The protocol is the product. The Rust binary is its reference implementation.**

## Three headline claims

1. **Smallest sufficient observation** — with explicit completeness, progressive disclosure and no silent reference loss.
2. **Checked actions and shareable failure evidence** — fewer silent wrong-page runs and clearer diagnosis.
3. **Cost per successful task** — measured across models, tools and English/Amharic workloads.

## Benchmark promises

The benchmark should:

- compare both default and tuned alternatives;
- use the same tasks, browser, model and harness where applicable;
- run deterministic local-page benchmarks separately from model-in-the-loop tests;
- report medians, success rates and variability across repeated runs;
- include dense pages, forms, dialogs, pagination, dynamic content and Amharic/English paired pages;
- publish raw traces, configurations and results.

No percentage reduction should be advertised until it has been measured under these rules.

## Responsible-use boundary

Saccade does not solve CAPTCHAs, bypass access controls or conceal automation. Users are responsible for website terms, authorization, privacy and reasonable request rates. Page text is treated as untrusted content, and risky actions can require confirmation. Untrusted-text marking is a mitigation, not a guarantee against prompt injection.

## What not to claim

Do not claim that Saccade is unique merely because it has:

- a compact page view;
- element IDs or references;
- delta observations;
- batches;
- sessions or profiles;
- an MCP server;
- a Python wrapper;
- parallel sessions;
- a goal filter.

These are useful capabilities, but similar features already exist in current tools or published research. Saccade's differentiation is the combination of budgeted observations, explicit completeness, checked execution, measured cost, evidence and reproducible benchmarks.

## Short promotional copy

> Browser agents do not need more page text. They need the right page state, at the right cost, with proof that the action worked. Saccade provides budgeted observations, checked action batches and a receipt for every run. See less. Do more. Prove it.
