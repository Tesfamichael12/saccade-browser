# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Sessions that stay open between commands: `open`, `click`, `fill`, `select`, `press`, `scroll`,
  `look`, `receipt`, `close`, `sessions`.
- `saccade run` performs checked steps and stops at the first wrong result. Steps such as paying need
  approval first.
- Data modes `full`, `lite` and `text`, spending limits, allowed websites, and a receipt with
  measured bytes and time.
- `saccade mcp` offers the same functions to AI agents with four tools.
- `saccade export` saves a table or list of the page as CSV or JSON.
- `saccade check` reads a saved receipt in an automated test and fails when the run failed or cost more
  than allowed.
- `trace record --screenshot` keeps a picture of a failed run, unless a secret was typed.
  `trace replay --steps` tries changed steps on a recorded run.
- Python library without dependencies (`python/`), shell completion and manual pages.
- [User guide](docs/guide.md), a short Amharic introduction, starter tasks and release automation.
- `saccade trace record`, `replay` and `inspect`: one file per run, without passwords and cookies,
  that can be repeated without a network.
- Comparison with other browser tools on ten tasks (`bench/`).
- `bench/any_agent.py` lets any AI that can run commands do the ten tasks. Claude finished all of them.
- Comparison with a real AI model (`bench/model.py`). It shows the price first and needs a spending limit.
- Saccade runs on Windows, with Chrome or Edge. The automatic tests run on Linux, macOS and Windows.
- Schemas for steps and trace manifests. The receipt schema has a new, nested form.
- `saccade look <url>` opens a page in Chrome or Chromium and prints a short view within a token
  limit, with item states, embedded frames, shadow DOM and notes about unreadable parts.
- `saccade view` prints the view of a page saved with `look --save-sample`, without a browser.
- Password, one-time-code and card fields are detected and hidden automatically.
- `states` field for items, in both versions.
- `saccade doctor` checks that the browser can be found and started.
- Phase-by-phase build plan for the Rust and Blood versions (`docs/phases/`), with a feature list,
  research questions (`docs/research.md`), a threat model (`docs/threat-model.md`) and ADR 0004.
- Real token counting with `o200k_base`, now the default for `budget` and `bench`. Use
  `--tokenizer approx` for the old estimate.
- Shared test cases and a random comparison for the Rust and Blood versions (`conformance/`).
- Blood version: JSON results, `diff`, validation, stable error names, `o200k_base` token counts, and
  `look`, which reads one page in Chrome.
- `truncated` field listing items whose text was shortened to fit the budget.
- `budget_too_small` error that reports the smallest budget that works.
- Complete architecture document (`docs/architecture.md`).
- Implementation status matrix for team members (`docs/implementation-status.md`).
- Core features and positioning document (`docs/core-features.md`, renamed from positioning).
- Experimental Blood comparison implementation (`blood/`), covering budget and delta parity
  with VM tests and a comparison benchmark script.
- `saccade bench` command for in-process budget benchmarking.
- First Blood-vs-Rust comparison result (`blood/RESULTS.md`): identical checksums, Blood
  0.68–0.73× the Rust wall time on this machine (10k–20k iterations; not a general language claim).

### Changed

- Over MCP, the hint for the next part is now `cursor v1...`, as the tool needs it.
- A page that never stops working while it loads now gives `navigation_timeout`, not `browser_timeout`.
- Saccade starts about 0.07 s faster, because it prepares token counting while the browser starts.
- Cursors are now text such as `v1.3.d903e585`. A cursor is refused with `stale_cursor` after the page or
  the goal has changed. Repeat the goal when you continue.
- Command errors now start with a stable name, such as `error: invalid_cursor: ...`.
- The Blood program takes named options instead of positional ones.
- `blood/compare.py` tests pages of 6 to 3,000 items with equal work and alternating runs.
- Protocol version is now 0.2. A budget too small for any item is an error instead of an
  empty result, and a view with a shortened item is never `complete`.

### Fixed

- An action whose change report did not fit in `--max-tokens` was done but reported only as
  `budget_too_small`. The answer now says that it was done, and the next answer shows the changes.
- Notes and the final line break count toward the limit of a view, in both versions. Many browser dialogs
  give one note instead of one each.
- Error messages cut the names of very long items, and suggest the right item for a misspelled name.
- A session can open a new page after the current one crashed.
- A page with an endless script ends with an error soon after the time limit, not after a minute.
- A browser that is killed or frozen leaves no files or programs behind.
- Budgets are no longer far too generous for Amharic and similar scripts.
- Large pages no longer slow down sharply: 3,000 items that all fit take about 5 ms instead of 817 ms.
- A page that fits whole is returned whole, even if the last item is shorter than the hidden-items
  marker.
- Blood: items from another document are no longer reported as restored.
- Paging no longer gets stuck on an item larger than the token budget.

### Security

- Chrome no longer contacts Google by itself. Before, it also sent the structure of forms on the page.
- Sensitive values are now hidden in JSON and debug output. Previously `saccade diff --format json`
  printed them.
- JSON format errors no longer quote the input, which could reveal a secret.

## [0.1.0] - 2026-12-30

### Added

- Initial repository structure, documentation and governance files.
- Observation model with explicit document scope, element references and priority levels.
- Token-budgeted observation output with an estimated-token counter, priority ranking, goal
  matching, explicit completeness, omitted-item accounting and continuation cursors.
- Delta reports between two observations, including optional history for restored elements.
- Run receipt model covering steps, estimated tokens, bytes, duration and optional cost.
- Offline `saccade` CLI commands: `budget`, `diff`, `validate` and `doctor`.
- JSON Schemas for observations, budgeted observations, deltas and receipts.

[Unreleased]: https://github.com/Tesfamichael12/saccade-browser/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/Tesfamichael12/saccade-browser/releases/tag/v0.1.0
