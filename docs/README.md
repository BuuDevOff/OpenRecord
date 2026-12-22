# Open Record — documentation

This directory contains all non-code project documentation.

- [`guide/user-guide.md`](guide/user-guide.md) — what the app does today
  and how to use it, with what is not there yet.
- [`guide/developer-guide.md`](guide/developer-guide.md) — crates and
  layers, ports and adapters, adding a source kind, an output or a
  setting, tests and the gate, ADRs, security model and troubleshooting.
- [`guide/instant-delay.md`](guide/instant-delay.md) — what Instant
  Delay protects and what it cannot, and which parts are not in the app
  yet.
- [`guide/plugin-sdk.md`](guide/plugin-sdk.md) — writing, packaging,
  signing and installing a plugin: protocol 1, the four example plugins
  and templates.
- [`progress.md`](progress.md) — per-task evidence log. Every TASK.md
  checkbox gets an entry here before it is marked complete.
- [`owner-checks.md`](owner-checks.md) — what only the owner can check
  or decide: runs in the app's window, installs, ADR acceptance.
- [`benchmarks.md`](benchmarks.md) — benchmark methodology, scenarios
  and the rules for publishing numbers.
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
  incompatibilities (analysis for the owner, not legal advice).
- [`assets/`](assets/) — logos, banners and other long-lived visual
  assets referenced from `README.md`.

SDK and API references are not written yet (`TASK.md` section 16).
