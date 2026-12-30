# Saccade Implementation Status

Last updated: 30 December 2026 (commit `main` after the initial core and docs).

This file tells contributors what exists, what is partial and what is still open. **Update this
file in the same pull request that changes a capability.** Do not mark something Implemented
without a test or an explicit verification step.

Status meanings:

- **Implemented** — code, tests and documentation exist and pass CI.
- **Partial** — some code or schema exists, but behaviour or tests are incomplete.
- **Scaffolded** — interfaces/docs exist but runtime behaviour is absent.
- **Not started** — no implementation yet.
- **Deferred / non-goal** — deliberately out of scope for this phase.

## 1. Summary

| Area | Status | Notes |
|---|---|---|
| Observation model and validation | Implemented | `src/observation.rs`, unit tests |
| Priority inference and ranking | Implemented | dialog → control → heading → text |
| Token-budgeted observation | Implemented | hard estimated-token limit, goal match, explicit completeness, cursor |
| Delta reports | Implemented | added/changed/removed/restored (restored needs history) |
| Run receipt data model | Implemented (types only) | collector in the runtime is not built |
| Offline CLI | Implemented | `budget`, `diff`, `validate`, `doctor` |
| JSON Schemas | Implemented | observation, budgeted observation, delta, receipt |
| Protocol documentation | Partial | offline 0.1 protocol documented; action/evidence protocols still planned |
| Benchmark method | Scaffolded | policy only; no harness or results yet |
| Browser/CDP runtime | Not started | next major milestone |
| MCP server | Not started | planned after session/CDP foundation |
| Python/TypeScript SDK | Not started | thin IPC/JSON wrappers |
| Blood comparison implementation | Implemented; first benchmark recorded | budget + delta parity, 8 VM tests; Blood ≈0.68–0.73× Rust wall time on 10k–20k iterations (one machine); see §4 |

## 2. Feature-by-feature matrix

### Observation and budget (Workstream B)

| Capability | Status | Where | Next acceptance step |
|---|---|---|---|
| Observation JSON model | Implemented | `src/observation.rs`, `schemas/observation.schema.json` | — |
| Validate document/node IDs and duplicates | Implemented | `Observation::validate` | — |
| Priority inference from role/interactivity | Implemented | `Node::effective_priority`, tests | — |
| Redact `sensitive` node values | Implemented | `Node::render_line`, tests | runtime must auto-mark password fields |
| Configurable token counter trait | Implemented | `src/tokens.rs` | add model tokenizer adapters later |
| Approximate token counter (default) | Implemented | `src/tokens.rs` | document that it is not exact billing |
| Goal-aware ranking | Implemented | `src/budget.rs` | add benchmark for goal-match quality |
| Hard token budget | Implemented | `src/budget.rs` | — |
| Explicit `complete`, omitted counts, `next_cursor` | Implemented | `BudgetedObservation` | — |
| Cursor continuation | Implemented | `budget` + tests | — |
| Automatic representation choice (`look --auto`) | Not started | planned `src/observe.rs` | heuristic + benchmark |
| DOM-text fallback when AX is incomplete | Not started | planned `src/observe.rs` | fixtures with canvas/shadow DOM |
| Screenshot cost/selection | Not started | planned `src/observe.rs` | compare AX vs screenshot tokens |
| Stable refs across DOM rebuilds | Partial (design) | `docs/architecture.md`, `src/observation.rs` | implement identity matching with tests |
| Document epochs / stale-ref errors | Not started | planned `src/session.rs` | reject refs from old documents |

### Delta and receipts (Workstream B/C)

| Capability | Status | Where | Next acceptance step |
|---|---|---|---|
| Delta added/changed/removed | Implemented | `src/delta.rs`, tests | — |
| Restored detection with history | Implemented | `diff_with_history`, tests | integrate into session history |
| Compact delta text markers | Implemented | `Delta::render_text` | add range compression if needed |
| Receipt data model | Implemented | `src/receipt.rs`, schema | — |
| Receipt collector (tokens/bytes/time) | Not started | planned `src/receipt.rs` runtime | fill from observer and network events |
| Cost per successful task | Partial | `RunReceipt::estimated_cost_per_success` | benchmark runs + price config |
| CI budget gate | Not started | planned `src/report.rs` | `budget check` command |

### Browser, sessions and actions (Workstream A/C)

| Capability | Status | Next acceptance step |
|---|---|---|
| Chrome/Chromium launch + CDP connection | Not started | open a local page, return one observation |
| Headed and headless mode | Not started | expose `--headed` and verify both |
| Tab/target management | Not started | list/open/select tabs with stable IDs |
| Frame and shadow DOM handling | Not started | observe + expect inside frames |
| Page settle / expectation waits | Not started | deterministic wait tests |
| Checked action batches (`run`) | Not started | stop at first unmet `expect` |
| Dry-run and resume checkpoints | Not started | `--dry-run` and `--resume` tests |
| Typed action errors | Not started | error taxonomy from architecture §7 |
| Downloads/upload file inputs | Not started | download event and upload tests |
| Pagination / infinite scroll / virtual list | Not started | collector tests on local fixtures |
| Session daemon + local socket | Not started | second command reuses browser |
| Encrypted profiles / login handoff | Not started | headed login then headless reuse |
| Data saver modes + byte accounting | Not started | match DevTools within 5% |
| Passive network capture/in-session request | Not started | local fixture capture tests |
| Human handoff | Not started | pause/resume workflow |
| Consent policy and overlay detection | Not started | policy tests |
| Secrets and automatic redaction | Partial (manual `sensitive` flag only) | keychain + password/cookie/header redaction tests |
| Guarded side-effect confirmations | Not started | plan hash and stale-approval rejection |

