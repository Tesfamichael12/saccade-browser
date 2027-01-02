# Saccade Implementation Status

Last updated: 2 January 2027.

The [feature list](phases/features.md) shows every feature, its level and its status in Rust and Blood. This
page adds where the code is and what is still open. **Update both in the pull request that changes a
feature.** A feature is Done only when it works, has a test and is documented.

## Where things are

| Area | Code | Tests |
|---|---|---|
| Items, validation, hidden secrets | `src/observation.rs` | unit tests, `conformance/` |
| Ranking, token limit, paging | `src/budget.rs`, `src/tokens.rs` | unit tests, `conformance/` |
| Change reports | `src/delta.rs`, `src/changes.rs` | unit tests, `conformance/` |
| Chrome: starting, connecting, reading a page | `src/browser.rs`, `src/cdp.rs`, `src/observe.rs`, `src/look.rs` | `tests/browser.rs` |
| Differences between Linux, macOS and Windows | `src/os.rs` | all tests run on the three systems |
| Lasting identifiers | `src/identity.rs` | unit tests, `tests/browser.rs` |
| Sessions, actions, checked steps | `src/session.rs`, `src/act.rs`, `src/workflow.rs`, `src/ipc.rs` | `tests/session.rs`, `tests/steps.rs` |
| Allowed sites, approval, secrets | `src/policy.rs`, `src/secrets.rs` | `tests/session.rs`, `tests/steps.rs` |
| Data modes and receipts | `src/net.rs`, `src/receipt.rs` | `tests/data.rs` |
| Record and replay | `src/trace.rs`, `src/tape.rs` | `tests/trace.rs` |
| AI agents (MCP) | `src/mcp.rs` | `tests/mcp.rs` |
| Table and list export | `src/export.rs` | unit tests, `tests/session.rs` |
| Python library | `python/` | `python/tests/` |
| Comparison with other tools | `bench/` | checks success on the page itself |
| Blood version | `blood/` | `blood/*_tests.blood`, `conformance/`, `blood/compare_*.py` |

## Still open

| What | Why it is open |
|---|---|
| A comparison with a real AI model | [The program](../bench/model.py) is ready. It has not run, because it costs money. Claude finished [ten tasks](../bench/results/agent-claude.json) with Saccade, but we do not know how the other tools would do, or how small a view an agent can work with |
| The GitHub workflow for releases | It runs when the first version tag is pushed. The workflow for tests has run |
| Installation by someone outside the team | Needs people |
| The Amharic pages and introduction | A fluent speaker must check them |
| Downloads and file uploads | Not built |
| Saved logins | Postponed: needs a careful security design |

The [known limits](guide.md#known-limits) explain what users should expect. The
[starter tasks](starter-tasks.md) are good first changes.

## Before a feature is Done

- A test shows that it works, without a live website or a real password.
- Errors have a stable name and are in the protocol.
- A test shows that no secret appears in new output.
- Changes to the protocol or schemas are documented, and both are in the changelog.
- Anything that could change cost or speed is measured.
