# Blood comparison — measured results

## The same tests on a second computer

Date: 2027-01-02. A virtual machine from GitHub with 4 threads of an Intel Xeon 6973P-C. Rust 1.101.0, Blood
0.0.27, Clang 18. Other people's programs may run on the same hardware.

| | Rust | Blood |
|---|---:|---:|
| `look`, shop | 923 ms (920–937) | 906 ms (894–915) |
| `look`, Amharic article | 934 ms (915–952) | 910 ms (903–930) |
| `view`, shop, without Chrome | 89 ms | 6 ms |
| Highest memory of `view` | 56 MB | 22 MB |
| The core alone, 6 to 3,000 items | 8.0 µs to 1.8 ms | 10.7 µs to 3.1 ms (1.23 to 1.72 times as long) |

**This confirms the result below:** in a complete job the difference is 2 to 3%. Raw data:
[complete job](task-results-github.json) and [core](core-results-github.txt).

## Final test: one complete job

Date: 2027-01-01. Intel Core i7-1360P, plugged in, load about 2 on 16 threads. Rust 1.100.1, Blood 0.0.27, Clang
19, Chrome 159.

The job is `look`: start Chrome, load a page from this computer, read it and print the view. 20 runs each, taking
turns. The outputs were identical.

| | Rust | Blood |
|---|---:|---:|
| `look`, shop | 915 ms (892–927) | 897 ms (874–912) |
| `look`, Amharic article | 922 ms (903–939) | 898 ms (874–919) |
| `view`, shop: the same work on a saved page, without Chrome | 81 ms | 6 ms |
| `view`, Amharic article | 80 ms | 5 ms |
| Start and stop | 1.8 ms | 1.2 ms |
| Highest memory of `view` | 55 MB | 21 MB |
| Program size | 9.1 MB | 5.6 MB |

Median, with the middle half of the runs in brackets. Raw data: [task-results.json](task-results.json).

**In a complete job the two are equal.** The difference is 2 to 3%, and the runs of one program differ by more.

**Before this, Blood was 10% faster** (885 against 986 ms, [raw data](task-results-before.json)). Rust needs about
75 ms to build its token table, and Blood has a finished one in the program. Rust now builds it while Chrome
starts. `view` has no such waiting time, so there the difference is still visible.

```bash
python3 blood/compare_task.py target/release/saccade /tmp/saccade-blood
```

## Third test: the core, after safe cursors were added

Date: 2027-01-01. The same computer; 21 runs; `--tokenizer approx`; goal `checkout`. Median per call:

| Page | Budget | Rust (µs) | Blood (µs) | Blood ÷ Rust |
|---|---|---|---|---|
| 6 items | 120 tokens | 8.8 | 12.2 | 1.39 |
| 100 items | 800 tokens | 141.1 | 177.0 | 1.25 |
| 100 items | all fits | 66.7 | 102.8 | 1.54 |
| 1,000 items | 800 tokens | 743.2 | 1,202.4 | 1.62 |
| 1,000 items | all fits | 672.2 | 1,045.7 | 1.56 |
| 3,000 items | 800 tokens | 2,059.4 | 3,493.4 | 1.70 |
| 3,000 items | all fits | 2,019.7 | 3,144.9 | 1.56 |

Two separate runs gave the same picture ([full output](core-results.txt)). Rust is clearly faster here, while the
second test showed them almost level. Power mode, load and both programs changed in between, so the cause is not
known. Cursors do not explain it: when everything fits, Blood does not even calculate one.

## Second test: equal work, several page sizes

Date: 2027-01-01

Both programs do the same validation, build the same complete result and use the same search. The test
compares complete results before timing, alternates the order and removes start-up time.

**Treat this as a first look.** The laptop was on battery in power-saving mode, and another program
was keeping it busy. Repeat it on a quiet, plugged-in computer.

