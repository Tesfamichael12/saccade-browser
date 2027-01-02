# Saccade: Final Report

> **Draft for the team.** Parts marked **[TEAM]** need facts that only the team has: names, community work
> and each member's contribution. Everything else is based on the files it links to.

**[TEAM]** Group name, department, members, roles and repository link.

## Summary

An AI agent that uses a website usually receives the whole page again and again. That costs money, and when
a step fails, nobody may notice. Saccade is an open-source program between the agent and Chrome. It shows
the agent a short view with a fixed token limit, performs actions, checks each result, and reports what the
run cost. It can also save a run and repeat it without a network.

What we can show today:

- In our comparison on ten local tasks, Saccade returned **12,562 tokens**. Playwright MCP returned 82,565 and
  agent-browser 58,693, with default settings. All three finished every task.
- It stopped at the right step in **20 of 20** planted failures. Without expected results, 5 of the same 20
  were not noticed at all.
- **100 of 100** recorded runs gave the same result without a network.

- A real AI, Claude Opus 5.6, finished **10 of 10** tasks with Saccade, once each.

What we cannot show: **whether an AI does better with Saccade than with other tools.** A fixed script did the
comparison, and the test with the AI was small and used only Saccade. Saccade was also not
the fastest tool: agent-browser needed about half the time on our laptop and about a third on a second computer.

## 1. Goals and results

| Goal | Result | Proof |
|---|---|---|
| A token limit that is always kept and never hides something silently | **Reached.** Checked with random pages in both versions | [Shared cases](../../conformance/README.md), `src/budget.rs` |
| A receipt for every run | **Reached**, also for failed runs. Counted bytes are within 5% of what the server sent | `tests/data.rs` |
| Data modes | **Reached.** Lite used 33–40% less data on four websites. We had hoped for 50% | [Raw results](../../bench/results/data.json) |
| Offline replay that explains differences | **Reached on our pages.** 100 of 100 exact | [Raw results](../../bench/results/replay.json) |
| Stop at the first wrong step | **Reached.** 20 of 20, with no false alarm in 11 correct runs | `tests/steps.rs` |
| Fewer tokens at a similar success rate | **Partly reached.** Fewer in total, but shown only with a script, not a model | [Comparison](../../bench/RESULTS.md) |
| Fair comparison of Rust and Blood | **Partly reached.** Two computers, but only the part that exists in both | [Case study](rust-and-blood.md) |
| A public release | **Not reached yet.** The package builds and a clean installation works, but nothing is published | [Releasing](../releasing.md) |
| Ten outside testers, three issues, one contribution | **[TEAM]** | |

## 2. How it works

1. Saccade asks Chrome for the page in the form that screen readers use, and removes what is hidden or
   repeated.
2. Every item gets a short name such as `e12`, and keeps it while the page changes.
3. Items are ranked: dialogs, then buttons and fields, then headings, then text. A goal such as "checkout"
   moves matching items up. What fits the limit is shown. The rest is counted.
4. After an action, only the changes are reported.

The [architecture](../architecture.md) describes each part, and the [protocol](../protocol.md) each format.

## 3. How we worked

We divided the work into [eight phases](../phases/README.md). Each has a goal, tests and a list that says when
it is finished. Important choices are in [decision notes](../decisions/). We wrote down
[six research questions](../research.md) and what we expected **before** measuring, including what would prove
us wrong.

Every behaviour that Rust and Blood share is a test case, not a description. This found mistakes in both
versions.

AI tools wrote a large part of the code, tests and documents. **[TEAM]** Describe how you used them, and what
you checked and changed yourselves. Follow the rules of your course.

## 4. What we learned from the experiments

| Question | Answer |
|---|---|
| How small can a view be? | **Still open.** Our script succeeded even with 250 tokens, but it always knows what to look for |
| What saves most? | Change reports and the limit each save about half. A goal saves another 60% |
| Do checked steps find hidden failures? | Yes. Without them, 5 of 20 planted failures were not noticed and 1 was noticed too late |
| What does Amharic cost? | The same page costs 1.9 to 4.3 times as many tokens as in English |
| Does the language of the program matter? | Hardly. Reading a page takes 0.9 s in both. See the [case study](rust-and-blood.md) |
| What prevents replay? | Nothing did on our pages. They are too simple to answer the question |

