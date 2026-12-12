# ADR-0004: GPUI version pin and first window

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` sections 2, 3, 11. Depends on [ADR-0001](0001-gpui-as-ui-framework.md), [ADR-0002](0002-hexagonal-architecture.md) and [ADR-0003](0003-cargo-workspace-layout.md).
- **Supersedes / superseded by:** none

## Context

ADR-0001 adopted GPUI as the UI framework. Until now the `crates/ui`
crate was an empty stub. We need to:

- pin a specific GPUI version that is actually usable outside Zed;
- verify the license of that version against the Open Record Source
  Available draft;
- define the platform-feature matrix;
- open a real native window driven by GPUI to prove the integration
  compiles, links and runs on at least one supported platform.

GPUI was split out of the Zed monorepo into its own repository on
**2026-12-09**, three days before this ADR. The split published:

- Source: <https://github.com/zed-industries/gpui>, default branch `main`.
- Homepage and documentation: <https://gpui.rs/>.
- Crates on crates.io: `gpui`, `gpui_platform`, `gpui_macros` and the
  associated platform back-ends (`gpui_platform_windows`,
  `gpui_platform_linux`, `gpui_platform_macos`, `gpui_platform_apple`,
  `gpui_platform_ios`, `gpui_platform_web`), plus renderer crates
  (`gpui_renderer_d3d11`, `gpui_renderer_wgpu`) and utilities.
- Latest stable version: `0.3.0`, published `2026-12-09`.

## Decision

Open Record pins **`gpui = "0.3.0"`** and **`gpui_platform = "0.3.0"`**
from crates.io. We do not use a git dependency: the crates.io release is
reproducible, checksummed, and backed by trusted publishing from the
upstream repository.

Dependency declaration lives in `crates/ui/Cargo.toml`. Per-target
feature selection:

- **Windows:** `default-features = false`, features `font-kit`,
  `windows-manifest` (for `gpui`); default-less `gpui_platform` with
  `font-kit`.
- **Linux:** add `wayland` and `x11` on both crates.
- **macOS:** `font-kit` only on both crates.

A minimal hello-world window — a dark background with the Open Record
title — is rendered from `crates/ui::run()` and invoked from the
`apps/desktop` composition root. The UI crate owns the view types
(`impl Render`); the composition root owns the event loop (`Application`
run).

## Options considered

### Option A — crates.io pin at `0.3.0` (chosen)

- Pros: reproducible builds, checksummed releases, conventional cargo
  consumption, aligned with the "stable dependency surface" expectations
  recorded in ADR-0002. Zed's upstream announces 0.3.0 as the official
  split release of the standalone GPUI, with trusted publishing from
  GitHub Actions.
- Cons: `0.3.0` is **pre-1.0** and the upstream `README` explicitly
  warns that breaking changes may land between releases. We accept
  tracking those via regular minor upgrades through ADRs.

### Option B — git dependency pinned to a commit SHA

- Pros: could pick up an in-flight fix the published crate does not
  carry yet.
- Cons: `cargo-deny` is configured to deny unknown git sources
  (`deny.toml`), the dependency closure becomes harder to audit, and
  there is no checksum guarantee. Rejected unless a future bug demands
  it.

### Option C — vendored fork

- Pros: full local control.
- Cons: multiplies maintenance; defeats the point of ADR-0001;
  licensing obligations under Apache-2.0 would still apply. Rejected.

## Platform coverage and features

GPUI `0.3.0` default features are
`["font-kit", "wayland", "x11", "windows-manifest"]`. We **disable
defaults** and select per-target features so the Linux-only features do
not propagate to Windows and macOS builds:

```toml
[target.'cfg(windows)'.dependencies]
gpui          = { version = "0.3.0", default-features = false, features = ["font-kit", "windows-manifest"] }
gpui_platform = { version = "0.3.0", default-features = false, features = ["font-kit"] }

