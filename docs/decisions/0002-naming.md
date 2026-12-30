# ADR 0002: Product and package naming

- Status: accepted
- Date: 2026-12-30

## Context

The product name **Saccade** comes from the rapid eye movement used to jump attention between
points of interest. It fits the "see less, focus on what matters" idea and is already used in the
project documentation.

The bare names `saccade` were already taken on npm, PyPI and crates.io on 30 December 2026. A
package, repository or command that collides with an existing package would be confusing and
could install the wrong software.

## Decision

- Product and brand: **Saccade**
- GitHub repository: `saccade-browser`
- npm, PyPI and crates.io package: `saccade-browser`
- CLI command: `saccade`
- Python import: `saccade_browser`
- Tagline: **See less. Do more. Prove it.**

Availability checked on 30 December 2026:

| Name | npm | PyPI | crates.io | GitHub repo search |
|---|---|---|---|---|
| `saccade` | taken | taken | taken | existing names found |
| `saccade-browser` | available | available | available | no exact repository found |

## Consequences

- Never publish the package as `saccade`; the command name may still be `saccade` via a separate
  binary entry.
- Re-check registry availability before publishing a release.
- If a GitHub organisation becomes available, transfer or rename without changing the package
  name.
