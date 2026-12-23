# Architecture Decision Records

Part of the [developer guide](README.md). Decisions that shape the code
are written down in [`docs/adr/`](../adr/), one file per decision, so a
later change can find out why things are the way they are.

## The index

[`docs/adr/README.md`](../adr/README.md) lists every ADR with its number,
title and status. The owner accepted every one written until 2026-12-22;
later ones start as proposed. Numbers are not contiguous: gaps are
numbers that were set aside and never used, or are held by work in
progress.

Statuses:

- **proposed**: written and usually implemented, waiting for the
  owner's review. Code follows it, but it can still change.
- **accepted**: the owner agreed. Most ADRs are here. An accepted ADR is
  not rewritten: a later ADR amends or supersedes it, and the earlier one
  gets a line pointing to it.
- **superseded by ADR-XXXX** or **deprecated**: kept for history.

Good first reads: [ADR-0002](../adr/0002-hexagonal-architecture.md)
(hexagonal architecture), [ADR-0003](../adr/0003-cargo-workspace-layout.md)
(workspace layout), [ADR-0004](../adr/0004-gpui-version-pin.md) (the GPUI
pin), [ADR-0007](../adr/0007-media-clock-and-encode-loop.md) (the media
clock and encode loop), [ADR-0013](../adr/0013-durable-checkpoints-and-recovery-journal.md)
(the recovery journal),
[ADR-0061](../adr/0061-media-pipeline-canvases-scene-compositor-and-output-fan-out.md)
(the media pipeline) and
[ADR-0064](../adr/0064-plugin-abi-manifest-capabilities-and-isolation.md)
(plugins).

## When an ADR is needed

The index lists the decisions that must have one: adding or replacing a
direct runtime dependency, a platform-specific API, a change to the
public shape of a port in `openrecord-application`, a change to the
plugin manifest, ABI or distribution model, and a change to the
licensing posture. In practice, also write one for a new port or
adapter, a file format or a format version, a threading or durability
choice, a security boundary, or anything a later change would need the
reason for.

A small change that stays inside an existing decision does not need a new
ADR. While the ADR it follows is still proposed, a line added there (what
was built, where, how it is tested) keeps it current. Check the status
first: an accepted ADR is not edited, and a change to what it decided
needs a new ADR that amends it.

## Writing one

1. **Pick the number.** Take the next free number after the highest in
   the index, and check the open pull requests for numbers already
   taken.
2. **Copy the template.** Copy
   [`0000-adr-template.md`](../adr/0000-adr-template.md) to
   `NNNN-short-title.md`, the title in lower case with hyphens.
3. **Fill it in.** Header: status **Proposed**, the date, the authors,
   the related `TASK.md` items and ADRs, and, in recent ADRs, the
   **Code** and **Tests** that implement it. Then the context, the
   decision, the options considered with their licences, the
   consequences, and what is not done. State figures only when a run
   measured them; a threshold chosen by design says so.
4. **Index it.** Add its row to [`docs/adr/README.md`](../adr/README.md)
   in numeric order, in the same commit as the ADR:

   ```text
   | [NNNN](NNNN-short-title.md) | Title | proposed |
   ```

5. **Reference it.** Name the ADR in the module documentation of the code
   that implements it (`//! … (ADR-NNNN)`) and in the commits.
6. **Review.** The owner accepts it, asks for changes, or rejects it.
   Only the owner changes a status to accepted.

Commit an ADR on its own, with the `docs(adr)` scope:
`docs(adr): propose ADR-NNNN, <the decision in a few words>`.

## Related records

- [`TASK.md`](../../TASK.md) is the roadmap; a ticked item names its
  evidence.
- [`docs/progress.md`](../progress.md) is the evidence log, and
  [`docs/progress/`](../progress/) holds the audits per area.
- [`docs/owner-checks.md`](../owner-checks.md) lists what only the owner
  can check or decide, ADR acceptance included.
