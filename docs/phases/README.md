# Saccade Phases

This folder is the build plan for Saccade, from the current offline core to the submitted project.
Each phase has its own document. A phase is finished when every item in its "Done when" list is
true, not when its code is written.

## What we are building

Saccade sits between an AI agent and Chrome. The agent decides what to do. Saccade shows it a
short view of the page, performs the actions, checks each one and reports what the run cost.

Four things set it apart, and every phase exists to make at least one of them true:

1. **A hard token budget** that always says what was hidden.
2. **A receipt for every run**: estimated tokens, bytes, time and price.
3. **Data modes** (`full`, `lite`, `text`) with measured bytes.
4. **Offline replay** that says what it could not reproduce.

Compact views, element IDs, change reports, batches, sessions and an MCP server are also needed,
but other tools have them. We build them without calling them unique.

## Start here

| Document | What it is for |
|---|---|
| [Feature list](features.md) | Every feature, its phase and its current status |
| [Research questions](../research.md) | What the project will discover, and how |
| [Threat model](../threat-model.md) | What could go wrong, and how we protect users |
| [Protocol](../protocol.md) | The exact input and output formats |

## What makes this a serious project

- **Guarantees, not only features.** The core promises are written down and tested with random
  pages.
- **Questions, not only code.** Six research questions have expected answers and a method.
- **Fair evidence.** We compare tuned tools, turn off our own features and publish poor results.
- **Designed for failure.** Uncertain results, crashes, old IDs and repeated payments are part of
  the design.
- **Security from the beginning.** Each new input and output is checked against the threat model.
- **A real engineering decision.** Rust and Blood follow the same contract and are judged by rules
  agreed in advance.

## The phases

| Phase | Result | Claim it supports |
|---|---|---|
| [0. Correct core, two versions](phase-0-core.md) | Known bugs fixed; Rust and Blood pass the same test cases | Budget |
| [1. Read a page](phase-1-read.md) | `saccade look <url>` prints a correct view from real Chrome | Budget |
| [2. Act and check](phase-2-act.md) | A batch completes the shop task and stops at the first failure | Checked actions |
| [3. Data and receipts](phase-3-data.md) | Data modes work and every run prints its cost | Data modes, receipt |
| [4. Agents and benchmark](phase-4-agents.md) | An agent uses Saccade over MCP; one command reproduces our results | All, with evidence |
| [5. Record and replay](phase-5-replay.md) | The shop task replays with the network off | Replay |
| [6. Decide and release](phase-6-release.md) | Rust and Blood are compared, one is chosen and published | All |
| [7. Report and submit](phase-7-submit.md) | Report, slides, demo and corrected project document | All |

```text
0 core ──► 1 read ──► 2 act ──► 3 data ──► 4 agents ──► 6 release ──► 7 submit
                        │          │                        ▲
                        └──────────┴──► 5 replay ───────────┘
```

Phases 4 and 5 can run side by side once Phase 3 is finished. Benchmark pages and community work
start early and continue throughout.

## Two versions: Rust and Blood

We develop both versions and choose between them in Phase 6. The reasons and rules are in
[ADR 0004](../decisions/0004-two-implementations.md).

**One contract.** [protocol.md](../protocol.md) and the shared test cases define correct
behaviour. Neither version is right just because of what it happens to do.

**Every phase has a Rust track and a Blood track.** The shared behaviour is described first, then
what each version needs.

**Nobody waits.** If Blood lacks something a phase needs, record the gap in
[implementation-status.md](../implementation-status.md) and let the Rust track continue.

**Blood has two possible routes**, chosen by an experiment in Phase 0:

| Route | What Blood does | When we use it |
|---|---|---|
| **Full** | The whole tool, including the connection to Chrome | The experiment shows Blood can start Chrome and talk to it |
| **Core** | Ranking, budget and delta; the Rust program handles the browser and calls it | The experiment fails or is too fragile |

Both routes give a fair final comparison. The Core route compares less of the program, and the
final report must say so.

### What the first speed result tells us

The [first test](../../blood/RESULTS.md) took 607 ms in Rust and 412 ms in Blood. That is about
195 ms in total, spread over 20,000 calls, or roughly **0.01 ms per call**.

- **It was a real lead on that test**, and a good reason to keep developing Blood.
- **Users would not notice it yet.** One call is a tiny part of a step that also waits for Chrome
  and the website.
- **The test is too small to decide with.** It uses one page with 6 items. It also looks noisy:
  doubling the calls made Rust take 4.5 times as long and Blood 4.2 times.
- **The two programs did different work.** Rust validated the page on each call and built a fuller
  result.

A better test now gives both programs the same work, checks that their complete results match and uses
pages of 6 to 3,000 items. In its first run the two were almost equal: level on the smallest page, and
Rust 3–8% faster on the others. That run was on a different, busy laptop, so it must be repeated
before anyone relies on it.

The larger lesson is that replacing one slow loop made the biggest page over 100 times faster. Both
languages gained more from a better method than from each other. Each later phase adds measurements.

## How to read a phase document

| Section | What it tells you |
|---|---|
| Feature list | What will be built, with an ID for issues and pull requests |
| Work | Each task and its rules |
| Design in depth | Exact behaviour, formats, errors and unusual cases |
| Rust track, Blood track | What each version needs |
| Order of work | What to do first and what can happen at the same time |
| Tests and Done when | How we know it is finished |
| Risks | What may go wrong and how we will respond |

Phases 6 and 7 do not build new features, so some of these sections are different there.

## Rules for every phase

1. **Write the test case first**, then make both versions pass it.
2. **Keep changes small.** One task, one branch, one pull request.
3. **Use local pages only.** Tests never depend on a live website or a real account.
4. **Never print a secret.** Each new output path needs a redaction test.
5. **Do not publish a number without its method.** See
   [benchmark-method.md](../benchmark-method.md).
6. **Report success next to cost.** Fewer tokens with more failures is not an improvement.
7. **Update the records** in the same pull request: implementation status, changelog and, if the
   format changed, the protocol and schemas.

## If we run short of time

Cut from the top of this list first:

1. Python library
2. Table and list extraction
3. Encrypted saved logins (sessions still work, but logins are not kept)
4. `text` data mode (keep `full` and `lite`)
5. Blood's Full route (fall back to the Core route)

Do not cut the budget fixes, checked batches, receipts, `lite` mode, the shop-task replay or the
benchmark. The project's main claims depend on them.

**Already postponed:** trace viewer, parallel sessions, site adapters, TypeScript library, PDF
extraction, async jobs and watch mode.

## Words used in these documents

| Word | Meaning |
|---|---|
| **View** | The short text description of a page that Saccade gives the agent |
| **Item** or **node** | One line in a view: a button, heading, field or piece of text |
| **ID** or **ref** | The short name of an item, such as `e12` |
| **Document epoch** | One loaded document (`d1`, `d2`). IDs are only valid inside their own epoch |
| **Cursor** | A bookmark used to ask for the next part of a view |
| **Delta** | A report of what changed between two views |
| **Batch** | A list of steps run in one call, each with an optional expected result |
| **Receipt** | The cost summary of a run |
| **CDP** | Chrome DevTools Protocol, the interface used to control Chrome |
| **AX tree** | Chrome's accessibility tree: the roles and names of things on the page |
| **Test case** | A saved input and its exact expected output, run against both versions |
