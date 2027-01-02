# Phase 3: Data and Receipts

**Goal:** use less internet data and show what every run cost.

**Depends on:** Phase 2. **Needed by:** Phases 4 and 5.

## Why this matters

This phase delivers two of our four claims. The documentation we checked for Playwright MCP and
agent-browser does not describe a report of tokens, data or cost per run. Saving data also matters
to people on slow or expensive connections, who are a main audience for this project.

## Feature list

| ID | Feature | What it does | Level |
|---|---|---|---|
| F3.1 | Full mode | Loads everything and measures it | Must |
| F3.2 | Lite mode | Blocks images, video and fonts | Must |
| F3.3 | Text mode | Also blocks known ads and trackers | Should |
| F3.4 | Exceptions | Allows a blocked type or site when a page needs it | Must |
| F3.5 | Byte counter | Counts data really received from the network | Must |
| F3.6 | Blocked request counter | Counts exactly how many requests were stopped | Must |
| F3.7 | Live receipt | Reports tokens, data, time, steps and price | Must |
| F3.8 | Receipt for failed runs | Shows what a failure cost | Must |
| F3.9 | Price estimate | Uses the price set by the user | Must |
| F3.10 | Spending limits | Stops a run at a token, data, time or price limit | Must |
| F3.11 | Settings file | Stores defaults and catches spelling mistakes | Must |
| F3.12 | Blocking hint | Suggests `full` mode when blocking may have caused a failure | Should |
| F3.13 | Largest downloads | Lists which files used the most data | Should |
| F3.14 | CI cost check | Fails a test when a saved receipt passes a limit | Should |

## What the user gets

```bash
saccade open http://localhost:8000/shop.html --data lite
saccade run examples/shop.json
saccade receipt
```

The numbers below are examples, not results:

```text
Session shop      4 steps, 4 passed    2.1 s
Tokens            612 estimated in Saccade output (o200k_base)
Data              0.4 MB used, 37 requests blocked
Estimated cost    set a price per 1M tokens in saccade.toml
```

## Work

### 3.1 Data modes

| Mode | Blocks | Best for |
|---|---|---|
| `full` | Nothing | Pages that need images |
| `lite` (default) | Images, video and fonts | Most tasks |
| `text` | The same, plus known ads and trackers | Very slow connections |

- Keep CSS in every mode, because pages use it to hide and show content.
- Turn blocking on before the first request.
- Apply the mode to frames, new tabs and service workers too.
- Let users allow a site or file type that a page needs.
- If a step fails in `lite`, mention that blocking may be the cause.
- Use a small, documented tracker list whose license allows us to include it.

Blocking images can change a page. Every benchmark task must succeed in `lite`, or the failure must
be reported.

### 3.2 Count the data used

- Add up the bytes Chrome reports for finished requests.
- Include partial data from cancelled or failed requests.
- Count cached responses as zero network bytes.
- Include redirects, frames and service workers.
- State what is not counted, such as the browser's own background traffic.

### 3.3 Be honest about data saved

A blocked file is never downloaded, so **its size is unknown**. The protocol currently calls
`bytes_blocked` a measured value, which is wrong.

- Report `requests_blocked` as an exact count.
- Rename the size to `bytes_blocked_estimated`, leave it out when unknown, and say how it was
  estimated.
- For published savings, load the same page in `full` and `lite` and compare the bytes used. Use
  this method for our "at least 50% less data" goal.

### 3.4 Live receipts

Fill the existing receipt from real events:

| Field | Source |
|---|---|
| Steps and steps passed | Batch runner |
| Output tokens | Every reply Saccade sends, including errors and change reports |
| Tool description tokens | MCP server (Phase 4) |
| Bytes used and requests blocked | Network counter |
| Time | Session clock |
| Price | Tokens × the user's configured price |

- Show a receipt for a failed run too. Failures also cost money.
- Keep totals for each run and for the whole session.
- Support text and JSON output.
- Never include page text, full addresses with secrets, or typed values.

**Wording matters.** Saccade sees only its own output. It cannot see the agent's full
conversation, so the receipt must not claim to show the total model bill.

### 3.5 Spending limits

Add optional limits for tokens, bytes, time and price. When one is reached, stop **between** steps,
return `budget_exhausted` and include the receipt. Bytes can slightly pass the limit while a
response is arriving, so document that.

### 3.6 Settings file

```toml
max_tokens = 800
data = "lite"
allowed_sites = ["example.com", "*.example.org"]
confirm = ["pay", "delete", "send"]
price_per_million_tokens = 0.0
```

Command options override the file. Unknown settings produce an error, so a spelling mistake is not
ignored.

## Design in depth

### Following one request

| Event | What we record |
|---|---|
| Request starts | Number, type, site and frame |
| Our rules block it | One blocked request and no bytes |
| Redirect | The bytes of the redirect, then continue with the same request |
| Data arrives | A running total, used if the request never finishes |
| Request finishes | Chrome's final total, replacing the running total |
| Request fails or is cancelled | The running total |
| Answer comes from cache | Zero network bytes and one cached response |

