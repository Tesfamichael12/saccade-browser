# Saccade Architecture

Status: design baseline for the 0.1–0.4 milestones
Updated: 30 December 2026

Saccade is the **observation, action and evidence layer** between an agent harness and a real
browser. It is not a browser engine and it is not an autonomous agent. The harness decides what to
do; Saccade owns the browser contract, token budgets, checked execution and receipts.

## 1. System context

```text
┌───────────────────────────────────────────────────────────────────────┐
│ Agent harness: Claude Code, opencode, Cursor, custom loop, CI job     │
│   decides goals, reads observations, chooses tools and actions        │
└───────────────┬──────────────────────┬──────────────────────┬─────────┘
                │ CLI (shell)          │ MCP (stdio)          │ local IPC / SDK
                ▼                      ▼                      ▼
┌───────────────────────────────────────────────────────────────────────┐
│ Saccade runtime                                                       │
│                                                                       │
│  Interface adapters: CLI · MCP server · JSON-RPC/NDJSON socket · SDK  │
│                                                                       │
│  ┌──────────────┐  ┌──────────────┐  ┌──────────────┐  ┌────────────┐ │
│  │ Session /    │  │ Workflow     │  │ Policy &     │  │ Evidence & │ │
│  │ job manager  │  │ runner       │  │ budget guard │  │ receipts   │ │
│  └──────┬───────┘  └──────┬───────┘  └──────┬───────┘  └─────┬──────┘ │
│         │                 │                 │                │        │
│  ┌──────▼─────────────────▼─────────────────▼────────────────▼──────┐ │
│  │ Observation: fetch AX/DOM → compact view → rank → budget → delta │ │
│  │ Extraction: main content, tables, lists, PDFs, network responses │ │
│  │ Action: step batch, expectations, waits, frames, downloads       │ │
│  │ Network: data saver, passive capture, byte accounting             │ │
│  └───────────────────────────────┬──────────────────────────────────┘ │
└──────────────────────────────────┼────────────────────────────────────┘
                                   │ Chrome DevTools Protocol (CDP)
                                   ▼
┌───────────────────────────────────────────────────────────────────────┐
│ Chrome / Chromium (headed or headless) — tabs, frames, shadow DOM     │
└───────────────────────────────────────────────────────────────────────┘
```

The harness is never required to run screenshots through a vision model, and Saccade never
decides whether a task is worth doing. That separation is deliberate: it keeps Saccade testable
without a model and lets any harness use it.

## 2. Components

| Component | Responsibility | Planned module / source |
|---|---|---|
| Interface adapters | Expose the same operations through CLI, MCP and local IPC. Keep the MCP tool count small and typed. | `src/main.rs` (CLI), `src/mcp.rs` (planned), `src/ipc.rs` (planned) |
| Session and job manager | One background daemon per user; named sessions; document epochs; tabs/targets; long job IDs, cancellation and checkpoints. | `src/session.rs` (planned), `src/jobs.rs` (planned) |
| Browser controller | Launch and own Chrome/Chromium; navigate; wait; evaluate expectations; frames; dialogs; downloads; uploads; profiles. CDP only. | `src/browser.rs` (planned), `src/cdp.rs` (planned) |
| Observer | Read the accessibility tree, with a DOM-text fallback; produce candidate representations (`ax-interactive`, `ax-full`, `text`, `screenshot`, `html`, `diff`). | `src/observe.rs` (planned), `src/observation.rs` (implemented) |
| Rank and budget engine | Rank nodes by priority and goal; enforce a hard estimated-token budget; report exact inclusion/omission counts; return continuation cursors. | `src/budget.rs` (implemented), `src/tokens.rs` (implemented) |
| Delta engine | Compare observations by document-scoped ID; report added/changed/removed/restored nodes. | `src/delta.rs` (implemented) |
| Extractor | Main-content read; list/table extraction with a schema; CSV/JSON output; optional LLM fallback. | `src/extract.rs` (planned) |
| Network and data saver | Block images/video/fonts/trackers by mode; count bytes; passive request/response capture; bounded in-browser requests. | `src/net.rs` (planned) |
| Workflow runner | Parse and validate step files; run actions; check `expect` after every step; stop on mismatch; dry-run; resume from checkpoints; retry only safe steps. | `src/workflow.rs` (planned), `src/batch.rs` (planned) |
| Policy, safety and secrets | Allowed domains; consent mode; confirmation for side-effecting actions; secret references; redaction; read-only mode; human handoff. | `src/policy.rs` (planned), `src/secrets.rs` (planned) |
| Evidence and receipts | Store redacted artifacts, failure checkpoint screenshots, network/console summaries; build `RunReceipt`; expose a CI budget gate. | `src/receipt.rs` (implemented types), `src/trace.rs` (planned), `src/evidence.rs` (planned) |
| Benchmark harness | Deterministic local pages and tasks; baseline adapters; report success, tokens, calls, bytes, time and cost per successful task. | `bench/` (planned) |
| Watch and CI runner | Cron-friendly `watch --once` with `0` no change / `1` change / `2` error; JUnit/JSON reporters. | `src/watch.rs` (planned), `src/report.rs` (planned) |
| Config | `saccade.toml` loader, defaults, per-session profiles, token prices and budgets. | `src/config.rs` (planned) |

