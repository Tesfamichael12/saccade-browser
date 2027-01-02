# Presentation and Live Demo

For the people who present. The slides are in [slides.pptx](slides.pptx), with speaker notes. The plan is 12
minutes; change it if you get another limit.

| Time | Slides | What |
|---|---|---|
| 1 min | 1–2 | The problem |
| 1 min | 3 | The idea |
| 4 min | 4 | Live demo |
| 2 min | 5 | How it works |
| 2 min | 6–10 | Results, where we are not the best, Amharic, Rust and Blood |
| 2 min | 11–12 | What we learned, limits and what comes next |

## The demo

```bash
cargo build --release     # the day before
examples/demo.sh          # press Enter between the parts
```

It uses only pages on your computer, so **switch Wi-Fi off before you start** and say so.

| Part | Point at | Say |
|---|---|---|
| 1. Short view | The last line, which counts the hidden items | "It never hides something silently" |
| 2. Checked steps | The three passed steps | "One call, three actions, each one checked" |
| 3. Wrong result | The step that failed and the one that was not tried | "It did not press Confirm" |
| 4. Receipt | Tokens, data and time | "Every run has a price tag" |
| 5. Replay | "The shop is now off" | "The same run, without the shop" |

## Before the day

- [ ] Run the demo twice from start to end, once with Wi-Fi off.
- [ ] Copy the [recording of the demo](../../brand/demo.mp4) to two computers.
- [ ] Make the text in the terminal large enough for the last row.
- [ ] Plug the computer in and close other programs.
- [ ] Each member explains the whole project in one minute, and their own part in two.

**If the demo fails:** say "here is the recording" and continue. Do not repair it in front of people.

## Questions you will get

| Question | Short answer | More |
|---|---|---|
| Why not use Playwright MCP? | It is a good tool and does more. Ours returns less text by default, checks results, and gives a receipt and a replay | [Comparison](../../bench/RESULTS.md) |
| How do you know that an agent succeeds with less text? | We do not know yet. Only a script has done the tasks | [Research](../research.md) |
| Is it faster? | No. agent-browser is about twice as fast, because we wait until the page is quiet | [Comparison](../../bench/RESULTS.md) |
| What if a page lies to the agent? | Limits and approvals reduce the damage. Nobody can prevent it completely | [Threat model](../threat-model.md) |
| Why two languages? | To decide with measurements instead of opinions | [Case study](rust-and-blood.md) |
| Does it work in Amharic? | Yes, but the same page costs 1.9 to 4.3 times as many tokens | [Research](../research.md#results) |
| What is the biggest weakness? | Only ten tasks with one real AI, once each, and no comparison of tools with an AI | [Limits](../guide.md#known-limits) |
| Did AI write this? | **[TEAM]** Answer honestly, and show what you checked and decided | |
