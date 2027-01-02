# Phase 2: Act and Check

**Goal:** keep a browser open, perform actions and stop at the first result that is not as
expected.

**Depends on:** Phase 1. **Needed by:** Phases 3 to 5.

## Why this matters

An agent that continues after a failed step wastes money and can do harm, such as pressing "Pay"
on the wrong page. Other tools can run several commands in one call. Our addition is an expected
result for each step.

## Feature list

| ID | Feature | What it does | Level |
|---|---|---|---|
| F2.1 | Background session | Keeps Chrome open between commands | Must |
| F2.2 | Named sessions | Separates work into different browser profiles | Must |
| F2.3 | Basic actions | Click, fill, select, press and scroll | Must |
| F2.4 | Checks before acting | Confirms the target is current, visible, enabled and not covered | Must |
| F2.5 | Targets by role and name | Lets a script run without knowing IDs in advance | Must |
| F2.6 | Settle rule | Gives "the page is ready" an exact meaning | Must |
| F2.7 | Checked batches | Runs many steps and stops at the first wrong result | Must |
| F2.8 | Recovery steps | Runs a short `on_fail` list, such as closing a banner | Must |
| F2.9 | Trial run | `--dry-run` shows the plan without acting | Must |
| F2.10 | Change reports | Returns only what an action changed | Must |
| F2.11 | Typed errors | Explains what failed and what to try next | Must |
| F2.12 | Site limits | Blocks websites that are not allowed | Must |
| F2.13 | Risky-action confirmation | Stops before actions such as pay, delete or send | Must |
| F2.14 | Secret inputs | Reads a value without placing it in a file or output | Must |
| F2.15 | Planted-failure suite | Proves that 20 kinds of failure stop correctly | Must |
| F2.16 | First comparison | Measures other tools before we set a target | Must |
| F2.17 | Continue a stopped batch | Starts again from a safe, completed step | Should |

## What the user gets

```bash
saccade open http://localhost:8000/shop.html
saccade click e11
saccade run examples/shop.json
saccade close
```

```text
stopped at step 1 of 2: expected heading "Part 2"
found: alert "Name is required"
not attempted: click "Register"
```

## Work

### 2.1 Session process

- The first command starts a background process that owns Chrome. Later commands reuse it.
- Commands talk to it through a local socket that only the current user can open.
- Support named sessions, each with a separate browser profile.
- Close after 30 minutes without use, and clean up after a crash.
- If the command and the background process are different versions, say so clearly.
- Run commands for the same session one at a time.

### 2.2 Actions

Start with `click`, `fill`, `select`, `press` and `scroll`.

Before acting, check that the target belongs to the current epoch, still exists, is visible, is
enabled and is not covered by something else. Use real browser input events, not JavaScript
clicks, so that pages react as they would to a person.

A target can be an ID (`e11`) or a role and name (`button:Add Notebook 1`). If several items match,
return `ambiguous_target` with the candidates. Never pick one silently.

