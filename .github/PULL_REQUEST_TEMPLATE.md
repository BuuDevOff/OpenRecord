<!--
  Open Record pull request template.
  Keep the summary short; use the sections below for details.
-->

## Summary

<!-- 1-3 bullets, present tense: what changes and why. -->

## TASK.md reference

<!-- Which section(s) and checkbox(es) this PR advances. -->

- [ ] `TASK.md` §x — <bullet>

## Design notes / ADR

<!-- Link the ADR if one was required, or justify why none is needed. -->

## Implementation checklist

- [ ] All code, comments, identifiers and commit messages are in English.
- [ ] Hexagonal boundaries respected (domain/application do not import
      adapters).
- [ ] Unit tests added or updated where applicable.
- [ ] Platform coverage declared (which OSes were actually run on).
- [ ] `cargo fmt --all` is clean.
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` is clean.
- [ ] `cargo test --workspace` is green locally.
- [ ] Documentation updated (`README.md`, `docs/`, rustdoc).
- [ ] `docs/progress.md` entry added or updated with evidence.
- [ ] No secrets, personal recordings or local configuration committed.
- [ ] Third-party notices updated in `NOTICE` if dependencies changed.

## Platforms verified

<!-- Explicit list; "all three" without evidence is not acceptable. -->

- [ ] Windows: <OS version, hardware, result>
- [ ] Linux:   <distribution + compositor, hardware, result>
- [ ] macOS:   <macOS version, hardware, result>
- [ ] N/A for this change (why?)

## Benchmark evidence (if applicable)

<!-- Raw numbers, methodology, scenarios. See docs/benchmarks.md. -->

## Breaking changes / migration

<!-- Settings schema changes, plugin ABI changes, file-format changes. -->

## Security / privacy considerations

<!-- Data handled, credentials touched, new network endpoints, logs. -->

## Related issues

<!-- Fixes #123, Refs #456. -->
