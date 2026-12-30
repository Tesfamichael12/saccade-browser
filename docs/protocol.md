# Saccade Protocol — Version 0.1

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
| `sensitive` | no | Redact the value in rendered output. Defaults to `false`. |

Identifiers are scoped to a document epoch. They never imply stability across navigation.

### Priority inference

When `priority` is absent:

1. `alert`, `dialog`, `alertdialog` and `status` → `dialog`
2. `heading` → `heading`
3. any interactive element → `control`
4. everything else → `text`

## Budgeted observation

1. Validate the observation.
2. Rank nodes by `(priority, goal_match, document_order)`.
3. Skip `cursor` ranked nodes for continuation.
4. Add ranked nodes while the rendered content remains within `max_tokens` according to the
   selected token counter.
5. Render the selected nodes in document order.
6. Append a hidden-item marker whenever items were omitted.
7. Return `complete: true` only when no ranked nodes remain after this page.

The `content` string is a **hard** limit under the selected token counter. When the budget cannot
fit even the omission marker, `content` is empty and `stats` still reports what was omitted.

```json
{
  "protocol": "0.1",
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
  "next_cursor": 2
}
```

### Guarantees

- Every omission is counted in `stats`.
- A partial response always has `complete: false` and a `next_cursor`.
- Passing `next_cursor` returns the next page of the same ranked order.
- No silent reference loss: an omitted reference is visible in the counts, even if the budget is
  too small to render a marker.
- Deterministic: same observation, options and token counter produce the same result.

## Delta

A delta compares a baseline document and a current document by node identifier.

- A document change is reported as full removal plus addition.
- `restored` requires an earlier observation from the same document passed to
  `diff_with_history`.
- `changed` contains the complete before and after node.

Text markers: `+` added, `~` changed, `-` removed, `^` restored.

## Receipt

A receipt records what a run cost and what it accomplished:

- `success`, `steps`, `steps_passed`;
- optional `model_calls` from the harness;
- `observation_tokens_estimated` and `schema_tokens_estimated`;
- measured `bytes_used`, `bytes_blocked` and `duration_ms`;
- optional `estimated_cost_usd`;
- the `token_estimator` name;
- optional notes and non-determinism flags.

Cost per successful task is defined as total estimated cost divided by successful tasks. It is
only meaningful when costs are supplied by the harness or configured from model prices.

## Schemas

- [observation.schema.json](../schemas/observation.schema.json)
- [budgeted-observation.schema.json](../schemas/budgeted-observation.schema.json)
- [delta.schema.json](../schemas/delta.schema.json)
- [receipt.schema.json](../schemas/receipt.schema.json)

## Stability

Version 0.1 is experimental. The `protocol` field is included so incompatible changes can be
detected. Breaking changes require a new protocol version and a changelog entry.
