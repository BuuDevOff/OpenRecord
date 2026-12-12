# ADR-0003: Cargo workspace layout

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 2
- **Supersedes / superseded by:** none

## Context

Open Record is composed of 15+ domain and adapter crates plus a binary
composition root. We need a layout that:

- Expresses the hexagonal boundary from ADR-0002.
- Keeps individual compile units small enough for fast incremental
  builds.
- Allows platform-specific code to be `cfg`-gated inside its adapter
  crate without polluting the rest of the workspace.
- Is amenable to CI matrix builds (Windows, Linux, macOS).

## Decision

Adopt the following directory layout:

```text
apps/
  desktop/                 # Binary: composition root and GPUI shell.

crates/
  domain/                  # Pure domain.
  application/             # Use cases and ports.
  media-core/              # Shared timestamps, formats, media primitives.
  capture/                 # Platform capture adapters.
  compositor/              # GPU scene compositor.
  audio/                   # Real-time audio engine.
  encoding/                # Encoder abstraction and bindings.
  muxing/                  # Container muxing.
  streaming/               # Streaming transports and provider registry.
  recovery/                # Durable recovery journal and repair.
  storage/                 # Settings and credential store.
  plugins/                 # Plugin host.
  platform/                # OS integration.
  ui/                      # GPUI views, themes, tokens.
  telemetry/               # Tracing, metrics, crash plumbing.

tests/                     # Workspace-level integration tests.
benches/                   # Criterion benchmarks (added per subsystem).
docs/                      # ADRs, progress log, benchmarks, user guides.
```

Package names use the `openrecord-` prefix to avoid name collisions on
crates.io, even though we do not publish them.

A single root `Cargo.toml` declares the workspace, shared dependency
versions, rustfmt/clippy/toolchain configuration and release profiles.
Per-crate manifests pull from `[workspace.dependencies]` using the
`feature.workspace = true` pattern to prevent version drift.

## Options considered

### Option A — Flat workspace (chosen)

- Pros: Standard cargo workspace, familiar to contributors, trivial to
  build and test with `cargo` directly.
- Cons: The root `Cargo.toml` is a single point of coordination, which
  is a feature rather than a bug.

### Option B — Nested workspaces

- Pros: Could isolate the UI tree from the media tree.
- Cons: Adds complexity, breaks cargo's dependency resolution across
  the two trees without workarounds. Rejected.

### Option C — One mega-crate

- Pros: Fastest to boot.
- Cons: Compile times become untenable before alpha; `cfg`-gated
  platform code clutters every module. Rejected.

## Consequences

- Build times for a single-crate change stay bounded.
- Each crate can enable platform-specific features without touching
  others.
- Future crates (SDK, CLI tools, SBOM generators) can join the
  workspace under `apps/` or `crates/` as needed.
- `cargo doc --workspace --no-deps` produces a navigable rustdoc tree.
- A lints block defined at the workspace level is inherited by every
  crate with `lints.workspace = true`.

## Compliance and license notes

None.

## References

- `TASK.md` section 2.
- Cargo workspaces documentation:
  <https://doc.rust-lang.org/cargo/reference/workspaces.html>.
