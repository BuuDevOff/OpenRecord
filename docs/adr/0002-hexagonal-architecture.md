# ADR-0002: Hexagonal architecture

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` sections 0, 2
- **Supersedes / superseded by:** none
- **Amended by:** ADR-0017 (the `GpuInterop` layer: it may depend on
  `MediaCore` only, and the adapters, the composition root and the
  integration tests may depend on it).

## Context

Open Record integrates capture, GPU compositing, audio, encoding, muxing,
streaming, storage, plugins and UI across three operating systems. Each
subsystem has heavy, platform-specific dependencies. Without a strict
boundary:

- Business rules leak into platform code and become untestable.
- Platform differences propagate into every layer.
- Replacing an encoder, a capture backend or the UI becomes a
  multi-week refactor instead of an adapter swap.
- Unit tests become end-to-end tests by accident.

## Decision

Open Record adopts a **hexagonal (ports and adapters) architecture**:

- A pure **domain** crate (`openrecord-domain`) contains entities,
  value objects, invariants and domain errors. It depends on nothing
  except `std` and small utilities (`thiserror`).
- A thin **application** crate (`openrecord-application`) contains use
  cases and declares **ports** as traits. It depends only on
  `openrecord-domain`.
- Each infrastructure concern lives in its own **adapter** crate
  (`capture`, `compositor`, `audio`, `encoding`, `muxing`, `streaming`,
  `recovery`, `storage`, `platform`, `plugins`, `telemetry`, `ui`).
  Adapters implement the traits declared by the application layer.
- The **composition root** is the `apps/desktop` binary. It is the only
  place where adapters are instantiated and wired to application
  services.

Enforced rules:

1. `openrecord-domain` must not depend on any adapter crate.
2. `openrecord-application` must not depend on any adapter crate.
3. Adapter crates must not depend on each other unless an ADR records
   the exception.
4. The UI crate depends on application ports only, not on adapter
   crates.
5. A `cargo-deny` or custom CI check will enforce (1)-(4) as the
   workspace grows.

## Options considered

### Option A — Hexagonal (chosen)

Pros: clear boundaries, platform swapping, test-friendly domain,
scales to the number of subsystems planned for Open Record.

Cons: initial boilerplate overhead; some indirection on the hot
real-time paths that must be benchmarked and, where necessary, bypassed
through typed inline interfaces rather than through dyn-dispatch.

### Option B — Layered monolith

Pros: less boilerplate up front.

Cons: in a project with 15+ subsystems and 3 operating systems the
coupling becomes a maintenance liability well before the first alpha.

### Option C — Microkernel / plugin-first

Pros: ultimate extensibility.

Cons: wrong default. Plugins must sit *on top of* a strict core, not
replace it. We separately plan a plugin architecture (ADR TBD, TASK.md
section 12).

## Consequences

- Each new feature follows the same rhythm: define the domain change,
  add or refine a port in `openrecord-application`, implement the
  adapter(s), wire them in `apps/desktop`.
- Real-time hot paths (audio callback, frame producer, encoder thread)
  are allowed to use concrete types internally for performance; the port
  abstraction must not add allocations or locks on those paths. This is
  revisited per adapter.
- Enforcement rules are backed by CI once `cargo-deny` and a small
  custom check script are added (tracked in `TASK.md` section 14).

## Compliance and license notes

Architecture decisions have no license implications on their own.

## References

- Alistair Cockburn, "Hexagonal Architecture",
  <https://alistair.cockburn.us/hexagonal-architecture/>.
