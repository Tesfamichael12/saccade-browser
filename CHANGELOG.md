# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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
