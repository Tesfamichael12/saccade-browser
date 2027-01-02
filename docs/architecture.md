# Saccade Architecture

Updated: 1 January 2027. This describes what exists. The [feature list](phases/features.md) shows what does
not.

Saccade is the **observation, action and evidence layer** between an agent and a real browser. It is not a
browser engine and it is not an autonomous agent. The agent decides what to do; Saccade shows the page,
acts, checks the result and reports the cost.

## 1. The whole system

```text
   AI agent            person or script         Python program
      │ MCP                  │ command line            │ saccade_browser
      ▼                      ▼                         ▼
┌────────────────────────────────────────────────────────────────┐
│ mcp.rs               main.rs ◄─────────────── runs the program │
│    │                    │                                      │
│    │                    ▼ ipc.rs: private local socket         │
│    └──────────► session.rs: Session::handle ◄──────────────────│
│                  the only way in, and the only way text leaves │
│                         │                                      │
│   ┌───────────┬─────────┼──────────┬───────────┐               │
│   ▼           ▼         ▼          ▼           ▼               │
│ workflow    policy     act       changes    receipt            │
│ steps       approval   mouse,    what is    what it            │
│ and checks  and sites  keyboard  new        cost               │
│                         │                                      │
│   observe ► identity ► look ► budget ► tokens                  │
│   clean     name       one view, within the limit              │
│                         ▲                                      │
│                     browser.rs, cdp.rs, net.rs, tape.rs        │
└─────────────────────────┼──────────────────────────────────────┘
                          │ private pipe, no network port
                          ▼
                   Chrome or Chromium
```

Only `browser.rs`, `cdp.rs` and `act.rs` need Chrome. Everything that turns a captured page into a view works
on saved data, so it can be tested without a browser and compared with the Blood version.

## 2. Parts

| Part | What it does | Code |
|---|---|---|
| Ways in | Command line, MCP server with four tools, and the socket of the background process | `src/main.rs`, `src/mcp.rs`, `src/ipc.rs` |
| Session | One open browser, what the caller has already seen, and every command | `src/session.rs` |
| Steps | Reading step files, choosing an item, comparing the page with the expected result | `src/workflow.rs` |
| Actions | Mouse and keyboard input, sent as a person's input would be | `src/act.rs` |
| Browser | Starting and ending Chrome, tabs, frames, dialogs, waiting, capturing | `src/browser.rs`, `src/cdp.rs` |
| Page view | Cleaning a captured page, naming items, ranking them, applying the token limit | `src/observe.rs`, `src/identity.rs`, `src/look.rs`, `src/budget.rs`, `src/tokens.rs` |
| Changes | Reports that can be applied to the view the caller has; comparing two files | `src/changes.rs`, `src/delta.rs` |
| Data | Counting bytes and deciding what not to download | `src/net.rs` |
| Safety | Allowed sites, approval, finding and removing secrets | `src/policy.rs`, `src/secrets.rs` |
| Cost | Receipts, prices and limits | `src/receipt.rs` |
| Record and replay | Saving the answers a page received, and giving the same answers again | `src/trace.rs`, `src/tape.rs` |
| Export | Tables and lists as CSV or JSON | `src/export.rs` |
| Settings | `saccade.toml` | `src/config.rs` |
| Python library | Runs the program and reads its answers | `python/` |
| Comparison | Local pages, tasks and other tools | `bench/` |

## 3. What happens

### 3.1 `look`: one view

1. The session reads Chrome's accessibility tree and the page structure.
2. `observe` removes hidden, empty and repeated parts, and hides the values of secret fields.
3. `identity` gives every item a name such as `e12`. An item keeps its name when the page rebuilds it. If
   there is doubt, it gets a new one.
4. `look` and `budget` rank the items and keep what fits the limit. What was left out is counted, and a cursor
   continues from there.
5. Typed secrets are replaced in the text, and its tokens are added to the receipt.

### 3.2 `run`: checked steps

