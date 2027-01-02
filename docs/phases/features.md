# Feature List

Every planned feature in one place. Each phase document explains its features in detail.

**How to use this page:** choose a feature, open its phase document, build it with a test, then
update the status here in the same pull request.

| Status | Meaning |
|---|---|
| Done | Works, has tests and is documented |
| Partial | Some of it works; the missing part is stated |
| Not started | No code yet |

| Level | Meaning |
|---|---|
| Must | The phase cannot finish without it |
| Should | Valuable, but can move to later if recorded |

## The features that make Saccade different

| Claim | Main features |
|---|---|
| **Hard token budget** | F0.2 paging that ends, F0.3 shortened items, F0.4 real token counter, F0.5 safe cursors |
| **Receipt for every run** | F3.5 byte counter, F3.7 live receipt, F3.8 receipt for failures, F3.10 spending limits |
| **Data modes** | F3.1 full, F3.2 lite, F3.3 text, F3.6 blocked request counter |
| **Explained offline replay** | F5.1 record, F5.3 secret removal, F5.4 offline replay, F5.6 warnings |

Checked batches (F2.7) and the 20 planted failures (F2.15) support all four, because a low cost has
no value if the task failed.


## Phase 0: Correct core

Details: [phase-0-core.md](phase-0-core.md)

| ID | Feature | Level | Rust | Blood |
|---|---|---|---|---|
| F0.1 | Shared test cases | Must | Done: 45 of 45 pass | Done: 45 of 45 pass |
| F0.2 | Paging that always ends | Must | Done | Done |
| F0.3 | Shortened items | Must | Done | Done |
| F0.4 | Real token counter | Must | Done | Done |
| F0.5 | Safe cursors | Must | Done | Done |
| F0.6 | Secrets hidden everywhere | Must | Done | Done |
| F0.7 | Complete change reports | Must | Done in sessions; `diff` does not say where new items belong | As in Rust for `diff`; it has no sessions |
| F0.8 | Fast large pages | Must | Done | Done |
| F0.9 | Fair goal matching | Must | Done | Done |
| F0.10 | Typed errors | Must | Done | Done |
| F0.11 | Blood browser experiment | Must | Not needed | Done: it can control Chrome |
| F0.12 | Fair speed test | Must | Done: two computers | Done: two computers |
| F0.13 | Randomized tests | Should | Done: compared with Blood | Done: compared with Rust |

## Phase 1: Read a page

Details: [phase-1-read.md](phase-1-read.md)

| ID | Feature | Level | Rust | Blood |
|---|---|---|---|---|
| F1.1 | Browser launcher | Must | Done | Partial: no visible window |
| F1.2 | Page loading | Must | Done | Done |
| F1.3 | Compact page view | Must | Done | Done |
| F1.4 | Item states | Must | Done | Done |
| F1.5 | Text fallback | Must | Done | Done |
| F1.6 | Honest gaps | Must | Done | Done |
| F1.7 | Lasting IDs | Must | Done | Not started |
| F1.8 | Document epochs | Must | Done | Not started |
| F1.9 | Automatic secret detection | Must | Done | Done |
| F1.10 | Look closer | Must | Done | Done |
| F1.11 | Frames and shadow DOM | Must | Done | Done |
| F1.12 | Installation check | Must | Done | Not started |
| F1.13 | Saved page samples | Must | Done | Partial: reads samples, does not save them |
| F1.14 | Visible-first ranking | Should | Postponed: without a goal, page order already puts the top first | Not started |

## Phase 2: Act and check

Details: [phase-2-act.md](phase-2-act.md)

| ID | Feature | Level | Rust | Blood |
|---|---|---|---|---|
| F2.1 | Background session | Must | Done | Not started |
| F2.2 | Named sessions | Must | Done | Not started |
| F2.3 | Basic actions | Must | Done | Not started |
| F2.4 | Checks before acting | Must | Done | Not started |
| F2.5 | Targets by role and name | Must | Done | Not started |
| F2.6 | Settle rule | Must | Done | Not started |
| F2.7 | Checked batches | Must | Done | Not started |
| F2.8 | Recovery steps | Must | Done | Not started |
| F2.9 | Trial run | Must | Done | Not started |
| F2.10 | Change reports | Must | Done | Not started |
| F2.11 | Typed errors | Must | Done | Not started |
| F2.12 | Site limits | Must | Done | Not started |
| F2.13 | Risky-action confirmation | Must | Done | Not started |
| F2.14 | Secret inputs | Must | Done | Not started |
| F2.15 | Planted-failure suite | Must | Done | Not started |
| F2.16 | First comparison | Must | Done | Not started |
| F2.17 | Continue a stopped batch | Should | Done | Not started |

## Phase 3: Data and receipts

Details: [phase-3-data.md](phase-3-data.md)

| ID | Feature | Level | Rust | Blood |
|---|---|---|---|---|
| F3.1 | Full mode | Must | Done | Not started |
| F3.2 | Lite mode | Must | Done | Not started |
| F3.3 | Text mode | Should | Done | Not started |
| F3.4 | Exceptions | Must | Done | Not started |
| F3.5 | Byte counter | Must | Done | Not started |
| F3.6 | Blocked request counter | Must | Done | Not started |
| F3.7 | Live receipt | Must | Done | Not started |
| F3.8 | Receipt for failed runs | Must | Done | Not started |
| F3.9 | Price estimate | Must | Done | Not started |
| F3.10 | Spending limits | Must | Done | Not started |
| F3.11 | Settings file | Must | Done | Not started |
| F3.12 | Blocking hint | Should | Done | Not started |
| F3.13 | Largest downloads | Should | Done | Not started |
| F3.14 | CI cost check | Should | Done | Not started |

