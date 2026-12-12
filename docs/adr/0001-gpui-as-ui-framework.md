# ADR-0001: GPUI as the UI framework

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` sections 2, 3, 11
- **Supersedes / superseded by:** none

## Context

Open Record is a native streaming and recording application targeting
Windows, Linux (Wayland/X11 where supported) and macOS. The project
mandate explicitly rules out:

- Electron.
- Tauri.
- Any application shell built on an embedded web view.

Core non-functional requirements are:

- Native platform integration (file dialogs, notifications, hotkeys,
  per-monitor DPI, color management, transparency where supported).
- Deterministic frame pacing so UI redraws do not steal from the capture
  and encode pipelines.
- A single codebase across the three OSes, with the option to fall back
  to platform-specific code paths where a feature is not uniformly
  available.
- Rust, so that the UI layer links against the rest of the workspace
  without a foreign function interface.

## Decision

Open Record adopts **GPUI** (from the Zed editor project,
<https://github.com/zed-industries/zed>) as the UI framework for the
desktop shell.

The integration is consumed as an upstream crate dependency, pinned to a
reviewed revision in a later ADR (ADR-0004) when the integration lands.
GPL-licensed upstream code is **not** copied into this repository, since
Open Record is distributed under a Source Available draft that is not
GPL-compatible. Open Record links against GPUI the same way any
downstream consumer would.

## Options considered

### Option A — GPUI (chosen)

- Pros: Rust-native, GPU-accelerated renderer, used in a shipping
  production application (Zed), works on Windows, Linux and macOS,
  supports native windowing and modern hardware.
- Cons: Comparatively young, upstream API is evolving, documentation is
  thin, Linux support is still maturing. Licensing of the upstream crate
  must be re-verified at every version bump.

### Option B — egui + a native shell

- Pros: Mature, trivially cross-platform, permissive license.
- Cons: Immediate-mode paradigm is a poor fit for a professional
  non-linear-editor-style workspace with heavy state (scenes, sources,
  audio mixer, settings). Not representative of the target production
  experience.

### Option C — Iced

- Pros: Pure Rust, Elm-style, permissive license.
- Cons: Weaker platform integration story than GPUI, less investment in
  high-performance GPU rendering for complex surfaces.

### Option D — Slint

- Pros: Declarative, mature tooling.
- Cons: Mixed-license model with commercial terms, declarative markup
  language adds a boundary with the rest of the Rust workspace, limited
  integration with native platform APIs out of the box.

### Option E — Native per-platform UI (WinUI 3 / GTK4 / SwiftUI)

- Pros: Best possible integration per platform.
- Cons: Triples the UI maintenance burden and makes design consistency
  effectively impossible within a small team's budget. Breaks the
  single-language goal.

### Option F — A web-view shell (Electron, Tauri, WebView2)

- Rejected by the project mandate.

## Consequences

- Open Record's desktop binary links against GPUI. Changes to GPUI's
  public API are tracked in release notes and require explicit version
  bumps in the Cargo workspace.
- The UI crate (`crates/ui`) is the only crate allowed to depend on
  GPUI. Views depend on application-layer ports; application-layer code
  never imports GPUI directly.
- A separate ADR (ADR-0004, TBD) will pin an exact version, establish
  a platform-support matrix, and record the licensing audit for that
  version.
- Platform limitations (e.g. transparency, Wayland portals) are
  documented in `docs/progress.md` as they are discovered.

## Compliance and license notes

GPUI source is distributed under the licenses declared by the Zed
repository at the pinned revision. Open Record consumes it as an external
crate and does not vendor GPL-licensed source. Where a GPL-licensed
upstream crate is chosen, its license is listed in `NOTICE` and compliance
obligations (source offer, notices preservation) are documented.

## References

- <https://github.com/zed-industries/zed>
- <https://zed.dev/>
