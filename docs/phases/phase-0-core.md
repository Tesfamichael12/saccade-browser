# Phase 0: Correct Core, Two Versions

**Goal:** fix the known bugs in the offline core and make Rust and Blood give the same answers.

**Depends on:** nothing. **Needed by:** every other phase.

## Why this comes first

The token budget is our main claim, and today it fails in ways an agent would hit quickly. These
bugs are cheap to fix now. Once the browser, MCP server and traces depend on the output format,
each fix becomes a breaking change.

We also cannot compare two versions that behave differently. Shared test cases make the comparison
meaningful.

## Feature list

**Must** features are required to finish the phase. **Should** features can move to a later phase
if they are recorded. Progress is tracked in [features.md](features.md).

| ID | Feature | What it does | Level |
|---|---|---|---|
| F0.1 | Shared test cases | One set of inputs and exact outputs that both versions must match | Must |
| F0.2 | Paging that always ends | Every page returns at least one item or a clear error | Must |
| F0.3 | Shortened items | Shows the start of an item that is larger than the budget, with its ID and a cut marker | Must |
| F0.4 | Real token counter | Counts with `o200k_base` instead of guessing from characters | Must |
| F0.5 | Safe cursors | Rejects a cursor if the page or goal has changed | Must |
| F0.6 | Secrets hidden everywhere | No output format can print a sensitive value | Must |
| F0.7 | Complete change reports | A report contains enough to rebuild the new view | Must |
| F0.8 | Fast large pages | Work grows in line with page size, not with its square | Must |
| F0.9 | Fair goal matching | Short words are judged by letters, not bytes, in every script | Must |
| F0.10 | Typed errors | Same error names and meanings in both versions | Must |
| F0.11 | Blood browser experiment | Decides between the Full and Core routes | Must |
| F0.12 | Fair speed test | Several page sizes, equal work, complete output check | Must |
| F0.13 | Randomized tests | Generates unusual pages to search for broken guarantees | Should |

## Starting point

All seven problems below are closed, and both versions pass all 45 shared cases. Random pages, texts and
saved pages give identical results in both.

### Known problems

| # | Problem | Evidence when found | Status |
|---|---|---|---|
| 1 | **Paging gets stuck.** An item larger than the budget is never returned and the cursor never moves | Budget 60, cursor 1 returned no items and `next_cursor: 1` | **Fixed in both** |
| 2 | **Amharic is badly undercounted.** The estimate assumes 4 characters per token | A 210-character sample is estimated at 53 tokens; the o200k tokenizer gives 370 | **Fixed in both** |
| 3 | **Secrets leak in JSON deltas.** Text output hides them, JSON output does not | `diff --format json` printed the value of a field marked `sensitive` | **Fixed in both** |
| 4 | **Cursors can point into the wrong view.** A cursor is only a number, so it is accepted after the page or goal changes | `cursor` in `src/budget.rs` | **Fixed in both**: a cursor is refused after a change |
| 5 | **Large pages are slow.** The whole view is rebuilt for every item added | When everything fits, Rust takes about 91 ms for 1,000 items and 817 ms for 3,000 | **Fixed in both**; 3,000 items now take about 5 ms |
| 6 | **Deltas lose position.** Added items do not say where they belong, so the new view cannot be rebuilt | `Delta.added` holds items without a position | **Fixed in sessions** (Rust). `diff` compares two files the reader already has, so it still gives no position |
| 7 | **Short Amharic words match too easily.** The "longer than two" rule for goal words counts bytes, and one Amharic letter is three bytes | `goal_matches` in `src/budget.rs` | **Fixed in both** |

### Differences between the versions when we started

All of these are now closed, except `validate` and `doctor` in Blood and receipts, which belong to
later work.

| Behaviour | Rust | Blood |
|---|---|---|
| Invalid page (duplicate or empty IDs) | Returns an error | Accepted |
| Zero budget or cursor past the end | Returns an error | Returns an empty result |
| Unknown `priority` value | Returns an error | Treated as plain text |
| Control characters in names | Removed | Kept |
| Splitting goal words | Any whitespace | Single spaces only |
| `budget` command output | Full JSON result or text | Text only |
| `diff`, `validate` and `doctor` commands | Yes | No (`version` only) |
| Receipt | Data type only | None |

## Work

### 0.1 Shared test cases

**Status:** done. See [conformance/](../../conformance/README.md) for 45 cases, a runner and a random
comparison of two programs.

Each case has an input, the options and the exact expected output. The runner executes both programs
and compares complete results. The first benchmark compared only a sum of counts, which can match
even when the text differs.

Start with these groups: ranking, budget limits, paging, oversized items, goal matching in English
and Amharic, redaction in text and JSON, deltas, and invalid input.

### 0.2 Paging that always finishes

**Rule:** every successful page moves the cursor forward. Otherwise the call returns an error.

