# ADR 0004: Develop Rust and Blood, then choose

- Status: completed by [ADR 0005](0005-rust.md), which proposes Rust
- Date: 2027-01-01
- Changes: [ADR 0003](0003-blood-comparison.md), which limited Blood to a comparison experiment

## Context

The first recorded test showed the Blood core finishing 20,000 calls about 195 ms sooner than the
Rust core. The team wants to continue both versions and choose using results from the finished
work.

That test used one page with 6 items and did not include a browser. It is a reason to investigate
further, not enough to choose a language.

Blood is pre-alpha. Version 0.0.27 can start other programs, and its documentation describes a
WebSocket client and C libraries. We found no tokenizer or keychain. Nobody has yet shown Blood
controlling Chrome.

## Decision

- Develop both versions through the [project phases](../phases/README.md).
- Treat `docs/protocol.md` and the shared test cases as the definition of correct behaviour.
- Run an early experiment to choose Blood's route: the full tool, or only the core called by Rust.
- Do not let a missing Blood feature block the Rust version.
- Choose in [Phase 6](../phases/phase-6-release.md) using rules agreed before the final
  measurements.

## Consequences

- Changes to shared behaviour must be made twice, or the gap must be recorded.
- The team needs at least two people who can work on Blood.
- Blood stays pinned to one compiler version, and upgrades are deliberate.
- ADR 0003 still applies to fair measurement and to not publishing Blood before a decision.
- Rust remains the reference version until Phase 6.