- Rust `1.100.1`, Blood `0.0.27`, Clang 19; 11 runs; `--tokenizer approx`; goal `checkout`
- Command: `python3 blood/compare.py --runs 11`

| Page | Budget | Rust (µs per call) | Blood (µs per call) | Blood ÷ Rust |
|---|---|---|---|---|
| 6 items | 120 tokens | 21.2 | 21.5 | 1.01 |
| 100 items | 800 tokens | 425.6 | 455.5 | 1.07 |
| 100 items | all fits | 146.5 | 157.7 | 1.08 |
| 1,000 items | 800 tokens | 1,730.7 | 1,800.6 | 1.04 |
| 1,000 items | all fits | 1,577.3 | 1,621.5 | 1.03 |
| 3,000 items | 800 tokens | 4,720.0 | 4,971.1 | 1.05 |
| 3,000 items | all fits | 4,685.2 | 5,003.7 | 1.07 |

**What it suggests:** the two are almost equal. Blood's lead in the first test did not appear here, but
the computer, compiler versions and code all changed, so this does not show which change removed it.

**What mattered more:** before the search was improved, Rust needed about 817,000 µs for 3,000 items when
everything fits. The new method is over 100 times faster in the same language.

## First test: one small page

The code and command below are from before both versions were changed. `compare.py` no longer accepts
these options.

Date: 2026-12-31
Machine: Intel Core i7-8565U (Linux x86_64)
Fixture: `examples/observation.json` — 6 nodes, `--max-tokens 120`, goal `checkout`

## Toolchains

- Rust: `rustc 1.96.0 (ac68faa20 2026-05-25)`
- Blood: `blood 0.0.27 (#b574eb11, store vintage #b6a0044a)`
- Clang used by Blood: 18.1.8 (extracted local LLVM 18.1.8 packages; Clang 14 is not sufficient)
- Build: Rust `cargo build --release --locked`; Blood `blood build saccade_blood.main --release`

## Command

```bash
export PATH="$HOME/.blood/bin:$PATH"
export BLOOD_CC="$HOME/local/llvm18/bin/clang"
python3 blood/compare.py \
  --iterations 20000 \
  --max-tokens 120 \
  --goal checkout \
  --runs 5
```

## Output

```text
fixture: /home/tesfamichaelt/DEV/kiya/saccade-browser/examples/observation.json
iterations: 20000; max_tokens: 120; runs: 5
rustc: rustc 1.96.0 (ac68faa20 2026-05-25)
/home/tesfamichaelt/local/llvm18/bin/clang: 18
blood: blood 0.0.27 (#b574eb11, store vintage #b6a0044a)
...
rust:  median 607.25 ms  (ok tokens=1520000)
blood: median 411.87 ms  (ok tokens=1520000)
ratio (blood / rust): 0.68x
note: this compares these implementations on this machine, not the languages in general
```

Both implementations produced the same checksum (`ok tokens=1520000`), so ranking, budgeting and
rendering outputs matched on this fixture.

A second run with `--iterations 10000 --runs 3` produced:

```text
rust:  median 133.97 ms  (ok tokens=760000)
blood: median 98.29 ms  (ok tokens=760000)
ratio (blood / rust): 0.73x
```

Run-to-run noise on a laptop CPU is expected; the direction was consistent across runs.

## What this means — and does not mean

- For this small observation and these straightforward implementations, the **Blood build ran in
  roughly 0.68–0.73× the wall time of the Rust build** (about 27–32% less time), with identical
  output.
- The measured loop is dominated by string allocation, sorting and the budget loop; it is not a
  browser workload and not a language-wide benchmark.
- Both implementations were written for clarity, not micro-optimisation. A different allocator,
  representation or algorithm could change the result.
- The process startup and JSON decode happen once per command; at 10,000–20,000 iterations they
  are a small part of the timing.
- To reproduce, use the command above on your own machine and compare your own toolchain
  versions. Do not quote this as a universal claim about Rust vs Blood.
