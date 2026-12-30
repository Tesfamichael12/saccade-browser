# Benchmark method

Saccade publishes measurements with their method. This document is the baseline policy; the full
benchmark is a later milestone.

## Rules

1. **Local first.** Deterministic local test pages ship with the repository so results do not
   depend on live websites.
2. **Same conditions.** Same browser version, same tasks, same model and same agent harness for
   every tool. Run each tool with its default and its tuned configuration.
3. **Tokens and success together.** Report task success, observation tokens, tool calls, bytes
   used, duration and cost per successful task. Never report token reduction without success.
4. **Repeats.** Run enough repetitions to report a median and variability. Record every run,
   including failures and timeouts.
5. **Raw evidence.** Publish configurations, traces and a command that reproduces the table.
6. **No advertising before measurement.** Percentages in the README require a completed run under
   this method.
7. **Token estimates are labelled.** Use the model provider's tokenizer when measuring provider
   cost; label approximations as estimates.
8. **Paired languages.** Include equivalent English and Amharic pages with the same layout,
   controls and task. Do not compare unrelated pages.
9. **Live sites are separate.** Live-site tests are a secondary, labelled experiment because
   they are noisy and can change between runs.
