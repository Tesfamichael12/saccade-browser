# Phase 4: Agents and Benchmark

**Goal:** let AI agents use Saccade, then measure honestly whether it helps them.

**Depends on:** Phase 3. **Needed by:** Phase 6.

## Why this matters

Until now we have tested Saccade with scripts. This phase tests it with its real users: agents. It
also produces the evidence for every number in the README, report and presentation.

A shorter view is not automatically better. Published research found that compact views suit less
capable models, while more capable models can do better with detailed pages
([arXiv 2604.01535](https://arxiv.org/abs/2604.01535)). We must measure success as well as tokens.

## Feature list

| ID | Feature | What it does | Level |
|---|---|---|---|
| F4.1 | MCP server | Lets agents use Saccade directly | Must |
| F4.2 | Four small tools | Keeps the cost of tool descriptions low | Must |
| F4.3 | Helpful errors | Tells an agent how to recover | Must |
| F4.4 | Person-only approval | Stops an agent from approving its own risky action | Must |
| F4.5 | Ten local test pages | Gives every tool the same repeatable work | Must |
| F4.6 | English/Amharic pairs | Measures the effect of language fairly | Must |
| F4.7 | Automatic success checks | Judges the page, not the agent's words | Must |
| F4.8 | Model-free benchmark | Compares tools cheaply and repeatably | Must |
| F4.9 | Model benchmark | Measures success and cost with a real agent | Must |
| F4.10 | Feature comparison | Turns features off one at a time to see which ones help | Must |
| F4.11 | Budget curve | Finds the smallest budget that still works | Must |
| F4.12 | One-command report | Creates the tables and raw files | Must |
| F4.13 | Table and list export | Saves page data as JSON or CSV | Should |
| F4.14 | Python library | Uses Saccade from scripts and notebooks | Should |

## Work

### 4.1 MCP server

`saccade mcp` offers four tools:

| Tool | Purpose |
|---|---|
| `open` | Open a page and choose a data mode |
| `look` | Read the page, continue from a cursor or look closer |
| `run` | Run one or more checked steps |
| `session` | Show the receipt, list sessions or close one |

- Agents pay for every tool description, so keep them short and measure their tokens.
- Use the same code as the command line. The same request must give the same result.
- Errors must tell the agent what to try next.
- Send logs to the error stream, because normal output carries MCP messages.
- Apply the same safety rules. An agent cannot approve its own risky action: `confirm` must reach
  the person through the MCP client, or the action is refused.

Write setup instructions for at least two MCP clients and test both.

### 4.2 Benchmark pages

Use 10 local pages:

| Page | What it tests |
|---|---|
| `shop-en`, `shop-am` | Many similar controls, images and checkout |
| `form-en`, `form-am` | A multi-step form with errors |
| `article-en`, `article-am` | Long text with one needed fact |
| `table` | Finding a row and acting on it |
| `dialogs` | Cookie banner, warning and confirmation |
| `long-list` | Content that loads while scrolling |
| `frames` | Frames, shadow DOM and a canvas |

Each English/Amharic pair has the same layout, controls and task. A fluent Amharic speaker must
check the text. Each page has one task with an automatic success check based on the page's final
state, not on the agent's own claim.

### 4.3 Benchmark without a model

Run fixed scripts to measure tokens, bytes, time and success. This is free to repeat and gives
nearly the same result each time, so it can run in CI.

Compare Saccade with Playwright MCP and agent-browser. Add Stagehand if its setup allows a fair
test. For each tool:

- record the exact version;
- test the default settings **and** the best settings we can find;
- use the same browser, pages, tasks and token counter;
- count tool descriptions as well as replies;
- keep failed runs in the results.

Ask someone who did not write Saccade to check the other tools' settings.

### 4.4 Benchmark with a model

Run 10 tasks, three times per tool, with the same model and instructions. Record success, tokens,
number of calls, bytes, time and **cost per successful task**.

Before starting, estimate the price from one task, set a spending limit and get approval from
whoever pays. Three runs are few, so show every result and do not present small differences as
proof.

### 4.5 Amharic results

Report how many tokens each Amharic page costs compared with its English pair, before and after
Saccade, and for more than one tokenizer where possible.

One paper reports about 7.4 times more tokens for Amharic than English on one tokenizer. It
compares **translated sentences**, not web pages
([arXiv 2606.24460](https://arxiv.org/abs/2606.24460)). Use it as background and publish our own
page results separately. Saccade cannot change a model's tokenizer. It can only send less text.

### 4.6 One command

`saccade bench compare` builds what it needs, runs the model-free benchmark and writes the raw
results, a summary table, tool versions and machine details. The existing `bench` command measures
only the budget engine, so keep that as `bench core`.

### 4.7 Optional, if time allows

In this order: extract tables and lists to JSON or CSV, then a small Python library that calls the
same commands. Neither may delay the benchmark.

## Design in depth

### What we measure

| Measure | Exact meaning |
|---|---|
| Success | The page reaches the required final state |
| False success | The agent says it finished, but the page check fails |
| View tokens | All text returned by the tool during the task |
| Description tokens | Tool names, descriptions and input formats |
| Calls | Tool calls made during the task |
| Data | Network bytes received |
| Time | From the first call to the final check |
| Cost per successful task | Cost of **all** runs ÷ number of successful runs |

Cost per success includes failed runs. A tool that is cheap but often fails should look expensive.

### Task description

```json
{
  "id": "shop-en-checkout",
  "page": "shop-en",
  "goal": "Buy one Notebook and one Pen set.",
  "max_calls": 20,
  "success": {"order_placed": true, "items": ["notebook", "pen-set"]}
}
```

The check reads a small state object from the test page. The tool and agent are not told that it
exists.

### Experiment 1: compare tools

Use each tool with default and tuned settings. Write down the rules for tuning before starting: the
same person-hours for each tool, only documented options, and no options chosen for one page only.

### Experiment 2: which feature helps?

| Version of Saccade | What it shows |
|---|---|
| Everything on | Starting point |
| No budget | Effect of limiting the view |
| Budget without ranking | Effect of choosing items carefully |
| No change reports | Effect of sending only changes |
| No goal matching | Effect of the goal |
| No checked batches | Effect on hidden failures |

This is one of the most valuable parts of the project. It can show that a feature we worked hard on
does not help, and that is a useful result.

### Experiment 3: how small can a view be?

Run the same tasks with budgets of 250, 500, 1,000 and 2,000 tokens and with no limit. Draw success
and cost against budget. Use the result to choose the default budget, instead of guessing.

### Reading the results fairly

- Compare tools on the **same task**, then combine the differences.
- Show a range of likely values, not only an average. For success rates, use a 95% Wilson interval.
- With 10 tasks and 3 repeats, there are only 30 runs per tool. Even 27 successes out of 30 gives a
  likely range of about 74% to 97%.
- Therefore, small differences in success cannot be proved with this test. Say so.
- Decide which comparison is most important before running it.
- Keep crashes, timeouts and refusals in the results.

### What could mislead us

| Problem | What we do |
|---|---|
| We wrote both the pages and the tool | Invite outside pages and include known difficult ones |
| We know our own settings best | Ask another person to tune the other tools |
| The model changes during testing | Record its exact name and finish each comparison together |
| Local pages are simpler than real sites | State this limit next to the results |
| One token counter favours one tool | Count saved output again with a second counter |

### Edge cases to cover

- An agent sends an old ID, asks for the wrong tool or repeats one action.
- The MCP client disconnects during an action. Report the result as `unknown`.
- Page text tells the agent to use another tool or reveal data.
- Two clients connect to the same session.
- A reply reaches the client's own size limit.

## Order of work

| Step | Task | Depends on |
|---|---|---|
| 1 | Complete the 10 pages and success checks | – |
| 2 | Build the MCP server | – |
| 3 | Connect other tools to the benchmark | 1 |
| 4 | Run the model-free benchmark | 1, 3 |
| 5 | Test the agent on one task and estimate cost | 2 |
| 6 | Run Experiments 2 and 3 without a model where possible | 4 |
| 7 | Get cost approval and run the model benchmark | 5, 6 |
| 8 | Write the results, including limits | 7 |
| 9 | Add table export, then the Python library | 4 |

## Rust track

- New files: `src/mcp.rs` and the `bench/` folder. The `rmcp` crate provides MCP support.
- Keep the MCP layer thin, with no browser logic in it.

## Blood track

**Full route:** add the same four MCP tools. The Blood project lists an `mcp` package; check that it
works with our pinned version.

**Core route:** run the Rust MCP server with the Blood core switched on.

**Both routes:** treat Rust and Blood as two entries in the model-free benchmark. They must return
the same text, so token and success results should match. If they differ, there is a bug. Run the
paid model benchmark only once, because identical output gives the model no reason to behave
differently.

## Tests

- The command line and MCP return the same view and receipt.
- The server handles bad requests, a closed browser and a disconnected client.
- Each success check fails when the task is not completed.
- A new machine can reproduce the model-free table with one command.

## Done when

- [x] An agent finishes the shop task through MCP. *(Claude did, and the other nine tasks too.)*
- [x] The four tool descriptions have a measured token count.
- [ ] All 10 pages and tasks are in the repository, and the Amharic text has been checked. *(Not checked yet.)*
- [x] One command reproduces the model-free results.
- [ ] The model benchmark is complete, with every run saved. *(The comparison is ready, but not run: it costs money.)*
- [x] Each tool has default and tuned results.
- [x] README numbers link to their raw results, including any that do not favour Saccade.

## Risks

| Risk | Response |
|---|---|
| Saccade does not use fewer tokens | Publish it, find out why and lead with the claims that hold |
| Short views reduce success | Raise the default budget and improve ranking |
| Our pages favour Saccade | Include difficult pages and invite others to add some |
| Model runs cost too much | Use fewer tasks, but keep the three repeats |

## Not in this phase

Ranking live websites, testing many models or building our own agent.
