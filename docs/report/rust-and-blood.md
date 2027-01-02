# Case Study: One Program, Two Languages

We built the same program in Rust and in Blood, a young language that is not finished. This is what we learned.
The decision is in [ADR 0005](../decisions/0005-rust.md), and every measurement in
[blood/RESULTS.md](../../blood/RESULTS.md).

## How it began

Our first test showed Blood 200 ms faster than Rust. That was a real result, but it was the sum of **20,000 calls**
on a page with **six items**. For one call the difference was 0.01 ms, and no browser was involved. It was a good
reason to look closer, and a bad reason to choose a language.

## How we compared

1. **One contract.** 45 shared test cases say what is correct. Neither program is right just because of what it
   does.
2. **Rules before results.** We wrote down what a version must do and how large a difference must be to count (5%).
3. **Equal work.** The complete results are compared before any time is measured.
4. **Turns.** The programs run one after the other, in changing order.
5. **Random input.** Thousands of random pages and texts look for differences that we did not think of.

## What happened to the 200 ms

| Test | Result |
|---|---|
| First: one page with six items, older code, another computer | Blood needed about 30% less time |
| Second: equal work, on battery | Almost equal; Blood needed 1 to 8% more |
| Third: plugged in | Blood needed 25 to 70% more |
| A complete job with Chrome | Blood was 10% faster |
| The same, after one repair in Rust | Equal: 0.90 and 0.91 s |

The winner changed from test to test. Each number was correct, and none of them alone would have been a fair answer.

## What we learned

- **The method matters more than the language.** A better search made Rust over 100 times faster on a large page. The
  languages differed by less than two times.
- **Measure the complete job.** Blood's core is slower, and the complete job was still faster. The reason was not the
  language. Rust built a table at the start, and Blood had it ready.
- **Most of the time is not ours.** Reading a page takes 0.9 s. Our own work on it takes about 6 ms in Blood. Even a
  program without any cost would save less than 1%.
- **A second version finds mistakes in the first.** While writing Blood, we found three problems in Rust: files left
  after a crash, a page that blocked for a minute, and a slow start.
- **The missing parts cost more than the slow parts.** Blood had no tokenizer, so we wrote one. It could not pass
  Chrome's private connection to a new program, so we needed a small trick.

## What Blood did well

It builds in 4 seconds instead of 39, uses less than half of the memory, and makes a smaller program. It passed
every shared test that we gave it, without any package.

## Why we still chose Rust

Blood reads pages. It cannot click, give receipts or replay. The language is also an early version whose next
update may break our code. Our rules remove a version that does not meet the requirements, whatever its speed.

This is partly our own doing: we built those parts in Rust first. We say this openly, because it means that the
comparison does **not** show that Blood could not do them.

## Limits

- Two computers, both with Intel processors and Linux, and one person's way of writing each program. AI tools wrote much of both.
- Two programs were compared, not two languages.
- The team's experience with both languages is not measured. **[TEAM]** Add how long it took you to understand and
  repair each version.