1. The whole step file is checked before anything happens.
2. For each step: find the item, check that it can be used, check the rules, act, wait for the expected result.
3. At the first wrong result, the run stops and says which step failed, why, and what the page shows.
4. Nothing is repeated automatically. A step may name its own recovery in `on_fail`.
5. The answer is one report of what changed.

If the connection is lost right after an action, the result is **unknown**, not failed, so that nobody pays
twice.

### 3.3 Waiting

A page is settled when no request ran for 500 ms and nothing changed or moved for 200 ms, counted from the
action. An expected result must also hold steadily. This is the main reason why Saccade is not the fastest
tool in our [comparison](../bench/RESULTS.md).

### 3.4 Data

Chrome asks Saccade about every request before it is sent. Saccade refuses addresses that are not allowed and
files that the data mode does not need. Received bytes are measured. For refused requests only the number is
known, never the size.

### 3.5 Record and replay

While recording, every answer that the page receives is saved, and secrets are replaced before anything is
written. During replay the same answers come from the file, and every other request fails. The report names
what could not be repeated, such as a live connection.

## 4. Formats

The formats are described in the [protocol](protocol.md) and have their own version, so another program can
follow them.

| Format | Schema |
|---|---|
| Page | `schemas/observation.schema.json` |
| View within a limit | `schemas/budgeted-observation.schema.json` |
| Changes between two pages | `schemas/delta.schema.json` |
| Steps | `schemas/steps.schema.json` |
| Receipt | `schemas/receipt.schema.json` |
| Trace | `schemas/trace-manifest.schema.json` |

Errors have stable names, listed in the [protocol](protocol.md#errors).

## 5. Sessions

- A session is one background process with one Chrome and its own temporary profile. Sessions have names and
  share nothing.
- Commands for one session run one after another.
- Each loaded document has a number (`d1`, `d2`). An item of an older document is refused with `stale_ref`,
  so Saccade never clicks something that only looks the same.
- A new tab becomes the current page. When it closes, the previous one returns.
- After a page crashes, the session can open another page. After Chrome crashes, the session ends.
- A session closes after 30 minutes without use, and its profile is deleted. The next start also removes what a
  killed session left behind.

## 6. Safety

The [threat model](threat-model.md) lists the risks, the protection and what remains unsafe. The main choices
in the code are:

- **One exit.** All text leaves through `Session::handle`, which removes secrets. New commands cannot forget it.
- **No open port.** Chrome is controlled through a private pipe. The session's socket is in a folder that only
  the current user can open.
- **Nothing in the background.** Saccade sends no usage data, and Chrome's own connections are switched off.
- **Approval for risky steps.** It fits one exact step on one exact page, once. An AI agent cannot approve its
  own steps.

## 7. Blood version

`blood/` contains a second version of everything from a saved page to a view, and of `look`. It is a documented
experiment and is not needed to build or use Saccade. Both follow the [shared test cases](../conformance/README.md).

## 8. Distribution

- One program, `saccade`, and a Rust library, `saccade_browser`, in the package `saccade-browser`.
- It needs Chrome or Chromium on the same computer. It was tested only on Linux.
- Tests use pages on the same computer and never a live website.

## 9. Non-goals

- Replacing Chromium or implementing a rendering engine.
- Being an autonomous planner or deciding whether an action is appropriate.
- Solving CAPTCHAs or evading site controls.
- A hosted scraping platform, job queue or multi-tenant service.
- Storing or syncing secrets in the cloud.

## 10. Architecture decisions

- [ADR 0001: Scope and positioning](decisions/0001-scope.md)
- [ADR 0002: Product and package naming](decisions/0002-naming.md)
- [ADR 0003: Blood comparison implementation](decisions/0003-blood-comparison.md) (added with the
  Blood experiment)
- [ADR 0004: Develop Rust and Blood, then choose](decisions/0004-two-implementations.md)
- [ADR 0005: Release the Rust version](decisions/0005-rust.md)