Use the final total **instead of** the running total, never both. Each request ends in exactly one
state: finished, failed, blocked or cached. A test checks that these add up to the number started.

### Measured, estimated or unknown

| Value | Type | Reason |
|---|---|---|
| Bytes used | Measured | Chrome reports them |
| Requests blocked | Measured | We made the decision |
| Time | Measured | Session clock |
| Output tokens | Estimated | Another model may count differently |
| Price | Estimated | Based on estimated tokens and a user-supplied price |
| Bytes blocked | Estimated or unknown | The file was never downloaded |
| Total model bill | Unknown | Only the agent or provider can see it |

The receipt must show this difference in both text and JSON. If a value is unknown, leave it out.
Do not write zero, because zero means "we measured it and there was none".

### Receipt example

```json
{
  "protocol": "0.2",
  "success": false,
  "steps": 4,
  "steps_passed": 2,
  "stopped_by": "expectation",
  "tokens": {"output_estimated": 540, "counter": "o200k_base"},
  "network": {"bytes_used": 412300, "requests_blocked": 37, "requests_cached": 3},
  "duration_ms": 2140,
  "data_mode": "lite"
}
```

These are example numbers. The grouped layout is a proposal that changes the current flat format,
so agree on it before other tools start using receipts.

### Where tokens are counted

Count once, at the last step before text leaves Saccade. That covers views, change reports, errors
and warnings. Counting inside each feature would miss some output or count it twice.

### Limits

| Limit | Checked | May be passed slightly? |
|---|---|---|
| Tokens | Before sending a reply | No; shorten the reply instead |
| Time | During waiting and between steps | By a short clean-up time |
| Bytes | As data arrives and between steps | Yes, by data already on its way |
| Price | With the token limit | No |

Never interrupt between sending an action and checking its result. Otherwise the limit itself would
create an `unknown` result.

### Edge cases to cover

- Videos downloaded in parts, and very large files.
- WebSocket messages, live event streams and background beacons.
- Images included directly inside the page, which use no separate request.
- Icon fonts: blocking them can leave a button without a visible symbol.
- Pages that wait for an image before showing content.
- A blocked request that the page repeats forever.
- A session that uses several data modes.

## Order of work

| Step | Task | Depends on |
|---|---|---|
| 1 | Agree on the receipt format | – |
| 2 | Build a local server that counts what it sends | – |
| 3 | Count bytes in `full` mode and check them | 2 |
| 4 | Add blocking and exceptions | 3 |
| 5 | Connect the live receipt | 1, 3 |
| 6 | Add price, limits and settings | 5 |
| 7 | Test frames, tabs, service workers and cache | 4 |
| 8 | Measure `full`, `lite` and `text` | 7 |

Counting comes before blocking, so we can trust the numbers used to judge blocking.

## Rust track

- New files: `src/net.rs`, `src/config.rs`; extend `src/receipt.rs`.
- Keep counting separate from blocking, so `full` mode is measured by the same code.
- Update `schemas/receipt.schema.json` and the protocol in the same change.

## Blood track

**Full route:** implement blocking, counting and the live receipt. This is a good test of Blood's
handling of many events at once.

**Core route:** implement the receipt, price calculation and limits in Blood from a stream of
recorded network events.

**Both routes:** save network event logs from the test pages as shared cases. Both versions must
calculate the same totals.

## Tests

- **Local server check:** the test server counts the bytes it sends. Our count must match within
  5%. This is easier to repeat than reading Chrome's network panel by hand.
- **Chrome check:** compare with Chrome's network panel once per test page.
- **Cases:** compressed files, redirects, cached files, cancelled downloads, service workers and
  frames.
- Blocked file types never reach the local server.
- Receipts contain no planted secrets.

## Measure

On at least three image-heavy pages, record bytes, time and task success in each mode. Publish the
page size and number of images, so "image-heavy" has a clear meaning.

## Done when

- [ ] All three modes work, including in frames and new tabs. *(They work; frames and new tabs have no test of their own.)*
- [x] Counted bytes match the local server within 5%.
- [x] `lite` uses at least 50% less data on the image-heavy pages, or the real result is reported. *(33–40% on four real websites.)*
- [x] Every run, including a failed one, can print a receipt.
- [x] Measured and estimated values are clearly labelled.
- [x] Each spending limit stops a test run.
- [ ] Both versions calculate the same receipt from the same events. *(Not built in Blood.)*

## Risks

| Risk | Response |
|---|---|
| Blocking breaks a page | Allow exceptions and suggest `full` when a step fails |
| Service workers hide traffic | Count them separately, or turn them off and say so |
| Chrome's numbers differ from the server's | Explain the difference, such as headers, before changing the 5% rule |

## Not in this phase

Compressing content ourselves, using a proxy or reading the model provider's bill.
