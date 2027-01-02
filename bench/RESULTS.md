# Comparison with other browser tools

Measured on 1 January 2027 with Saccade 0.1.0 (not released), Playwright MCP 0.0.88, agent-browser
0.45.1 and Google Chrome 159, on a Linux laptop with 16 processor threads, plugged in.

Saccade returned the fewest tokens in every style. It was **not** the fastest: agent-browser needed
about half the time.

## Result

Ten tasks, each done twice. All tools completed every run. Numbers are sums over the ten tasks.

| Tool | Style | Success | Tokens returned | Tool descriptions | Calls | Seconds |
|---|---|---:|---:|---:|---:|---:|
| Saccade | default | 20/20 | 12,562 | 447 | 53 | 29.6 |
| Playwright MCP | default | 20/20 | 82,565 | 4,722 | 90 | 33.3 |
| agent-browser | default | 20/20 | 58,693 | 8,340 | 94 | 16.8 |
| Saccade | tuned | 20/20 | 5,084 | 447 | 53 | 29.5 |
| Playwright MCP | tuned | 20/20 | 6,067 | 4,722 | 81 | 32.6 |
| agent-browser | tuned | 20/20 | 38,453 | 8,340 | 59 | 18.5 |
| Saccade | known | 20/20 | 1,942 | 447 | 21 | 29.7 |
| Playwright MCP | known | 20/20 | 3,519 | 4,722 | 20 | 16.1 |
| agent-browser | known | 20/20 | 3,191 | 13,678 | 20 | 14.4 |

- **default**: look, act and look again, as each project tells an agent to work.
- **tuned**: documented options that lower the cost, such as search and goals.
- **known**: the page is already known, so all steps go in one call.

On 2 January the tokens were counted again after a change to the limit. Saccade's sums changed by at most 15
tokens (default 12,562, tuned 5,069, known 1,943). A shorter hint for the next part then
saved about 10 more (12,553, 5,055 and 1,931).

**A second computer gave the same picture** ([raw data](results/comparison-github.json)). It was a virtual
machine from GitHub with 4 threads, on 2 January. All tools completed every run again. With default settings
Saccade returned 12,562 tokens, Playwright MCP 82,566 and agent-browser 59,147. agent-browser was even further
ahead in time: 9.9 seconds, against 27.8 for Saccade and 33.0 for Playwright MCP.

Tool descriptions are counted once. A model usually reads them again in every turn, unless they are
cached.

## Where Saccade is worse

- **Time.** After each action it waits until the page has been quiet for at least half a second.
- **Long lists.** With tuned settings, Playwright MCP needs 199 tokens for that task and Saccade 1,417.
- **Single tasks.** In the known style, agent-browser needs fewer tokens for the order table (72
  against 119), and Playwright MCP for the long list (254 against 299). In the tuned style, both other
  tools need fewer for some small pages.

## Which parts help

Saccade with default settings, ten tasks. Every run succeeded.

| Token limit of one reply | 250 | 500 | 800 (default) | 1,000 | 2,000 | none |
|---|---:|---:|---:|---:|---:|---:|
| Tokens returned | 6,220 | 9,911 | 12,562 | 14,325 | 18,769 | 22,709 |

Without change reports, and looking at the page again after each action, the default setting returns
25,955 tokens instead of 12,562.

Lower limits cost less here because the fixed script knows what to search for. A real agent may need
to look more often, so the default stays at 800 until that is measured.

## What this does not show

- **No AI model was used in the comparison.** A fixed script reads the replies and picks the next action. It cannot be
  confused by a short view, and a real model can.
- We wrote the pages and the tasks. Nobody else has tuned the other tools.
- Ten small local pages are not the web.
- Tokens are counted with `o200k_base`, which is an estimate for other models.
- Times in the table come from two runs on one laptop. After them, we made the start of Saccade about 0.07 s faster. The
  table does not include this.
- A fluent speaker has not checked the Amharic pages yet.

## Repeat it

```bash
cargo build --release
(cd bench/tools && npm ci --ignore-scripts)
python3 bench/compare.py
python3 bench/compare.py --tools saccade --styles default --budgets 250,500,800,1000,2000,0
python3 bench/compare.py --tools saccade --styles default --no-changes
```

## First test with a real AI

On 2 January, Claude Opus 5.6 in Claude Code did the ten tasks with Saccade, once each. Every task had a new
helper that saw only the task and the tool descriptions. **All 10 succeeded**, judged by the page and not by the AI
([raw data](results/agent-claude.json)).

| | Claude | Our fixed script, default style |
|---|---:|---:|
| Tasks finished | 10 of 10 | 20 of 20 |
| Calls | 42 | 53 |
| Tokens returned by Saccade | 9,736 | 12,562 |

It needed fewer calls because it did several steps in one call and gave goals. One click was refused, because a
cookie question covered the button. Claude read the reason, accepted the question and continued.

**What this does not show:** ten runs are few, the pages are ours, and no other tool was tested in this way. So it
does not say that an AI works better with Saccade.

**What the AI found unclear:** the hint for the next part was written for a terminal (repaired after the test), a
hidden field does not say whether it is filled, and `^` also marks an item that came back with another text.

**Test your own AI.** It must be able to run commands. Keep the first command running in one terminal:

```bash
python3 bench/any_agent.py start --name "Name of your AI"
python3 bench/any_agent.py task shop-en   # give the text that this prints to your AI, in a new chat
```

Do not let the AI read this project, because it contains the answers. The result is saved in `results/agent.json`.

## Comparison with a real AI model

This test is ready but **has not been run**, because it costs money. Claude does the ten tasks with each tool,
three times. We estimate $10 to $36 for everything with Claude
Opus 5.6, or $0.30 to $1 with Claude Haiku 5.5 (add `--model claude-haiku-5-5 --prices 0.10,0.125,0.01,0.50`).

```bash
pip install anthropic
python3 bench/model.py   # only prints the estimate; free
python3 bench/model.py --run --limit 1 --tasks shop-en --repeat 1   # costs money, at most $1
```

Every run is in [results/](results/). The full replies are saved next to them on your computer and are
not part of the repository.
