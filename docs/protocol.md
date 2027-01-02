# Saccade Protocol — Version 0.2

The protocol is the stable contract between Saccade's Rust implementation and any other
implementation (MCP server, SDK, alternative CLI).

Tokens are **estimated** by the token counter named in the envelope. Saccade can measure its own
output and network bytes; it cannot see the model provider's full prompt or exact bill.

## Observation

An observation is a document-scoped list of elements and text items.

```json
{
  "document": "d1",
  "mode": "ax-interactive",
  "url": "https://example.test/checkout",
  "title": "Checkout",
  "nodes": [
    {"id": "e1", "role": "heading", "name": "Checkout"},
    {"id": "e2", "role": "button", "name": "Pay", "interactive": true},
    {"id": "e3", "role": "textbox", "name": "Email", "interactive": true},
    {"id": "e4", "role": "dialog", "name": "Cookie consent"}
  ]
}
```

### Node fields

| Field | Required | Meaning |
|---|---|---|
| `id` | yes | Document-scoped identifier; only `A-Z a-z 0-9 : / _ - .` are allowed. |
| `role` | yes | Accessibility role or element kind. |
| `name` | no | Accessible name or visible text. Defaults to `""`. |
| `value` | no | Field value. Never rendered when `sensitive` is true. |
| `interactive` | no | Whether the agent can act on the element. Defaults to `false`. |
| `priority` | no | Explicit override: `dialog`, `control`, `heading` or `text`. |
| `sensitive` | no | Replace the value with `[redacted]` in every output, including JSON. Defaults to `false`. |
| `states` | no | List of `checked`, `mixed`, `pressed`, `selected`, `expanded`, `collapsed`, `disabled`, `readonly`, `required`, `invalid`. Shown as `[required, invalid]` after the value. |
| `context` | no | Nearby text that tells equal controls apart. Shown as `in "Notebook 1"` before the states, and also matched by the goal. |

Identifiers are scoped to a document epoch. They never imply stability across navigation.

### Priority inference

When `priority` is absent:

1. `alert`, `dialog`, `alertdialog` and `status` → `dialog`
2. `heading` → `heading`
3. any interactive element → `control`
4. everything else → `text`

## Budgeted observation

1. Validate the observation.
2. Rank nodes: priority `dialog` first, then by goal score (highest first), then by priority, then
   in document order. The score is 3 when the name or context contains the whole goal, plus for each
   word of the goal 2 when the node has the same word, or 1 when the word is a part of the text. That
   last rule needs 3 letters, or 2 when the word is not plain ASCII. Case is ignored, and words end
   at spaces, `, . ; : ! ? ( ) " '` and `፣ ። ፤ ፡`.
3. Continue after the nodes that `cursor` names.
4. Add ranked nodes while the rendered content remains within `max_tokens` according to the
   selected token counter.
5. Render the selected nodes in document order.
6. Append a hidden-item marker whenever items were omitted.
7. If not even one node fits, shorten the next ranked node: keep its identifier and role, keep as
   much text as fits and append `[cut: N characters hidden]`. List it in `truncated`.
8. Return `complete: true` only when no ranked nodes remain and no node was shortened.

