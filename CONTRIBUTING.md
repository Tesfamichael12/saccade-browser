# Contributing to Saccade

Thanks for helping. Code, tests, documentation, translations, benchmarks and bug reports are all
welcome.

## Before you start

- Search existing issues before opening a new one.
- For a large change, open an issue or discussion first so the design can be agreed.
- Never include passwords, cookies, API keys or private page content in an issue, a test fixture
  or a trace attachment.

## Development setup

Requirements: Rust 1.96 or later.

```bash
git clone https://github.com/Tesfamichael12/saccade-browser.git
cd saccade-browser
cargo build
cargo test
```

Run the same checks CI runs:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo build --release && python3 conformance/run.py target/release/saccade
PATH="$PWD/target/release:$PATH" python3 -m unittest discover -s python/tests
```

Tests with a real page need Chrome or Chromium and are skipped without it. They use only pages on your
computer. [Starter tasks](docs/starter-tasks.md) lists good first changes.

If you change ranking, budgets, deltas or errors, add a [shared test case](conformance/README.md) and
update the Blood version or record the gap.

## Making a change

1. Comment on the issue you are working on.
2. Create a branch:
   - `feat/short-name`
   - `fix/short-name`
   - `docs/short-name`
3. Keep the pull request small and focused.
4. Add or update a test whenever behaviour changes.
5. Update `CHANGELOG.md` under `Unreleased` for user-visible changes.
6. If you change the protocol or an architectural decision, add or update a record in
   `docs/decisions/`.

## Commit messages

Use [Conventional Commits](https://www.conventionalcommits.org/):

```text
feat: add cursor continuation to budgeted observation
fix: reject duplicate reference identifiers
docs: explain token estimates versus exact model billing
test: add property checks for delta round trips
ci: run clippy with warnings denied
```

Sign off your commits to certify the Developer Certificate of Origin:

```bash
git commit -s
```

## Tests

- Protocol types and algorithms need unit tests in `src/` or integration tests in `tests/`.
- Bug fixes should include a regression test.
- Tests must not depend on live websites, network access or real credentials.
- Prefer small deterministic fixtures. Include the page/document identity in fixture names.

## Code standards

- Safety: `unsafe` is forbidden. The only exception is the Windows part of `src/os.rs`, and each use explains why
  it is safe.
- Public APIs require documentation comments.
- Keep modules focused on one responsibility.
- Use typed errors; do not panic on user input.
- Do not introduce a dependency without explaining why it is needed.
- Prefer explicit, reversible decisions and document them.

## Review

One approval and passing checks are required before merging. Review the work, not the person.
We aim to reply within a few working days.

By contributing, you agree that your contribution is licensed under the MIT License and that you
will follow [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
