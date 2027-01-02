# Phase 6: Decide and Release

**Goal:** choose between Rust and Blood using evidence, then publish a version that strangers can
install.

**Depends on:** Phases 4 and 5. **Needed by:** Phase 7.

## Rule for this phase

**No new features.** Only fixes, measurements, documentation and release work. Move unfinished
ideas to the issue list.

## Feature list

| ID | Feature or output | What it gives | Level |
|---|---|---|---|
| F6.1 | Agreed comparison rules | A fair decision | Must |
| F6.2 | Final Rust and Blood results | Evidence from complete tasks, not one small test | Must |
| F6.3 | Decision note | A permanent explanation of the choice | Must |
| F6.4 | Security review | A check of every promise in the [threat model](../threat-model.md) | Must |
| F6.5 | Ready-made programs | Installation without building the code | Must |
| F6.6 | Package release | Installation with one command | Must |
| F6.7 | Automated release | The same steps every time | Must |
| F6.8 | Complete user guide | Help for every command, setting and error | Must |
| F6.9 | Outside installation test | Proof that new users can start | Must |
| F6.10 | Public limits | An honest list of what does not work | Must |
| F6.11 | Compatibility promise | Explains which changes users should expect | Must |
| F6.12 | Amharic quick start | Helps Ethiopian users begin | Should |
| F6.13 | Shell completion and manual pages | Makes the command easier to use | Should |

## Part A: Rust or Blood?

### A.1 Agree on the rules first

Confirm the rules below **before** running the final comparison. Changing them after seeing the
result would make the decision unfair.

### A.2 Requirements

A version can be chosen only if it passes all of these:

| Requirement | How we check |
|---|---|
| Correct | Passes every shared test case for its route |
| Safe | No planted secret appears in any output |
| Stops correctly | Passes the planted failures that apply to its route |
| Stable | No crash, hang or leftover browser in 100 repeated shop runs |
| Installable | A new user can install it from written steps |
| Maintainable | At least two team members can fix a bug in it |

A fast version that fails a requirement is not chosen.

### A.3 Measurements

| Measurement | Why it matters |
|---|---|
| Full task time | What a user really experiences |
| Time in our own code | What the language and our code affect |
| Time for one view: 6 to 3,000 items | Shows how each version handles large pages |
| Start-up time | Affects every command |
| Peak memory | Matters on small computers |
| Program size | Matters on slow connections |
| Build time | Affects contributors |
| Amount of code and number of bugs found | Shows the cost of development |
| Supported systems and toolchain changes | Shows the cost of maintenance |

**Method:** use the same computer, browser, pages and output. Alternate the versions, run each
measurement at least 20 times, report the median and the spread, and save all raw results. Repeat
on a second computer.

Compare full programs only if Blood took the Full route. On the Core route, compare the Rust core
with the Blood core inside the same program.

### A.4 How to decide

1. Remove any version that fails a requirement.
2. If both pass, compare **full task time**. Treat a difference as meaningful only if it is at
   least 5% and larger than the normal variation between runs, on both computers.
3. If there is no meaningful difference, choose the version that is easier to install, maintain and
   secure.
4. Record the decision, the results and any disagreement in a decision note.

| Result | What we release |
|---|---|
| Rust is chosen | Rust program; Blood stays as a documented experiment |
| Blood is chosen | Blood program; Rust stays as the reference |
| Blood is clearly better only in the core | Rust program with an optional Blood core |

The speed lead in the first test counts as one measurement. Blood's own project calls it early
pre-alpha, with no promise of compatibility before 1.0, so maintenance needs equal attention.

Whatever the result, the comparison is useful material for the final report.

### A.5 The comparison in depth

**Where does the time go?** Divide every task into four parts:

| Part | Can the language change it? |
|---|---|
| Website and network | No |
| Chrome's work | No |
| Waiting for the page to settle | Mostly no; our rules control it |
| Saccade's own code | Yes |

If our own code takes 2% of a task, making it twice as fast saves about 1% in total. This
calculation shows the largest benefit any language could bring, before we run the race.

**Keep the race fair:**

- Use the same algorithm in both. If one version gets a better algorithm, give it to the other.
- Use release builds, and record compiler versions and settings.
- Warm up each program, then alternate the order: Rust-Blood, then Blood-Rust.
- Keep the computer plugged in, close other programs and watch for slowing caused by heat.
- Test that doubling the work roughly doubles the time. If it does not, find out why first.
- Compare complete output before reading the clock.
- Do not remove slow results unless the reason is recorded and applies to both versions.

**Look beyond speed.** Keep a short log throughout the project for each version: bugs, hours lost to
tool problems, missing libraries and changes needed after upgrades. This information cannot be
recreated accurately at the end.

