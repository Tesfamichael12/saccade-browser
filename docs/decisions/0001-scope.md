# ADR 0001: Project scope and positioning

- Status: accepted
- Date: 2026-12-30

## Context

Browser agents for LLM-based harnesses commonly pay for large observations, make many model
round-trips, and sometimes continue after a failed step. Existing browser automation tools and
research already cover compact snapshots, delta observations, batching, sessions and MCP servers.

Saccade needs a narrow, defensible role that a small team can build and benchmark.

## Decision

Saccade is an **observation and action layer for browser agents**, not a browser engine or an
autonomous agent.

Its four differentiators are:

1. **Budgeted observation with explicit completeness.** A hard estimated-token budget, priority
   ranking, goal matching, explicit partial results and continuation cursors. The contract is
   "no silent reference loss", not "every reference always fits".
2. **A receipt for every run.** Estimated tokens, measured bytes and time, steps and optional
   cost; later, cost per successful task.
3. **Data modes with measured bytes** for low-bandwidth and metered connections.
4. **Offline evidence and replay diagnostics** that record why a run cannot be faithfully
   replayed.

Checked action batches, deterministic extraction, sessions and MCP are table-stakes capabilities
that make the tool complete; they are not claimed as unique.

## Consequences

- We do not implement a rendering engine. Chromium is controlled over CDP.
- We do not ship an autonomous agent loop; harnesses orchestrate and decide.
- Claims about token savings, speed or cost require a benchmark run with published method.
- Features that do not serve budget, reliability or evidence are deprioritized.
- The protocol is versioned so alternative implementations can exist.
