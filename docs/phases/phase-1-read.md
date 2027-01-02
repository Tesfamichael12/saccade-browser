# Phase 1: Read a Page

**Goal:** open a real page in Chrome and print a short, correct and safe view of it.

**Depends on:** Phase 0. **Needed by:** Phases 2 to 5.

## Why this matters

Everything after this needs the browser connection, which makes this the riskiest phase. Until it
works, Saccade only processes example files. If it runs late, cut optional features immediately.

## Feature list

| ID | Feature | What it does | Level |
|---|---|---|---|
| F1.1 | Browser launcher | Finds, starts and always cleans up Chrome | Must |
| F1.2 | Page loading | Opens an address and explains failures clearly | Must |
| F1.3 | Compact page view | Turns Chrome's AX tree into short, readable lines | Must |
| F1.4 | Item states | Shows checked, disabled, expanded, selected, required and invalid | Must |
| F1.5 | Text fallback | Adds visible text that the AX tree misses | Must |
| F1.6 | Honest gaps | Says when a canvas or frame could not be read | Must |
| F1.7 | Lasting IDs | Keeps an ID when a page rebuilds the same element | Must |
| F1.8 | Document epochs | Stops old IDs from being used on a new page | Must |
| F1.9 | Automatic secret detection | Recognizes password, code and card fields | Must |
| F1.10 | Look closer | `--full`, `--at` and `--cursor` | Must |
| F1.11 | Frames and shadow DOM | Reads content inside embedded parts of a page | Must |
| F1.12 | Installation check | `doctor` finds browser problems and suggests fixes | Must |
| F1.13 | Saved page samples | Real AX trees stored for tests without a browser | Must |
| F1.14 | Visible-first ranking | Ranks items on screen above items far below | Should |

## What the user gets

```bash
saccade look http://localhost:8000/shop.html --max-tokens 500 --goal "checkout"
```

```text
d1 "Test shop" http://localhost:8000/shop.html
e1 heading "Test shop"
e6 button "Cart (0)"
e11 button "Add Notebook 1"
... 140 more items hidden by the token budget
```

In this phase each `look` starts Chrome, reads one page and closes it. Keeping the browser open
between commands comes in Phase 2.

## Work

### 1.1 Start and stop Chrome

- Find Chrome, Chromium or Chrome for Testing. Allow a path in the settings.
- Use a new temporary profile, never the user's own profile.
- Support headless (default) and `--headed`.
- Close Chrome and delete the profile on success, error and Ctrl+C.
- `saccade doctor` reports the browser path and version, and how to fix a missing browser.

**Security note:** controlling Chrome through a debugging port opens a port on the local machine,
and other local programs could try to use it. Prefer Chrome's pipe connection if the library
supports it. Otherwise use a random local-only port and document the limit. The project document
currently promises "no open network port", so it must match what we ship.

### 1.2 Load a page

- Wait for the main document, then a short basic settle. The complete rule comes in Phase 2.
- Record the final address after redirects.
- Return separate errors for an unreachable site, a certificate problem, a timeout and a crashed
  page.

### 1.3 Read and clean the AX tree

- Skip ignored nodes, empty containers and text that only repeats its parent's name.
- Keep the states an agent needs: checked, disabled, expanded, selected, required and invalid.
- Mark an item interactive from its role and state.
- Keep document order.

The current `Node` has no place for these states. Add a `states` list to the protocol, schema and
both versions.

### 1.4 Fill the gaps in the AX tree

The AX tree can miss canvas content, some custom controls and text that is not exposed to
accessibility tools.

- Compare it with the page's visible text and add what is missing as text items.
- When content cannot be read, such as a canvas, add a line that says so.
- Include same-site frames and open shadow DOM. If a frame cannot be read, show it as unreadable.

The view must never look complete when Saccade knows something is missing.

### 1.5 Give items lasting IDs

1. Start a new epoch (`d1`, `d2`) when Chrome loads a new document. A change inside a single-page
   app keeps the same epoch.
2. Inside an epoch, the same Chrome node number keeps the same ID.
3. If a page rebuilds an element, reuse the old ID only when **exactly one** lost item and
   **exactly one** new item share the same role, name and frame.
4. If there is any doubt, create a new ID.
5. Never reuse an ID for something else in the same epoch.

A wrong match can make an agent click the wrong button. A new ID only costs a few tokens.

### 1.6 Hide secrets automatically

Mark password fields, one-time-code fields and payment-card fields as sensitive from their type
and autocomplete attributes. Remove the value before it enters the view, logs or errors. If a page
switches a password field to visible text, it stays sensitive for the rest of that epoch.

### 1.7 Look closer

- `look --full`: no ranking or budget.
- `look --at e41`: only that part of the page. This is also how an agent reads the full text of an
  item shortened in Phase 0. It becomes useful across commands once Phase 2 adds sessions.
- `look --cursor ...`: the next part of the same view.

### 1.8 First test pages

Create these in `bench/pages/`, served by a small local server:

| Page | What it tests |
|---|---|
| `shop-en` | Many similar buttons, a cart and a confirmation dialog |
| `form-en` | A five-step registration form with required fields and a password |
| `frames` | A frame, shadow DOM, a canvas and a custom control |

Each page has a hand-written list of what a correct view must contain. Start `shop-am` too if an
Amharic speaker is available.

## Design in depth

### From page to view

