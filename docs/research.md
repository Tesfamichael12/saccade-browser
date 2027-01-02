# Research Questions

Saccade is a tool, but it is also an experiment. These questions guide what we measure, so that the
final report explains something new instead of only describing a program.

For each question we state what we expect **before** measuring. An incorrect guess is still a
useful result, as long as it is reported.

| # | Question | Phase |
|---|---|---|
| Q1 | How small can a page view be before agents start to fail? | [4](phases/phase-4-agents.md) |
| Q2 | Which technique saves the most: budget, ranking, change reports or goal matching? | [4](phases/phase-4-agents.md) |
| Q3 | Do checked steps prevent failures that would otherwise go unnoticed? | [2](phases/phase-2-act.md), [4](phases/phase-4-agents.md) |
| Q4 | How much more do Amharic pages cost, and does Saccade help them equally? | [4](phases/phase-4-agents.md) |
| Q5 | Does the choice of Rust or Blood matter in a complete browser task? | [6](phases/phase-6-release.md) |
| Q6 | What stops a browser run from being replayed offline? | [5](phases/phase-5-replay.md) |

## Q1: How small can a view be?

- **Why it matters:** the smallest view is not always the cheapest. A view that is too small causes
  extra calls and failures.
- **We expect:** success stays level as the budget shrinks, then falls quickly at some point.
- **Method:** run the same tasks at 250, 500, 1,000 and 2,000 tokens and without a limit.
- **We would be wrong if:** success falls steadily, or even large budgets reduce it.
- **Useful result:** a default budget based on evidence.

