# Blood comparison implementation

This directory is an **experimental parity and performance comparison** of the Saccade budget
core, written in [Blood](https://blood-lang.org/). It is not part of the Rust release path and
must not be published as a Saccade package.

Blood is a young pre-alpha language (no backward-compatibility guarantee before 1.0), so the
implementation is pinned and isolated here deliberately.

## Pinned toolchain

- Implemented and tested against **Blood 0.0.27** (`blood --version`).
- Native builds need **Clang 16+**. `blood test --engine vm` runs without Clang.
- The first local run used Clang 14 and could not build natively. Clang 18.1.8 was then installed
  locally (user-space LLVM packages) and both implementations were built and measured.
- Measured result and full environment are in [`RESULTS.md`](RESULTS.md). Install Clang 16+ (or
  point `BLOOD_CC` at one) before re-running.

## What is implemented

| Capability | Rust reference | Blood comparison |
|---|---|---|
| Observation JSON decode | yes (serde) | yes (`@derive(std.Json)`) |
| Priority inference | yes | yes |
| Goal ranking | yes | yes |
| Hard token budget + omission marker | yes | yes |
| Document-order rendering | yes | yes |
| Cursor continuation | yes | yes |
| Sensitive-value redaction | yes | yes |
| Delta (added/changed/removed/restored) | yes | yes |
| Run receipt | yes | no (planned if the comparison continues) |
| CLI `budget` / `bench` / `version` | `budget` / `bench` / `doctor` | `budget` / `bench` / `version` |

The Blood implementation uses only `std` and no packages.

## Run tests

From this directory:

```bash
export PATH="$HOME/.blood/bin:$PATH"

# Type-check without Clang:
blood check

# VM test runner; works with Clang 14:
blood test --engine vm

# Native test runner; needs Clang 16+:
blood test --release
```

## Build and use

```bash
blood build --release saccade_blood.main -o /tmp/saccade-blood
/tmp/saccade-blood budget ../examples/observation.json 120 checkout
/tmp/saccade-blood bench ../examples/observation.json 1000 120
```

## Compare with Rust

`compare.py` builds the Rust release binary and the Blood binary, runs the same in-process
benchmark on the same fixture, checks that both report the same checksum, and prints the median
wall time of repeated runs.

```bash
python3 blood/compare.py \
  --fixture examples/observation.json \
  --iterations 1000 \
  --max-tokens 120 \
  --runs 3
```

The script refuses to report timings unless Clang 16+ is available. It reports the machine,
compiler versions and commands so a result can be reproduced. Do not publish a speed claim
without the full output and environment.

## Notes on fairness

- Both implementations parse the observation JSON once, then run the budget loop in memory.
- Both use the same `ceil(Unicode scalar values / 4)` token approximation.
- Process startup and JSON parsing are included in the measured command, so use a large enough
  `--iterations` to make the algorithm dominate.
- Rust is compiled with the repository's release profile; Blood is built with `--release`.
- The implementations are intentionally straightforward rather than micro-optimised. A fair
  conclusion is about these implementations on this machine, not the languages in general.