### Extraction, evidence and integration (Workstream D)

| Capability | Status | Next acceptance step |
|---|---|---|
| Main-content markdown/text/html read | Not started | deterministic fixture extraction |
| List/table extraction with schema | Not started | JSON + CSV tests |
| PDF text extraction | Not started | page-range fixture test |
| Evidence pack / redacted trace | Not started | one run zip + replay constraints |
| Async jobs / status / cancel / resume | Not started | long flow test |
| MCP server (small tool surface) | Not started | open/look/run/read/session calls |
| Local IPC protocol | Not started | NDJSON job/event test |
| Python SDK | Not started | thin wrapper over IPC |
| TypeScript SDK | Not started | thin wrapper over IPC |
| Watch (`--once`, exit codes) | Not started | change/no-change/error tests |
| JUnit/JSON CI reporter | Not started | reporter fixture |
| Site adapters | Not started | one adapter test fixture |

### Quality, benchmark and community (Workstreams E/F)

| Capability | Status | Where | Next acceptance step |
|---|---|---|---|
| Unit tests for core | Implemented | `src/*` tests | 22 unit tests at last check |
| Integration contract tests | Implemented | `tests/protocol_contract.rs` | extend for new envelopes |
| CI format/lint/test/build | Implemented | `.github/workflows/ci.yml` | keep green on every PR |
| Dependency audit in CI | Implemented | `cargo audit` job | — |
| Benchmark method document | Implemented | `docs/benchmark-method.md` | — |
| Local benchmark pages and task suite | Not started | planned `bench/` | commit pages + runner |
| Token/byte/cost benchmark harness | Not started | planned `bench/` | publish first baseline |
| English–Amharic paired fixtures | Not started | planned `bench/` | add paired pages and metrics |
| Issue templates / PR template | Implemented | `.github/` | — |
| README, CONTRIBUTING, CoC, SECURITY | Implemented | repo root | keep updated |
| Branding assets | Not started | planned `brand/` | logo, colors, social preview |
| Promotion / feedback log | Not started | planned `docs/community/` | post links and decisions |

## 3. How to claim and finish a task

1. Pick an item with status **Not started** or **Partial**.
2. Open or comment on an issue that names the capability and this file's row.
3. Write the test or fixture first (see Architecture §3 for the expected flow).
4. Implement the smallest complete slice; do not mix unrelated areas.
5. Run `cargo fmt --all -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`,
   `cargo test --all-targets --all-features`.
6. Update this file (status and next acceptance step) and `CHANGELOG.md` under `Unreleased`.
7. Open a pull request using the template.

### Definition of done for runtime features

- local deterministic test passes in CI;
- no live website or real credential required;
- errors are typed and documented;
- no secret appears in output or fixtures (add a redaction test);
- protocol/schema changes are versioned and documented;
- benchmark-relevant changes have a measurement or a note that measurement is pending.

## 4. Blood comparison implementation

A parallel implementation of the budget/delta core is kept in `blood/` for language and
performance comparison only. It is not part of the Rust release path and must not be published as
the `saccade` package.

- Status: **Implemented under the Blood VM** — `blood check` passes and
  `blood test --engine vm` passes 8 tests (ranking, budget, cursor, redaction, delta, restored,
  JSON decode).
- Native build: verified after installing Clang 18.1.8 locally (Clang 14 is not sufficient).
- Benchmark: first recorded run in `blood/RESULTS.md` — Blood ran in ~0.68–0.73× Rust wall time
  with identical checksums (10k and 20k iterations, one laptop; not a general language claim).
- Comparison command: `python3 blood/compare.py --iterations 20000 --max-tokens 120 --goal checkout`.
- See `blood/README.md` and `blood/RESULTS.md` for the pinned Blood version, commands, status and
  benchmark outputs.

## 5. Known gaps and risks

- The approximate token counter (`approx-chars-per-token`) is **not** a model tokenizer. Benchmarks
  must label it and, where provider billing matters, measure the provider's tokenizer.
- `Node::sensitive` is currently the only redaction mechanism. Runtime collection must set it
  automatically for password fields and redact cookies/headers before MCP responses.
- The dominant cost in real agent loops is the full conversation context, not only our
  observation. Receipts must distinguish "tokens in Saccade output" from "full model bill".
- Chrome automation edge cases (downloads, PDFs, iframes, shadow DOM, mobile viewports) need
  explicit fixtures; do not assume a generic snapshot handles them.
- The Blood toolchain is pre-alpha and its API changes between releases. Pin the compiler version
  in the package and update the benchmark only when the toolchain is upgraded deliberately.