## Phase 4: Agents and benchmark

Details: [phase-4-agents.md](phase-4-agents.md)

| ID | Feature | Level | Rust | Blood |
|---|---|---|---|---|
| F4.1 | MCP server | Must | Done | Not started |
| F4.2 | Four small tools | Must | Done | Not started |
| F4.3 | Helpful errors | Must | Done | Not started |
| F4.4 | Person-only approval | Must | Done | Not started |
| F4.5 | Ten local test pages | Must | Done | Not started |
| F4.6 | English/Amharic pairs | Must | Done; a fluent speaker must check the Amharic | Not started |
| F4.7 | Automatic success checks | Must | Done | Not started |
| F4.8 | Model-free benchmark | Must | Done | Not started |
| F4.9 | Model benchmark | Must | Partial: one AI finished 10 of 10 tasks with Saccade; the comparison of tools has not run, because it costs money | Not started |
| F4.10 | Feature comparison | Must | Done | Not started |
| F4.11 | Budget curve | Must | Done | Not started |
| F4.12 | One-command report | Must | Done | Not started |
| F4.13 | Table and list export | Should | Done | Not started |
| F4.14 | Python library | Should | Done | Not started |

## Phase 5: Record and replay

Details: [phase-5-replay.md](phase-5-replay.md)

| ID | Feature | Level | Rust | Blood |
|---|---|---|---|---|
| F5.1 | Record a run | Must | Done | Not started |
| F5.2 | One trace file | Must | Done | Not started |
| F5.3 | Secret removal | Must | Done | Not started |
| F5.4 | Offline replay | Must | Done | Not started |
| F5.5 | Result comparison | Must | Done | Not started |
| F5.6 | Replay warnings | Must | Done | Not started |
| F5.7 | Fixed clock and random values | Must | Done | Not started |
| F5.8 | Exit codes | Must | Done | Not started |
| F5.9 | Safe file opening | Must | Done | Not started |
| F5.10 | Trace check | Must | Done | Not started |
| F5.11 | Shared format | Must | Done | Not started |
| F5.12 | Failure screenshot | Should | Done | Not started |
| F5.13 | Test a changed step file | Should | Done | Not started |

## Phase 6: Decide and release

Details: [phase-6-release.md](phase-6-release.md)

| ID | Output | Level | Status |
|---|---|---|---|
| F6.1 | Agreed comparison rules | Must | Done: written before the measurement |
| F6.2 | Final Rust and Blood results | Must | Done on two computers, for the parts that exist in both |
| F6.3 | Decision note | Must | Done: [ADR 0005](../decisions/0005-rust.md); the team must confirm it |
| F6.4 | Security review | Must | Done by us; someone else should repeat it |
| F6.5 | Ready-made programs | Must | Automation ready; the first real run is on GitHub |
| F6.6 | Package release | Must | Package builds; not published |
| F6.7 | Automated release | Must | Ready; not run yet |
| F6.8 | Complete user guide | Must | Done: [guide](../guide.md) |
| F6.9 | Outside installation test | Must | Clean install tested by us and on a new virtual machine; needs five people from outside |
| F6.10 | Public limits | Must | Done: [known limits](../guide.md#known-limits) |
| F6.11 | Compatibility promise | Must | Done: [releasing](../releasing.md) |
| F6.12 | Amharic quick start | Should | Written; a fluent speaker must check it |
| F6.13 | Shell completion and manual pages | Should | Done: `saccade completions` and `saccade manual` |
| F6.14 | macOS and Windows | Should | Done in Rust: all tests run there; few people have used it |

## Phase 7: Report and submit

Details: [phase-7-submit.md](phase-7-submit.md)

| ID | Output | Level | Status |
|---|---|---|---|
| F7.1 | Corrected project document | Must | Not started: needs the editable file |
| F7.2 | Claims record | Must | Done: [claims](../report/claims.md); a second person should check it |
| F7.3 | Final report | Must | Draft: [report](../report/final-report.md); parts marked [TEAM] are open |
| F7.4 | Research answers | Must | Done: [results](../research.md#results); the first question needs more runs with an AI model |
| F7.5 | Rust and Blood case study | Must | Done: [case study](../report/rust-and-blood.md) |
| F7.6 | Presentation and live demo | Must | Draft: [slides](../report/slides.pptx), [guide](../report/presentation.md) and an offline demo; [recorded](../../brand/demo.mp4), but not practised |
| F7.7 | Brand pack | Must | Done: [brand](../../brand/README.md) |
| F7.8 | Community record | Must | Team: nothing recorded yet |
| F7.9 | Starter tasks | Must | Done: [starter tasks](../starter-tasks.md) |
| F7.10 | Complete submission | Must | Team |
| F7.11 | Technical article | Should | Done: the case study can be published as an article |
| F7.12 | Amharic introduction | Should | Written: [guide](../guide-am.md); a fluent speaker must check it |

## Postponed

These ideas are useful, but would take time from the four main claims:

| Feature | Why it waits |
|---|---|
| Visual trace viewer | `trace inspect` covers the basic need |
| Parallel sessions | Other tools already offer this |
| Website-specific adapters | Expensive to maintain |
| TypeScript library | MCP and the command line already support other languages |
| PDF text extraction | A separate problem from browser control |
| Background jobs and watch mode | Need stable sessions first |
| Encrypted saved logins | Need a careful security design and a system keychain |
| Automatic choice of view type | Needs benchmark results first |