- If the next item does not fit even on an empty page, include it with its ID, its role and as much
  text as fits, followed by a clear cut marker.
- List shortened items in a new `truncated` field with the number of hidden characters.
- If even the shortened line does not fit, return `budget_too_small` with the smallest budget that
  would work.

**Status:** done in both versions. The Rust test pages through 400 random pages with three counters.
Both versions now follow protocol 0.2.

### 0.3 Honest token counts

**Status:** done in Rust (`--tokenizer o200k_base`, the default). It adds about 5 MB to the program
and about 0.2 s the first time a process counts tokens. A session that stays open pays this once.

- Add a counter that uses the real `o200k_base` tokenizer and make it the default.
- Keep the 4-characters estimate for fast tests, clearly named.
- Record the counter name in every result, as we do now.
- Say plainly that Claude and other models use different tokenizers, so the number is an estimate
  for them.

The limit is only hard **for the named counter**. All documentation must use that wording.

### 0.4 Cursors tied to their view

Replace the plain number with a short text cursor containing the position and a fingerprint of the
ranked view (document, goal and items). If the fingerprint does not match, return `stale_cursor`
and ask for a new view. Agents should treat the cursor as opaque text.

### 0.5 Faster budget loop

**Status:** done in both versions, with a simpler method than first planned. First try the whole page.
If it does not fit, use a binary search for the number of items that fit, and count the complete view
each time. A page with 3,000 items now needs about 13 attempts instead of 3,000.

This mattered far more than the choice of language: showing all 3,000 items went from about 817 ms to
5 ms in Rust.

### 0.6 Safe and complete deltas

- Hide sensitive values in every serialized form, including JSON deltas. Report that a secret
  changed without showing either value. **Done in Rust:** the item itself hides the value, so new
  output code cannot forget to.
- Give each added or restored item the ID of the item before it.
- Add a round-trip test: old view + delta = new view, including order, using random changes.

### 0.7 Blood parity

**Status:** done for `budget`, `diff` and `bench`, with the same options, JSON results and error names as
Rust, and for real token counts, safe cursors and reading one page. `validate` and `doctor` exist only in
Rust.

### 0.8 Blood browser experiment

Answer one question: **can Blood control Chrome reliably enough for the Full route?** Write a
small throwaway program that:

1. starts Chrome, or connects to one that a script started;
2. opens a WebSocket to Chrome;
3. loads a local page and reads its AX tree;
4. handles a timeout and a closed browser without hanging.

What the Blood documentation says so far:

| Need | Status |
|---|---|
| WebSocket client | Documented in the `http` package |
| Tasks, channels and timeouts | Documented |
| Building a C library that Rust can call | Documented (`cdylib`, `staticlib`) |
| Starting another program | Available in 0.0.27 (`std.sys.Process`, `spawn_io`), including detached programs |
| Tokenizer | None documented |
| System keychain | None documented |
| Cryptography | Available, described by its authors as unaudited |

Starting programs was confirmed in the guide built into our pinned 0.0.27. The other entries come from
online pages that describe Blood's development branch, so check them in 0.0.27. Nothing here rules out
the Full route, but only the experiment can prove it.

**Result: yes.** Blood starts Chrome, talks to it through a private pipe, reads a page and handles a slow,
closed or stopped browser. The code is in `blood/chrome.blood`, and `python3 blood/compare_look.py` shows the
same views as Rust. The Full route is therefore possible, but only its first part (`look`) was built. Sessions,
actions, receipts and replay exist only in Rust.

### 0.9 A better speed test

- **Pages:** 6, 100, 1,000 and 3,000 items, plus one Amharic page.
- **Budgets:** 120, 800 and "everything fits".
- **Runs:** alternate Rust and Blood, and report the median and the spread.
- **Equal work:** the same validation, token counter and result fields.
- **Check:** compare the complete output before accepting any timing.

**Status:** done on one computer. `python3 blood/compare.py` times the core and
`python3 blood/compare_task.py` times one complete job, with an Amharic page. Results are in
[RESULTS.md](../../blood/RESULTS.md). A second computer is still needed.

## Design in depth

### Guarantees

These statements define the core. Each needs a randomized test, not only an example.

| # | Guarantee |
|---|---|
| G1 | A view never exceeds its budget for the named counter |
| G2 | Following cursors returns every item exactly once, then stops |
| G3 | Every successful page with items left moves forward by at least one item |
| G4 | The ID of a returned item is never shortened |
| G5 | `complete` is true only if nothing was left out and nothing was shortened |
| G6 | The same input and options always give exactly the same output |
| G7 | A sensitive value never appears in text, JSON, errors or debug output |
| G8 | Old view + change report = new view, including order |
| G9 | Rust and Blood give identical output |

If a guarantee turns out to be impossible, change its wording in the documents. Do not leave a
promise that the program cannot keep.

### How the budget is filled