Current implementation coverage is tracked in [implementation-status.md](implementation-status.md).

## 3. Data flow

### 3.1 `look`: one observation

1. The harness calls `saccade look` (or `saccade_look` over MCP) with a goal and token budget.
2. The session resolves the active document epoch and page.
3. The observer takes the cheapest suitable raw representation from CDP (accessibility tree,
   DOM text, screenshot reference or HTML).
4. The rank/budget engine ranks nodes and fits them into `max_tokens` using the configured token
   counter. It never silently drops references: partial results have `complete: false`, counts and
   `next_cursor`.
5. The delta engine compares the result with the previous observation of the same document and
   emits only changes when applicable.
6. The response envelope includes the content, stats, budget, protocol version and any artifact
   pointer.
7. The evidence layer records the observation and adds its estimated tokens to the receipt.

### 3.2 `run`: one checked workflow

1. The harness supplies a validated step file (or a named flow and variables).
2. Policy checks allowed domains, confirmation rules, budget limits and read-only mode before any
   action.
3. For each step: resolve target, check visibility/occlusion, perform the action, wait for the
   declared expectation, observe and compare.
4. On the first unmet expectation, the workflow stops, records the step and reason, captures a
   small observation and an optional checkpoint screenshot, and returns `success: false`.
5. The final response is one delta plus a receipt. Side-effecting steps are never retried
   automatically. Safe steps can have explicit `on_fail` recovery.
6. Artifacts and traces go to a run directory; secrets and cookies are redacted.

### 3.3 Data saver and network capture

1. Before navigation, install request interception (CDP Fetch/Network) for the selected mode
   (`full`, `lite`, `text`).
2. Blocked requests are counted, requested resources (CSS, required APIs) stay enabled.
3. `Network.loadingFinished` and response metadata provide measured bytes used. The receipt
   reports used and blocked bytes separately.
4. Passive capture records request/response metadata for extraction without making new requests;
   in-browser requests are opt-in and policy checked.

## 4. Protocol contracts

The wire formats are versioned separately from the binary so alternative implementations can be
tested against the same fixtures.

| Contract | Purpose | Document / schema |
|---|---|---|
| Observation | Document-scoped nodes with roles, names, values, interactivity, priority, sensitivity. | [protocol.md](protocol.md), `schemas/observation.schema.json` |
| Budgeted observation | Rendered content, hard budget accounting, completeness, stats, next cursor. | [protocol.md](protocol.md), `schemas/budgeted-observation.schema.json` |
| Delta | Added, changed, removed, restored and unchanged counts. | [protocol.md](protocol.md), `schemas/delta.schema.json` |
| Action batch / step file | Ordered actions, targets, expectations, waits, checkpoints, failure policy. | [protocol.md](protocol.md) (to extend in 0.2) |
| Run receipt | Success, steps, tokens (estimated), bytes, duration, cost. | [protocol.md](protocol.md), `schemas/receipt.schema.json` |
| Error envelope | Stable error class, target, reason, recovery hint. | planned |
| Evidence pack | Redacted run artifacts, trace, network summary and replay constraints. | planned |

## 5. Concurrency, sessions and lifetimes

- A **session** is one browser profile plus zero or more tabs. Sessions have names and are isolated.
- A **document epoch** (`d1`, `d2`, …) changes on navigation or document replacement. Element
  references (`d1/e12`, `d1/f2/e7`) are only valid inside their epoch. A stale ref is an error,
  never a silent click on a same-looking element.
- The daemon communicates over a local socket readable only by the current user. On Unix, socket
  permissions are owner-only; no network port is opened.
- Long workflows run as jobs with checkpoints. `status`, `logs`, `cancel` and `resume` are
  available from CLI and MCP. Cancellation must leave the browser in a known state or record it.
- Tabs opened by target links are tracked and associated with the session; downloads and popups
  belong to the session that started them.
- Sessions time out after inactivity (target: 30 minutes) and release browser processes.

## 6. Security and trust model

- **Untrusted page content:** every observation is labelled as page content. Prompt-injection
  mitigation is best-effort: marking and goal-scoped views reduce exposure; they do not prove
  safety.
