# Saccade in Blood

This folder contains the Blood version of Saccade's core, written in
[Blood](https://blood-lang.org/). It is a documented experiment: the Rust version is the one we release. See
[ADR 0005](../docs/decisions/0005-rust.md) and the [case study](../docs/report/rust-and-blood.md). Do not
publish it as a Saccade package.

Blood is a young pre-alpha language with no promise of compatibility before 1.0, so the compiler
version is pinned.

## Pinned toolchain

- Implemented and tested against **Blood 0.0.27** (`blood --version`).
- Native builds need **Clang 16+**. `blood test --engine vm` runs without Clang.
- The first local run used Clang 14 and could not build natively. Clang 18.1.8 was then installed
  locally (user-space LLVM packages) and both implementations were built and measured.
- Measured result and full environment are in [`RESULTS.md`](RESULTS.md). Install Clang 16+ (or
  point `BLOOD_CC` at one) before re-running.

## What is implemented

| Capability | Rust | Blood |
|---|---|---|
| Ranking, goal matching and token budget | yes | yes |
| Paging with safe cursors, shortened items and error names | yes | yes |
| Validation and hidden secrets | yes | yes |
| Deltas as text and JSON | yes | yes |
| Real `o200k_base` token counts | yes | yes |
| `view`: clean a saved page | yes | yes |
| `look`: open a page in Chrome and read it | yes | yes, one page, without a visible window or data limits |
| Sessions, clicking, typing, receipts, MCP, record and replay | yes | no |
| `validate` and `doctor` | yes | no |

Blood uses only `std`, no packages, and one small C file that puts the token vocabulary into the
program.

## Files

| File | Content |
|---|---|
| `main.blood` | Ranking, budget, cursors, deltas and the command line |
| `tokens.blood`, `unicode.blood` | The `o200k_base` token counter |
| `observe.blood` | From a captured page to a short list of items |
| `chrome.blood` | Starting Chrome, loading a page and capturing it |
| `vocabulary/` | The C file, and the generated vocabulary (not in Git) |
| `*_tests.blood` | Tests |
| `compare*.py` | Comparisons with the Rust version |

## Prepare the vocabulary once

```bash
cargo fetch                         # gets the tiktoken-rs package, which contains the vocabulary
python3 blood/make_vocabulary.py    # checks it and writes blood/vocabulary/o200k_base.bin
```

The build fails without this file.

## Run tests

From this directory:

```bash
export PATH="$HOME/.blood/bin:$PATH"

blood check

# Without Clang. One test reads a real file, which the VM does not allow:
blood test --engine vm --skip-tag native

# All tests; needs Clang 16+:
blood test --release
```

## Build and use

```bash
blood build --release saccade_blood.main -o /tmp/saccade-blood
/tmp/saccade-blood look example.com --max-tokens 300
/tmp/saccade-blood budget --input ../examples/observation.json --max-tokens 120 --goal checkout
/tmp/saccade-blood diff --before ../examples/observation-before.json \
  --after ../examples/observation-after.json

# Check it against the shared cases
python3 ../conformance/run.py /tmp/saccade-blood
```

`look` needs Chrome or Chromium, and works only on systems with `/bin/sh`. Blood can connect only the
first three files of a new program, but Chrome's private pipe uses files 3 and 4. A short shell command
moves them and is then replaced by Chrome. No network port is opened, and the temporary profile is
removed afterwards, also after an error or Ctrl+C.

## Check that both versions agree

```bash
python3 blood/compare_tokens.py target/release/saccade /tmp/saccade-blood  # random texts
python3 blood/compare_views.py target/release/saccade /tmp/saccade-blood   # changed saved pages
python3 blood/compare_look.py target/release/saccade /tmp/saccade-blood    # real pages in Chrome
```

The last one also checks slow pages, wrong addresses, a killed browser and Ctrl+C, and that no browser
or file is left behind. It uses only pages on this computer.

## Compare the speed

```bash
python3 blood/compare.py                                                 # the core alone
python3 blood/compare_task.py target/release/saccade /tmp/saccade-blood   # one complete job
```

The first one builds both programs, checks that they give the same complete result, then times pages of 6 to
3,000 items. It takes about a minute; more with `--runs 21`. For a result worth keeping, plug the computer in, close other
programs and save the full output.

What makes it fair:

- Both use the same method, validation, result and token estimate.
- Each timing alternates which program goes first.
- Start-up and page reading are measured separately and removed.
- The middle half of the runs is shown, so noise is visible.

It compares these two programs on two computers, not the languages in general.
