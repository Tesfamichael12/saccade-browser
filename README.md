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
- a command-line program, an MCP server and a Python library for browser agents;
- a checked workflow runner with deterministic extraction and actionable failures;
- a run receipt and evidence system: tokens, bytes, time, steps and cost;
- a reproducible benchmark for browser-agent tools, including paired English/Amharic pages.

**Saccade is not:**

- a browser engine or a Chromium replacement;
- an autonomous web agent;
- a CAPTCHA solver or automation-concealment tool;
- a reason to ignore website terms, authorization or privacy rules.

## Project status

**Early development — `0.1.0`, not released.** Reading, acting, checking, receipts, the MCP server and
offline replay work with Chrome on Linux, macOS and Windows. The [feature list](docs/phases/features.md) shows the status of
every part, and the [known limits](docs/guide.md#known-limits) say when not to use it.

In our [comparison](bench/RESULTS.md), Saccade returned the fewest tokens in total, but it was not the
fastest. A fixed script did those tasks. In a [first small test with a real AI](bench/RESULTS.md#first-test-with-a-real-ai),
Claude finished all ten, once each. Other AI models have not been tested.

## Quick start

Requirements: Rust 1.96 or later.

```bash
git clone https://github.com/Tesfamichael12/saccade-browser.git
cd saccade-browser
cargo build --release
cargo test
```

Use a real page (needs Chrome or Chromium; on Windows, Edge works too and the program is `target\release\saccade.exe`):

```bash
saccade=target/release/saccade
$saccade look en.wikipedia.org --max-tokens 300   # read a page once

$saccade open example.com                         # keep it open and act on it
$saccade click 'link:Learn more'
$saccade run steps.json                           # checked steps, stops at the first wrong result
$saccade receipt                                  # tokens, data and time used
$saccade close

$saccade trace record run.trace example.com steps.json
$saccade trace replay run.trace                   # the same run without a network
$saccade mcp                                      # the same functions for AI agents
```

The [user guide](docs/guide.md) explains every step. The formats are in the
[protocol](docs/protocol.md). The comparison with other tools is in
[bench/RESULTS.md](bench/RESULTS.md).

Try the offline observation tools:

```bash
# Apply a 60-token budget with a goal
cargo run --quiet -- budget \
  --input examples/observation.json \
  --max-tokens 60 \
  --goal "checkout"

# Continue it: repeat the goal and pass its next_cursor
cargo run --quiet -- budget \
  --input examples/observation.json \
  --max-tokens 60 \
  --goal "checkout" \
  --cursor v1.3.d903e585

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

Tokens are counted with `o200k_base`, which is an estimate for models that use another tokenizer.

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
├── conformance/         Test cases shared by the Rust and Blood versions
├── blood/               Blood version, an experiment that reads pages
├── bench/               Test pages and the comparison with other tools
├── python/              Python library
├── brand/               Logo and colours
├── docs/
│   ├── core-features.md Core features, positioning and selling points
│   ├── architecture.md  System architecture and component model
│   ├── implementation-status.md  What exists and who can build next
│   ├── guide.md         User guide
│   ├── report/          Final report, case study, claims and presentation
│   ├── phases/          Build plan and feature list, one document per phase
│   ├── research.md      Questions the project will answer
│   ├── threat-model.md  Risks and protections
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

The work is divided into eight documented phases, for both the Rust and Blood versions. See
[docs/phases/](docs/phases/README.md).

See [docs/core-features.md](docs/core-features.md) for the product position,
[docs/architecture.md](docs/architecture.md) for the complete system design,
[docs/protocol.md](docs/protocol.md) for the wire contract, and
[docs/implementation-status.md](docs/implementation-status.md) for what exists and what team
members can pick up next.

## Rust and Blood

[`blood/`](blood/) contains a second version in Blood, a young systems language. It reads pages and passes the
same [shared test cases](conformance/README.md), but it cannot click or replay. Reading a page takes the
same time in both. We release the Rust version; the [case study](docs/report/rust-and-blood.md) explains why.
You do not need Blood to use Saccade.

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
