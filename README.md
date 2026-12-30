# Saccade

> **See less. Do more. Prove it.**

[![CI](https://github.com/Tesfamichael12/saccade-browser/actions/workflows/ci.yml/badge.svg)](https://github.com/Tesfamichael12/saccade-browser/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE.md)

Saccade is an open-source **observation and action layer for browser agents**. It gives an agent
the smallest sufficient page view, reports partial observations explicitly, runs checked action
batches, and produces a receipt for every run: estimated tokens, network bytes, latency and
success.

Saccade is a tool, not an autonomous agent. The agent harness decides what to do; Saccade owns the
browser contract, budgets and evidence.

## What this is — and what it is not

**Saccade is:**

- a budgeted observation protocol with explicit completeness and continuation cursors;
- a Rust CLI, MCP server and local IPC interface for browser agents;
- a checked workflow runner with deterministic extraction and actionable failures;
- a run receipt and evidence system: tokens, bytes, time, steps and cost;
- a reproducible benchmark for browser-agent tools, including paired English/Amharic pages.

**Saccade is not:**

- a browser engine or a Chromium replacement;
- an autonomous web agent;
- a CAPTCHA solver or automation-concealment tool;
- a reason to ignore website terms, authorization or privacy rules.

## Project status

**Early development — `0.1.0`.** The repository currently contains the protocol model, the
budgeted observation engine, delta reports, receipt types and an offline CLI for inspecting
observations. The Chrome DevTools Protocol (CDP) browser backend, MCP server and workflow runner
are the next milestones; see [docs/protocol.md](docs/protocol.md) and the roadmap below.

Nothing in this repository promises a measured speedup yet. Benchmark numbers will be published
with their configurations, raw traces and failure rates.

## Quick start

Requirements: Rust 1.96 or later.

```bash
git clone https://github.com/Tesfamichael12/saccade-browser.git
cd saccade-browser
cargo build --release
cargo test
```

Try the offline observation tools:

```bash
# Apply a 120-token budget with a goal
cargo run --quiet -- budget \
  --input examples/observation.json \
  --max-tokens 120 \
  --goal "checkout"

# Continue an explicitly partial observation
cargo run --quiet -- budget \
  --input examples/observation.json \
  --max-tokens 120 \
  --cursor 3

# Compare two observations
cargo run --quiet -- diff \
  --before examples/observation-before.json \
  --after examples/observation-after.json

# Run the in-process budget benchmark
cargo run --release -- bench \
  --input examples/observation.json \
  --iterations 1000 \
  --max-tokens 120 \
  --goal "checkout"

# Check the local installation
cargo run --quiet -- doctor
```

`budget` prints estimated-token accounting, an explicit `complete` flag, reference counts and a
`next_cursor` when something was omitted.

## Core principles

1. **The smallest sufficient observation.** Do not send the page; send what the task needs.
2. **No silent reference loss.** Partial observations are explicit and resumable.
3. **Checked actions.** A workflow stops at the first unmet expectation instead of continuing on
   the wrong page.
4. **Costs are visible.** Tokens, bytes, time and estimated price belong in every receipt.
5. **Evidence over claims.** Benchmarks include baselines, run counts and raw results.
6. **Safe defaults.** Side-effecting steps are not retried automatically. Secrets are references.

## Repository layout

```text
saccade-browser/
├── src/                 Rust library and `saccade` CLI
├── tests/               Protocol and behaviour tests
├── examples/            Small JSON observations and workflow examples
├── schemas/             Versioned JSON Schemas
├── blood/               Experimental Blood parity/benchmark implementation
├── docs/
│   ├── core-features.md Core features, positioning and selling points
│   ├── architecture.md  System architecture and component model
│   ├── implementation-status.md  What exists and who can build next
│   ├── protocol.md      Observation, delta and run-receipt contract
│   └── decisions/       Architecture decision records
├── .github/             CI, issue forms and pull-request template
├── README.md
├── LICENSE.md           MIT
├── CONTRIBUTING.md
├── CODE_OF_CONDUCT.md
├── SECURITY.md
└── CHANGELOG.md
```

## Roadmap

- `0.1.x` — protocol types, budgeted observation, delta reports, receipts, offline CLI.
- `0.2.x` — CDP browser backend, compact page views, sessions and data modes.
- `0.3.x` — checked batches, structured extraction, downloads/uploads, pagination.
- `0.4.x` — MCP server, async jobs, evidence packs and budget gates.

See [docs/core-features.md](docs/core-features.md) for the product position,
[docs/architecture.md](docs/architecture.md) for the complete system design,
[docs/protocol.md](docs/protocol.md) for the wire contract, and
[docs/implementation-status.md](docs/implementation-status.md) for what exists and what team
members can pick up next.

## Experimental Blood comparison

[`blood/`](blood/) contains a parallel implementation of the budget and delta core in Blood, a
pre-alpha systems language, for comparison only. It is pinned to Blood `0.0.27`, passes
`blood check` and `blood test --engine vm` (8 tests), and is not part of the Rust release path.
Native builds and timing need Clang 16+; run `python3 blood/compare.py` after installing it.

## Contributing

Contributions are welcome — code, tests, docs, translations, benchmarks and bug reports.
Read [CONTRIBUTING.md](CONTRIBUTING.md) and look for issues labelled `good first issue`.

## Security

Report vulnerabilities privately as described in [SECURITY.md](SECURITY.md). Do not open a public
issue for a security problem.

## Responsible use

Follow each website's terms and privacy rules. Saccade does not solve CAPTCHAs or hide automation.
Never commit credentials or saved browser sessions.

## License

MIT. See [LICENSE.md](LICENSE.md).
