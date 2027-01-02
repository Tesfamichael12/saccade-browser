# User Guide

Saccade lets a program or an AI agent use websites through Chrome. It shows a short view of a page,
does actions, checks each result and reports what it cost.

- [Install](#install)
- [Your first task](#your-first-task)
- [Choose an item](#choose-an-item)
- [Checked steps](#checked-steps)
- [Connect an AI agent](#connect-an-ai-agent)
- [Save data and money](#save-data-and-money)
- [Passwords and payments](#passwords-and-payments)
- [Record and replay](#record-and-replay)
- [Tables](#tables)
- [Settings](#settings)
- [When something goes wrong](#when-something-goes-wrong)
- [Known limits](#known-limits)

## Install

You need Linux, macOS or Windows, Rust 1.96 or later, and Chrome or Chromium. On Windows, Edge works too, and
Rust also asks for the "Visual Studio C++ Build Tools".

```bash
git clone https://github.com/Tesfamichael12/saccade-browser.git
cd saccade-browser
cargo install --path .
saccade doctor
```

`doctor` should end with `status: ok`. If Chrome is in an unusual place, set `SACCADE_BROWSER` to its
path. We work on Linux. On macOS and Windows our automatic tests pass, but few people have used it there.

## Your first task

```console
$ saccade open example.com
d1 "Example Domain" https://example.com/
e1 text "This domain is for use in documentation examples..."
e7 link "Learn more"

$ saccade click 'link:Learn more'
ok: click link "Learn more"
d2 "Example Domains" https://www.iana.org/help/example-domains
...

$ saccade receipt
$ saccade close
```

Each line is one item: an identifier, its role and its name. After an action you only see **what
changed**. The marks are `+` new, `~` changed, `-` gone, `^` back as before, and `@ after` for the place
of the new items.

A session stays open between commands and closes by itself after 30 minutes without use. Use
`--session NAME` to have several.

A long page is cut to 800 tokens, or to `--max-tokens`. With `look` and `open` this covers everything that
is printed. After an action it covers the list of changes. If even that does not fit, the answer still says
that the action was done. To see more:

| Command | Shows |
|---|---|
| `saccade look --goal "checkout"` | Items about checkout first |
| `saccade look --cursor v1...` | The next part. Repeat the same `--goal` |
| `saccade look --at e12` | One item with everything inside it |
| `saccade look --full` | Everything |

## Choose an item

Use an identifier such as `e11`, or a role with the **complete** name, such as `button:Save`.

Names are better in saved steps, because identifiers only live as long as the page. When several items
have the same name, add text that is near the right one:

```bash
saccade click button:Add --in "Notebook 2"
```

Saccade never guesses. If nothing or more than one item fits, it stops and lists similar items.

## Checked steps

A click that "worked" can still lead to the wrong page. Say what you expect, and Saccade stops at the
first step that gives something else:

```json
[
  {"click": "button:Add", "in": "Notebook 1",
   "expect": {"role": "status", "name": "Notebook 1 was added to your cart"}},
  {"fill": "textbox:City", "value": "Adama"},
  {"click": "button:Checkout", "expect": {"role": "dialog", "contains": "Place this order"}}
]
```

```bash
saccade run steps.json --dry-run    # check the file and the first step
saccade run steps.json
saccade run steps.json --from 3     # continue after you solved a problem
```

Expect `role` with `name` or `contains`, and if needed `in`, `value`, `states`, `gone` or `url`. Use
`on_fail` for a step that closes a banner. The [protocol](protocol.md#steps) lists every field.

In our test with 20 planted failures, all 20 stopped at the right step. Without expected results, five
of them were not noticed at all.

If the status is **unknown**, the browser was lost after the action was sent. Look at the real result,
such as your orders, before you repeat it.

## Connect an AI agent

`saccade mcp` gives an agent four tools: `open`, `look`, `run` and `session`. For a program that reads
an `mcpServers` list:

```json
{
  "mcpServers": {
    "saccade": {"command": "saccade", "args": ["mcp", "--data", "lite"]}
  }
}
```

To let the agent type a secret without reading it, name an environment variable with `--secret NAME`.
Set `allowed_sites` in the settings whenever you can.

Only you can approve a risky step. If your program cannot show Saccade's question, the step is refused.

From Python, use the [Python library](../python/README.md).

## Save data and money

| Mode | Downloads |
|---|---|
| `--data full` | Everything |
| `--data lite` (default) | No images, video or fonts |
| `--data text` | Also no well-known advertising and tracking sites |

If a page does not work, try `full`. When an expected result does not appear, the message tells you how
many requests were blocked.

`saccade receipt` shows the data that was really used, and how many requests were blocked. It does not
say how much was "saved", because nobody can know the size of a file that was never downloaded.

To fail an automated test when a run becomes too expensive:

```bash
saccade receipt --format json > receipt.json
saccade check receipt.json --max-tokens 5000 --max-bytes 1000000
```

## Passwords and payments

```bash
read -rs SHOP_PASSWORD && export SHOP_PASSWORD
saccade fill textbox:Password --value-env SHOP_PASSWORD
```

Saccade hides this value everywhere, even if the page shows it. A value written directly in a command
can be seen by other programs on your computer.

Buttons with words such as "Pay", "Delete" or "Send", in English or Amharic, stop and print a code. Add
`--approve CODE` to allow **exactly that step once**. A button named "Continue" can also pay, so add
your own words to `confirm` and read the page before you approve.

## Record and replay

```bash
saccade trace record run.trace example.com steps.json --screenshot
saccade trace inspect run.trace
saccade trace replay run.trace
saccade trace replay run.trace --steps new-steps.json
```

Replay shows the same pages without a network, so you can find out why a run failed or repair its
steps. Recording does the steps **for real**. Steps that need approval stop, unless you add
`--allow-risky`.

Passwords, cookies and login headers are removed. **Names, messages and account details are not.** Read
the file before you share it. A picture (`--screenshot`) shows everything on the screen, so none is taken
after a secret was typed.

## Tables

```bash
saccade export --table 1 --output prices.csv
saccade export --table 1 --format json
```

Without a number, a page with several tables lists them. Cells can contain text that a spreadsheet
program runs as a formula, so import files from unknown websites as plain text.

## Settings

Saccade reads `saccade.toml` in the current folder, or the file given with `--config`.

```toml
max_tokens = 800                  # of one reply
data = "lite"
data_allow = ["cdn.example.com"]  # download from here although the mode blocks it
allowed_sites = ["example.com", "*.example.com"]
confirm = ["pay", "delete", "send", "transfer", "ክፈል", "ሰርዝ", "ላክ"]
price_per_million_tokens = 3.0    # of your model, for the price in receipts

[limits]                          # a session stops when it reaches one
tokens = 50000
bytes = 20000000
seconds = 600
price = 0.5
```

`allowed_sites` is about pages. An allowed page can still load files and frames from other sites.

## When something goes wrong

Every problem starts with a fixed name. The most common ones:

| Name | What to do |
|---|---|
| `target_not_found` | Read the similar items in the message; the name must be complete |
| `ambiguous_target` | Add `--in` or `"in"` with text near the right item |
| `stale_ref` | The page is new. Look again, or use role and name |
| `stale_cursor` | The page or goal has changed. Take a new view |
| `covered_by` | Close the banner or dialog that the message names |
| `unexpected_result` | Read "found": it shows what appeared instead |
| `not_settled` | The page never becomes quiet. Add an expected result |
| `confirmation_required` | Check the page, then approve the step yourself |
| `authentication_required` | The website asks to sign in |
| `navigation_timeout` | The connection is slow. Use `--timeout 90` with `open` |
| `budget_too_small` | Use at least the number in the message |
| `budget_exhausted` | A limit in your settings was reached |

The [protocol](protocol.md#errors) has all names.

## Known limits

- **Hidden text on a page can still influence an AI agent.** Use `allowed_sites` and approvals.
- Saccade does not solve CAPTCHAs and does not hide that a program controls the browser. Some websites
  refuse it.
- Pictures, drawings and video have no text. The view says when a part cannot be read.
- It waits until a page is quiet, so it is slower than tools that do not.
- In a replay, the clock starts at the recorded time and keeps running. A page that shows milliseconds can
  differ; the result then names `time` as a possible cause.
- If Chrome freezes while it starts, the error comes after about 30 seconds.
- Logins end when a session closes.
- One page is used at a time. A new tab becomes the current page.
- Uploading files and dragging are not supported.
- Chrome's check against dangerous websites is off, because it would use data in the background.
- Tokens are counted for one tokenizer. Your model may count a little differently.
- Only one AI model has used it so far: Claude finished our ten test tasks, once each. Please
  [test yours](../bench/RESULTS.md#first-test-with-a-real-ai) and tell us.
