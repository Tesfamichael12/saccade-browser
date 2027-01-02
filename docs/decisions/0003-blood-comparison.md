# ADR 0003: Blood comparison implementation

- Status: accepted; role of Blood changed by [ADR 0004](0004-two-implementations.md)
- Date: 2026-12-30

## Context

The project's reference implementation is Rust. We want to evaluate whether a second
implementation in Blood — a pre-alpha systems language with fast compile/check feedback and
native code generation — is useful for comparison and possibly for a hot path later.

Adding a second implementation has costs: it can drift from the Rust protocol, confuse users
about which package is canonical, and depend on a toolchain with no backward compatibility before
1.0. It should therefore be isolated and optional.

## Decision

Add `blood/` as an experimental comparison implementation:

- same budget and delta logic as the Rust core, tested under the Blood VM;
- pinned to the Blood version documented in `blood/README.md` (0.0.27 at the time of writing);
- uses only `std`, no external packages;
- not published to registries;
- not required by the Rust CI job;
- benchmarked only through `blood/compare.py` on a machine with Clang 16+;
- results are reported with toolchain versions, fixture, commands and all outputs.

## Consequences

- The reference implementation and contract remain Rust + `docs/protocol.md`.
- Any change to ranking, budgeting or delta semantics must update both implementations, or
  explicitly record the divergence in `docs/implementation-status.md`.
- Blood syntax and APIs may break between releases; upgrades are deliberate and pinned.
- The comparison is a measurement, not an argument that one language is universally faster.