Earlier research gives reasons for caution.
["Read More, Think More"](https://arxiv.org/abs/2604.01535) found that more capable models can
benefit from detailed pages. The best budget may therefore depend on the model.

## Q2: Which technique helps most?

- **Why it matters:** other tools also offer short views and change reports. We need to know whether
  our budget and ranking add anything.
- **We expect:** change reports save the most in long tasks, and the budget saves the most on large
  pages.
- **Method:** turn off one feature at a time and keep everything else the same.
- **We would be wrong if:** removing a feature changes neither cost nor success.
- **Useful result:** advice on which features deserve more work, or should be removed.

## Q3: Do checked steps prevent hidden failures?

- **Why it matters:** the most harmful failure is one that looks like success.
- **We expect:** checked batches stop at the real problem, while unchecked batches sometimes
  continue.
- **Method:** run the 20 planted failures with and without expectations. Count correct stops, late
  stops, hidden failures and correct runs stopped by mistake.
- **We would be wrong if:** both versions find the same failures, or checks stop many correct runs.
- **Limit:** we created the failures ourselves. They show that the method works, not how often
  these problems happen on real websites.

## Q4: What do Amharic pages cost?

- **Why it matters:** if the same page costs more in Amharic, Amharic users pay more for the same
  service.
- **We expect:** Amharic pages use more tokens, but less than sentence studies suggest, because IDs,
  roles and markup stay in English.
- **Method:** compare paired pages with the same layout and task, using at least two token counters.
  Report full views and budgeted views separately.
- **We would be wrong if:** page results match the sentence results, or ranking is worse in Amharic.
- **Useful result:** an open set of paired pages that others can use.

["The African Language Tax"](https://arxiv.org/abs/2606.24460) studied translated sentences. Our
question is about complete web pages and tasks.

One early sign: a short Amharic phrase, repeated to 210 characters, used 370 tokens with
`o200k_base`. One short sample is not a result, but it shows why the question is worth asking.

## Q5: Does Rust or Blood matter?

- **Why it matters:** comparing languages with small tests can lead to poor decisions.
- **We expect:** the difference is visible in the core, but small in a complete task, because most
  time is spent waiting for Chrome and the page.
- **Method:** the same algorithm, output and pages, with time divided between the website, Chrome,
  waiting and our code.
- **We would be wrong if:** complete tasks differ by at least 5% on both test computers.
- **Useful result:** a documented example of testing a young language in a real project, including
  development effort and not only speed.

## Q6: What prevents offline replay?

- **Why it matters:** replay helps people understand failures, but only if they know when to trust
  it.
- **We expect:** most local pages replay. Live connections and removed logins cause most failures.
- **Method:** replay all benchmark tasks 10 times and classify each difference by cause.
- **We would be wrong if:** random values or request order cause more failures than missing data.
- **Useful result:** a clear list of causes and how common each one is in our pages.

## Rules for all experiments

1. Write the question, expected result, method and main measurement before running it.
2. Save the raw data, settings, versions and failed runs.
3. Repeat measurements and show the range.
4. Change one thing at a time.
5. Separate what we measured from what we think it means.
6. State what the experiment cannot show.
7. Publish results that do not support Saccade.

## Results

Measured on 1 January 2027. None of these experiments used an AI model. A
[small test](../bench/RESULTS.md#first-test-with-a-real-ai) with one followed on 2 January.

| Question | Short answer | What we expected | Evidence |
|---|---|---|---|
| Q1 | No limit was too small for our fixed script, not even 250 tokens. **The real question is still open** | Success would fall at some point | [budgets.json](../bench/results/budgets.json) |
| Q2 | Change reports and goals save the most | Partly right | [Comparison](../bench/RESULTS.md) |
| Q3 | Yes. Without expected results, 5 of 20 failures were not noticed and 1 was noticed too late | Right | [Table](../bench/results/unchecked-steps.md) |
| Q4 | The same page costs 1.9 to 4.3 times as many tokens in Amharic | Wrong for long texts | [languages.json](../bench/results/languages.json) |
| Q5 | Hardly. Reading one page takes the same time in both. What a version *cannot do* mattered more | Right, on two computers | [Case study](report/rust-and-blood.md) |
| Q6 | Nothing did: 100 of 100 replays were exact. Our pages are too simple to show the causes | Not answered | [replay.json](../bench/results/replay.json) |

### Q1: How small can a view be?

All ten tasks succeeded at 250, 500, 800, 1,000 and 2,000 tokens and without a limit. This does not show
that 250 is enough. Our script always knows which words to search for. A model has to work them out from
what it sees. A real model finished all ten tasks with the default of 800. Smaller limits have not been tried with
one, so we keep 800.

### Q2: Which technique helps most?

| Change to the default setting | Tokens returned |
|---|---:|
| Default: limit of 800 and change reports | 12,562 |
| No change reports; look again after each action | 25,955 |
| No limit | 22,709 |
| With a goal for each step | 5,084 |

Change reports and the limit each save about half. A goal saves another 60%, but the agent must know what
it is looking for. We did not measure ranking without goals separately.

### Q3: Do checked steps prevent hidden failures?

We ran the 20 planted failures twice: with the expected results, and with them removed.

| | With expected results | Without |
|---|---:|---:|
| Stopped at the right step | 20 | 13 |
| Noticed at a later step | 0 | 1 |
| **Not noticed** | 0 | **5** |
| Not comparable: the run ended before the browser crash | 0 | 1 |

The five are a wrong result text, a late dialog, an unexpected dialog, a redirect to a sign-in page and a
tab that closes itself. All 11 correct runs passed with expected results, so there were no false
alarms. We made the failures ourselves, so this says nothing about how often they happen.

### Q4: What do Amharic pages cost?

Whole view of the same page, English and Amharic:

| Page | `cl100k_base` | `o200k_base` | Items that fit in 500 tokens |
|---|---:|---:|---:|
| Shop | 1,433 and 3,126 (2.2×) | 1,393 and 2,577 (1.9×) | 31 and 16 |
| Form | 93 and 204 (2.2×) | 91 and 168 (1.9×) | 7 and 7 |
| Article | 687 and 3,836 (5.6×) | 680 and 2,932 (4.3×) | 42 and 18 |

We expected roles and identifiers, which stay in English, to soften the difference. They do on pages with
many controls, and hardly at all in long texts. The Amharic pages have *fewer* characters, so the tokenizer
causes the difference. With a fixed limit, an Amharic user sees about half as many items. A limit does not
treat both languages equally, so the limit for Amharic pages should be about twice as high.

A fluent speaker has not checked the pages yet.

### Q5: Does Rust or Blood matter?

Reading one page took 0.91 s in Rust and 0.90 s in Blood. The difference of 2 to 3% is smaller than the
difference between two runs. In the core alone, Blood needed 1.25 to 1.70 times as long as Rust, but that is a few
thousandths of a second. We could not compare a longer task, because Blood cannot click. The
[case study](report/rust-and-blood.md) has the details, and [ADR 0005](decisions/0005-rust.md) the decision.

### Q6: What prevents offline replay?

Each of the ten tasks was recorded once and replayed ten times with the server switched off. All 100
replays were exact. Separate tests show that Saccade names missing answers, live connections and removed
cookies as causes, but we cannot say how common they are on real websites.

One cause was our own. At first, scrolling pages replayed differently, because Chrome showed a warning bar
during replay and the page became 56 pixels shorter. Every page now has a fixed size.

### Also measured: data modes

One page load on a real website, middle of two runs, received data:

| Website | Full | Lite | Items in the view |
|---|---:|---:|---|
| en.wikipedia.org, Addis Ababa | 854 kB | 524 kB (−39%) | Same |
| am.wikipedia.org | 602 kB | 367 kB (−39%) | Same |
| www.bbc.com/amharic | 1,318 kB | 793 kB (−40%) | Same |
| www.python.org | 515 kB | 344 kB (−33%) | Same |

GitHub did not load completely on our slow connection, so it is left out. Text mode saved nothing more
than lite mode where both loaded. Websites change, so these numbers will too.
[Raw results](../bench/results/data.json).