Use the error names in [the protocol](../protocol.md#errors). Each error
includes what was found and what the agent can do next.

### 2.3 Know when the page has settled

"Wait until the page is quiet" needs an exact meaning. A page is settled when all of these are
true:

| Signal | Starting value |
|---|---|
| No network requests in progress | 500 ms |
| No changes to the page structure | 200 ms |
| Screen updates completed | 2 frames |

- The default limit is 10 seconds per step and can be changed.
- If the step has an `expect`, check it repeatedly and continue as soon as it is true.
- Long-lived connections, such as live updates, do not count as unfinished requests.
- If the limit is reached, report which signal was still active.

These are starting values. Tune them on the test pages and record the final choice.

### 2.4 Step files

```json
[
  {"click": "button:Add Notebook 1",
   "expect": {"role": "button", "name": "Cart (1)"}},
  {"click": "button:Cart (1)",
   "expect": {"role": "dialog", "name": "Confirm order"}},
  {"click": "button:Place order",
   "expect": {"role": "text", "name": "Order placed"}}
]
```

- Check the whole file before the first action.
- Support `timeout_ms`, and `on_fail` for a short recovery such as closing a cookie banner.
- `expect` can also check that something is gone, a field value or the page address.
- An expectation that was already true before the action gives a warning, because it proves
  nothing.
- `--dry-run` shows what would happen without acting.
- Retries are off by default. Never retry a step that pays, sends, submits or deletes.

Write the format as a schema and add it to the protocol.

### 2.5 Change reports after actions

After an action or batch, return only what changed, using `+`, `~`, `-` and `^`. Write long removals
as ranges, such as `e3-e8`. The change report also has a token budget. If it would cost more than a
new view, send the view.

Hide secrets typed by `fill` everywhere, including in the echoed command and error messages. Allow
a value to come from an environment variable, so it never appears in a step file.

### 2.6 Basic safety rules

- `allowed_sites` limits where the browser may go, including redirects and new tabs.
- `confirm` lists words such as "pay", "delete" and "send". Matching actions stop until the caller
  approves that exact step.
- Label page text as website content. This reduces the risk from hidden instructions but does not
  remove it.

Word matching is a helpful warning, not a guarantee. A button labelled "Continue" can still pay.
Say this in the user guide, and include Amharic words in the examples.

### 2.7 Planted failures

Create 20 small cases. In each one, the batch must stop at the correct step with the correct
reason.

| # | Case | # | Case |
|---|---|---|---|
| 1 | Button does not exist | 11 | Server returns an error page |
| 2 | Button is disabled | 12 | Redirect to a sign-in page |
| 3 | Button is hidden | 13 | Redirect to a site that is not allowed |
| 4 | Button is covered by a banner | 14 | Tab closes during a step |
| 5 | Two buttons share a name | 15 | Browser crashes |
| 6 | ID comes from an old document | 16 | Frame disappears |
| 7 | Required field is empty | 17 | Page never settles |
| 8 | Result text is wrong | 18 | Element is replaced just before the click |
| 9 | Dialog appears too late | 19 | Field rejects the typed value |
| 10 | Unexpected dialog appears | 20 | Action needs confirmation |

Also test the opposite: correct runs must not be stopped by mistake.

### 2.8 First comparison with other tools

Run the shop and form tasks with Playwright MCP and agent-browser, using both their default and
their best settings. Record tokens and success. **Use this result to set our token target.** The
original "40% fewer" goal was chosen before anything had been measured.

## Design in depth

### The life of one step

```text
check rules → find target → check target → act → settle → check result
     │             │             │          │       │          │
     └─────────────┴─ not attempted ┘       └─ unknown ┘     failed / passed
```

| Result | Meaning | Safe to try again? |
|---|---|---|
| `passed` | The action ran and the expected result appeared | Not needed |
| `not_attempted` | We stopped before touching the page | Yes |
| `failed` | The action ran, but the result was wrong | Only if the action is safe to repeat |
| `unknown` | The action was sent, then the browser or connection failed | **No**, a person or agent must check first |

`unknown` is important. If Chrome crashes just after "Pay" is clicked, we cannot know whether the
payment happened. Reporting a simple failure could lead an agent to pay twice.

### Finding the target

1. An ID must belong to the current epoch and still exist. Otherwise return `stale_ref`.
2. A role and name must match exactly one item. Compare the full name after removing extra spaces.
3. If nothing matches, list up to three similar items.
4. If several match, list them and stop.

Immediately before clicking, scroll the target into view and check which element is at the click
point. If another element is there, return `covered_by` with its name. The page can still change
between this check and the click, so the expected result remains the final proof.

### Session process

| State | Accepts commands? | Leaves when |
|---|---|---|
| Starting | Waits | Chrome is ready or fails to start |
| Ready | Yes | A command begins |
| Busy | Queues | The command ends |
| Closing | No | Chrome has closed |
| Broken | Only `close` and `receipt` | The user closes it |

Messages are one JSON object per line:

```json
{"id": 7, "version": "0.2", "command": "click", "target": "e11"}
{"id": 7, "ok": false, "error": {"name": "covered_by", "by": "e40 dialog \"Cookies\""}}
```

Limit message size and reject unknown fields. On start-up, detect a socket left by a crashed
process and check that the process is really gone before removing it.

### Batch rules

- Look at the page before the first step, so warnings about expectations that are already true are
  possible.
- Use one settle period per step, not several added together.
- `on_fail` runs once, may not contain another `on_fail`, and follows the same safety rules.
- After recovery, repeat the original step only if it was `not_attempted`.
- Return one change report from the first view to the last. Report short-lived messages, such as an
  error that appeared and vanished, separately.

### Safety decisions

| Condition | Decision |
|---|---|
| The site is not allowed | Refuse |
| A matching word is found and no approval was given | Stop and ask |
| Approval exists but the page or target has changed | Refuse and ask again |
| A form sends data to another site | Stop and ask |

An approval belongs to one exact step: the target, address, epoch and typed values. It is used once.

### Edge cases to cover

- A click that opens a new tab, starts a download or shows a browser dialog.
- A button that moves during an animation.
- A field that formats text while it is being typed, such as a phone number.
- Autocomplete lists that cover the next field.
- An expectation that is true briefly and then becomes false.
- Two commands sent to one session at the same moment.
- The user closing a headed browser during a batch.

## Order of work

| Step | Task | Depends on |
|---|---|---|
| 1 | Define the step-file format and result names | – |
| 2 | Build the session process | – |
| 3 | Add target finding, checks and actions | 2 |
| 4 | Add the settle rule and expectations | 3 |
| 5 | Build planted-failure pages | 1 |
| 6 | Build the batch runner and change reports | 1, 4 |
| 7 | Add safety rules and secret inputs | 6 |
| 8 | Pass all 20 failures, repeatedly | 5, 7 |
| 9 | Compare with other tools and set the target | 6 |

## Rust track

- New files: `src/session.rs`, `src/workflow.rs`, `src/policy.rs`, `src/ipc.rs`.
- Keep step-file checking and expectation matching free of browser code, so the shared cases can
  test them.
- Use one clear owner for the browser connection, so commands cannot interfere with each other.

## Blood track

**Full route:** implement the session process, actions and batch runner. First check local sockets
and running as a background process. If either is missing, Blood may run a whole batch in one
process for the comparison.

**Core route:** implement step-file checking, expectation matching and change reports in Blood,
called by the Rust program.

**Both routes:** use the same 20 failure cases and compare the stop step, the reason and the text.

## Tests

- The shop and form tasks finish from start to end.
- All 20 planted failures stop at the right step.
- Repeat the whole set 20 times to find unreliable tests. Fix the cause, not the time limit.
- The old view plus the change report equals the new view after every action.
- Another user on the same machine cannot open the socket.

## Measure

Record the time for each step, split into browser waiting, settling and our own code. Also record
the tokens per task and the result of every repeated run.

## Done when

- [x] A second command reuses the open browser.
- [x] The shop task completes with one `run` command.
- [x] 20 of 20 planted failures stop at the correct step, and correct runs are not stopped.
- [x] The settle rule is documented with its final values.
- [x] Typed secrets do not appear in any output.
- [ ] The first comparison is saved and the token target has been set from it. *(Saved; the team has not set a target.)*
- [ ] Blood passes the shared batch cases for its route. *(Not built in Blood.)*

## Risks

| Risk | Response |
|---|---|
| Waiting rules make tests unreliable | Prefer `expect` over quiet time, and log which signal blocked |
| Chrome is left running after a crash | Record its process ID and clean up only processes we started |
| Too many action types | Finish the five listed here before adding others |

## Not in this phase

File uploads, downloads, drag and drop, several tabs at once and saved logins.
