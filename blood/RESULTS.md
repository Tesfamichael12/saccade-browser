# Blood comparison — measured result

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