Steps 4 and 7 use a fixed binary search, described in
[Phase 0](phases/phase-0-core.md#how-the-budget-is-filled). Implementations must follow it exactly to
return identical pages.

The `content` string is a **hard** limit under the selected token counter. When the budget cannot
fit even a shortened node, the call fails with `budget_too_small` and the smallest budget that
returns that node.

The text views of `look`, `view` and `open` count everything that is printed: title, items, notes and the
final line break.

To read a shortened node in full, repeat the request with the same cursor and a larger budget.

```json
{
  "protocol": "0.2",
  "document": "d1",
  "url": "https://example.test/checkout",
  "title": "Checkout",
  "mode": "ax-interactive",
  "goal": "pay",
  "complete": false,
  "budget": {
    "max_tokens": 120,
    "estimated_tokens": 117,
    "token_estimator": "approx-chars-per-token"
  },
  "stats": {
    "nodes_total": 4,
    "nodes_included": 2,
    "nodes_omitted": 2,
    "interactive_total": 2,
    "interactive_included": 2,
    "interactive_omitted": 0
  },
  "content": "e2 button \"Pay\"\ne4 dialog \"Cookie consent\"\n... 2 more items hidden by the token budget",
  "next_cursor": "v1.2.d1bd0739"
}
```

### Guarantees

- Every omission is counted in `stats`.
- A partial response always has `complete: false`. It has a `next_cursor` whenever nodes remain.
- Passing `next_cursor` returns the next page of the same ranked order. Every page moves forward, so
  following cursors always ends.
- A cursor is `v1.<position>.<fingerprint>`. The fingerprint is the 32-bit FNV-1a hash, as 8 hexadecimal
  digits, of these lines, each ended by a line feed: the document, the goal, and every ranked node as
  it is rendered. Another page or goal returns `stale_cursor`; a cursor that cannot be read returns
  `invalid_cursor`. Another token limit is allowed.
- No silent reference loss: omitted references are counted, and an identifier is never shortened.
- Shortened nodes are listed in `truncated` with the number of hidden characters.
- Deterministic: same observation, options and token counter produce the same result.

## Delta

A delta compares a baseline document and a current document by node identifier.

- A document change is reported as full removal plus addition.
- `restored` requires an earlier observation from the same document passed to
  `diff_with_history`.
- `changed` contains the complete before and after node, except that sensitive values are redacted.
  A changed secret is reported as a change without showing either value.

Text markers: `+` added, `~` changed, `-` removed, `^` restored.

## Change reports

In a session, a reply after an action contains only what changed since **the last view or report the
caller received**. Lines are in page order:

| Line | Meaning |
|---|---|
| `- e4` or `- e4-e9` | These items are gone |
| `@ after e3` | The items below this line belong after `e3` (or after `the start`) |
| `+ e10 button "Pay"` | New item |
| `~ e5 textbox "City" value="Adama"` | The item changed; this is its complete new line |
| `^ e7 text "Total"` | An earlier item is back or moved here |
| `^ e1-e9` | These items are back, exactly as they were |

A range covers the items between its ends in the order of the view where they were last shown.
When a report would cost more than the whole view, the whole view is sent.

## Steps

`run` takes a list of 1 to 200 steps. Each has exactly one of `click`, `fill`, `select`, `press`,
`scroll` and `open`, and may have `expect`, `timeout_ms`, `accept_dialog` and `on_fail`.

```json
[
  {"click": "button:Add", "in": "Notebook 2", "expect": {"name": "Cart (1)"}},
  {"fill": "textbox:PIN", "value_env": "PIN"}
]
```

Nothing runs when any step in the list is wrong. A run stops at the first step that does not pass:

| Status | Meaning |
|---|---|
| `passed` | The action ran and the expected result appeared |
| `not_attempted` | Nothing was done to the page |
| `failed` | The action ran, and the result was wrong |
| `unknown` | The browser was lost after the action was sent. It may have worked, so check before repeating it |

Without `expect`, a step ends when the page is quiet: no request for 500 ms, and no change or
scrolling for 200 ms. Live connections do not count. The longest wait is 5 seconds.

Steps on controls whose name contains a word from `confirm`, such as "Pay", return
`confirmation_required` until they are approved.

## Receipt

A receipt records what a run or session cost: steps, estimated tokens, measured bytes, requests,
time, and a price when one is set. Values that are not known are left out. Tokens cover only what
Saccade returned. The model's own text and repeated context are not included.

## Traces

A trace is a zip file that holds one run:

| File | Content |
|---|---|
| `manifest.json` | Versions, address, settings, start time, and a checksum of every other file |
| `steps.jsonl` | Each step and how it ended |
| `views/0000.txt`, ... | The whole view after opening the page and after each step |
| `requests.jsonl`, `bodies/<sha256>` | Every request and its answer |
| `receipt.json` | What the run cost |
| `failure.png` | The page where the run stopped, only when asked for |

Cookies, login headers, typed secrets and values with secret names are replaced before anything is
written. Names, messages and account details on the page are **not** recognized as private.

Replay answers every request from the file and blocks all other traffic. Results are `exact`,
`same_outcome`, `different` and `not_possible` (data is missing). Exit codes: 0 for the first two
(1 for `same_outcome` with `--strict`), 1 different, 2 invalid file, 3 data is missing.

## Token counters

| Name in results | `--tokenizer` | Meaning |
|---|---|---|
| `o200k_base` | `o200k_base` (default) | Exact for models using that tokenizer; an estimate for others, including Claude |
| `approx-chars-per-token` | `approx` | One token per four characters. Far too low for Amharic |

Page text that spells a control token, such as `<|endoftext|>`, counts as ordinary text. Text longer
than 64 KiB is counted in pieces of at most 64 KiB, split between characters, and the counts are added.

## Errors

A failed command prints `error: <name>: <explanation>` to standard error. Programs should act on the
name only. An explanation never repeats secrets.

| Area | Names |
|---|---|
| Input | `invalid_json`, `invalid_observation`, `invalid_budget`, `budget_too_small`, `invalid_cursor`, `stale_cursor`, `file_not_read`, `file_not_written`, `invalid_settings`, `invalid_steps`, `invalid_target`, `invalid_key`, `invalid_arguments`, `invalid_session`, `secret_missing` |
| Browser | `browser_not_found`, `browser_crashed`, `browser_refused`, `browser_timeout`, `page_crashed`, `page_closed`, `interrupted` |
| Opening | `navigation_failed`, `navigation_timeout`, `site_not_allowed`, `http_error`, `authentication_required` |
| Target | `target_not_found`, `ambiguous_target`, `stale_ref`, `frame_detached`, `not_visible`, `covered_by`, `disabled`, `wrong_action`, `table_not_found` |
| Result | `unexpected_result`, `value_rejected`, `not_settled`, `confirmation_required`, `budget_exhausted` |
| Session | `no_session`, `session_failed`, `session_lost`, `version_mismatch` |
| Trace | `invalid_trace`, `trace_not_saved` |

## Schemas

- [observation.schema.json](../schemas/observation.schema.json)
- [budgeted-observation.schema.json](../schemas/budgeted-observation.schema.json)
- [delta.schema.json](../schemas/delta.schema.json)
- [receipt.schema.json](../schemas/receipt.schema.json)
- [steps.schema.json](../schemas/steps.schema.json)
- [trace-manifest.schema.json](../schemas/trace-manifest.schema.json)

## Stability

Version 0.2 is experimental. Rust implements all of it. Blood implements observations, budgets and
deltas. The [shared test cases](../conformance/README.md) check both. The `protocol` field is included so incompatible changes can be
detected. Breaking changes require a new protocol version and a changelog entry.
