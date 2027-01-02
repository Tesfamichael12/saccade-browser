# Starter Tasks

Small tasks for a first contribution. Each needs no knowledge of the whole project. Read
[CONTRIBUTING.md](../CONTRIBUTING.md) first, and write in an issue that you started one.

| # | Task | Where | Done when |
|---|---|---|---|
| 1 | Add words that should need approval in your language, such as "pay" and "delete" | `src/policy.rs` | The test `risky_words…` has an example, and a harmless word with a similar start is not stopped |
| 2 | Check the Amharic test pages and correct mistakes | `bench/pages/*-am.html`, `bench/tasks.json` | `python3 bench/compare.py --tools saccade` still shows 10/10 |
| 3 | Write a page that Saccade reads badly, and describe what is wrong | `tests/browser.rs` | The test fails today and shows the wrong lines |
| 4 | Use Saccade on your own Mac or Windows computer and write down each step and problem. Only the automatic tests have run there | `docs/guide.md` | The guide says what works |
| 5 | Keep merged cells readable: option to repeat the text of a merged cell | `src/export.rs` | A test with `rowspan` and `colspan` passes |
| 6 | Show how long each step took in the text result of `run` | `src/session.rs` | The output of a run with two steps shows two times |
| 7 | Translate the [Amharic introduction](guide-am.md) into another language | `docs/` | A fluent second person has read it |

Tasks 1 to 3 need no Rust experience.
