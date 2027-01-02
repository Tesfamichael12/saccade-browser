# Releasing

For the person who publishes a version. A version on crates.io or PyPI can never be replaced.

1. Run the [full check](../CONTRIBUTING.md#tests) and the benchmark on the version to release.
2. Move the entries under "Unreleased" in the changelog to the new version, and set the version in
   `Cargo.toml` and `python/pyproject.toml`.
3. Merge, and wait until every check on `main` passes.
4. Create and push the tag, such as `v0.1.0`. GitHub builds the programs, tests them and prepares a
   **draft** with checksums.
5. Download one program from the draft and follow the README on a computer without Saccade.
6. Publish the draft.
7. Try `cargo publish --dry-run`, let a second person read its file list, then run `cargo publish`.
8. Install the public package on a clean computer. Announce the version only after that works.

If a release is broken, run `cargo yank`, publish a new patch version and explain it in the changelog.
Never replace files under an existing version.

## What may change

Before version 1.0, commands and formats can change. Every change is in the changelog with what to do.
Trace files have a format number, and Saccade refuses a number that it does not know.
