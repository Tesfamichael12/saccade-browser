# Shared Test Cases

These cases define how Saccade behaves. The Rust and Blood versions must give the same answer to
every one. If a program and a case disagree, decide which one is right by reading
[protocol.md](../docs/protocol.md), then fix the other.

## Run them

```bash
cargo build --release
python3 conformance/run.py target/release/saccade

# Both versions (build Blood from the blood/ folder first)
blood build --release saccade_blood.main -o /tmp/saccade-blood
python3 conformance/run.py target/release/saccade /tmp/saccade-blood

# Look for differences on random pages
python3 conformance/random_compare.py target/release/saccade /tmp/saccade-blood
```

Use `--only paging` to run one group.

## What a case contains

```text
cases/<group>/<name>/
  case.json     what it protects, the command and the expected result
  *.json        the input pages
```

| Field in `case.json` | Meaning |
|---|---|
| `protects` | One sentence: the promise that would be broken if this case failed |
| `args` | Command-line options; file names are relative to the case folder |
| `expect` | Exactly one of `json`, `text` or `error` (the stable error name) |
| `never_contains` | Optional text that must not appear in any output, such as a planted secret |

Only error names are compared. Programs may word their explanations differently.

## Rules

1. Write the expected result from the protocol, not by copying what a program printed.
2. Explain every change to an expected result in the pull request.
3. Fake secrets only. Never use a real password or a page with private content.
4. If one version cannot pass yet, add the case to `known-gaps.json` with a reason. The runner asks
   you to remove it once it passes. A leaked secret always fails, even if listed.