| Stage | Input | Output | Needs a browser? |
|---|---|---|---|
| 1. Capture | Live page | Raw AX tree, visible text, field types and frame list | Yes |
| 2. Clean | Raw data | Useful items in page order | No |
| 3. Protect | Items | Items with secrets removed | No |
| 4. Identify | Items and the previous view | Items with IDs | No |
| 5. Rank and fit | Items, goal and budget | Final view | No |

Only the first stage needs Chrome. The other four use saved samples, which makes tests fast and
lets Rust and Blood receive exactly the same input.

Stage 3 comes before IDs, ranking and logging, so a secret exists in our program for the shortest
possible time.

### Cleaning rules

| Found in the AX tree | What we do |
|---|---|
| Ignored node | Skip it, but check its children |
| Group with no name | Skip it and keep its children |
| Text identical to its parent button or link | Remove the duplicate |
| Several text pieces in one paragraph | Join them |
| Image with a description | Keep it as text |
| Image without a description | Skip it, unless it can be clicked |
| Clickable item without a name | Keep it and show that it has no name |
| Long list of similar items | Keep them; ranking decides what fits |

Each rule needs a saved sample showing why it exists. This prevents the rules from becoming a pile
of special cases that nobody dares to remove.

### ID matching

```text
for each item in the new view:
    if Chrome's node number was seen in this epoch: keep its ID
    else: put it in "new"
"lost" = old items whose node number is gone
for each (role, name, frame) group:
    if it has exactly one lost and one new item: reuse the ID
    else: create new IDs
```

| Situation | Expected result |
|---|---|
| The name changes but the element stays | Same ID |
| One "Save" button is rebuilt | Same ID |
| Two "Delete" buttons are rebuilt | New IDs |
| A list is sorted again without rebuilding | IDs move with their elements |
| One "Delete" is removed and an unrelated "Delete" appears | The rule reuses the ID, which is **wrong** |

The last case is a known weakness of matching by role and name alone. Reduce it by also comparing
the nearest heading, list item or table row. If that context differs, create a new ID. Keep this
case in the tests.

### Frames

Items inside a frame use IDs such as `f2/e7`. Frames from other websites can run in a separate
Chrome process and need their own connection. The view shows where a frame starts and its site, so
an agent can tell embedded content from the main page.

### Errors

| Name | Meaning |
|---|---|
| `browser_not_found` | No supported browser is installed |
| `browser_crashed` | Chrome closed unexpectedly |
| `navigation_failed` | Address, connection or certificate problem |
| `navigation_timeout` | The page did not load in time |
| `page_crashed` | The page's process failed |
| `stale_ref` | The ID belongs to an earlier document or removed item |

### Edge cases to cover

- Empty pages, pages that are only a canvas, and pages with thousands of items.
- Redirect chains, downloads instead of pages, and pages that open a dialog immediately.
- Right-to-left text, Amharic, emoji and very long names.
- A password field that changes to visible text.
- A page that changes while we are reading it. Retry once, then mark the view as changing.
- A page that puts text resembling a Saccade view in its content.

## Order of work

| Step | Task | Depends on |
|---|---|---|
| 1 | Test the CDP library: AX tree, request pausing and raw commands | – |
| 2 | Start and clean up Chrome | 1 |
| 3 | Load a page and save a raw sample | 2 |
| 4 | Create test pages with their expected contents | – |
| 5 | Clean the tree and detect secrets | 3, 4 |
| 6 | Add IDs and epochs | 5 |
| 7 | Add text fallback, frames and gap messages | 5 |
| 8 | Connect ranking, budget and the `look` command | 6 |
| 9 | Run browser tests in CI | 8 |

After step 3, browser work and view work can continue separately.

## Rust track

- New files: `src/cdp.rs`, `src/browser.rs`, `src/observe.rs`.
- Use our own small client over Chrome's private pipe instead of `chromiumoxide` and `tokio`. It
  needs no open port and fewer dependencies.
- Keep cleaning and ID matching as plain functions that work on saved data and need no browser.

## Blood track

**Full route:** build the same browser layer on the Phase 0 experiment: connection, load, AX tree
and shutdown.

**Core route:** Rust reads the page, and Blood receives the raw items as JSON or through a C
interface, then returns the view.

**Both routes:** save raw AX trees from the test pages and add them to the shared test cases. This
lets Blood develop cleaning and ID matching without waiting for its browser connection.

## Tests

- Each test page contains its required items and no secrets.
- A rebuilt table keeps its button IDs.
- Two buttons with the same name never exchange IDs.
- An old ID is rejected after a new document loads.
- No Chrome process or temporary profile remains after success, failure or Ctrl+C.
- Both versions produce the same view from the same saved AX tree.

## Measure

For each page, record the tokens in the full view and the budgeted view, the time spent waiting for
Chrome, and the time spent in our own code. The last two show how much language speed can matter
in real use.

## Done when

- [x] `saccade look <url>` gives a correct view of all three pages.
- [x] Missing or unreadable content is stated in the view.
- [x] Password values never appear, including in error messages.
- [x] ID tests pass for rebuilt and duplicate elements.
- [ ] Browser tests run in CI. *(Ready, but never run on GitHub.)*
- [x] Blood passes the saved-page cases, and also loads a live local page on the Full route.

## Risks

| Risk | Response |
|---|---|
| The CDP library lacks something | Send raw CDP commands, or replace it behind our interface |
| Chrome behaves differently in CI | Pin one Chrome for Testing version there |
| The AX tree is poor on real sites | Improve the text fallback before adding new features |

## Not in this phase

Clicking, typing, sessions, data blocking, screenshots and choosing a view type automatically.