```text
rank all items once
remaining = ranked items from the cursor
if the view of all remaining items fits: return it, complete
low = 0, high = remaining - 1
while low < high:
    middle = low + half of (high - low), rounded up
    if the view of the first `middle` items fits: low = middle
    else: high = middle - 1
if low is 0: shorten the next item, or return budget_too_small
else: return the first `low` items in page order
```

Every attempt counts the complete view, including the "N more items hidden" line. A tokenizer can join
the end of one line to the start of the next, so adding separate counts would be close, but not a
proof. Both versions must follow these steps exactly, or they may choose differently.

### Cursor format

```text
v1.<position>.<fingerprint>
```

The fingerprint covers the document ID, the goal and the ranked lines. Use a simple hash that is
easy to write identically in both languages, such as 64-bit FNV-1a. It detects mistakes, not
attacks, so it does not need to be a security hash.

| Situation | Result |
|---|---|
| Nothing changed | Next page |
| Page, goal or document changed | `stale_cursor` |
| Different budget | Accepted, because the ranking is the same |
| Damaged text or unknown version | `invalid_cursor` |

### Shared test case format

```text
conformance/cases/paging/oversized-item/
  case.json       what it protects, the command, and the result or error name
  input.json      the page
```

To change an expected file, explain the reason in the pull request. Never regenerate all expected
files just to make tests pass.

### Errors

| Name | When | What the caller should do |
|---|---|---|
| `invalid_json` | Not JSON, or a field has the wrong type or an unknown value | Fix the input |
| `invalid_observation` | Duplicate or malformed ID, or empty role | Fix the input |
| `invalid_budget` | Budget is zero | Use a positive number |
| `budget_too_small` | Even the shortened item does not fit | Use the suggested minimum |
| `invalid_cursor` | Cursor cannot be read | Start again without a cursor |
| `stale_cursor` | The view has changed | Take a new view |

### Edge cases to cover

- An empty page, a page with one item, and a page where every item is oversized.
- Names containing quotes, backslashes, line breaks, emoji and mixed Amharic and English.
- Megabytes of one repeated character. Three million spaces crashed the tokenizer library until long
  text was counted in pieces.
- Page text that imitates our own output, such as `... 5 more items hidden`.
- A goal that is empty, matches nothing or matches everything.
- An item that moves position without changing its content.
- A field that becomes sensitive, or stops being sensitive, between two views.

## Order of work

| Step | Task | Depends on |
|---|---|---|
| 1 | Fix secrets and paging in Rust (**done**) | – |
| 2 | Create the shared test format and runner (**done**) | – |
| 3 | Write the first shared cases (**done**) | 2 |
| 4 | Bring Blood up to the same contract (**done**) | 2 |
| 5 | Run the Blood browser experiment (**done**) | – |
| 6 | Add the real token counter (**done**) | 2 |
| 7 | Add safe cursors in both versions, and complete deltas in sessions (**done**) | 2 |
| 8 | Replace the slow budget loop in both versions (**done**) | 6 |
| 9 | Build the fair speed test (**done**) and repeat it on a second computer | 3, 8 |

Steps 5 and 7 can be done by different people at the same time.

## Rust track

- Likely files: `src/budget.rs`, `src/delta.rs`, `src/tokens.rs`, `src/error.rs`, `src/main.rs`.
- The `tiktoken-rs` crate provides `o200k_base` and works offline. Check its effect on program size
  and start-up time.
- Hide secrets when converting to output, not by asking each caller to remember.

## Blood track

- Files: `blood/main.blood`, `blood/main_tests.blood`, `blood/compare.py`.
- **Tokenizer:** Blood has none, so this version reads the same vocabulary and does the counting itself.
  More than 20,000 random texts gave the same count as Rust.
- **No CI job.** Blood stays an experiment after Phase 6, and its installer would be downloaded and run on
  every pull request. Run its checks by hand, as its [README](../../blood/README.md) explains.

## Tests

- All shared cases pass in both versions, or the gap is listed in the implementation status.
- Paging through a random page returns every item exactly once and always ends.
- No view exceeds its budget for its named counter, in English or Amharic.
- A planted secret never appears in any output format.

## Done when

- [x] All seven known problems are fixed in Rust and have regression tests.
- [x] They are fixed in Blood, or have a recorded reason and owner.
- [x] One command runs the shared cases against both versions.
- [x] The Blood route is chosen and recorded.
- [x] The new speed test has been run and its full output saved.
- [x] The protocol, schemas and changelog describe the new cursor, `truncated` field and errors.

## Risks

| Risk | Response |
|---|---|
| The format changes break examples | The protocol is experimental; raise its version and update the examples together |
| A Blood tokenizer takes too long | Keep the estimate in Blood and compare speed with the estimate in both |
| The Blood experiment drags on | Stop at the first hard blocker and take the Core route |

## Not in this phase

Anything that needs a browser, apart from the Blood experiment.