**Write the decision so that it can be challenged:** include the strongest argument for the version
that was not chosen, and say what new evidence would change the decision.

## Part B: Release

### B.1 Final checks

- Run all tests, the 20 planted failures and the complete benchmark on the release version.
- Check dependencies for known security problems (`cargo audit`) and licenses (`cargo deny`).
- Search the full Git history for passwords, keys and private data.
- Review every output path for secrets.
- Confirm that documentation examples work when copied and pasted.
- Confirm that every published number links to its raw result.

### B.2 Version and name

The changelog already has a `0.1.0` section, but the repository has no `v0.1.0` tag. The project
document promises `0.1.0` as the public release. **Recommendation:** merge the unreleased changes
into `0.1.0` and use it for the first public version.

Publish as `saccade-browser`, with the command `saccade`. The name was free on crates.io, npm and
PyPI at the last check, so check again immediately before publishing. A version published to
crates.io cannot be deleted or replaced, so do a trial run first and have a second person approve.

### B.3 Packages

- Ready-made programs for Linux, and for macOS if someone can test it.
- `cargo install saccade-browser`, if the Rust program is released.
- Checksums for each download.
- Clear instructions for installing Chrome. Do not include Chrome in our package.
- State which systems are untested.

### B.4 Installation test

Ask five people outside the team to follow only the README. Watch without helping. Record the time,
each problem and their system. The goal is a first successful example in five minutes or less.
Fix the most common problem and test again with someone new.

### B.5 Publish

1. Merge the final changes and wait for all checks to pass.
2. Update the changelog, version and README.
3. Create the tag and the GitHub release.
4. Publish the package.
5. Install from the public package on a clean computer.
6. Announce it only after that installation works.

## Release in depth

### Security review

One person who did not write the feature checks each item:

- [x] Search every output for planted secrets: text, JSON, errors, logs, receipts and traces.
- [ ] Try to open the session socket as another user. *(Permissions checked; no second user was available.)*
- [x] Try to leave the allowed sites using redirects, frames, new tabs and links.
- [x] Try to reuse an approval after the page has changed.
- [x] Open damaged and harmful step files, settings and traces.
- [x] Confirm that Chrome profiles are removed.
- [x] Confirm that Saccade sends no usage data.

### Automated release

```text
tag → run all checks → build programs → test each program → create checksums
    → draft release → person approves → publish
```

Keep the final approval manual. Give the release job only the permissions it needs, and never store
a publishing key in the repository.

### Compatibility promise

Before version 1.0, commands and formats may change. Each change must appear in the changelog with
instructions. Receipts, step files and traces contain a format version. Saccade refuses a newer
format with a clear message instead of guessing.

### Documents a new user needs

| Document | Question it answers |
|---|---|
| README | What is this, and how do I start? |
| User guide | How do I complete a real task? |
| Command reference | What does each option do? |
| Error guide | What does this message mean? |
| Agent setup | How do I connect my agent? |
| Benchmark report | Does it really help? |
| Known limits | When should I not use it? |

### If the release goes wrong

- Keep the previous download available.
- Mark a broken crates.io version as withdrawn (`cargo yank`). This stops new projects from
  choosing it but does not delete it.
- Publish a new patch version. Never replace files under an existing version number.
- Explain the problem in the changelog and release notes.

## Order of work

| Step | Task | Depends on |
|---|---|---|
| 1 | Stop adding features and agree on comparison rules | – |
| 2 | Check requirements for both versions | 1 |
| 3 | Run the final comparison on two computers | 2 |
| 4 | Make and record the decision | 3 |
| 5 | Complete the security review and fix problems | 1 |
| 6 | Build release packages and documents | 4 |
| 7 | Test installation with outside users | 6 |
| 8 | Publish, install again and announce | 5, 7 |

## Done when

- [x] The comparison rules were agreed before the final measurements.
- [x] Both versions have results, and the decision is recorded. *(The team must confirm it.)*
- [ ] All tests and planted failures pass on the released version.
- [x] No secrets or private data are in the repository history.
- [ ] The public version installs on a clean computer.
- [ ] Five outside people have tested the installation, and their results are recorded.
- [x] Known limits are listed in the README.

## Risks

| Risk | Response |
|---|---|
| The team disagrees about the winner | Follow the agreed rules and record the other opinion |
| The package name has been taken | Use the GitHub release and choose a new package name together |
| A serious bug appears late | Delay the release or remove the feature; do not hide it |
| The chosen version is hard to install | Release ready-made programs first |

## Not in this phase

New features, large rewrites or changing the output format without a serious reason.
