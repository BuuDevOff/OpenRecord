# Open Record — documentation

This directory contains all non-code project documentation.

- [`guide/user-guide.md`](guide/user-guide.md) — what the app does today
  and how to use it, with what is not there yet: an index over one page
  per topic in `guide/user/` (scenes
  and sources, audio, recording and the library, streaming, recovery,
  appearance, hotkeys, plugins and the marketplace, settings backup and
  accounts, other settings).
- [`dev/`](dev/README.md) — the developer guide: building and testing
  on Windows (toolchain, gate, GPU and WARP rules), the architecture
  (crates and layers, ports and adapters, the composition root, adding a
  source kind, an output or a setting), ADRs, the plugin host and
  protocol, troubleshooting (logs, crash logs, safe mode) and the
  security model.
- [`guide/instant-delay.md`](guide/instant-delay.md) — what Instant
  Delay does in the app today, what it protects and what it cannot, and
  which parts are built but not wired yet.
- [`guide/plugin-sdk.md`](guide/plugin-sdk.md) — writing, packaging,
  signing and installing a plugin: protocol 1, the four example plugins
  and templates.
- [`progress.md`](progress.md) — per-task evidence log. Every TASK.md
  checkbox gets an entry here before it is marked complete.
- [`owner-checks.md`](owner-checks.md) — what only the owner can check
  or decide: runs in the app's window, installs, ADR acceptance.
- [`benchmarks.md`](benchmarks.md) — results beside OBS Studio, their
  limits, and links to the [protocol](benchmarks/protocol.md), the
  [harness](benchmarks/harness.md) and the
  [component measurements](benchmarks/components.md).
- [`testing/`](testing/) — what ran on which system and backend, and what
  that blocks ([support matrix](testing/support-matrix.md)); which tests
  need which hardware ([test plan](testing/hardware-test-plan.md)).
- [`adr/`](adr/) — Architecture Decision Records.
- [`formats.md`](formats.md) — which codecs Open Record writes into
  which file format (MP4, MOV, MKV, WebM), and which format to choose.
- [`architecture/threading.md`](architecture/threading.md) — pipeline
  threads, channels, backpressure, real-time rules and shutdown order.
- [`architecture/multitrack-compatibility.md`](architecture/multitrack-compatibility.md)
  — what each container carries for several audio tracks, what editors
  and players are said to do with them (to be checked by the owner), and
  the owner's manual checks.
- [`security/`](security/) — the threat model (assets, trust
  boundaries, threats per area, mitigations and gaps) and the privacy
  model with data retention; reporting a vulnerability is in
  [`../SECURITY.md`](../SECURITY.md).
- [`research/`](research/) — the upstream audit with pinned reviewed
  versions and the index of official platform SDK documentation.
- [`licensing/`](licensing/) — the dependency and licence matrix of the
  shipped graph, and codec patents, redistribution terms and GPL
  incompatibilities; who owns what, and whether contributors should sign
  an agreement (analysis for the owner, not legal advice).
- [`assets/`](assets/) — logos, banners and other long-lived visual
  assets referenced from `README.md`.

No API reference is published: each crate's is built from its doc
comments with `cargo doc`, as the
[developer guide](dev/README.md#api-documentation) says. The plugin SDK
is described in [`guide/plugin-sdk.md`](guide/plugin-sdk.md).