- **Secrets:** password values are never rendered in plain text. Cookies, `Set-Cookie`,
  `Authorization`, `Proxy-Authorization` and configured secret values are redacted from
  observations, traces and error logs. Redaction is tested as a first-class requirement.
- **Confirmation:** actions that pay, delete, send, submit or change account settings require an
  explicit confirmation or a reviewed plan with the exact target, URL, document epoch and plan
  hash. A changed page invalidates the approval.
- **Network boundary:** allowed domains are checked before requests; the proxy and profile are
  local. No telemetry is sent by default.
- **Filesystem:** allowed upload paths are explicit; download paths are confined to the run
  directory; file permissions are owner-only for session state.
- **Not provided:** CAPTCHA solving, anti-bot evasion, hidden automation, credential harvesting,
  mass submissions or bypassing access controls.

## 7. Failure model

Actions return a typed error rather than a generic timeout:

| Class | Meaning | Typical recovery |
|---|---|---|
| `not_visible` | Element exists but is not perceivable | scroll, scope observation, wait |
| `disabled` | Control is disabled | wait for state change, inspect form |
| `covered_by` | Another element intercepts the target | inspect overlay, dismiss if allowed |
| `stale_ref` | Reference belongs to an old document epoch or removed node | re-observe, use a fresh ref |
| `ambiguous_target` | More than one candidate matches | scope target or use a selector |
| `frame_detached` | Frame navigated or disappeared | wait, re-resolve frame |
| `navigation_interrupted` | Navigation changed during the wait | retry observation, not the action |
| `download_timeout` | Download did not start or finish | inspect download events, retry policy |
| `rate_limited` | Site is throttling | back off, report to harness |
| `authentication_required` | Session expired or login missing | human handoff |
| `budget_exhausted` | Token, byte, time or price limit reached | raise budget or simplify task |

Each error returns a small relevant observation plus an artifact pointer for the full evidence,
never an unbounded page dump.

## 8. Module map and workstreams

| Workstream | Owns | Primary paths |
|---|---|---|
| A — Browser and sessions | CDP client, Chrome launch, tabs, waits, daemon, profiles, downloads/uploads | `src/browser.rs`, `src/cdp.rs`, `src/session.rs`, `src/download.rs`, `src/upload.rs` |
| B — Observation and budget | observation model, observer, ranker, budget, delta, token counters | `src/observation.rs`, `src/observe.rs`, `src/budget.rs`, `src/delta.rs`, `src/tokens.rs` |
| C — Workflow, network and safety | step runner, expectations, policy, data saver, network capture, secrets, consent, trace | `src/workflow.rs`, `src/batch.rs`, `src/policy.rs`, `src/net.rs`, `src/secrets.rs`, `src/trace.rs` |
| D — Interfaces and extraction | CLI, MCP, local IPC, SDKs, read/extract/PDF, evidence artifacts | `src/main.rs`, `src/mcp.rs`, `src/ipc.rs`, `src/extract.rs`, `src/evidence.rs` |
| E — Quality and release | tests, fuzz/fixtures, benchmark harness, CI, release | `tests/`, `bench/`, `.github/workflows/` |
| F — Community and docs | README, protocol docs, ADRs, branding, issues, feedback | `docs/`, `brand/`, `README.md`, `CONTRIBUTING.md` |

A small team can combine workstreams. The rule is one owner per path and no direct edits to
another owner's module without a pull request.

## 9. Deployment and distribution

- One Rust binary (`saccade`) plus a library crate (`saccade_browser`).
- Package name `saccade-browser`; installed command `saccade`.
- Browser requirement: Chrome or Chromium reachable locally. CI and tests use local fixture pages
  and do not require live websites.
- MCP over stdio for compatibility; local IPC (JSON-RPC/NDJSON over a user-only socket) for
  high-frequency agents; CLI for shell-capable harnesses.
- Optional site adapters and benchmark harness are versioned data files, not compiled in.
- A Blood reference implementation lives in `blood/` as an experimental comparison only; it is not
  required to build or use Saccade.

## 10. Non-goals

- Replacing Chromium or implementing a rendering engine.
- Being an autonomous planner or deciding whether an action is appropriate.
- Solving CAPTCHAs or evading site controls.
- A hosted scraping platform, job queue or multi-tenant service.
- Storing or syncing secrets in the cloud.

## 11. Architecture decisions

- [ADR 0001: Scope and positioning](decisions/0001-scope.md)
- [ADR 0002: Product and package naming](decisions/0002-naming.md)
- [ADR 0003: Blood comparison implementation](decisions/0003-blood-comparison.md) (added with the
  Blood experiment)