[target.'cfg(target_os = "linux")'.dependencies]
gpui          = { version = "0.3.0", default-features = false, features = ["font-kit", "wayland", "x11"] }
gpui_platform = { version = "0.3.0", default-features = false, features = ["font-kit", "wayland", "x11"] }

[target.'cfg(target_os = "macos")'.dependencies]
gpui          = { version = "0.3.0", default-features = false, features = ["font-kit"] }
gpui_platform = { version = "0.3.0", default-features = false, features = ["font-kit"] }
```

The GPUI documentation records:

- **Windows:** no extra features required; windowing uses Win32,
  text uses DirectWrite.
- **Linux / FreeBSD:** enable at least one of `wayland`, `x11`.
- **macOS:** `font-kit` required for text.

## Compliance and license notes

- GPUI `0.3.0` on crates.io declares `license = "Apache-2.0"`. Confirmed
  from the published crate metadata and from the upstream
  `crates/gpui/Cargo.toml` at the release SHA
  `d68056de83980c92283bc9db0479ab0576e06b15` (trusted-publishing
  provenance recorded by crates.io).
- Apache-2.0 is **compatible** with the Open Record Source Available
  draft: it is permissive, requires attribution and retention of the
  LICENSE / NOTICE files, and does not impose copyleft obligations.
- `NOTICE` records GPUI's Apache-2.0 obligations explicitly, including
  preservation of `LICENSE`, `NOTICE` and significant contribution
  notices from the upstream repository.
- No GPL-licensed Zed source is copied into this repository. Open
  Record links against the published Apache-2.0 crates only; the Zed
  editor (GPL-3.0-or-later) is not a dependency.
- No new restrictive license is introduced. `deny.toml` already permits
  `Apache-2.0`.

## Consequences

- `crates/ui` becomes the only crate that depends on `gpui` /
  `gpui_platform`. The composition root (`apps/desktop`) depends on
  `crates/ui` and calls into it; no other crate imports GPUI.
- Views (`impl Render`) live in `crates/ui`. The application-layer
  ports they drive are already defined in
  `crates/application::ports::*`; wiring real adapters to those ports
  lands in later ADRs.
- The `windows-manifest` feature embeds a manifest resource on Windows
  via the `embed-resource` crate. The build may take substantially
  longer on first compile because it fetches and builds GPUI's
  dependency closure. The release profile already strips symbols; we
  do not change that.
- Edition `2024` is required by GPUI `0.3.0`. Our workspace crates stay
  on edition `2021`; they can still consume a 2024-edition dependency.
  Rust `1.85` or later is required on the toolchain; `rust-toolchain.toml`
  already pins `stable`.
- Breaking changes may land between GPUI minor versions. Every bump
  must be justified in its own ADR (0004.1, 0004.2, …) or in a
  dedicated upgrade ADR, together with an audit of the Apache-2.0
  `NOTICE` obligations for the new revision.

## Verification

Acceptance criteria for this ADR:

1. `cargo build -p openrecord-desktop` succeeds on Windows.
2. `cargo run -p openrecord-desktop` opens a native window with the
   Open Record title and a dark background.
3. `docs/progress.md` records the actual command output, OS version,
   hardware and build time.
4. `NOTICE` carries the Apache-2.0 attribution for GPUI and lists the
   additional GPUI sibling crates pulled in through the dependency
   graph.

Linux and macOS acceptance are **not** attempted in the session that
ships this ADR; they are recorded as separate blockers in
`docs/progress.md`.

## References

- Upstream repository: <https://github.com/zed-industries/gpui>
- Project site: <https://gpui.rs/>
- Installation docs: <https://gpui.rs/docs/installation/>
- Windows platform notes: <https://gpui.rs/docs/platforms/windows/>
- Linux platform notes: <https://gpui.rs/docs/platforms/linux/>
- macOS platform notes: <https://gpui.rs/docs/platforms/macos/>
- crates.io metadata consulted for `0.3.0` on 2026-12-12.
