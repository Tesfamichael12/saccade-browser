# Phase 5: Record and Replay

**Goal:** save a run in one file, repeat it without internet and explain anything that cannot be
repeated.

**Depends on:** Phase 3. Can run beside Phase 4. **Needed by:** Phase 6.

## Why this matters

Websites change, so a failed run is often impossible to study later. Replay lets a developer see
whether the page, the network or the agent caused the problem. In the Playwright MCP and
agent-browser documentation we checked, we did not find offline replay of a recorded run.

It is also part of the live demo: turn Wi-Fi off and run the shop task again.

## Feature list

| ID | Feature | What it does | Level |
|---|---|---|---|
| F5.1 | Record a run | Saves steps, views and page responses | Must |
| F5.2 | One trace file | Keeps the evidence together in a documented format | Must |
| F5.3 | Secret removal | Cleans data before it reaches the disk | Must |
| F5.4 | Offline replay | Repeats the run without any network access | Must |
| F5.5 | Result comparison | Shows the first step where replay became different | Must |
| F5.6 | Replay warnings | Explains time, random, live and missing data | Must |
| F5.7 | Fixed clock and random values | Makes more pages repeat exactly | Must |
| F5.8 | Exit codes | Lets automated tests understand the result | Must |
| F5.9 | Safe file opening | Protects against damaged or harmful traces | Must |
| F5.10 | Trace check | `trace inspect` shows contents, limits and removed data | Must |
| F5.11 | Shared format | Lets Rust and Blood open each other's traces | Must |
| F5.12 | Failure screenshot | Saves one picture when a run fails | Should |
| F5.13 | Test a changed step file | Runs new steps against saved responses | Should |

## What the user gets

```bash
saccade trace record shop.trace -- run examples/shop.json
saccade trace replay shop.trace
```

```text
replayed 4 of 4 steps, network off
same result: yes
warning: page reads the current time (no effect on this view)
```

## Work

### 5.1 Trace file

One compressed file with a documented, versioned format:

| Part | Contents |
|---|---|
| Summary | Format version, Saccade version, Chrome version, screen size and language |
| Steps | Actions, expectations, results and times |
| Views | The view or change report after each step |
| Responses | Address, method, status, headers and body of each page request |
| Receipt | The original cost summary |
| Limits | What was removed, and what may not replay |

Set size limits for one response and for the whole file. If something is left out, list it. Treat
trace files as untrusted input when opening them: check sizes and paths, and never run anything
from them outside the page.

### 5.2 Remove secrets before saving

- Remove cookies, `Authorization` headers and other login headers.
- Remove password values, typed secrets and matching request fields.
- Remove known secret values wherever they appear, including addresses and response bodies.
- Write only the cleaned data to disk. Never save first and clean later.
- Make the file readable only by its owner.

**Limit to state clearly:** a page can contain private data that Saccade cannot recognize, such as
a name or an account balance. `trace record` must warn users to check a file before sharing it.

### 5.3 Replay without a network

- Use a new browser profile and answer every request from the trace.
- Block everything else, so a missing response can never reach the real internet.
- Match requests by method, address and body. Use recorded order when the same request has several
  answers.
- If a request has no match, name it and the step that needed it.
- Run the same steps and expectations, then compare each view with the recording.

Removing cookies means a page that needs a login may act differently. Because the saved responses
are used, many pages will still work. Report those that do not.

### 5.4 Explain what cannot be repeated

| Flag | Meaning |
|---|---|
| `time` | The page reads the current time |
| `random` | The page uses random values |
| `live-network` | The page uses a live connection, such as a WebSocket |
| `missing-response` | A request was not in the trace |
| `removed-secret` | A needed value was removed for safety |
| `service-worker` | Background page code handled requests |

Many pages read the time or a random value without it mattering. A warning on every page would be
ignored. Separate the two cases:

- **Seen:** the page used it, but the views still match.
- **Affected the result:** the views differ, and this is a possible cause.

Offer a fixed clock and fixed random values during replay, on by default, and record that they were
used. Describe causes as "possible" unless a second run confirms them.

### 5.5 Exit codes

| Code | Meaning |
|---|---|
| 0 | Every step gave the same result |
| 1 | Replay ran, but a result was different |
| 2 | The command or trace file is invalid |
| 3 | The trace cannot be replayed faithfully, and the reason is given |

These let automated tests use replay without reading the text output.

### 5.6 Offline demo

Prepare the shop trace, a planted-failure trace and a screen recording as a backup. Practise with
the computer's network switched off, not only with Chrome's offline setting.

## Design in depth

### Inside the trace

```text
shop.trace (zip)
├── manifest.json      versions, settings, limits and file list
├── steps.jsonl        one line per step
├── views/0001.txt     view or change report
├── requests.jsonl     one line per request
├── bodies/<hash>      response content, stored once even if used twice
└── receipt.json       original receipt
```

