# Claims Record

Every number and strong statement that we publish, with its evidence. If a claim is not here, do not use it. If
the evidence changes, change the claim everywhere.

**[TEAM]** A person who did not do the work should repeat each check and write their name.

| Claim | Evidence | Conditions | Checked by |
|---|---|---|---|
| Returned the fewest tokens of three tools, in each of three styles | [comparison.json](../../bench/results/comparison.json), repeated on a [second computer](../../bench/results/comparison-github.json) | Sum of ten local tasks, done by a script; not for every single task | |
| All tools finished every task | The same file | The test server judges success | |
| agent-browser is faster in all three styles | The same file, and [comparison-github.json](../../bench/results/comparison-github.json) | Two computers, two runs each | |
| A view never exceeds its token limit | Unit tests in `src/budget.rs` and `src/look.rs`, `tests/session.rs`, [conformance/](../../conformance/README.md) | Counted with `o200k_base`; other models count differently | |
| Paging shows every item once and always ends | The same tests, with random pages | The page must not change in between; then the cursor is refused | |
| Stops at the right step in 20 of 20 planted failures | `tests/steps.rs`, [bench/steps.json](../../bench/steps.json) | We planted them | |
| Claude Opus 5.6 finished 10 of 10 tasks | [agent-claude.json](../../bench/results/agent-claude.json) | Once each, on our own local pages; the page judged success | |
| No false alarm in 11 correct runs | `tests/steps.rs` | Local pages | |
| Without expected results, 5 of the 20 are not noticed | [unchecked-steps.md](../../bench/results/unchecked-steps.md) | One more could not be compared | |
| Counted bytes are within 5% of what was sent | `tests/data.rs` | Local server, with frames, a worker, redirects and compressed files | |
| Lite mode used 33–40% less data, with the same items in the view | [data.json](../../bench/results/data.json) | Four websites, one day, two runs each | |
| 100 of 100 offline replays were exact | [replay.json](../../bench/results/replay.json) | Ten local tasks, ten times each | |
| 100 of 100 shop runs passed and left no program or profile behind | [stability.json](../../bench/results/stability.json) | Linux, Chrome 159 | |
| The same page costs 1.9 to 4.3 times as many tokens in Amharic | [languages.json](../../bench/results/languages.json) | Three page pairs, `o200k_base`; the Amharic is not checked yet | |
| Chrome contacts nobody by itself | [background.json](../../bench/results/background.json) | Chrome 159; repeat after large updates | |
| Planted passwords appear in no output and no trace | `tests/session.rs`, `tests/trace.rs`, `conformance/` | Only for typed secrets and recognizable fields, not for other private text on a page | |
| Rust and Blood give identical views | `blood/compare_*.py`, [conformance/](../../conformance/README.md) | For the parts that exist in both | |

## Do not say

| Statement | Why not |
|---|---|
| "AI agents succeed just as often with Saccade" | One AI did ten tasks once, and only with Saccade |
| "Works with every AI" | It uses the common MCP standard, but only Claude has been tested |
| "The fastest tool" | It is not |
| "Saves 85% of your costs" | Only Saccade's own output was counted, not the complete bill of a model |
| "Nothing is ever hidden" | Items are left out. We say how many |
| "Safe against hidden instructions" | The risk is smaller, not gone |
| "Perfect replay" | It is exact on our pages, and it explains differences |
| "Rust is faster than Blood" | We compared two programs, not two languages |
| "Blood is 200 ms faster" | That was 20,000 calls on one small page. Later tests did not confirm it |
