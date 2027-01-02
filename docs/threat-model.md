# Threat Model

This document lists what could go wrong, what Saccade does about it and what remains unsafe. Update
it whenever a feature adds a new input, output, file or connection.

[SECURITY.md](../SECURITY.md) explains how to report a problem privately.

## What we protect

| Asset | Example of harm |
|---|---|
| Passwords, codes and card details | They appear in a view, log or trace |
| Logged-in sessions | Another person controls the user's account |
| Actions | An agent pays, deletes or sends something by mistake |
| Private page content | A shared trace reveals personal information |
| The user's computer | A harmful page or file reads or changes local files |
| Money and data | A repeated loop uses a large amount of tokens or internet data |

## Who or what we do not trust

| Source | Trusted? | Reason |
|---|---|---|
| Page text, scripts and downloads | No | Any website can contain them |
| Trace files from another person | No | They can be damaged or harmful |
| Step files from another person | No | They can contain risky actions |
| The AI agent | Partly | A page can influence it, and it can make mistakes |
| Other users on the same computer | No | They must not control the session |
| The user's own commands and settings | Yes | The user is in charge |
| Chrome | Yes | We depend on its protection and updates |

We cannot protect against someone who already controls the user's account or computer.

## Threats and responses

| # | Threat | Response | Phase | Status |
|---|---|---|---|---|
| T1 | A secret appears in normal output | The item hides its own value in text, JSON and debug output | 0 | Done |
| T2 | A secret field is not recognized | Detect password, code and card fields | 1 | Done for the types and names that websites normally use |
| T3 | A typed secret appears in an error or command | Accept secrets separately and remove them from all output | 2 | Done |
| T4 | Page text gives instructions to the agent | Label page text, limit sites and confirm risky actions | 2 | Done; reduces the risk only |
| T5 | Page text imitates Saccade's own messages | Escape page text and keep our markers outside quotes | 0 | Done |
| T6 | An agent clicks the wrong element | Strict IDs, a final check before clicking and expected results | 1–2 | Done |
| T7 | A payment or message is repeated | No automatic retries; report uncertain results as `unknown` | 2 | Done |
| T8 | An old approval is used on a changed page | Each approval fits one exact step and is used once | 2 | Done |
| T9 | An agent approves its own action | Approval must come from a person | 4 | Done |
| T10 | Another user controls the session | A socket that only the owner can open | 2 | Done |
| T11 | Another local program uses Chrome's debugging connection | Prefer a pipe; otherwise use a random local port | 1 | Done: a private pipe, no open port |
| T12 | A redirect reaches a site that is not allowed | Check redirects, frames and new tabs | 2 | Done: 13 ways to leave were tried and blocked |
| T13 | A trace contains secrets | Clean before writing; search for planted secrets | 5 | Done |
| T14 | A trace contains private text | Warn the user before sharing | 5 | Done; cannot be fully automatic |
| T15 | A harmful trace damages files or fills the disk | Check paths and limit sizes | 5 | Done |
| T16 | Costs grow without control | Limits for tokens, data, time and price | 3 | Done |
| T17 | A dependency is unsafe | Automatic checks and few dependencies | All | `cargo audit` runs in CI; last result clean |
| T18 | Someone publishes a false release | Few publishers, protected accounts and checksums | 6 | Checksums and a manual approval are ready; accounts are up to the publisher |
| T19 | Chrome sends data about the user to its maker, such as the fields of a form | Switch these features off and check the browser's own network log | 6 | Done for Chrome 159; repeat after large updates |
| T20 | A picture of a failure shows a secret | Only on request, and never after a secret was typed | 5 | Done |
| T21 | A table cell runs as a formula in a spreadsheet program | Warn in the help and the guide | 4 | Warning only |

## Risks that remain

State these openly in the user guide:

- **Hidden instructions can still influence an agent.** Labels and limits reduce this risk but
  cannot remove it.
- **Risky words are not a complete safety check.** A "Continue" button can make a payment.
- **Saccade cannot recognize all private information** in page text or traces.
- **A page can change between our check and the click.** The expected result detects many of these
  cases, but only after the action.
- **Chrome can have its own security problems.** Users should keep it updated.
- **Chrome's check against dangerous websites is off.** A new profile has no list of them, and asking
  for each page would send data in the background.
- **`allowed_sites` covers pages.** An allowed page can still load files and frames from other sites.

## What Saccade will not do

It will not solve CAPTCHAs, hide that a browser is automated, bypass access controls or collect
login details.

## Security review

Done on 1 January 2027 by the authors, with Chrome 159 on Linux. Someone else should repeat it.

| Check | Result |
|---|---|
| Planted secrets in text, JSON, errors, receipts and traces | None found (automatic tests) |
| Session socket and folder | Only their owner can open them (automatic test, and tried as a second user on Linux). On Windows, this depends on the protection of the user's own folder, and a folder chosen with `SACCADE_RUNTIME_DIR` is not checked |
| Leave the allowed site by link, new tab, script, delay, redirect, refresh and form | All 13 ways blocked, and the other server received no request |
| Use an approval again or after a change | Refused (automatic test) |
| Damaged and harmful trace, step and settings files | Refused with a clear name (automatic tests) |
| Browser profiles and processes after 100 runs | None left |
| Connections nobody asked for | **Found:** Chrome contacted Google and sent form fields. Fixed; now none |
| Known problems in dependencies | None (`cargo audit`) |
| Keys or passwords in the Git history | None found |

## Questions for every new feature

1. Does it read something from a page, file or another program?
2. Could its output contain a secret?
3. Can it change something outside the computer, such as sending or buying?
4. What happens if it stops halfway?
5. Can an agent use it without a person noticing?
6. Which test proves the protection works?