Each listed file has a size and checksum, so a damaged trace is found before replay begins. The
checksum detects accidents. It does not prove who made the file.

### Matching requests

1. Remove the part of the address after `#`, and put query values in a standard order.
2. Look for the same method, address and body.
3. If there are several answers, use them in the recorded order.
4. If only known time or cache values differ, accept the match and give a warning.
5. Otherwise return `missing-response`. Never guess using only a similar address.

### Levels of replay

| Level | Meaning |
|---|---|
| **Exact** | Every view and step result matches |
| **Same outcome** | All steps give the same result, but some view text differs |
| **Different** | At least one step gives another result |
| **Not possible** | Required data is missing |

Exact and Same outcome return code 0, but the output states which one happened. An optional
`--strict` setting accepts only Exact.

### Finding the cause of a difference

1. Replay normally with the fixed clock and random values.
2. If the result differs, replay again in the same way.
3. If the two replays also differ from each other, something is still changing. Check `random`,
   `time` and the order of requests.
4. If they agree with each other but not with the recording, suspect removed or missing data.
5. Report the first different step, the changed items and the possible causes.

### Privacy model

| Data | Treatment |
|---|---|
| Cookies and login headers | Always removed |
| Password and card fields | Always removed |
| Secrets supplied through Saccade | Removed wherever the exact value appears |
| Encoded forms of those secrets | Also search URL-encoded, JSON-escaped and Base64 forms |
| Tokens in addresses | Removed when the parameter name suggests a secret |
| Names, messages and account details | **Not recognized automatically**; warn the user |

Test this by placing unique fake secrets in every possible location, then searching all unpacked
files for each one.

### Opening an untrusted trace

- Reject files that try to write outside their folder.
- Limit the unpacked size, number of files and compression ratio.
- Replay in a new profile with no saved logins.
- Refuse access to local files and the real network.
- Remember that page scripts in a trace will run in Chrome. Warn users about unknown traces.

### Edge cases to cover

- The same address returns different answers.
- A page requests data in another order during replay.
- Responses are streamed, compressed, empty or only part of a file.
- A page uses a service worker, WebSocket or live event stream.
- A login redirect appears because cookies were removed.
- Recording stops halfway because the computer or browser fails.
- The trace was made by a newer version of Saccade.

## Order of work

| Step | Task | Depends on |
|---|---|---|
| 1 | Write the trace format and privacy rules | – |
| 2 | Build shared secret removal and its tests | 1 |
| 3 | Record responses, steps and views | 2 |
| 4 | Answer requests from a trace with the network blocked | 3 |
| 5 | Compare results and add exit codes | 4 |
| 6 | Detect time, random and live data | 4 |
| 7 | Add protection against harmful files | 1 |
| 8 | Replay all benchmark tasks | 5, 6 |
| 9 | Prepare and practise the demo | 8 |

Secret removal is built before recording. This way, no early trace contains real secrets.

## Rust track

- New file: `src/trace.rs`; reuse the request handling from `src/net.rs`.
- Keep reading, cleaning and comparing traces separate from the browser.
- Use one shared redaction module for views, receipts, errors and traces.

## Blood track

**Full route:** record and replay the same file format.

**Core route:** read a trace, clean it and compare views in Blood.

**Both routes:** a trace recorded by one version must open in the other. This is a strong test that
the format is documented properly. Blood's cryptography is described by its authors as unaudited,
so do not use it to protect saved logins.

## Tests

- All benchmark tasks replay offline, or return code 3 with a correct reason.
- A network monitor or firewall rule confirms that replay makes no outside request.
- Planted secrets are absent from the **uncompressed** contents of the trace.
- Pages that show the time, a random number or live data receive the right flag.
- Damaged, oversized and harmful trace files are rejected safely.
- The same trace replayed 10 times gives the same result.

## Measure

Record trace size, recording slowdown, replay time and the share of benchmark tasks that replay
faithfully. Publish that share, even if it is not 100%.

## Done when

- [x] The shop task replays with the computer's network off.
- [x] Every other benchmark task replays or explains why it cannot.
- [x] No planted secret is found in any trace.
- [x] Exit codes and flags are documented and tested.
- [ ] Rust and Blood can read each other's traces, for the parts Blood supports. *(Not built in Blood.)*
- [ ] The offline demo has been practised and has a recorded backup. *(Recorded, not practised.)*

## Risks

| Risk | Response |
|---|---|
| Real sites rarely replay perfectly | Promise explained replay, not perfect replay |
| A secret is missed | Warn before sharing, and treat each leak as a security bug |
| Files become too large | Limit sizes, and record in `lite` by default |

## Not in this phase

A visual trace viewer, editing traces, sharing them online or replaying live connections.