The Amharic result has a practical meaning: with one fixed limit, an Amharic user sees about half as many items.
The limit for Amharic pages should be about twice as high.

The full answers, with what was expected and what could be wrong, are in
[research.md](../research.md#results).

## 5. Six problems and how we solved them

### Paging that never ended

- **What we saw:** the next part of a view was empty and had the same cursor.
- **Why it mattered:** an agent could repeat the request forever.
- **Cause:** one item was larger than the whole limit.
- **Change:** the item is shortened and keeps its name, and a cursor always moves forward.
- **How we know:** a test follows the cursors through 400 random pages.
- **Lesson:** test a promise with unusual input, not only with examples.

### Amharic was counted far too low

- **What we saw:** a text of 210 characters was estimated at 53 tokens. It has 370.
- **Why it mattered:** the limit, our main promise, was wrong for Amharic.
- **Cause:** we guessed one token for every four characters, which fits English.
- **Change:** a real tokenizer in both versions.
- **How we know:** both versions gave the same count for more than 20,000 random texts.
- **Lesson:** an estimate that works for English is not neutral.

### A password in the JSON output

- **What we saw:** the text output hid passwords, and `diff --format json` printed them.
- **Cause:** each output had to remember to hide them.
- **Change:** the item itself hides its value, and all text leaves through one place.
- **How we know:** tests plant secrets and search every output and trace.
- **Lesson:** make the safe way the only way.

### Chrome sent data to Google

- **What we saw:** while we opened a page on our own computer, Chrome contacted Google several times and
  sent the structure of its form.
- **Cause:** normal functions of Chrome, such as filling in forms.
- **Change:** these functions are switched off.
- **How we know:** Chrome's own network log shows no such connection any more.
- **Lesson:** "we send no data" is also a promise about the programs we use.

### Replay that differed on scrolling pages

- **What we saw:** a long list scrolled less during replay than during recording.
- **Cause:** we first suspected slow drawing, and were wrong. Chrome showed a warning bar during replay, which
  made the page 56 pixels shorter.
- **Change:** every page has a fixed size.
- **How we know:** all ten tasks replay exactly, ten times each.
- **Lesson:** measure before repairing. Our first two repairs treated the wrong cause, and we removed them.

### Large pages were slow

- **What we saw:** 3,000 items took 817 ms.
- **Cause:** the view was built again for every added item.
- **Change:** a search that builds it only a few times. It now takes a few milliseconds.
- **Lesson:** the method made a difference of more than 100 times. The language made a difference of less
  than two times.

## 6. Limits

- Only ten runs with one real AI model, without a comparison. This is the largest gap.
- Times come from one Linux laptop and one rented virtual machine. On macOS and
  Windows only the automatic tests have run.
- We wrote the test pages and the planted failures ourselves.
- A fluent speaker has not checked the Amharic pages.
- Hidden text on a page can still influence an AI agent.
- The security review was done by the authors.

More in the [guide](../guide.md#known-limits) and the [threat model](../threat-model.md#risks-that-remain).

## 7. Community and feedback

**[TEAM]** Posts, replies, testers, outside issues and contributions, and what you changed because of them. Ask
before you use someone's name. If a goal was missed, say what you tried.

[Starter tasks](../starter-tasks.md) are ready for new contributors.

## 8. What comes next

1. Compare the three tools with a real AI model, at several token limits. The [program](../../bench/model.py) for it is ready.
2. Find out how much of the waiting time is needed, because waiting is why Saccade is not the fastest.
3. Publish version 0.1.0 and let five people install it.
4. A higher default limit for scripts such as Amharic.

## 9. Contributions

**[TEAM]** For each member: what they built, one problem they solved, one review they gave, and what they
learned, with links.
