# Dependency and licence matrix of the shipped graph

This document is the reference for `TASK.md` 2.4a: which third-party
crates Open Record builds and ships for the six targets of `deny.toml`,
under which licences, and what those licences ask of a binary
distribution. Codec patents, redistribution terms of platform and vendor
binaries and GPL incompatibilities are in
[`codec-patents-and-redistribution.md`](codec-patents-and-redistribution.md).
The per-crate data is also in [`dependencies.csv`](dependencies.csv).

- **Not legal advice.** Everything here is an analysis for the owner, not
  legal advice. It reads declared licence expressions and a few licence
  files; it does not replace review by counsel. Nothing here changes
  `LICENSE`, and nothing here accepts or rejects a dependency: those are
  owner decisions, listed under [Owner decisions](#owner-decisions).
- **Read on:** 2026-12-13, at commit `7af8869` (branch
  `wf/research-architecture`; `Cargo.toml` and `Cargo.lock` identical to
  that commit), with cargo 1.100.1 and cargo-deny 0.20.2. Every number
  below comes from a command listed under [Commands run](#commands-run).
- **Since then** (read on 2026-12-22 at `b757f0d5`, the same `cargo tree`
  commands): 489 crates are linked on at least one target. The four new
  ones, `ureq` 3.6.0, `ureq-proto` 0.7.2, `httparse` 1.10.1 and
  `utf8-zero` 0.8.1, are `MIT OR Apache-2.0`; no version of the others
  changed. The counts and tables below are those of 2026-12-13. Each
  release carries the exact list for its own commit: the bill of
  materials of ADR-0325 and `THIRD-PARTY-NOTICES.html`.
- **Upstreams that are not dependencies** (OBS Studio, FFmpeg, openh264,
  wasmtime, sentry-rust, CPAL): their licence texts and pinned reviewed
  versions are in
  [`docs/research/upstream-audit.md`](../research/upstream-audit.md) and
  are not repeated here.

## Summary

- `Cargo.lock` holds 728 packages: 24 workspace crates and 704
  third-party crates. Filtered to the six targets, 643 third-party crates
  remain in `cargo metadata`, and 584 of them are actually built for at
  least one target.
- **485 third-party crates are linked** into what ships (the `openrecord`
  executable and, on Windows, the virtual camera DLL) on at least one
  target: 279 on Windows x64, 280 on Windows arm64, 415 on Linux x64, 412
  on Linux arm64, 293 on macOS x64 and 291 on macOS arm64. GPUI brings
  424 of them, 271 only through GPUI.
- `cargo deny check licenses` passes: "licenses ok: 0 errors, 0
  warnings, 626 notes". Every linked and every build-time crate is in
  the graph that check covers.
- **No GPL, LGPL or AGPL crate ships.** One linked crate, `self_cell`
  1.3.0 (Linux only, through GPUI), offers GPL-2.0-only as an
  alternative to Apache-2.0; it is taken under Apache-2.0.
- **MPL-2.0:** `option-ext` 0.2.0 is linked on all six targets (through
  `dirs`); `cbindgen` 0.28.0 is a build tool on a macOS build host only.
- **Apache-2.0 duties:** 22 linked crates keep Apache-2.0 whatever the
  choice among their allow-listed alternatives (14 GPUI crates, `ring`
  and seven others). None of them ships a `NOTICE` file in its
  crates.io package.
- **Unicode-3.0:** 20 linked crates (ICU4X, and `unicode-ident` on
  Linux). **ring** 0.17.14 is `Apache-2.0 AND ISC`.
- **windows crate:** two versions are linked on Windows (0.62.2 through
  GPUI, 0.101.0 our own). The 0.57 and 0.61 versions that ADR-0017
  counts are in `Cargo.lock` only and are never built.
- **wgpu** 31.0.1 (MIT OR Apache-2.0) is already linked on Linux, through
  `gpui_platform_linux` and `gpui_renderer_wgpu`.
- The licence texts and notices that MIT, BSD, ISC, Apache-2.0,
  Unicode-3.0, Zlib and MPL-2.0 ask for go into every package as
  `THIRD-PARTY-NOTICES.html`, made by the release workflow (ADR-0035),
  with a bill of materials beside it (ADR-0325).

## Scope and definitions

**What ships.** Two workspace crates produce artifacts that reach users:

- `openrecord-desktop`, the `openrecord` executable (`apps/desktop`);
- `openrecord-virtual-camera-source`, the camera media source DLL
  (`crate-type = ["cdylib", "rlib"]`; its dependencies are Windows-only,
  ADR-0016).

The other workspace members do not ship: `openrecord-audio-codecs` and
`openrecord-audio-devices` (not linked by the application yet), `xtask`
(repository automation) and `openrecord-tests` (integration tests). They
add no third-party crate to the normal and build trees: for every
target, the workspace tree has as many crates as the tree of the two
shipped crates, which it contains. Only their dev-dependencies add
crates (see dev in the table below).

**Targets.** The six `[graph] targets` of `deny.toml`:
`x86_64-pc-windows-msvc` (win-x64), `aarch64-pc-windows-msvc`
(win-arm64), `x86_64-unknown-linux-gnu` (linux-x64),
`aarch64-unknown-linux-gnu` (linux-arm64), `x86_64-apple-darwin`
(mac-x64) and `aarch64-apple-darwin` (mac-arm64). Nothing was compiled
for this document: every set is Cargo's resolution of the same lockfile
for each target.

**Kinds.** Each crate gets a kind per target. The tables show the
strongest one; the Targets column lists the targets where it applies
and names other kinds in brackets, for example "Linux (build on
Windows, macOS)".

| Kind | Meaning | Ships? |
|---|---|---|
| linked | In the normal (non-build, non-proc-macro) dependency tree of `openrecord-desktop` or `openrecord-virtual-camera-source` for that target: compiled for the target and linked. Code the program never calls may still be removed by the linker. | yes |
| proc-macro | A procedural macro. It runs inside the compiler on the build host. | no |
| build | A build-dependency, or a library that a proc-macro or a build script uses. It runs on the build host. | no |
| build (native macOS host) | A build-dependency whose platform condition Cargo evaluates against the host (see [below](#build-time-crates-depend-on-the-build-host)). From a Windows host it is not built; on a macOS build host it is. | no |
| dev | Only reached through dev-dependencies (tests). | no |
| not built | In `Cargo.lock` and in `cargo metadata --filter-platform`, but in no `cargo tree` of the six targets: an optional dependency whose feature is off, or a crate for another platform. | no |

**Pulled in by** names the direct third-party dependency of a workspace
crate through which a crate is reached ("direct" when it is one itself),
in the tree of its kind, up to three names.

## Counts: from Cargo.lock to what ships

| Set | Third-party crates | Workspace crates | Command |
|---|---:|---:|---|
| `Cargo.lock` | 704 | 24 | `cargo metadata` without a platform filter |
| Union over the six targets | 643 | 24 | `cargo metadata --filter-platform <triple>` |
| Built for at least one target (subset of the 643) | 584 | 24 | `cargo tree` (575), plus 9 build crates of a native macOS host |
| Linked on at least one target | 485 | 20 | `cargo tree -e normal,no-proc-macro` on the two shipped crates |
| cargo-deny's graph (not a subset of the 643) | 602 | 24 | `cargo deny list` |

cargo-deny's 602 are not a step of that funnel. 584 of them are among
the 643: 582 of the 584 built crates (all but the dev-only `rcgen` and
`yasna`) and 2 crates that are never built. The other 18 are not in
`cargo metadata` for any of the six targets
([Appendix C](#appendix-c-crates-only-in-cargo-denys-graph)). That
cargo-deny's overlap with the 643 equals the built count, 584, is a
coincidence.

Per target (third-party crates only):

| Target | `cargo metadata --filter-platform` | `cargo tree -e normal,build` (workspace) | Linked | Proc-macro and build (Windows host) | Build, native macOS host | Dev only |
|---|---:|---:|---:|---:|---:|---:|
| win-x64 | 398 | 340 | 279 | 61 | 0 | 8 |
| win-arm64 | 396 | 340 | 280 | 60 | 0 | 8 |
| linux-x64 | 532 | 486 | 415 | 71 | 0 | 7 |
| linux-arm64 | 528 | 482 | 412 | 70 | 0 | 7 |
| mac-x64 | 402 | 341 | 293 | 48 | 10 | 8 |
| mac-arm64 | 399 | 338 | 291 | 47 | 10 | 8 |
| At least one target | 643 | | 485 | 83 | 9 | 7 |

- In each row, linked plus proc-macro and build equals the workspace
  tree. The last row counts each crate once, under its strongest kind
  (linked, then proc-macro and build, then native macOS host, then dev):
  485 + 83 + 9 + 7 = 584. The 83 are 53 proc-macros and 30 build crates.
- Dev only per target includes `socket2` 0.6.7 on Windows and macOS (a
  dev-dependency of `openrecord-streaming`, linked on Linux through GPUI)
  and the seven crates of `rcgen`. The native macOS host column counts
  `fastrand` 2.5.0, which is linked on Linux.

What separates the sets:

- **Cargo.lock to the six targets (704 to 643).** 61 crates are in no
  `cargo metadata --filter-platform` result for the six targets: iOS
  (`gpui_platform_ios`), the web (`gpui_platform_web`, `js-sys`,
  `web-sys`), Android (`jni`), UEFI (`r-efi`) and others. cargo-deny
  still keeps 18 of them (next point but one).
- **Metadata to built (643 to 584).** `cargo metadata` reports the
  lockfile resolve, which keeps optional dependencies that the feature
  resolver does not switch on for these targets. 59 crates are never
  built; the largest group is `zed-scap` 0.3.0, an optional GPUI
  dependency (feature `screen-capture`, off) that brings `sysinfo` 0.31,
  `windows-capture` 1.5 and the `windows` 0.57 and 0.61 families. They
  are listed in [Appendix B](#appendix-b-crates-that-are-never-built).
- **cargo-deny's graph against the trees.** The two sets differ both
  ways:
  - 29 crates are in cargo-deny's graph and in no per-target tree. Nine
    are the `cbindgen` build tree of a macOS host. The other 20 come from
    how a target list filters edges: an edge is kept when its condition
    matches any listed target, so a crate reached through an edge for one
    target and then an edge for another is kept although no single target
    builds it. Example: `windows-targets` 0.52.6 is linked only on
    Windows arm64 (through `ring` and `windows-sys` 0.52), and its edge to
    `windows_x86_64_msvc` 0.52.6 holds for Windows x64; cargo-deny lists
    `windows_x86_64_msvc`, no tree builds it. Of the 20, `winapi` 0.3.9
    and `windows_x86_64_msvc` 0.52.6 are in Appendix B (not built); the
    other 18 are outside `cargo metadata` for every target and listed in
    Appendix C. For instance `wgpu-hal`, built only on Linux, has
    `cfg(windows)` edges to `glutin_wgl_sys` and `range-alloc`, and
    `zed-font-kit`, built on Linux and macOS, has a Windows edge to
    `dwrote`.
  - `rcgen` 0.14.12 and `yasna` 0.6.0 are in the trees and not in
    cargo-deny's list. Both are dev-only (test certificates for the
    RTMPS tests, `crates/streaming`). The debug log of `cargo deny list`
    does not show them as filtered; the cause was not determined. Both are
    `MIT OR Apache-2.0`.
  - **Coverage:** every crate of kind linked, proc-macro, build or build
    (native macOS host) is in cargo-deny's graph, so `cargo deny check
    licenses` checks all of them.

### Build-time crates depend on the build host

Cargo evaluates the platform condition of a build-dependency against the
host, not the target: "the dependency will only be built when the host
platform matches the specified target" (Cargo reference, specifying
dependencies). Every tree here was resolved on a Windows x64 host, so
the proc-macro and build sets for Linux and macOS are what a cross build
from Windows would compile, and a lower bound for a native build.
`cargo metadata --filter-platform` applies the target to build
dependencies as well; following its build edges, and keeping the crates
cargo-deny also keeps, adds 9 crates on a macOS host: `cbindgen` 0.28.0
(MPL-2.0, a build-dependency of `gpui_platform_apple`), its TOML stack
and `tempfile` (and `fastrand`, already linked on Linux). No Linux host
addition was found this way. Linked sets are not affected: normal
dependencies are evaluated against `--target`.

## Licence summary

Crates per declared licence expression and kind. Expressions are shown
as the crates declare them; `/` is the old crates.io separator, which
cargo-deny reads as `OR` (for example `bitstream-io`, declared
`MIT/Apache-2.0`, is listed by `cargo deny list` under both MIT and
Apache-2.0).

| Licence expression (as declared) | Linked | Proc-macro | Build | Build, native macOS host | Dev | Not built | Total |
|---|---:|---:|---:|---:|---:|---:|---:|
| `MIT OR Apache-2.0` | 218 | 24 | 16 | 7 | 7 | 30 | 302 |
| `MIT` | 93 | 15 | 11 | 1 |  | 16 | 136 |
| `Apache-2.0 OR MIT` | 52 | 4 | 1 |  |  | 2 | 59 |
| `MIT/Apache-2.0` | 17 | 1 | 1 |  |  | 4 | 23 |
| `Unicode-3.0` | 19 | 3 |  |  |  |  | 22 |
| `Apache-2.0` | 18 | 2 |  |  |  |  | 20 |
| `Zlib OR Apache-2.0 OR MIT` | 13 | 1 |  |  |  | 1 | 15 |
| `Unlicense OR MIT` | 8 |  |  |  |  | 2 | 10 |
| `BSD-3-Clause` | 6 |  |  |  |  | 2 | 8 |
| `MIT OR Apache-2.0 OR Zlib` | 6 |  |  |  |  |  | 6 |
| `BSD-2-Clause` | 4 |  |  |  |  |  | 4 |
| `Apache-2.0/MIT` | 3 |  |  |  |  |  | 3 |
| `ISC` | 3 |  |  |  |  |  | 3 |
| `Zlib` | 2 |  |  |  |  | 1 | 3 |
| `Apache-2.0 OR ISC OR MIT` | 2 |  |  |  |  |  | 2 |
| `Apache-2.0 OR MIT OR Zlib` | 1 | 1 |  |  |  |  | 2 |
| `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | 2 |  |  |  |  |  | 2 |
| `BSD-2-Clause OR Apache-2.0 OR MIT` | 1 | 1 |  |  |  |  | 2 |
| `BSD-3-Clause OR Apache-2.0` | 2 |  |  |  |  |  | 2 |
| `MIT OR Zlib OR Apache-2.0` | 2 |  |  |  |  |  | 2 |
| `MPL-2.0` | 1 |  |  | 1 |  |  | 2 |
| `Unlicense/MIT` | 2 |  |  |  |  |  | 2 |
| `(Apache-2.0 OR MIT) AND BSD-3-Clause` | 1 |  |  |  |  |  | 1 |
| `(MIT OR Apache-2.0) AND Unicode-3.0` | 1 |  |  |  |  |  | 1 |
| `0BSD OR Apache-2.0` | 1 |  |  |  |  |  | 1 |
| `0BSD OR MIT OR Apache-2.0` | 1 |  |  |  |  |  | 1 |
| `Apache-2.0 AND ISC` | 1 |  |  |  |  |  | 1 |
| `Apache-2.0 OR BSL-1.0` | 1 |  |  |  |  |  | 1 |
| `Apache-2.0 OR GPL-2.0-only` | 1 |  |  |  |  |  | 1 |
| `BSD-2-Clause OR MIT OR Apache-2.0` | 1 |  |  |  |  |  | 1 |
| `CC0-1.0` |  |  | 1 |  |  |  | 1 |
| `CC0-1.0 OR Apache-2.0` |  |  |  |  |  | 1 | 1 |
| `CC0-1.0 OR MIT-0 OR Apache-2.0` | 1 |  |  |  |  |  | 1 |
| `MIT / Apache-2.0` | 1 |  |  |  |  |  | 1 |
| `Zlib OR MIT OR Apache-2.0` |  | 1 |  |  |  |  | 1 |
| **Total** | **485** | **53** | **30** | **9** | **7** | **59** | **643** |

### Licences kept by the linked crates

When an expression offers alternatives, Open Record needs only one of
them. For planning the notices file, each `OR` below is resolved to the
alternative from the `deny.toml` allow-list with the fewest duties for a
binary distribution, in this order: MIT, ISC, BSD-2-Clause,
BSD-3-Clause, Zlib, CC0-1.0, Apache-2.0, Apache-2.0 WITH LLVM-exception,
Unicode-3.0, MPL-2.0. This is a planning aid, not an election; electing
a licence is the owner's call. `AND` keeps every part.

| Licence kept | win-x64 | win-arm64 | linux-x64 | linux-arm64 | mac-x64 | mac-arm64 | Union |
|---|---:|---:|---:|---:|---:|---:|---:|
| MIT | 229 | 230 | 360 | 357 | 245 | 243 | 425 |
| ISC | 3 | 3 | 4 | 4 | 3 | 3 | 4 |
| BSD-2-Clause | 4 | 4 | 4 | 4 | 4 | 4 | 4 |
| BSD-3-Clause | 8 | 8 | 9 | 9 | 7 | 7 | 9 |
| Zlib | 2 | 2 | 2 | 2 | 2 | 2 | 2 |
| CC0-1.0 | 1 | 1 | 0 | 0 | 0 | 0 | 1 |
| Apache-2.0 | 13 | 13 | 18 | 18 | 13 | 13 | 22 |
| Unicode-3.0 | 19 | 19 | 20 | 20 | 19 | 19 | 20 |
| MPL-2.0 | 1 | 1 | 1 | 1 | 1 | 1 | 1 |
| **Linked crates** | **279** | **280** | **415** | **412** | **293** | **291** | **485** |

The licence rows add up to three more than the linked total (488 against
485 for the union, 280 against 279 on Windows x64): a crate with `AND`
is counted once per licence it keeps. These are `ring` (Apache-2.0 and
ISC, all six targets), `unicode-ident` (MIT and Unicode-3.0, Linux) and
`encoding_rs` (MIT and BSD-3-Clause, Linux).

Linked crates that keep something other than MIT alone:

| Crate | Version | Declared | Kept | Targets | Pulled in by |
|---|---|---|---|---|---|
| arrayref | 0.3.9 | `BSD-2-Clause` | BSD-2-Clause | all six | gpui, gpui_platform |
| audio-codec-algorithms | 0.8.1 | `0BSD OR Apache-2.0` | Apache-2.0 | all six | rubato |
| av1-grain | 0.2.5 | `BSD-2-Clause` | BSD-2-Clause | all six | rav1e |
| codespan-reporting | 0.13.1 | `Apache-2.0` | Apache-2.0 | Linux | gpui_platform |
| dunce | 1.0.5 | `CC0-1.0 OR MIT-0 OR Apache-2.0` | CC0-1.0 | Windows | gpui_platform |
| encoding_rs | 0.8.44 | `(Apache-2.0 OR MIT) AND BSD-3-Clause` | MIT AND BSD-3-Clause | Linux | gpui_platform |
| exr | 1.74.3 | `BSD-3-Clause` | BSD-3-Clause | all six | gpui, gpui_platform, image |
| foldhash | 0.2.0 | `Zlib` | Zlib | all six | gpui, gpui_platform, serde_json |
| gethostname | 1.1.0 | `Apache-2.0` | Apache-2.0 | Linux | gpui_platform |
| gpui | 0.3.0 | `Apache-2.0` | Apache-2.0 | all six | direct, gpui_platform |
| gpui_http_client | 0.3.0 | `Apache-2.0` | Apache-2.0 | all six | gpui, gpui_platform |
| gpui_platform | 0.3.0 | `Apache-2.0` | Apache-2.0 | all six | direct |
| gpui_platform_apple | 0.3.0 | `Apache-2.0` | Apache-2.0 | macOS | gpui_platform |
| gpui_platform_linux | 0.3.0 | `Apache-2.0` | Apache-2.0 | Linux | gpui_platform |
| gpui_platform_macos | 0.3.0 | `Apache-2.0` | Apache-2.0 | macOS | gpui_platform |
| gpui_platform_windows | 0.3.0 | `Apache-2.0` | Apache-2.0 | Windows | gpui_platform |
| gpui_refineable | 0.3.0 | `Apache-2.0` | Apache-2.0 | all six | gpui, gpui_platform |
| gpui_renderer_d3d11 | 0.3.0 | `Apache-2.0` | Apache-2.0 | Windows | gpui_platform |
| gpui_renderer_wgpu | 0.3.0 | `Apache-2.0` | Apache-2.0 | Linux | gpui_platform |
| gpui_scheduler | 0.3.0 | `Apache-2.0` | Apache-2.0 | all six | gpui, gpui_platform |
| gpui_shared_string | 0.3.0 | `Apache-2.0` | Apache-2.0 | all six | gpui, gpui_platform |
| gpui_sum_tree | 0.3.0 | `Apache-2.0` | Apache-2.0 | all six | gpui, gpui_platform |
| gpui_util | 0.3.0 | `Apache-2.0` | Apache-2.0 | all six | gpui, gpui_platform |
| icu_collections | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |
| icu_locale_core | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |
| icu_locale_fallback | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |
| icu_locale_fallback_data | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |
| icu_normalizer | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |
| icu_normalizer_data | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |
| icu_properties | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |
| icu_properties_data | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |
| icu_provider | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |
| icu_segmenter | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |
| icu_segmenter_data | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |
| lebe | 0.5.3 | `BSD-3-Clause` | BSD-3-Clause | all six | gpui, gpui_platform, image |
| libloading | 0.8.9 | `ISC` | ISC | Linux | gpui_platform |
| litemap | 0.8.3 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |
| moxcms | 0.8.2 | `BSD-3-Clause OR Apache-2.0` | BSD-3-Clause | all six | gpui, gpui_platform, image |
| option-ext | 0.2.0 | `MPL-2.0` | MPL-2.0 | all six | dirs, gpui_platform |
| potential_utf | 0.1.6 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |
| pxfm | 0.2.1 | `BSD-3-Clause OR Apache-2.0` | BSD-3-Clause | all six | gpui, gpui_platform, image |
| rav1e | 0.8.1 | `BSD-2-Clause` | BSD-2-Clause | all six | direct |
| ring | 0.17.14 | `Apache-2.0 AND ISC` | ISC AND Apache-2.0 | all six | rustls-platform-verifier, rustls |
| rustls-webpki | 0.103.17 | `ISC` | ISC | all six | rustls-platform-verifier, rustls |
| ryu | 1.0.23 | `Apache-2.0 OR BSL-1.0` | Apache-2.0 | all six | gpui, gpui_platform |
| self_cell | 1.3.0 | `Apache-2.0 OR GPL-2.0-only` | Apache-2.0 | Linux | gpui_platform |
| sha1_smol | 1.0.1 | `BSD-3-Clause` | BSD-3-Clause | Windows, Linux | gpui, gpui_platform, zbus-secret-service-keyring-store |
| slotmap | 1.1.1 | `Zlib` | Zlib | all six | gpui, gpui_platform |
| spirv | 0.4.0+sdk-1.4.341.0 | `Apache-2.0` | Apache-2.0 | Linux | gpui_platform |
| subtle | 2.6.1 | `BSD-3-Clause` | BSD-3-Clause | all six | gpui_platform, rustls-platform-verifier, rustls |
| tiny-skia | 0.12.0 | `BSD-3-Clause` | BSD-3-Clause | all six | gpui, gpui_platform |
| tiny-skia-path | 0.12.0 | `BSD-3-Clause` | BSD-3-Clause | all six | gpui, gpui_platform |
| tinystr | 0.8.5 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |
| unicode-ident | 1.0.27 | `(MIT OR Apache-2.0) AND Unicode-3.0` | MIT AND Unicode-3.0 | Linux (build on Windows, macOS) | gpui_platform, zbus-secret-service-keyring-store |
| unicode-linebreak | 0.1.5 | `Apache-2.0` | Apache-2.0 | Linux | gpui_platform |
| untrusted | 0.9.0 | `ISC` | ISC | all six | rustls-platform-verifier, rustls |
| v_frame | 0.3.9 | `BSD-2-Clause` | BSD-2-Clause | all six | rav1e |
| writeable | 0.6.4 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |
| yoke | 0.8.4 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |
| zerofrom | 0.1.8 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |
| zerotrie | 0.2.5 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |
| zerovec | 0.11.9 | `Unicode-3.0` | Unicode-3.0 | all six | gpui, gpui_platform |

## Flags

### No GPL, LGPL or AGPL crate ships

The claim, and its scope: no linked or build-time crate declares a
licence expression whose only options are GPL-family licences. It rests
on declared crate licences; licence headers of individual files inside
crates were not audited, except for the files named in this document.

1. `cargo deny --offline check licenses --show-stats` exits 0 with
   "licenses ok: 0 errors, 0 warnings, 626 notes". The allow-list in
   `deny.toml` contains no GPL, LGPL or AGPL identifier, and
   `confidence-threshold = 0.9`; a crate passes only if one alternative
   of its expression is allow-listed.
2. `cargo deny --offline list -f json -l license` reports
   `"unlicensed": []`: no crate without a recognised licence.
3. Every linked and build-time crate is in that graph
   ([Counts](#counts-from-cargolock-to-what-ships)).
4. Among the 643 crates of the six targets, exactly one licence
   expression mentions a GPL licence (table below).
5. In the whole `Cargo.lock`, `r-efi` 5.3.0 and 7.2.0 declare
   `MIT OR Apache-2.0 OR LGPL-2.1-or-later`. They are not in
   `cargo metadata` for any of the six targets.

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| self_cell | 1.3.0 | `Apache-2.0 OR GPL-2.0-only` | linked | Linux | gpui_platform |

`self_cell` is reached through `cosmic-text`, GPUI's Linux text stack
(`cargo tree -i self_cell`). Its package holds `LICENSE-APACHE` and
`LICENSE-GPLv2`; Open Record relies on the Apache-2.0 option.

### Licences outside the allow-list

These identifiers appear only as alternatives next to an allow-listed
licence, which is why `check licenses` passes: 0BSD, MIT-0, Unlicense,
BSL-1.0 and GPL-2.0-only.

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| adler2 | 2.0.1 | `0BSD OR MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| aho-corasick | 1.1.5 | `Unlicense OR MIT` | linked | all six | gpui, gpui_platform, tracing-subscriber |
| audio-codec-algorithms | 0.8.1 | `0BSD OR Apache-2.0` | linked | all six | rubato |
| byteorder | 1.5.1 | `Unlicense OR MIT` | linked | all six | gpui, gpui_platform, windows-native-keyring-store |
| byteorder-lite | 0.1.0 | `Unlicense OR MIT` | linked | all six | gpui, gpui_platform, image |
| dunce | 1.0.5 | `CC0-1.0 OR MIT-0 OR Apache-2.0` | linked | Windows | gpui_platform |
| jiff | 0.2.46 | `Unlicense OR MIT` | linked | all six | gpui, gpui_platform |
| jiff-core | 0.1.8 | `Unlicense OR MIT` | linked | all six | gpui, gpui_platform |
| jiff-static | 0.2.46 | `Unlicense OR MIT` | not built | all six | jiff |
| jiff-tzdb | 0.1.10 | `Unlicense OR MIT` | linked | Windows | gpui, gpui_platform |
| jiff-tzdb-platform | 0.1.3 | `Unlicense OR MIT` | linked | Windows | gpui, gpui_platform |
| memchr | 2.8.4 | `Unlicense OR MIT` | linked | all six | futures, gpui, gpui_platform, rav1e, +3 |
| ryu | 1.0.23 | `Apache-2.0 OR BSL-1.0` | linked | all six | gpui, gpui_platform |
| same-file | 1.0.6 | `Unlicense/MIT` | linked | Linux, macOS | gpui_platform |
| self_cell | 1.3.0 | `Apache-2.0 OR GPL-2.0-only` | linked | Linux | gpui_platform |
| termcolor | 1.4.1 | `Unlicense OR MIT` | not built | Linux | codespan-reporting |
| walkdir | 2.5.1 | `Unlicense/MIT` | linked | Linux, macOS | gpui_platform |

### MPL-2.0: file-level copyleft

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| cbindgen | 0.28.0 | `MPL-2.0` | build (native macOS host) | macOS | gpui_platform |
| option-ext | 0.2.0 | `MPL-2.0` | linked | all six | dirs, gpui_platform |

- **What MPL-2.0 asks** (text read from `option-ext`'s `LICENSE.txt`):
  §3.2(a): whoever distributes Covered Software in executable form must
  make its source available and tell recipients how to get it, at no
  more than the cost of distribution; §3.2(b): the executable may be
  under other terms if they do not limit the recipients' rights in the
  source; §3.3: a Larger Work may be distributed under terms of one's
  choice, provided the MPL requirements are met for the Covered
  Software. The copyleft is per file: changes to `option-ext`'s files
  would stay under MPL-2.0; Open Record's own files are not affected.
- **`option-ext` 0.2.0:** two source files (`src/lib.rs`, 71 lines;
  `src/impl.rs`, 20 lines), used unmodified from crates.io (repository
  `https://github.com/soc/option-ext.git` per its manifest). It reaches
  the binary through `dirs` 6.0.0 and `dirs-sys` 0.5.0
  (`openrecord-storage`, ADR-0014), and through GPUI. On our reading,
  the duty that remains is §3.2(a): a source offer, or a pointer to the
  crates.io source, in the notices that ship with the binary.
- **`cbindgen` 0.28.0** runs only at build time, on a macOS host, to
  generate headers for `gpui_platform_apple`; it is not distributed.
- **`dwrote` 0.11.5** (MPL-2.0) is in cargo-deny's graph only, through
  the Windows edge of `zed-font-kit`, which is built on Linux and macOS
  ([Appendix C](#appendix-c-crates-only-in-cargo-denys-graph)). No
  target builds it, but `cargo deny check licenses` evaluates it.
- `MPL-2.0` is in the allow-list today. Keeping it there is an owner
  decision.

### Apache-2.0: notices and the NOTICE file

Crates that keep Apache-2.0 whatever the choice among their
alternatives (the two proc-macros run at build time and do not ship):

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| audio-codec-algorithms | 0.8.1 | `0BSD OR Apache-2.0` | linked | all six | rubato |
| codespan-reporting | 0.13.1 | `Apache-2.0` | linked | Linux | gpui_platform |
| gethostname | 1.1.0 | `Apache-2.0` | linked | Linux | gpui_platform |
| gpui | 0.3.0 | `Apache-2.0` | linked | all six | direct, gpui_platform |
| gpui-macros | 0.3.0 | `Apache-2.0` | proc-macro | all six | gpui, gpui_platform |
| gpui_derive_refineable | 0.3.0 | `Apache-2.0` | proc-macro | all six | gpui, gpui_platform |
| gpui_http_client | 0.3.0 | `Apache-2.0` | linked | all six | gpui, gpui_platform |
| gpui_platform | 0.3.0 | `Apache-2.0` | linked | all six | direct |
| gpui_platform_apple | 0.3.0 | `Apache-2.0` | linked | macOS | gpui_platform |
| gpui_platform_linux | 0.3.0 | `Apache-2.0` | linked | Linux | gpui_platform |
| gpui_platform_macos | 0.3.0 | `Apache-2.0` | linked | macOS | gpui_platform |
| gpui_platform_windows | 0.3.0 | `Apache-2.0` | linked | Windows | gpui_platform |
| gpui_refineable | 0.3.0 | `Apache-2.0` | linked | all six | gpui, gpui_platform |
| gpui_renderer_d3d11 | 0.3.0 | `Apache-2.0` | linked | Windows | gpui_platform |
| gpui_renderer_wgpu | 0.3.0 | `Apache-2.0` | linked | Linux | gpui_platform |
| gpui_scheduler | 0.3.0 | `Apache-2.0` | linked | all six | gpui, gpui_platform |
| gpui_shared_string | 0.3.0 | `Apache-2.0` | linked | all six | gpui, gpui_platform |
| gpui_sum_tree | 0.3.0 | `Apache-2.0` | linked | all six | gpui, gpui_platform |
| gpui_util | 0.3.0 | `Apache-2.0` | linked | all six | gpui, gpui_platform |
| ring | 0.17.14 | `Apache-2.0 AND ISC` | linked | all six | rustls-platform-verifier, rustls |
| ryu | 1.0.23 | `Apache-2.0 OR BSL-1.0` | linked | all six | gpui, gpui_platform |
| self_cell | 1.3.0 | `Apache-2.0 OR GPL-2.0-only` | linked | Linux | gpui_platform |
| spirv | 0.4.0+sdk-1.4.341.0 | `Apache-2.0` | linked | Linux | gpui_platform |
| unicode-linebreak | 0.1.5 | `Apache-2.0` | linked | Linux | gpui_platform |

- **What Apache-2.0 §4 asks** for a redistribution in object form (text
  read from `gpui`'s `LICENSE-APACHE`): give recipients a copy of the
  licence (a); mark modified files (b); keep copyright, patent, trademark
  and attribution notices in source form (c); and, if the work ships a
  `NOTICE` file, include its attribution notices in the distribution (d).
- **NOTICE files:** the root directory of every crates.io package in the
  matrix was listed for files whose name starts with `NOTICE`. Only
  `cfg_aliases` 0.2.2 has one (`NOTICES.md`); it is MIT and build-only.
  None of the crates above carries a `NOTICE` file in its package, so
  §4(d) adds nothing for them today. Open Record's own `NOTICE` already
  carries GPUI's attribution (ADR-0004).
- **Patent grant:** Apache-2.0 §3 grants a patent licence from each
  contributor and ends it for anyone who sues claiming the work
  infringes. It does not cover codec patents of third parties
  ([codec analysis](codec-patents-and-redistribution.md)).

### Unicode-3.0, CC0-1.0 and Zlib

**Unicode-3.0** (text read from `icu_properties`' `LICENSE`): the
copyright and permission notice must appear with all copies of the data
files or software, or in associated documentation.

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| icu_collections | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_locale_core | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_locale_fallback | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_locale_fallback_data | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_normalizer | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_normalizer_data | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_properties | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_properties_data | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_provider | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_segmenter | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_segmenter_data | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| litemap | 0.8.3 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| potential_utf | 0.1.6 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| tinystr | 0.8.5 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| unicode-ident | 1.0.27 | `(MIT OR Apache-2.0) AND Unicode-3.0` | linked | Linux (build on Windows, macOS) | gpui_platform, zbus-secret-service-keyring-store |
| writeable | 0.6.4 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| yoke | 0.8.4 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| yoke-derive | 0.8.4 | `Unicode-3.0` | proc-macro | all six | gpui, gpui_platform |
| zerofrom | 0.1.8 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| zerofrom-derive | 0.1.8 | `Unicode-3.0` | proc-macro | all six | gpui, gpui_platform |
| zerotrie | 0.2.5 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| zerovec | 0.11.9 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| zerovec-derive | 0.11.7 | `Unicode-3.0` | proc-macro | all six | gpui, gpui_platform |

**CC0-1.0** (text read from `tiny-keccak`'s `LICENSE`): no notice is
required, but §4(a) states that no patent rights of the affirmer are
waived or licensed. `tiny-keccak` is CC0-only and build-only (Linux);
`dunce` can be taken under CC0-1.0 or Apache-2.0 (MIT-0 is not in the
allow-list).

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| dunce | 1.0.5 | `CC0-1.0 OR MIT-0 OR Apache-2.0` | linked | Windows | gpui_platform |
| imgref | 1.12.3 | `CC0-1.0 OR Apache-2.0` | not built | all six | loop9, ravif |
| tiny-keccak | 2.0.2 | `CC0-1.0` | build | Linux | gpui_platform |

**Zlib** (text read from `foldhash`'s `LICENSE`): altered source versions
must be marked, the notice may not be removed from source distributions,
and an acknowledgement in product documentation is appreciated but not
required. Only `foldhash` 0.2.0 and `slotmap` 1.1.1 are Zlib-only; every
other crate below offers MIT or Apache-2.0 too.

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| bytemuck | 1.25.2 | `Zlib OR Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform, image |
| bytemuck_derive | 1.12.1 | `Zlib OR Apache-2.0 OR MIT` | proc-macro | all six | gpui, gpui_platform, image |
| dispatch2 | 0.3.1 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui, gpui_platform |
| foldhash | 0.2.0 | `Zlib` | linked | all six | gpui, gpui_platform, serde_json |
| glow | 0.18.0 | `MIT OR Apache-2.0 OR Zlib` | linked | Linux | gpui_platform |
| macro_rules_attribute | 0.2.3 | `Apache-2.0 OR MIT OR Zlib` | linked | Linux | gpui_platform |
| macro_rules_attribute-proc_macro | 0.2.3 | `Apache-2.0 OR MIT OR Zlib` | proc-macro | Linux | gpui_platform |
| miniz_oxide | 0.8.9 | `MIT OR Zlib OR Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| miniz_oxide | 0.9.1 | `MIT OR Zlib OR Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| objc2-app-kit | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| objc2-core-foundation | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui, gpui_platform |
| objc2-core-graphics | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| objc2-core-text | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| objc2-core-video | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui, gpui_platform |
| objc2-io-surface | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | not built | macOS | objc2-core-graphics, objc2-core-video |
| objc2-metal | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui, gpui_platform |
| objc2-quartz-core | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| objc2-security | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| objc2-uniform-type-identifiers | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| objc2-user-notifications | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| raw-window-handle | 0.6.2 | `MIT OR Apache-2.0 OR Zlib` | linked | all six | gpui, gpui_platform |
| slotmap | 1.1.1 | `Zlib` | linked | all six | gpui, gpui_platform |
| tinyvec | 1.13.3 | `Zlib OR Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform |
| visibility | 0.1.1 | `Zlib OR MIT OR Apache-2.0` | proc-macro | all six | rubato |
| xkeysym | 0.2.1 | `MIT OR Apache-2.0 OR Zlib` | linked | Linux | gpui_platform |
| zlib-rs | 0.6.9 | `Zlib` | not built | all six | flate2 |
| zune-core | 0.5.4 | `MIT OR Apache-2.0 OR Zlib` | linked | all six | gpui, gpui_platform, image |
| zune-inflate | 0.2.54 | `MIT OR Apache-2.0 OR Zlib` | linked | all six | gpui, gpui_platform, image |
| zune-jpeg | 0.5.15 | `MIT OR Apache-2.0 OR Zlib` | linked | all six | gpui, gpui_platform, image |

### ring

`ring` 0.17.14 is linked on all six targets through `rustls` and
`rustls-platform-verifier` (`openrecord-streaming`, RTMPS, ADR-0023). It
declares `Apache-2.0 AND ISC`, and both apply. Its `LICENSE` (read from
the package) says new code is under an ISC-style licence
(`LICENSE-other-bits`), code taken from BoringSSL is under Apache-2.0
(`LICENSE-BoringSSL`), some BoringSSL code is under ISC, and a polyfill
taken from `once_cell` is under MIT or Apache-2.0; `third_party/fiat`
carries Apache-2.0. The package has no `NOTICE` file. On our reading, a
binary distribution therefore needs the ISC notice and the Apache-2.0
text (analysis, not legal advice; see the top of this document).

### AND and WITH expressions

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| encoding_rs | 0.8.44 | `(Apache-2.0 OR MIT) AND BSD-3-Clause` | linked | Linux | gpui_platform |
| linux-raw-sys | 0.12.1 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | linked | Linux | fs4, gpui_platform, zbus-secret-service-keyring-store |
| ring | 0.17.14 | `Apache-2.0 AND ISC` | linked | all six | rustls-platform-verifier, rustls |
| rustix | 1.1.6 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | linked | Linux, macOS | fs4, gpui_platform, zbus-secret-service-keyring-store |
| unicode-ident | 1.0.27 | `(MIT OR Apache-2.0) AND Unicode-3.0` | linked | Linux (build on Windows, macOS) | gpui_platform, zbus-secret-service-keyring-store |

- `encoding_rs` (Linux, through GPUI): its `COPYRIGHT` file says the code
  is Apache-2.0 or MIT and that data derived from the WHATWG Encoding
  Standard is under BSD-3-Clause (`LICENSE-WHATWG`); both notices apply.
- `unicode-ident` is linked on Linux, through `naga` (wgpu's shader
  translator) and through `syn` 3.0.10 and `proc-macro2`, which the
  D-Bus crates `zvariant_utils` and `zbus_utils` use as normal
  dependencies (GPUI's Linux platform and the Secret Service store). It
  keeps its Unicode-3.0 part.
- `rustix` and `linux-raw-sys` offer `Apache-2.0 WITH LLVM-exception`
  among three alternatives; MIT is enough.
- `ring`: see above.

### Old `/` separators

29 crates still declare licences with `/` (or ` / `) instead of `OR`.
cargo-deny reads them as `OR`. They need no action, but an SBOM tool
that requires strict SPDX expressions may reject them.

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| asn1-rs-impl | 0.2.0 | `MIT/Apache-2.0` | not built | all six | asn1-rs |
| bitstream-io | 4.10.0 | `MIT/Apache-2.0` | linked | all six | rav1e |
| core_detect | 1.0.0 | `MIT/Apache-2.0` | linked | Linux x64 | gpui_platform |
| downcast-rs | 1.2.1 | `MIT/Apache-2.0` | linked | Linux | gpui_platform |
| etagere | 0.2.15 | `MIT/Apache-2.0` | linked | all six | gpui, gpui_platform |
| float-ord | 0.3.2 | `MIT / Apache-2.0` | linked | Linux, macOS | gpui_platform |
| flume | 0.12.0 | `Apache-2.0/MIT` | linked | all six | gpui, gpui_platform |
| foreign-types | 0.5.0 | `MIT/Apache-2.0` | linked | macOS | gpui_platform |
| foreign-types-macros | 0.2.4 | `MIT/Apache-2.0` | proc-macro | macOS | gpui_platform |
| foreign-types-shared | 0.3.1 | `MIT/Apache-2.0` | linked | macOS | gpui_platform |
| khronos-egl | 6.0.0 | `MIT/Apache-2.0` | linked | Linux | gpui_platform |
| minimal-lexical | 0.2.1 | `MIT/Apache-2.0` | not built | all six | nom |
| num-bigint-dig | 0.9.1 | `MIT/Apache-2.0` | linked | Linux | gpui_platform |
| pathfinder_geometry | 0.5.1 | `MIT/Apache-2.0` | linked | Linux, macOS | gpui_platform |
| pollster | 0.4.0 | `Apache-2.0/MIT` | linked | all six | gpui, gpui_platform |
| qoi | 0.4.1 | `MIT/Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| quick-error | 2.0.1 | `MIT/Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| rangemap | 1.9.0 | `MIT/Apache-2.0` | linked | Linux | gpui_platform |
| rustc-demangle | 0.1.28 | `MIT/Apache-2.0` | linked | all six | gpui, gpui_platform |
| rustc-hash | 1.1.0 | `Apache-2.0/MIT` | linked | Linux | gpui_platform |
| rusticata-macros | 4.1.0 | `MIT/Apache-2.0` | not built | all six | asn1-rs, der-parser, x509-parser |
| same-file | 1.0.6 | `Unlicense/MIT` | linked | Linux, macOS | gpui_platform |
| scoped-tls | 1.0.1 | `MIT/Apache-2.0` | linked | Linux | gpui_platform |
| serde_urlencoded | 0.7.1 | `MIT/Apache-2.0` | linked | all six | gpui, gpui_platform |
| svg_fmt | 0.4.5 | `MIT/Apache-2.0` | linked | all six | gpui, gpui_platform |
| unicode-vo | 0.1.0 | `MIT/Apache-2.0` | linked | all six | gpui, gpui_platform |
| version_check | 0.9.5 | `MIT/Apache-2.0` | build | all six | gpui, gpui_platform |
| walkdir | 2.5.1 | `Unlicense/MIT` | linked | Linux, macOS | gpui_platform |
| winapi | 0.3.9 | `MIT/Apache-2.0` | not built | Windows | dwrote, filedescriptor, ntapi, wio, zed-font-kit |

### Several versions of the windows crates

ADR-0017 notes that `Cargo.lock` holds the `windows` crate in four
versions (0.57, 0.61, 0.62, 0.101). Per target:

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| windows | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | direct |
| windows | 0.57.0 | `MIT OR Apache-2.0` | not built | Windows | sysinfo |
| windows | 0.61.3 | `MIT OR Apache-2.0` | not built | Windows | windows-capture, zed-scap |
| windows | 0.62.2 | `MIT OR Apache-2.0` | linked | Windows | gpui, gpui_platform |
| windows-core | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | direct, windows |
| windows-core | 0.57.0 | `MIT OR Apache-2.0` | not built | Windows | windows |
| windows-core | 0.61.2 | `MIT OR Apache-2.0` | not built | Windows | windows, windows-collections, windows-future, windows-numerics |
| windows-core | 0.62.2 | `MIT OR Apache-2.0` | linked | Windows | gpui, gpui_platform |
| windows-sys | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | dirs, fs4 |
| windows-sys | 0.52.0 | `MIT OR Apache-2.0` | linked | Windows arm64 | rustls-platform-verifier, rustls |
| windows-sys | 0.61.2 | `MIT OR Apache-2.0` | linked | Windows | rustls-platform-verifier, tracing-subscriber, windows-native-keyring-store |
| windows-targets | 0.52.6 | `MIT OR Apache-2.0` | linked | Windows arm64 | rustls-platform-verifier, rustls |

- Linked on Windows: `windows` 0.101.0 (Open Record, one version for every
  crate that shares Direct3D 11 objects, ADR-0017) and 0.62.2 (GPUI), with
  their `windows-core` versions; `windows-sys` 0.101.0, 0.61.2 and, on
  arm64 only, 0.52.0 (through `ring`).
- 0.57.0 and 0.61.3 are never built: they come with `sysinfo` 0.31 and
  `windows-capture` 1.5, behind GPUI's optional `zed-scap`.
- ADR-0017's reason holds: COM wrappers of 0.62 and 0.101 are distinct
  types, so GPUI's Direct3D objects and Open Record's cannot be passed to
  each other directly. All the versions are `MIT OR Apache-2.0`.

### Direct dependencies of the shipped crates

| Direct dependency | Version | Licence | Declared by | Targets | Linked crates reached through it | Only through it |
|---|---|---|---|---|---:|---:|
| apple-native-keyring-store | 1.0.3 | `MIT OR Apache-2.0` | `openrecord-storage` | macOS | 10 | 1 |
| bytes | 1.12.2 | `MIT` | `openrecord-application`, `openrecord-encoding`, `openrecord-muxing`, `openrecord-nvenc`, `openrecord-streaming` | all six | 1 | 0 |
| crossbeam-channel | 0.5.17 | `MIT OR Apache-2.0` | `openrecord-application`, `openrecord-audio`, `openrecord-capture`, `openrecord-virtual-camera` | all six | 2 | 1 |
| dirs | 6.0.0 | `MIT OR Apache-2.0` | `openrecord-storage` | all six | 6 | 0 |
| fs4 | 1.1.1 | `MIT OR Apache-2.0` | `openrecord-recovery` | all six | 8 | 1 |
| futures | 0.3.34 | `MIT OR Apache-2.0` | `openrecord-application`, `openrecord-desktop` | all six | 11 | 0 |
| gpui | 0.3.0 | `Apache-2.0` | `openrecord-ui` | all six | 424 | 271 |
| gpui_platform | 0.3.0 | `Apache-2.0` | `openrecord-ui` | all six | 424 | 271 |
| image | 0.25.10 | `MIT OR Apache-2.0` | `openrecord-capture`, `openrecord-ui` | all six | 42 | 0 |
| keyring-core | 1.1.0 | `MIT OR Apache-2.0` | `openrecord-storage` | all six | 3 | 0 |
| libc | 0.2.191 | `MIT OR Apache-2.0` | `openrecord-platform`, `openrecord-virtual-camera` | all six | 1 | 0 |
| mach2 | 0.6.0 | `BSD-2-Clause OR MIT OR Apache-2.0` | `openrecord-platform` | macOS | 1 | 0 |
| rav1e | 0.8.1 | `BSD-2-Clause` | `openrecord-encoding` | all six | 36 | 14 |
| rtrb | 0.4.1 | `MIT OR Apache-2.0` | `openrecord-audio` | all six | 1 | 1 |
| rubato | 5.1.1 | `MIT OR Apache-2.0` | `openrecord-audio` | all six | 9 | 6 |
| rustls | 0.23.49 | `Apache-2.0 OR ISC OR MIT` | `openrecord-streaming` | all six | 14 | 0 |
| rustls-platform-verifier | 0.7.1 | `MIT OR Apache-2.0` | `openrecord-streaming` | all six | 26 | 3 |
| serde | 1.0.230 | `MIT OR Apache-2.0` | `openrecord-plugins`, `openrecord-recovery`, `openrecord-storage` | all six | 2 | 0 |
| serde_json | 1.0.157 | `MIT OR Apache-2.0` | `openrecord-plugins`, `openrecord-recovery`, `openrecord-storage` | all six | 9 | 0 |
| thiserror | 1.0.69 | `MIT OR Apache-2.0` | `openrecord-application`, `openrecord-capture`, `openrecord-domain`, `openrecord-gpu`, `openrecord-media-core`, `openrecord-storage` | all six | 1 | 0 |
| tracing | 0.1.44 | `MIT` | `openrecord-application`, `openrecord-audio`, `openrecord-capture`, `openrecord-compositor`, `openrecord-desktop`, `openrecord-encoding`, `openrecord-gpu`, `openrecord-muxing`, `openrecord-nvenc`, `openrecord-platform`, `openrecord-plugins`, `openrecord-recovery`, `openrecord-storage`, `openrecord-streaming`, `openrecord-telemetry`, `openrecord-virtual-camera` | all six | 5 | 0 |
| tracing-subscriber | 0.3.23 | `MIT` | `openrecord-desktop`, `openrecord-telemetry` | all six | 21 | 6 |
| unicode-segmentation | 1.14.0 | `MIT OR Apache-2.0` | `openrecord-ui` | all six | 1 | 0 |
| windows | 0.101.0 | `MIT OR Apache-2.0` | `openrecord-capture`, `openrecord-gpu`, `openrecord-nvenc`, `openrecord-platform`, `openrecord-virtual-camera`, `openrecord-virtual-camera-source` | Windows | 11 | 7 |
| windows-core | 0.101.0 | `MIT OR Apache-2.0` | `openrecord-virtual-camera-source` | Windows | 4 | 0 |
| windows-native-keyring-store | 1.1.0 | `MIT OR Apache-2.0` | `openrecord-storage` | Windows | 8 | 1 |
| zbus-secret-service-keyring-store | 1.0.1 | `MIT OR Apache-2.0` | `openrecord-storage` | Linux | 88 | 2 |

`gpui` and `gpui_platform` are counted together, because most GPUI
crates are reached through both: their two rows show the figures for
the pair. "Only through it" counts linked crates that no other direct
dependency reaches.

## Proposed deny.toml changes for the owner

Not applied. `deny.toml` changed only in comments that point here.

These follow `cargo deny list -l license`, which is what the check
evaluates.

1. **Keep or drop `MPL-2.0`** in `[licenses] allow`. cargo-deny lists
   three MPL-2.0-only crates: `option-ext` (linked), `cbindgen` (macOS
   build host) and `dwrote` (in its graph only, never built). Dropping
   `MPL-2.0` would fail the check until `dirs` is replaced, GPUI stops
   using `cbindgen`, and `dwrote` leaves the graph.
2. **Keep or drop `CC0-1.0`.** cargo-deny lists `tiny-keccak`
   (CC0-1.0 only, build-only on Linux) and `dunce`, which also offers
   Apache-2.0. CC0 grants no patent rights (§4(a)).
3. **Optional guard against GPL codec wrappers.** The allow-list already
   rejects GPL-only crates. A `[bans] deny` list of crate names (for
   example sys crates for x264, x265 or FDK AAC) would also catch a crate
   that declared its licence wrongly. Names would have to be chosen and
   checked; none is in `Cargo.lock` today.
4. **The `[bans]` comment** says GPL is "tracked explicitly here" while
   `deny = []`. GPL is in fact excluded by the allow-list; the comment now
   says so and points here.

## Owner decisions

- **Third-party notices and SBOM (`TASK.md` 1.9): settled** by ADR-0035
  (`cargo-about`) and ADR-0325 (`xtask sbom`). A release needs the
  licence texts and notices of 485 linked crates (MIT, ISC, BSD-2-Clause,
  BSD-3-Clause, Zlib, Apache-2.0, Unicode-3.0, MPL-2.0), the AOMedia
  patent licence for rav1e
  ([codec analysis](codec-patents-and-redistribution.md#av1)) and a
  source pointer for `option-ext`: all in `THIRD-PARTY-NOTICES.html`,
  the last one in `NOTICE` too.
- **`NOTICE` against `LICENSE` §3.9.** §3.9 says "The NOTICE file lists
  such components and their terms". `NOTICE` lists a handful of
  components and points to `THIRD-PARTY-NOTICES.html` for the rest; it
  does not list `ring`, `rustls` or the ICU4X crates, for example. Whether
  `NOTICE` lists every component or points to a generated file is for
  the owner. This change corrects `NOTICE` on facts only: GPUI crate
  names, wgpu already in the Linux graph, the AOMedia licence wording,
  and the pointer to this matrix.
- **MPL-2.0 acceptance** and the source-offer mechanism for `option-ext`.
- **CC0-1.0** for build-time use (`tiny-keccak`).
- **Re-run this matrix** whenever `Cargo.lock` changes: GPUI upgrades
  (ADR-0004) bring most of the graph.

## Re-generating the matrix

Run the commands below from the repository root, at the commit to
document. Then, per target:

1. linked = the crates of the `-e normal,no-proc-macro` tree of the two
   shipped crates;
2. proc-macro and build = the crates of their `-e normal,build` tree that
   are not linked (proc-macro when the crate has a `proc-macro` target);
3. dev = the crates of the workspace `-e normal,build,dev` tree that are
   in neither;
4. build (native macOS host) = from `cargo metadata --filter-platform`,
   the targets of build edges with a platform condition, declared by a
   crate built for the target, and their normal and build dependencies,
   kept when `cargo deny list` lists them and no other kind applies;
5. not built = in `cargo metadata --filter-platform` and none of the
   above.

Workspace crates are recognised by the path in `cargo tree`'s `{p}`
output. "Pulled in by" follows the parent of each line of the
`--prefix depth` output. The script that did this was not committed; the
rules above are the specification.

## Commands run

From the repository root, on Windows 11 x64, 2026-12-13. `<triple>` is
each of the six targets.

```text
cargo --version                       # cargo 1.100.1 (3acc79c0c 2026-11-05)
cargo deny --version                  # cargo-deny 0.20.2
cargo metadata --format-version 1 --offline --locked
cargo metadata --format-version 1 --offline --locked --filter-platform <triple>
cargo tree --offline --locked -e normal,build --target <triple> --prefix depth --format "{p}|{l}"
cargo tree --offline --locked -e normal,build --target <triple> -p openrecord-desktop -p openrecord-virtual-camera-source --prefix depth --format "{p}|{l}"
cargo tree --offline --locked -e normal,no-proc-macro --target <triple> -p openrecord-desktop -p openrecord-virtual-camera-source --prefix depth --format "{p}|{l}"
cargo tree --offline --locked -e dev --target <triple> --prefix depth --format "{p}|{l}"
cargo tree --offline --locked -e normal,build,dev --target <triple> --prefix depth --format "{p}|{l}"
cargo tree --offline --locked --target all -e normal,build,dev -i <crate> --depth 6
    # <crate>: cbindgen, tokio, windows@0.57.0, windows@0.61.3, windows-capture, ravif, zlib-rs
cargo tree --offline --locked -e normal,no-proc-macro --target x86_64-unknown-linux-gnu -p openrecord-desktop -i syn@3.0.10 --depth 4
cargo tree --offline --locked -e normal,no-proc-macro --target x86_64-unknown-linux-gnu -p openrecord-desktop -i self_cell --depth 5
cargo tree --offline --locked -e normal,no-proc-macro --target x86_64-pc-windows-msvc -p openrecord-desktop -i option-ext --depth 6
cargo tree --offline --locked -e normal,no-proc-macro --target x86_64-unknown-linux-gnu -p openrecord-desktop -i unicode-ident --depth 3
cargo deny --offline list -f json -l crate
cargo deny --offline list -f json -l license
cargo deny --offline list -f tsv
cargo deny --offline --exclude-dev list -f json -l crate
cargo deny --offline -L debug list -f tsv
cargo deny --offline check licenses
cargo deny --offline check licenses --show-stats
cargo deny --offline check            # after the comment edits to deny.toml
```

- `--offline --locked` kept Cargo from touching the network or the
  lockfile; every command exited 0.
- A first workspace tree with `-e all` was discarded: `all` includes
  feature edges, which the parser did not expect.
- `cargo deny list` printed 626 crates with and without `--exclude-dev`;
  its debug log says "gathered 628 crates" and lists 100 crates as
  filtered.
- The NOTICE scan listed the root directory of each of the 643 packages
  in Cargo's local registry cache, where all of them were present
  (Cargo had downloaded them for earlier builds; nothing was downloaded
  for this document).
- The full `cargo deny --offline check` printed "advisories ok, bans ok,
  licenses ok, sources ok" (exit 0) with `duplicate` warnings, which
  `multiple-versions = "warn"` allows. `--offline` checks advisories
  against the local copy of the advisory database without fetching it.

## Sources

Local files, from the crates.io packages in Cargo's registry cache:

- `option-ext` 0.2.0: `LICENSE.txt` (MPL-2.0 §1.5, §3.2, §3.3),
  `Cargo.toml`, `src/`.
- `gpui` 0.3.0: `LICENSE-APACHE` (Apache-2.0 §3 and §4).
- `ring` 0.17.14: `LICENSE`, `LICENSE-other-bits`, `LICENSE-BoringSSL`,
  `third_party/fiat/LICENSE`, `Cargo.toml` (`license`).
- `icu_properties` 2.4.0: `LICENSE` (Unicode License v3).
- `tiny-keccak` 2.0.2: `LICENSE` (CC0 1.0, §4(a)).
- `foldhash` 0.2.0: `LICENSE` (Zlib).
- `encoding_rs` 0.8.44: `COPYRIGHT`.
- `self_cell` 1.3.0: package listing (`LICENSE-APACHE`, `LICENSE-GPLv2`).
- `gpui_platform_apple` 0.3.0 and `gpui` 0.3.0: `Cargo.toml` (the
  `cbindgen` build-dependency; the optional `zed-scap`).

Web pages, read on 2026-12-13:

- Cargo reference, specifying dependencies (build dependencies and
  platform conditions):
  <https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html>

## Appendix A: per-crate table

All 584 third-party crates built for at least one of the six targets.
[`dependencies.csv`](dependencies.csv) holds the 643 crates of the six
targets (Appendices A and B) with one kind column per target, `-` where
the crate is not in `cargo metadata` for that target. In its
`pulled_in_by` column, a crate's own name means it is a direct
dependency (the tables say "direct"). `in_cargo_deny_graph` says whether
`cargo deny list` lists the crate.

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| accesskit | 0.24.1 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| accesskit_atspi_common | 0.19.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| accesskit_consumer | 0.38.0 | `MIT OR Apache-2.0` | linked | all six | gpui_platform |
| accesskit_macos | 0.26.3 | `MIT OR Apache-2.0` | linked | macOS | gpui_platform |
| accesskit_unix | 0.22.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| accesskit_windows | 0.34.0 | `MIT OR Apache-2.0` | linked | Windows | gpui_platform |
| addr2line | 0.27.1 | `Apache-2.0 OR MIT` | linked | Linux, macOS | gpui, gpui_platform |
| adler2 | 2.0.1 | `0BSD OR MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| aes | 0.9.4 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| ahash | 0.8.17 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| aho-corasick | 1.1.5 | `Unlicense OR MIT` | linked | all six | gpui, gpui_platform, tracing-subscriber |
| aligned | 0.4.3 | `MIT OR Apache-2.0` | linked | all six | rav1e |
| aligned-vec | 0.6.4 | `MIT` | linked | all six | rav1e |
| allocator-api2 | 0.2.22 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| anyhow | 1.0.105 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, rav1e |
| apple-native-keyring-store | 1.0.3 | `MIT OR Apache-2.0` | linked | macOS | direct |
| arg_enum_proc_macro | 0.3.4 | `MIT` | proc-macro | all six | rav1e |
| arrayref | 0.3.9 | `BSD-2-Clause` | linked | all six | gpui, gpui_platform |
| arrayvec | 0.7.9 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, rav1e |
| as-raw-xcb-connection | 1.0.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| as-slice | 0.2.1 | `MIT OR Apache-2.0` | linked | all six | rav1e |
| ash | 0.38.0+1.3.281 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| ashpd | 0.13.13 | `MIT` | linked | Linux | gpui_platform |
| ashpd | 0.14.3 | `MIT` | linked | Linux | gpui_platform |
| async-broadcast | 0.7.2 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| async-channel | 2.5.0 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform, zbus-secret-service-keyring-store |
| async-executor | 1.14.1 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| async-fs | 2.3.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| async-io | 2.6.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| async-lock | 3.5.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| async-net | 2.0.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| async-process | 2.6.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| async-recursion | 1.2.0 | `MIT OR Apache-2.0` | proc-macro | Linux | gpui_platform, zbus-secret-service-keyring-store |
| async-signal | 0.2.15 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| async-task | 4.8.0 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform, zbus-secret-service-keyring-store |
| async-trait | 0.1.92 | `MIT OR Apache-2.0` | proc-macro | all six | direct, gpui_platform, zbus-secret-service-keyring-store |
| atomic-waker | 1.1.2 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| atspi | 0.29.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| atspi-common | 0.13.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| atspi-proxies | 0.13.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| audio-codec-algorithms | 0.8.1 | `0BSD OR Apache-2.0` | linked | all six | rubato |
| audioadapter | 5.0.0 | `MIT OR Apache-2.0` | linked | all six | rubato |
| audioadapter-buffers | 5.2.0 | `MIT OR Apache-2.0` | linked | all six | rubato |
| audioadapter-sample | 5.2.0 | `MIT OR Apache-2.0` | linked | all six | rubato |
| autocfg | 1.5.1 | `Apache-2.0 OR MIT` | build | all six | gpui, gpui_platform, image, +3 |
| av-scenechange | 0.14.1 | `MIT` | linked | all six | rav1e |
| av1-grain | 0.2.5 | `BSD-2-Clause` | linked | all six | rav1e |
| backtrace | 0.3.77 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| base64 | 0.23.1 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| bit-set | 0.11.1 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| bit-vec | 0.10.2 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| bit_field | 0.10.4 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| bitflags | 2.13.2 | `MIT OR Apache-2.0` | linked | all six | apple-native-keyring-store, fs4, gpui, +4 |
| bitstream-io | 4.10.0 | `MIT/Apache-2.0` | linked | all six | rav1e |
| block-buffer | 0.12.2 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| block-padding | 0.4.2 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| block2 | 0.6.2 | `MIT` | linked | macOS | gpui, gpui_platform |
| blocking | 1.7.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| built | 0.8.1 | `MIT` | build | all six | rav1e |
| bytemuck | 1.25.2 | `Zlib OR Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform, image |
| bytemuck_derive | 1.12.1 | `Zlib OR Apache-2.0 OR MIT` | proc-macro | all six | gpui, gpui_platform, image |
| byteorder | 1.5.1 | `Unlicense OR MIT` | linked | all six | gpui, gpui_platform, windows-native-keyring-store |
| byteorder-lite | 0.1.0 | `Unlicense OR MIT` | linked | all six | gpui, gpui_platform, image |
| bytes | 1.12.2 | `MIT` | linked | all six | direct, gpui, gpui_platform |
| calloop | 0.14.5 | `MIT` | linked | Linux | gpui_platform |
| calloop-wayland-source | 0.4.2 | `MIT` | linked | Linux | gpui_platform |
| cbc | 0.2.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| cbindgen | 0.28.0 | `MPL-2.0` | build (native macOS host) | macOS | gpui_platform |
| cc | 1.14.0 | `MIT OR Apache-2.0` | build | all six | gpui, gpui_platform, rustls-platform-verifier, +1 |
| cfg-if | 1.0.5 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image, +5 |
| cfg_aliases | 0.2.2 | `MIT` | build | Linux | gpui_platform |
| cipher | 0.5.2 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| cmov | 0.5.4 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| codespan-reporting | 0.13.1 | `Apache-2.0` | linked | Linux | gpui_platform |
| color_quant | 1.1.0 | `MIT` | linked | all six | gpui, gpui_platform, image |
| concurrent-queue | 2.5.0 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform, zbus-secret-service-keyring-store |
| const-oid | 0.10.3 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| const-random | 0.1.20 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| const-random-macro | 0.1.18 | `MIT OR Apache-2.0` | proc-macro | Linux | gpui_platform |
| convert_case | 0.10.0 | `MIT` | build | all six | gpui, gpui_platform |
| core-foundation | 0.10.1 | `MIT OR Apache-2.0` | linked | macOS | apple-native-keyring-store, gpui_platform, rustls-platform-verifier |
| core-foundation-sys | 0.8.7 | `MIT OR Apache-2.0` | linked | macOS | apple-native-keyring-store, gpui_platform, rustls-platform-verifier |
| core-graphics | 0.24.0 | `MIT OR Apache-2.0` | linked | macOS | gpui_platform |
| core-graphics-types | 0.2.0 | `MIT OR Apache-2.0` | linked | macOS | gpui_platform |
| core-text | 21.0.0 | `MIT OR Apache-2.0` | linked | macOS | gpui_platform |
| core_detect | 1.0.0 | `MIT/Apache-2.0` | linked | Linux x64 | gpui_platform |
| core_maths | 0.1.1 | `MIT` | linked | Linux | gpui, gpui_platform |
| cosmic-text | 0.19.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| cpubits | 0.1.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| cpufeatures | 0.3.2 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| crc32fast | 1.5.6 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| crossbeam-channel | 0.5.17 | `MIT OR Apache-2.0` | linked | all six | direct |
| crossbeam-deque | 0.8.8 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image, +1 |
| crossbeam-epoch | 0.9.21 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image, +1 |
| crossbeam-utils | 0.8.23 | `MIT OR Apache-2.0` | linked | all six | crossbeam-channel, gpui, gpui_platform, +3 |
| crunchy | 0.2.4 | `MIT` | build | Linux | gpui_platform |
| crypto-common | 0.2.2 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| ctor | 1.0.14 | `Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| ctutils | 0.4.9 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| data-url | 0.3.2 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| deranged | 0.5.9 | `MIT OR Apache-2.0` | dev | all six | rcgen |
| derive_more | 2.1.1 | `MIT` | linked | all six | gpui, gpui_platform |
| derive_more-impl | 2.1.1 | `MIT` | proc-macro | all six | gpui, gpui_platform |
| digest | 0.11.3 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| dirs | 6.0.0 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_platform |
| dirs-sys | 0.5.0 | `MIT OR Apache-2.0` | linked | all six | dirs, gpui_platform |
| dispatch2 | 0.3.1 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui, gpui_platform |
| displaydoc | 0.2.7 | `MIT OR Apache-2.0` | proc-macro | all six | gpui, gpui_platform |
| dlib | 0.5.3 | `MIT` | linked | Linux | gpui_platform |
| document-features | 0.2.12 | `MIT OR Apache-2.0` | proc-macro | Linux | gpui_platform |
| downcast-rs | 1.2.1 | `MIT/Apache-2.0` | linked | Linux | gpui_platform |
| dunce | 1.0.5 | `CC0-1.0 OR MIT-0 OR Apache-2.0` | linked | Windows | gpui_platform |
| dyn-clone | 1.0.20 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| either | 1.19.0 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image, +1 |
| embed-resource | 3.0.12 | `MIT` | build | Windows | gpui, gpui_platform |
| encoding_rs | 0.8.44 | `(Apache-2.0 OR MIT) AND BSD-3-Clause` | linked | Linux | gpui_platform |
| endi | 1.1.1 | `MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| enumflags2 | 0.7.12 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| enumflags2_derive | 0.7.12 | `MIT OR Apache-2.0` | proc-macro | Linux | gpui_platform, zbus-secret-service-keyring-store |
| enumn | 0.1.14 | `MIT OR Apache-2.0` | proc-macro | all six | gpui, gpui_platform |
| equator | 0.4.2 | `MIT` | linked | all six | rav1e |
| equator-macro | 0.4.2 | `MIT` | proc-macro | all six | rav1e |
| equivalent | 1.0.3 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform, serde_json |
| errno | 0.3.15 | `MIT OR Apache-2.0` | linked | Linux, macOS | fs4, gpui_platform, zbus-secret-service-keyring-store |
| etagere | 0.2.15 | `MIT/Apache-2.0` | linked | all six | gpui, gpui_platform |
| euclid | 0.22.14 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| event-listener | 5.4.2 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform, zbus-secret-service-keyring-store |
| event-listener-strategy | 0.5.4 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform, zbus-secret-service-keyring-store |
| exr | 1.74.3 | `BSD-3-Clause` | linked | all six | gpui, gpui_platform, image |
| fastrand | 2.5.0 | `Apache-2.0 OR MIT` | linked | Linux (build (native macOS host) on macOS) | gpui_platform, zbus-secret-service-keyring-store |
| fax | 0.2.7 | `MIT` | linked | all six | gpui, gpui_platform, image |
| fdeflate | 0.3.7 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| filedescriptor | 0.8.3 | `MIT` | linked | Linux | gpui_platform |
| find-msvc-tools | 0.1.18 | `MIT OR Apache-2.0` | build | all six | gpui, gpui_platform, rustls-platform-verifier, +1 |
| flate2 | 1.1.11 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| float-cmp | 0.9.0 | `MIT` | linked | all six | gpui, gpui_platform |
| float-ord | 0.3.2 | `MIT / Apache-2.0` | linked | Linux, macOS | gpui_platform |
| flume | 0.12.0 | `Apache-2.0/MIT` | linked | all six | gpui, gpui_platform |
| foldhash | 0.2.0 | `Zlib` | linked | all six | gpui, gpui_platform, serde_json |
| font-types | 0.11.3 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| font-types | 0.12.7 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| fontconfig-parser | 0.5.9 | `MIT` | linked | Linux | gpui, gpui_platform |
| fontdb | 0.23.0 | `MIT` | linked | Linux | gpui_platform |
| fontdb | 0.24.0 | `MIT` | linked | all six | gpui, gpui_platform |
| foreign-types | 0.5.0 | `MIT/Apache-2.0` | linked | macOS | gpui_platform |
| foreign-types-macros | 0.2.4 | `MIT/Apache-2.0` | proc-macro | macOS | gpui_platform |
| foreign-types-shared | 0.3.1 | `MIT/Apache-2.0` | linked | macOS | gpui_platform |
| form_urlencoded | 1.2.3 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| freetype-sys | 0.20.1 | `MIT` | linked | Linux | gpui_platform |
| fs4 | 1.1.1 | `MIT OR Apache-2.0` | linked | all six | direct |
| futures | 0.3.34 | `MIT OR Apache-2.0` | linked | all six | direct, gpui, gpui_platform |
| futures-channel | 0.3.34 | `MIT OR Apache-2.0` | linked | all six | futures, gpui, gpui_platform, +1 |
| futures-core | 0.3.34 | `MIT OR Apache-2.0` | linked | all six | futures, gpui, gpui_platform, +1 |
| futures-executor | 0.3.34 | `MIT OR Apache-2.0` | linked | all six | futures, gpui, gpui_platform |
| futures-io | 0.3.34 | `MIT OR Apache-2.0` | linked | all six | futures, gpui, gpui_platform, +1 |
| futures-lite | 2.7.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| futures-macro | 0.3.34 | `MIT OR Apache-2.0` | proc-macro | all six | futures, gpui, gpui_platform, +1 |
| futures-sink | 0.3.34 | `MIT OR Apache-2.0` | linked | all six | futures, gpui, gpui_platform, +1 |
| futures-task | 0.3.34 | `MIT OR Apache-2.0` | linked | all six | futures, gpui, gpui_platform, +1 |
| futures-util | 0.3.34 | `MIT OR Apache-2.0` | linked | all six | futures, gpui, gpui_platform, +1 |
| gethostname | 1.1.0 | `Apache-2.0` | linked | Linux | gpui_platform |
| getrandom | 0.2.17 | `MIT OR Apache-2.0` | linked | all six | rustls-platform-verifier, rustls |
| getrandom | 0.3.4 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| getrandom | 0.4.4 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, zbus-secret-service-keyring-store |
| gif | 0.14.2 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| gimli | 0.34.1 | `MIT OR Apache-2.0` | linked | Linux, macOS | gpui, gpui_platform |
| glow | 0.18.0 | `MIT OR Apache-2.0 OR Zlib` | linked | Linux | gpui_platform |
| gpu-allocator | 0.28.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| gpui | 0.3.0 | `Apache-2.0` | linked | all six | direct, gpui_platform |
| gpui-macros | 0.3.0 | `Apache-2.0` | proc-macro | all six | gpui, gpui_platform |
| gpui_derive_refineable | 0.3.0 | `Apache-2.0` | proc-macro | all six | gpui, gpui_platform |
| gpui_http_client | 0.3.0 | `Apache-2.0` | linked | all six | gpui, gpui_platform |
| gpui_platform | 0.3.0 | `Apache-2.0` | linked | all six | direct |
| gpui_platform_apple | 0.3.0 | `Apache-2.0` | linked | macOS | gpui_platform |
| gpui_platform_linux | 0.3.0 | `Apache-2.0` | linked | Linux | gpui_platform |
| gpui_platform_macos | 0.3.0 | `Apache-2.0` | linked | macOS | gpui_platform |
| gpui_platform_windows | 0.3.0 | `Apache-2.0` | linked | Windows | gpui_platform |
| gpui_refineable | 0.3.0 | `Apache-2.0` | linked | all six | gpui, gpui_platform |
| gpui_renderer_d3d11 | 0.3.0 | `Apache-2.0` | linked | Windows | gpui_platform |
| gpui_renderer_wgpu | 0.3.0 | `Apache-2.0` | linked | Linux | gpui_platform |
| gpui_scheduler | 0.3.0 | `Apache-2.0` | linked | all six | gpui, gpui_platform |
| gpui_shared_string | 0.3.0 | `Apache-2.0` | linked | all six | gpui, gpui_platform |
| gpui_sum_tree | 0.3.0 | `Apache-2.0` | linked | all six | gpui, gpui_platform |
| gpui_util | 0.3.0 | `Apache-2.0` | linked | all six | gpui, gpui_platform |
| half | 2.7.1 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| harfrust | 0.12.0 | `MIT` | linked | all six | gpui, gpui_platform |
| harfrust | 0.5.2 | `MIT` | linked | Linux | gpui_platform |
| hash32 | 0.3.1 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| hashbrown | 0.14.5 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| hashbrown | 0.16.1 | `MIT OR Apache-2.0` | linked | all six | gpui_platform |
| hashbrown | 0.17.2 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, serde_json |
| heapless | 0.9.4 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| heck | 0.4.1 | `MIT OR Apache-2.0` | build (native macOS host) | macOS | gpui_platform |
| heck | 0.5.0 | `MIT OR Apache-2.0` | build | all six | gpui, gpui_platform |
| hex | 0.4.3 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| hkdf | 0.13.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| hmac | 0.13.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| http | 1.6.0 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| http-body | 1.1.0 | `MIT` | linked | all six | gpui, gpui_platform |
| hybrid-array | 0.4.16 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| icu_collections | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_locale_core | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_locale_fallback | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_locale_fallback_data | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_normalizer | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_normalizer_data | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_properties | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_properties_data | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_provider | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_segmenter | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| icu_segmenter_data | 2.4.0 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| idna | 1.1.0 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| idna_adapter | 1.2.2 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform |
| image | 0.25.10 | `MIT OR Apache-2.0` | linked | all six | direct, gpui, gpui_platform |
| image-webp | 0.2.5 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| imagesize | 0.15.0 | `MIT` | linked | all six | gpui, gpui_platform |
| indexmap | 2.15.0 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform, serde_json |
| inout | 0.2.6 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| inventory | 0.3.25 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| is-docker | 0.2.0 | `MIT` | linked | Linux | gpui_platform |
| is-wsl | 0.4.0 | `MIT` | linked | Linux | gpui_platform |
| itertools | 0.14.0 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, rav1e |
| itoa | 1.0.19 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, serde_json |
| jiff | 0.2.46 | `Unlicense OR MIT` | linked | all six | gpui, gpui_platform |
| jiff-core | 0.1.8 | `Unlicense OR MIT` | linked | all six | gpui, gpui_platform |
| jiff-tzdb | 0.1.10 | `Unlicense OR MIT` | linked | Windows | gpui, gpui_platform |
| jiff-tzdb-platform | 0.1.3 | `Unlicense OR MIT` | linked | Windows | gpui, gpui_platform |
| keyring-core | 1.1.0 | `MIT OR Apache-2.0` | linked | all six | direct, apple-native-keyring-store, windows-native-keyring-store, +1 |
| khronos-egl | 6.0.0 | `MIT/Apache-2.0` | linked | Linux | gpui_platform |
| kurbo | 0.13.1 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform |
| lazy_static | 1.5.1 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, tracing-subscriber |
| lebe | 0.5.3 | `BSD-3-Clause` | linked | all six | gpui, gpui_platform, image |
| libc | 0.2.191 | `MIT OR Apache-2.0` | linked | all six | direct, apple-native-keyring-store, dirs, +7 |
| libloading | 0.8.9 | `ISC` | linked | Linux | gpui_platform |
| libm | 0.2.16 | `MIT` | linked | all six | gpui, gpui_platform, image, +3 |
| linebender_resource_handle | 0.1.1 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| link-section | 0.19.4 | `Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| linktime-proc-macro | 0.2.3 | `Apache-2.0 OR MIT` | proc-macro | macOS | gpui_platform |
| linux-raw-sys | 0.12.1 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | linked | Linux | fs4, gpui_platform, zbus-secret-service-keyring-store |
| litemap | 0.8.3 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| litrs | 1.1.0 | `MIT OR Apache-2.0` | build | Linux | gpui_platform |
| lock_api | 0.4.14 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| log | 0.4.35 | `MIT OR Apache-2.0` | linked | all six | apple-native-keyring-store, gpui, gpui_platform, +7 |
| lyon_geom | 1.0.20 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| lyon_path | 1.0.19 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| mach2 | 0.6.0 | `BSD-2-Clause OR MIT OR Apache-2.0` | linked | macOS | direct, gpui_platform |
| macro_rules_attribute | 0.2.3 | `Apache-2.0 OR MIT OR Zlib` | linked | Linux | gpui_platform |
| macro_rules_attribute-proc_macro | 0.2.3 | `Apache-2.0 OR MIT OR Zlib` | proc-macro | Linux | gpui_platform |
| matchers | 0.2.0 | `MIT` | linked | all six | tracing-subscriber |
| maybe-rayon | 0.1.1 | `MIT` | linked | all six | rav1e |
| md-5 | 0.11.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| memchr | 2.8.4 | `Unlicense OR MIT` | linked | all six | futures, gpui, gpui_platform, +4 |
| memmap2 | 0.9.12 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| miniz_oxide | 0.8.9 | `MIT OR Zlib OR Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| miniz_oxide | 0.9.1 | `MIT OR Zlib OR Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| moxcms | 0.8.2 | `BSD-3-Clause OR Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| multiversion | 0.8.1 | `MIT OR Apache-2.0` | linked | Windows x64, Linux x64, macOS x64 | gpui, gpui_platform, image |
| multiversion-macros | 0.8.1 | `MIT OR Apache-2.0` | proc-macro | Windows x64, Linux x64, macOS x64 | gpui, gpui_platform, image |
| multiversion_no_op | 1.0.0 | `Apache-2.0 OR MIT` | proc-macro | Linux | gpui_platform |
| naga | 31.0.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| naga-types | 31.0.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| new_debug_unreachable | 1.0.6 | `MIT` | linked | all six | rav1e |
| no_std_io2 | 0.9.4 | `Apache-2.0 OR MIT` | linked | all six | rav1e |
| nom | 8.0.0 | `MIT` | linked | all six | rav1e |
| noop_proc_macro | 0.3.0 | `MIT` | proc-macro | all six | rav1e |
| notify-rust | 4.19.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| nu-ansi-term | 0.50.3 | `MIT` | linked | all six | tracing-subscriber |
| num | 0.4.3 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| num-bigint | 0.4.8 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, rav1e, zbus-secret-service-keyring-store |
| num-bigint-dig | 0.9.1 | `MIT/Apache-2.0` | linked | Linux | gpui_platform |
| num-complex | 0.4.6 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| num-conv | 0.2.2 | `MIT OR Apache-2.0` | dev | all six | rcgen |
| num-derive | 0.4.2 | `MIT OR Apache-2.0` | proc-macro | all six | rav1e |
| num-integer | 0.1.47 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, rav1e, rubato, +1 |
| num-iter | 0.1.46 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| num-rational | 0.4.2 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, rav1e, zbus-secret-service-keyring-store |
| num-traits | 0.2.19 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image, +3 |
| num_cpus | 1.17.0 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| objc-sys | 0.3.5 | `MIT` | linked | macOS | gpui_platform |
| objc2 | 0.5.3 | `MIT` | linked | macOS | gpui_platform |
| objc2 | 0.6.5 | `MIT` | linked | macOS | gpui, gpui_platform |
| objc2-app-kit | 0.2.2 | `MIT` | linked | macOS | gpui_platform |
| objc2-app-kit | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| objc2-core-foundation | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui, gpui_platform |
| objc2-core-graphics | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| objc2-core-text | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| objc2-core-video | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui, gpui_platform |
| objc2-encode | 4.1.0 | `MIT` | linked | macOS | gpui, gpui_platform |
| objc2-foundation | 0.2.2 | `MIT` | linked | macOS | gpui_platform |
| objc2-foundation | 0.3.2 | `MIT` | linked | macOS | gpui, gpui_platform |
| objc2-metal | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui, gpui_platform |
| objc2-quartz-core | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| objc2-security | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| objc2-uniform-type-identifiers | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| objc2-user-notifications | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| object | 0.40.0 | `Apache-2.0 OR MIT` | linked | Linux, macOS | gpui, gpui_platform |
| once_cell | 1.21.4 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, rustls-platform-verifier, +3 |
| oo7 | 0.7.3 | `MIT` | linked | Linux | gpui_platform |
| open | 5.4.5 | `MIT` | linked | Linux | gpui_platform |
| openssl-probe | 0.2.2 | `MIT OR Apache-2.0` | linked | Linux | rustls-platform-verifier |
| option-ext | 0.2.0 | `MPL-2.0` | linked | all six | dirs, gpui_platform |
| ordered-float | 5.5.1 | `MIT` | linked | Linux | gpui_platform |
| ordered-stream | 0.2.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| parking | 2.2.1 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform, zbus-secret-service-keyring-store |
| parking_lot | 0.12.5 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| parking_lot_core | 0.9.12 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| paste | 1.0.15 | `MIT OR Apache-2.0` | proc-macro | all six | rav1e |
| pastey | 0.1.1 | `MIT OR Apache-2.0` | proc-macro | all six | rav1e |
| pastey | 0.2.3 | `MIT OR Apache-2.0` | proc-macro | Linux | gpui_platform |
| pathfinder_geometry | 0.5.1 | `MIT/Apache-2.0` | linked | Linux, macOS | gpui_platform |
| pathfinder_simd | 0.5.7 | `MIT OR Apache-2.0` | linked | Linux, macOS | gpui_platform |
| pbkdf2 | 0.13.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| percent-encoding | 2.3.2 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| phf | 0.13.1 | `MIT` | linked | Linux | gpui_platform |
| phf_generator | 0.13.1 | `MIT` | build | Linux | gpui_platform |
| phf_macros | 0.13.1 | `MIT` | proc-macro | Linux | gpui_platform |
| phf_shared | 0.13.1 | `MIT` | linked | Linux | gpui_platform |
| pico-args | 0.5.0 | `MIT` | linked | all six | gpui, gpui_platform |
| pin-project | 1.2.0 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform |
| pin-project-internal | 1.2.0 | `Apache-2.0 OR MIT` | proc-macro | all six | gpui, gpui_platform |
| pin-project-lite | 0.2.19 | `Apache-2.0 OR MIT` | linked | all six | futures, gpui, gpui_platform, +3 |
| piper | 0.2.5 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| pkg-config | 0.3.34 | `MIT OR Apache-2.0` | build | Linux | gpui_platform |
| png | 0.18.1 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| polling | 3.12.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| pollster | 0.4.0 | `Apache-2.0/MIT` | linked | all six | gpui, gpui_platform |
| polycool | 0.4.0 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| potential_utf | 0.1.6 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| powerfmt | 0.2.1 | `MIT OR Apache-2.0` | dev | all six | rcgen |
| ppv-lite86 | 0.2.21 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| presser | 0.3.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| proc-macro-crate | 3.5.0 | `MIT OR Apache-2.0` | build | Linux | gpui_platform, zbus-secret-service-keyring-store |
| proc-macro2 | 1.0.107 | `MIT OR Apache-2.0` | linked | Linux (build on Windows, macOS) | gpui_platform, zbus-secret-service-keyring-store |
| profiling | 1.0.18 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, rav1e |
| profiling-procmacros | 1.0.18 | `MIT OR Apache-2.0` | proc-macro | all six | gpui, gpui_platform, rav1e |
| pxfm | 0.2.1 | `BSD-3-Clause OR Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| qoi | 0.4.1 | `MIT/Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| quick-error | 2.0.1 | `MIT/Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| quick-xml | 0.41.0 | `MIT` | build | Linux | gpui_platform |
| quote | 1.0.47 | `MIT OR Apache-2.0` | linked | Linux (build on Windows, macOS) | gpui_platform, zbus-secret-service-keyring-store |
| rand | 0.9.5 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| rand_chacha | 0.9.0 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| rand_core | 0.9.5 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| rangemap | 1.9.0 | `MIT/Apache-2.0` | linked | Linux | gpui_platform |
| rav1e | 0.8.1 | `BSD-2-Clause` | linked | all six | direct |
| raw-window-handle | 0.6.2 | `MIT OR Apache-2.0 OR Zlib` | linked | all six | gpui, gpui_platform |
| rayon | 1.12.0 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image, +1 |
| rayon-core | 1.13.0 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image, +1 |
| rcgen | 0.14.12 | `MIT OR Apache-2.0` | dev | all six | direct |
| read-fonts | 0.37.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| read-fonts | 0.41.0 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| ref-cast | 1.0.27 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| ref-cast-impl | 1.0.27 | `MIT OR Apache-2.0` | proc-macro | all six | gpui, gpui_platform |
| regex | 1.13.2 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| regex-automata | 0.4.19 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, tracing-subscriber |
| regex-syntax | 0.8.12 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, tracing-subscriber |
| renderdoc-sys | 1.1.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| resvg | 0.49.0 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform |
| rgb | 0.8.53 | `MIT` | linked | all six | gpui, gpui_platform |
| ring | 0.17.14 | `Apache-2.0 AND ISC` | linked | all six | rustls-platform-verifier, rustls |
| roxmltree | 0.21.3 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| rtrb | 0.4.1 | `MIT OR Apache-2.0` | linked | all six | direct |
| rubato | 5.1.1 | `MIT OR Apache-2.0` | linked | all six | direct |
| rustc-demangle | 0.1.28 | `MIT/Apache-2.0` | linked | all six | gpui, gpui_platform |
| rustc-hash | 1.1.0 | `Apache-2.0/MIT` | linked | Linux | gpui_platform |
| rustc-hash | 2.1.4 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform |
| rustc_version | 0.4.1 | `MIT OR Apache-2.0` | build | all six | gpui, gpui_platform |
| rustix | 1.1.6 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | linked | Linux, macOS | fs4, gpui_platform, zbus-secret-service-keyring-store |
| rustls | 0.23.49 | `Apache-2.0 OR ISC OR MIT` | linked | all six | direct, rustls-platform-verifier |
| rustls-native-certs | 0.8.5 | `Apache-2.0 OR ISC OR MIT` | linked | Linux | rustls-platform-verifier |
| rustls-pki-types | 1.16.0 | `MIT OR Apache-2.0` | linked | all six | rustls-platform-verifier, rustls |
| rustls-platform-verifier | 0.7.1 | `MIT OR Apache-2.0` | linked | all six | direct |
| rustls-webpki | 0.103.17 | `ISC` | linked | all six | rustls-platform-verifier, rustls |
| rustversion | 1.0.23 | `MIT OR Apache-2.0` | proc-macro | Linux | gpui_platform |
| ryu | 1.0.23 | `Apache-2.0 OR BSL-1.0` | linked | all six | gpui, gpui_platform |
| same-file | 1.0.6 | `Unlicense/MIT` | linked | Linux, macOS | gpui_platform |
| schemars | 1.2.3 | `MIT` | linked | all six | gpui, gpui_platform |
| schemars_derive | 1.2.3 | `MIT` | proc-macro | all six | gpui, gpui_platform |
| scoped-tls | 1.0.1 | `MIT/Apache-2.0` | linked | Linux | gpui_platform |
| scopeguard | 1.2.0 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| seahash | 4.1.0 | `MIT` | linked | all six | gpui, gpui_platform |
| secret-service | 5.2.0 | `MIT OR Apache-2.0` | linked | Linux | zbus-secret-service-keyring-store |
| security-framework | 3.7.0 | `MIT OR Apache-2.0` | linked | macOS | apple-native-keyring-store, rustls-platform-verifier |
| security-framework-sys | 2.17.0 | `MIT OR Apache-2.0` | linked | macOS | apple-native-keyring-store, rustls-platform-verifier |
| self_cell | 1.3.0 | `Apache-2.0 OR GPL-2.0-only` | linked | Linux | gpui_platform |
| semver | 1.0.28 | `MIT OR Apache-2.0` | linked | macOS (build on Windows, Linux) | gpui_platform |
| serde | 1.0.230 | `MIT OR Apache-2.0` | linked | all six | direct, gpui, gpui_platform, +1 |
| serde_bytes | 0.11.19 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| serde_core | 1.0.230 | `MIT OR Apache-2.0` | linked | all six | apple-native-keyring-store, gpui, gpui_platform, +9 |
| serde_derive | 1.0.230 | `MIT OR Apache-2.0` | proc-macro | all six | gpui, gpui_platform, serde, +1 |
| serde_derive_internals | 0.30.0 | `MIT OR Apache-2.0` | build | all six | gpui, gpui_platform |
| serde_json | 1.0.157 | `MIT OR Apache-2.0` | linked | all six | direct, gpui, gpui_platform |
| serde_repr | 0.1.21 | `MIT OR Apache-2.0` | proc-macro | Linux | gpui_platform, zbus-secret-service-keyring-store |
| serde_spanned | 0.6.9 | `MIT OR Apache-2.0` | build (native macOS host) | macOS | gpui_platform |
| serde_spanned | 1.1.3 | `MIT OR Apache-2.0` | build | Windows | gpui, gpui_platform |
| serde_urlencoded | 0.7.1 | `MIT/Apache-2.0` | linked | all six | gpui, gpui_platform |
| sha1_smol | 1.0.1 | `BSD-3-Clause` | linked | Windows, Linux | gpui, gpui_platform, zbus-secret-service-keyring-store |
| sha2 | 0.11.3 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| sharded-slab | 0.1.7 | `MIT` | linked | all six | tracing-subscriber |
| shlex | 2.0.1 | `MIT OR Apache-2.0` | build | all six | gpui, gpui_platform, rustls-platform-verifier, +1 |
| signal-hook-registry | 1.4.9 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| simd-adler32 | 0.3.10 | `MIT` | linked | all six | gpui, gpui_platform, image |
| simd_helpers | 0.1.1 | `MIT` | proc-macro | all six | rav1e |
| simdutf8 | 0.1.5 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| simplecss | 0.2.2 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform |
| siphasher | 1.0.5 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| skrifa | 0.40.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| skrifa | 0.44.0 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| slab | 0.4.12 | `MIT` | linked | all six | futures, gpui, gpui_platform, +1 |
| slotmap | 1.1.1 | `Zlib` | linked | all six | gpui, gpui_platform |
| smallvec | 1.16.6 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image, +1 |
| smol | 2.0.2 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| smol_str | 0.3.7 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| socket2 | 0.6.7 | `MIT OR Apache-2.0` | linked | Linux (dev on Windows, macOS) | gpui_platform |
| spin | 0.10.1 | `MIT` | linked | all six | gpui, gpui_platform |
| spin | 0.9.9 | `MIT` | linked | all six | gpui, gpui_platform |
| spirv | 0.4.0+sdk-1.4.341.0 | `Apache-2.0` | linked | Linux | gpui_platform |
| stable_deref_trait | 1.2.1 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, rav1e |
| static_assertions | 1.1.0 | `MIT OR Apache-2.0` | linked | Windows, Linux | gpui_platform |
| strict-num | 0.1.1 | `MIT` | linked | all six | gpui, gpui_platform |
| strum | 0.28.0 | `MIT` | linked | all six | gpui, gpui_platform |
| strum_macros | 0.28.0 | `MIT` | proc-macro | all six | gpui, gpui_platform |
| subtle | 2.6.1 | `BSD-3-Clause` | linked | all six | gpui_platform, rustls-platform-verifier, rustls |
| svg_fmt | 0.4.5 | `MIT/Apache-2.0` | linked | all six | gpui, gpui_platform |
| svgtypes | 0.16.2 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform |
| swash | 0.2.10 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| syn | 2.0.119 | `MIT OR Apache-2.0` | build | all six | gpui, gpui_platform, image, +8 |
| syn | 3.0.10 | `MIT OR Apache-2.0` | linked | Linux (build on Windows, macOS) | gpui_platform, zbus-secret-service-keyring-store |
| synstructure | 0.14.0 | `MIT` | build | all six | gpui, gpui_platform |
| sys-locale | 0.3.2 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| taffy | 0.16.1 | `MIT` | linked | all six | gpui, gpui_platform |
| target-features | 0.1.6 | `MIT OR Apache-2.0` | linked | Windows x64, Linux x64, macOS x64 | gpui, gpui_platform, image |
| tempfile | 3.27.0 | `MIT OR Apache-2.0` | build (native macOS host) | macOS | gpui_platform |
| thiserror | 1.0.69 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_platform |
| thiserror | 2.0.21 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, rav1e |
| thiserror-impl | 1.0.69 | `MIT OR Apache-2.0` | proc-macro | all six | gpui_platform, thiserror |
| thiserror-impl | 2.0.21 | `MIT OR Apache-2.0` | proc-macro | all six | gpui, gpui_platform, rav1e |
| thread_local | 1.1.10 | `MIT OR Apache-2.0` | linked | all six | tracing-subscriber |
| tiff | 0.11.3 | `MIT` | linked | all six | gpui, gpui_platform, image |
| time | 0.3.55 | `MIT OR Apache-2.0` | dev | all six | rcgen |
| time-core | 0.1.9 | `MIT OR Apache-2.0` | dev | all six | rcgen |
| tiny-keccak | 2.0.2 | `CC0-1.0` | build | Linux | gpui_platform |
| tiny-skia | 0.12.0 | `BSD-3-Clause` | linked | all six | gpui, gpui_platform |
| tiny-skia-path | 0.12.0 | `BSD-3-Clause` | linked | all six | gpui, gpui_platform |
| tinystr | 0.8.5 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| tinyvec | 1.13.3 | `Zlib OR Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform |
| toml | 0.8.23 | `MIT OR Apache-2.0` | build (native macOS host) | macOS | gpui_platform |
| toml | 1.2.3+spec-1.1.0 | `MIT OR Apache-2.0` | build | Windows | gpui, gpui_platform |
| toml_datetime | 0.6.11 | `MIT OR Apache-2.0` | build (native macOS host) | macOS | gpui_platform |
| toml_datetime | 1.1.3+spec-1.1.0 | `MIT OR Apache-2.0` | build | Windows, Linux | gpui, gpui_platform, zbus-secret-service-keyring-store |
| toml_edit | 0.22.27 | `MIT OR Apache-2.0` | build (native macOS host) | macOS | gpui_platform |
| toml_edit | 0.25.21+spec-1.1.0 | `MIT OR Apache-2.0` | build | Linux | gpui_platform, zbus-secret-service-keyring-store |
| toml_parser | 1.1.7+spec-1.1.0 | `MIT OR Apache-2.0` | build | Windows, Linux | gpui, gpui_platform, zbus-secret-service-keyring-store |
| toml_write | 0.1.2 | `MIT OR Apache-2.0` | build (native macOS host) | macOS | gpui_platform |
| toml_writer | 1.2.0+spec-1.1.0 | `MIT OR Apache-2.0` | build | Windows | gpui, gpui_platform |
| tracing | 0.1.44 | `MIT` | linked | all six | direct, gpui_platform, tracing-subscriber, +1 |
| tracing-attributes | 0.1.32 | `MIT` | proc-macro | all six | gpui_platform, tracing-subscriber, tracing, +1 |
| tracing-core | 0.1.37 | `MIT` | linked | all six | gpui_platform, tracing-subscriber, tracing, +1 |
| tracing-log | 0.2.0 | `MIT` | linked | all six | tracing-subscriber |
| tracing-subscriber | 0.3.23 | `MIT` | linked | all six | direct |
| ttf-parser | 0.25.1 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| typenum | 1.20.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| unicode-bidi | 0.3.18 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| unicode-ident | 1.0.27 | `(MIT OR Apache-2.0) AND Unicode-3.0` | linked | Linux (build on Windows, macOS) | gpui_platform, zbus-secret-service-keyring-store |
| unicode-linebreak | 0.1.5 | `Apache-2.0` | linked | Linux | gpui_platform |
| unicode-script | 0.5.9 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| unicode-segmentation | 1.14.0 | `MIT OR Apache-2.0` | linked | all six | direct, gpui, gpui_platform |
| unicode-vo | 0.1.0 | `MIT/Apache-2.0` | linked | all six | gpui, gpui_platform |
| unicode-width | 0.2.3 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| untrusted | 0.9.0 | `ISC` | linked | all six | rustls-platform-verifier, rustls |
| url | 2.5.9 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| usvg | 0.49.0 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform |
| utf8_iter | 1.1.0 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform |
| utf_types | 1.0.0 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform |
| uuid | 1.29.3 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform, zbus-secret-service-keyring-store |
| v_frame | 0.3.9 | `BSD-2-Clause` | linked | all six | rav1e |
| version_check | 0.9.5 | `MIT/Apache-2.0` | build | all six | gpui, gpui_platform |
| visibility | 0.1.1 | `Zlib OR MIT OR Apache-2.0` | proc-macro | all six | rubato |
| vswhom | 0.1.0 | `MIT` | build | Windows | gpui, gpui_platform |
| vswhom-sys | 0.1.3 | `MIT` | build | Windows | gpui, gpui_platform |
| waker-fn | 1.2.0 | `Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform |
| walkdir | 2.5.1 | `Unlicense/MIT` | linked | Linux, macOS | gpui_platform |
| wayland-backend | 0.3.17 | `MIT` | linked | Linux | gpui_platform |
| wayland-client | 0.31.15 | `MIT` | linked | Linux | gpui_platform |
| wayland-cursor | 0.31.14 | `MIT` | linked | Linux | gpui_platform |
| wayland-protocols | 0.32.13 | `MIT` | linked | Linux | gpui_platform |
| wayland-protocols-plasma | 0.3.12 | `MIT` | linked | Linux | gpui_platform |
| wayland-protocols-wlr | 0.3.12 | `MIT` | linked | Linux | gpui_platform |
| wayland-scanner | 0.31.11 | `MIT` | proc-macro | Linux | gpui_platform |
| wayland-sys | 0.31.11 | `MIT` | linked | Linux | gpui_platform |
| web-time | 1.1.0 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform |
| weezl | 0.1.12 | `MIT OR Apache-2.0` | linked | all six | gpui, gpui_platform, image |
| wgpu | 31.0.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| wgpu-core | 31.0.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| wgpu-core-deps-linux-android-bsd | 31.0.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| wgpu-hal | 31.0.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| wgpu-naga-bridge | 31.0.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| wgpu-sync | 31.0.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| wgpu-types | 31.0.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| which | 8.0.7 | `MIT` | linked | Windows | gpui, gpui_platform |
| windowfunctions | 0.1.1 | `MIT` | linked | all six | rubato |
| windows | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | direct |
| windows | 0.62.2 | `MIT OR Apache-2.0` | linked | Windows | gpui, gpui_platform |
| windows-collections | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | windows |
| windows-collections | 0.3.2 | `MIT OR Apache-2.0` | linked | Windows | gpui, gpui_platform |
| windows-core | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | direct, windows |
| windows-core | 0.62.2 | `MIT OR Apache-2.0` | linked | Windows | gpui, gpui_platform |
| windows-future | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | windows |
| windows-future | 0.3.2 | `MIT OR Apache-2.0` | linked | Windows | gpui, gpui_platform |
| windows-implement | 0.101.0 | `MIT OR Apache-2.0` | proc-macro | Windows | windows-core, windows |
| windows-implement | 0.60.2 | `MIT OR Apache-2.0` | proc-macro | Windows | gpui, gpui_platform |
| windows-interface | 0.101.0 | `MIT OR Apache-2.0` | proc-macro | Windows | windows-core, windows |
| windows-interface | 0.59.3 | `MIT OR Apache-2.0` | proc-macro | Windows | gpui, gpui_platform |
| windows-link | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | dirs, fs4, windows-core, +1 |
| windows-link | 0.2.1 | `MIT OR Apache-2.0` | linked | Windows | gpui, gpui_platform, rustls-platform-verifier, +2 |
| windows-native-keyring-store | 1.1.0 | `MIT OR Apache-2.0` | linked | Windows | direct |
| windows-numerics | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | windows |
| windows-numerics | 0.3.1 | `MIT OR Apache-2.0` | linked | Windows | gpui, gpui_platform |
| windows-reference | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | windows |
| windows-registry | 0.6.1 | `MIT OR Apache-2.0` | linked | Windows | gpui_platform |
| windows-result | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | windows-core, windows |
| windows-result | 0.4.1 | `MIT OR Apache-2.0` | linked | Windows | gpui, gpui_platform |
| windows-strings | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | windows-core, windows |
| windows-strings | 0.5.1 | `MIT OR Apache-2.0` | linked | Windows | gpui, gpui_platform |
| windows-sys | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | dirs, fs4 |
| windows-sys | 0.52.0 | `MIT OR Apache-2.0` | linked | Windows arm64 | rustls-platform-verifier, rustls |
| windows-sys | 0.61.2 | `MIT OR Apache-2.0` | linked | Windows | rustls-platform-verifier, tracing-subscriber, windows-native-keyring-store |
| windows-targets | 0.52.6 | `MIT OR Apache-2.0` | linked | Windows arm64 | rustls-platform-verifier, rustls |
| windows-threading | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | windows |
| windows-threading | 0.2.1 | `MIT OR Apache-2.0` | linked | Windows | gpui, gpui_platform |
| windows-time | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | windows |
| windows_aarch64_msvc | 0.52.6 | `MIT OR Apache-2.0` | linked | Windows arm64 | rustls-platform-verifier, rustls |
| winnow | 0.7.15 | `MIT` | build (native macOS host) | macOS | gpui_platform |
| winnow | 1.0.5 | `MIT` | linked | Linux (build on Windows) | gpui_platform, zbus-secret-service-keyring-store |
| winreg | 0.56.0 | `MIT` | build | Windows | gpui, gpui_platform |
| writeable | 0.6.4 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| x11rb | 0.13.2 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| x11rb-protocol | 0.13.2 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| xcursor | 0.3.12 | `MIT` | linked | Linux | gpui_platform |
| xkbcommon | 0.8.0 | `MIT` | linked | Linux | gpui_platform |
| xkeysym | 0.2.1 | `MIT OR Apache-2.0 OR Zlib` | linked | Linux | gpui_platform |
| xmlwriter | 0.1.0 | `MIT` | linked | all six | gpui, gpui_platform |
| y4m | 0.8.0 | `MIT` | linked | all six | rav1e |
| yasna | 0.6.0 | `MIT OR Apache-2.0` | dev | all six | rcgen |
| yazi | 0.2.2 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| yeslogic-fontconfig-sys | 6.0.2 | `MIT` | linked | Linux | gpui_platform |
| yoke | 0.8.4 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| yoke-derive | 0.8.4 | `Unicode-3.0` | proc-macro | all six | gpui, gpui_platform |
| zbus | 5.19.0 | `MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| zbus | 6.6.0 | `MIT` | linked | Linux | gpui_platform |
| zbus-lockstep | 0.5.2 | `MIT` | linked | Linux | gpui_platform |
| zbus-lockstep-macros | 0.5.2 | `MIT` | proc-macro | Linux | gpui_platform |
| zbus-secret-service-keyring-store | 1.0.1 | `MIT OR Apache-2.0` | linked | Linux | direct |
| zbus_macros | 5.19.0 | `MIT` | proc-macro | Linux | gpui_platform, zbus-secret-service-keyring-store |
| zbus_macros | 6.6.0 | `MIT` | proc-macro | Linux | gpui_platform |
| zbus_names | 4.3.5 | `MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| zbus_utils | 6.2.0 | `MIT` | linked | Linux | gpui_platform |
| zbus_xml | 5.2.1 | `MIT` | linked | Linux | gpui_platform |
| zcheapstr | 1.4.0 | `MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| zed-font-kit | 0.3.0 | `MIT OR Apache-2.0` | linked | Linux, macOS | gpui_platform |
| zed-xim | 0.3.0 | `MIT` | linked | Linux | gpui_platform |
| zed-xim-ctext | 0.3.0 | `MIT` | linked | Linux | gpui_platform |
| zed-xim-parser | 0.3.0 | `MIT` | linked | Linux | gpui_platform |
| zeno | 0.3.3 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| zerocopy | 0.8.66 | `BSD-2-Clause OR Apache-2.0 OR MIT` | linked | all six | gpui, gpui_platform, image |
| zerocopy-derive | 0.8.66 | `BSD-2-Clause OR Apache-2.0 OR MIT` | proc-macro | all six | gpui, gpui_platform, image |
| zerofrom | 0.1.8 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| zerofrom-derive | 0.1.8 | `Unicode-3.0` | proc-macro | all six | gpui, gpui_platform |
| zeroize | 1.9.2 | `Apache-2.0 OR MIT` | linked | all six | gpui_platform, rustls-platform-verifier, rustls, +2 |
| zeroize_derive | 1.5.0 | `Apache-2.0 OR MIT` | proc-macro | Linux | gpui_platform, rustls-platform-verifier, rustls, +1 |
| zerotrie | 0.2.5 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| zerovec | 0.11.9 | `Unicode-3.0` | linked | all six | gpui, gpui_platform |
| zerovec-derive | 0.11.7 | `Unicode-3.0` | proc-macro | all six | gpui, gpui_platform |
| zgvariant | 2.0.0 | `MIT` | linked | Linux | gpui_platform |
| zgvariant_derive | 2.0.0 | `MIT` | proc-macro | Linux | gpui_platform |
| zmij | 1.0.23 | `MIT` | linked | all six | gpui, gpui_platform, serde_json |
| zocket | 0.2.1 | `MIT` | linked | Linux | gpui_platform |
| zruntime | 0.2.5 | `MIT` | linked | Linux | gpui_platform |
| zune-core | 0.5.4 | `MIT OR Apache-2.0 OR Zlib` | linked | all six | gpui, gpui_platform, image |
| zune-inflate | 0.2.54 | `MIT OR Apache-2.0 OR Zlib` | linked | all six | gpui, gpui_platform, image |
| zune-jpeg | 0.5.15 | `MIT OR Apache-2.0 OR Zlib` | linked | all six | gpui, gpui_platform, image |
| zvariant | 5.15.1 | `MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| zvariant_derive | 5.15.1 | `MIT` | proc-macro | Linux | gpui_platform, zbus-secret-service-keyring-store |
| zvariant_utils | 4.2.0 | `MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |

## Appendix B: crates that are never built

In `cargo metadata --filter-platform` for at least one of the six
targets, and in none of the trees.

| Crate | Version | Licence (declared) | In `cargo metadata` for | Depended on by (lockfile) | In cargo-deny's graph |
|---|---|---|---|---|---|
| asn1-rs | 0.7.2 | `MIT OR Apache-2.0` | all six | der-parser, oid-registry, x509-parser | no |
| asn1-rs-derive | 0.6.0 | `MIT OR Apache-2.0` | all six | asn1-rs | no |
| asn1-rs-impl | 0.2.0 | `MIT/Apache-2.0` | all six | asn1-rs | no |
| avif-serialize | 0.8.9 | `BSD-3-Clause` | all six | ravif | no |
| bit-vec | 0.9.1 | `Apache-2.0 OR MIT` | all six | yasna | no |
| block2 | 0.5.1 | `MIT` | macOS | objc2-app-kit, objc2-core-data, objc2-core-image, objc2-foundation, objc2-metal, objc2-quartz-core | no |
| bumpalo | 3.20.4 | `MIT OR Apache-2.0` | all six | wasm-bindgen-macro-support | no |
| data-encoding | 2.11.1 | `MIT` | all six | x509-parser | no |
| der-parser | 10.0.0 | `MIT OR Apache-2.0` | all six | x509-parser | no |
| imgref | 1.12.3 | `CC0-1.0 OR Apache-2.0` | all six | loop9, ravif | no |
| jiff-static | 0.2.46 | `Unlicense OR MIT` | all six | jiff | no |
| jobserver | 0.1.35 | `MIT OR Apache-2.0` | all six | cc | no |
| loop9 | 0.1.5 | `MIT` | all six | ravif | no |
| minimal-lexical | 0.2.1 | `MIT/Apache-2.0` | all six | nom | no |
| mio | 1.2.6 | `MIT` | Linux | tokio | no |
| nom | 7.1.3 | `MIT` | all six | asn1-rs, der-parser, rusticata-macros, x509-parser | no |
| ntapi | 0.4.3 | `Apache-2.0 OR MIT` | Windows | sysinfo | no |
| objc2-core-data | 0.2.2 | `MIT` | macOS | objc2-app-kit | no |
| objc2-core-image | 0.2.2 | `MIT` | macOS | objc2-app-kit | no |
| objc2-io-surface | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | macOS | objc2-core-graphics, objc2-core-video | no |
| objc2-metal | 0.2.2 | `MIT` | macOS | objc2-core-image, objc2-quartz-core | no |
| objc2-quartz-core | 0.2.2 | `MIT` | macOS | objc2-app-kit | no |
| oid-registry | 0.8.1 | `MIT OR Apache-2.0` | all six | x509-parser | no |
| rand | 0.8.8 | `MIT OR Apache-2.0` | Linux | zed-scap | no |
| rand_chacha | 0.3.1 | `MIT OR Apache-2.0` | Linux | rand | no |
| rand_core | 0.6.4 | `MIT OR Apache-2.0` | Linux | rand, rand_chacha | no |
| ravif | 0.13.0 | `BSD-3-Clause` | all six | image | no |
| rusticata-macros | 4.1.0 | `MIT/Apache-2.0` | all six | asn1-rs, der-parser, x509-parser | no |
| synstructure | 0.13.2 | `MIT` | all six | asn1-rs-derive | no |
| sysinfo | 0.31.4 | `MIT` | Windows, Linux | zed-scap | no |
| termcolor | 1.4.1 | `Unlicense OR MIT` | Linux | codespan-reporting | no |
| time-macros | 0.2.32 | `MIT OR Apache-2.0` | all six | time | no |
| tokio | 1.54.2 | `MIT` | Linux | wasm-bindgen-futures, zbus | no |
| wasm-bindgen | 0.2.130 | `MIT OR Apache-2.0` | all six | console_error_panic_hook, getrandom, glow, gpui_platform_web, jiff, js-sys, rav1e, uuid, v_frame, wasm-bindgen-futures, web-sys, web-time, wgpu, wgpu-hal | no |
| wasm-bindgen-macro | 0.2.130 | `MIT OR Apache-2.0` | all six | wasm-bindgen | no |
| wasm-bindgen-macro-support | 0.2.130 | `MIT OR Apache-2.0` | all six | wasm-bindgen-macro | no |
| wasm-bindgen-shared | 0.2.130 | `MIT OR Apache-2.0` | all six | wasm-bindgen, wasm-bindgen-macro-support | no |
| winapi | 0.3.9 | `MIT/Apache-2.0` | Windows | dwrote, filedescriptor, ntapi, wio, zed-font-kit | yes |
| windows | 0.57.0 | `MIT OR Apache-2.0` | Windows | sysinfo | no |
| windows | 0.61.3 | `MIT OR Apache-2.0` | Windows | windows-capture, zed-scap | no |
| windows-capture | 1.5.0 | `MIT` | Windows | zed-scap | no |
| windows-collections | 0.2.0 | `MIT OR Apache-2.0` | Windows | windows | no |
| windows-core | 0.57.0 | `MIT OR Apache-2.0` | Windows | windows | no |
| windows-core | 0.61.2 | `MIT OR Apache-2.0` | Windows | windows, windows-collections, windows-future, windows-numerics | no |
| windows-future | 0.2.1 | `MIT OR Apache-2.0` | Windows | windows, windows-capture | no |
| windows-implement | 0.57.0 | `MIT OR Apache-2.0` | Windows | windows-core | no |
| windows-interface | 0.57.0 | `MIT OR Apache-2.0` | Windows | windows-core | no |
| windows-link | 0.1.3 | `MIT OR Apache-2.0` | Windows | windows, windows-core, windows-future, windows-numerics, windows-result, windows-strings, windows-threading | no |
| windows-numerics | 0.2.0 | `MIT OR Apache-2.0` | Windows | windows | no |
| windows-result | 0.1.2 | `MIT OR Apache-2.0` | Windows | windows-core | no |
| windows-result | 0.3.4 | `MIT OR Apache-2.0` | Windows | windows-core | no |
| windows-strings | 0.4.2 | `MIT OR Apache-2.0` | Windows | windows-core | no |
| windows-threading | 0.1.0 | `MIT OR Apache-2.0` | Windows | windows-future | no |
| windows_x86_64_msvc | 0.52.6 | `MIT OR Apache-2.0` | Windows x64 | windows-targets | yes |
| x11 | 2.21.0 | `MIT` | Linux | xcb, zed-scap | no |
| x509-parser | 0.18.1 | `MIT OR Apache-2.0` | all six | rcgen | no |
| xcb | 1.7.1 | `MIT` | Linux | zed-scap | no |
| zed-scap | 0.3.0 | `MIT` | Windows, Linux | gpui, gpui_platform_linux | no |
| zlib-rs | 0.6.9 | `Zlib` | all six | flate2 | no |

## Appendix C: crates only in cargo-deny's graph

In `cargo deny list` but in no `cargo metadata --filter-platform` result
for the six targets, so neither in the tables above nor in the CSV, and
never built. Each is reached, directly or through other crates of this
list, from a crate built for one target by an edge whose condition holds
only for another target.

| Crate | Version | Licence (declared) | Parent in `Cargo.lock` [condition of the edge] |
|---|---|---|---|
| dwrote | 0.11.5 | `MPL-2.0` | zed-font-kit [`cfg(target_family = "windows")`] |
| gl_generator | 0.14.0 | `Apache-2.0` | glutin_wgl_sys |
| glutin_wgl_sys | 0.6.1 | `Apache-2.0` | wgpu-hal [`cfg(windows)`] |
| khronos_api | 3.1.0 | `Apache-2.0` | gl_generator |
| mac-notification-sys | 0.6.16 | `MIT/Apache-2.0` | notify-rust [`cfg(target_os = "macos")`] |
| memoffset | 0.9.1 | `MIT` | uds_windows |
| range-alloc | 0.1.5 | `MIT OR Apache-2.0` | wgpu-hal [`cfg(windows)`] |
| raw-window-metal | 1.1.0 | `MIT OR Apache-2.0` | wgpu-hal [`cfg(target_vendor = "apple")`] |
| schannel | 0.1.31 | `MIT` | rustls-native-certs [`cfg(windows)`] |
| tauri-winrt-notification | 0.8.1 | `MIT OR Apache-2.0` | notify-rust [`cfg(target_os = "windows")`] |
| uds_windows | 1.2.1 | `MIT` | zbus [`cfg(windows)`] |
| wgpu-core-deps-apple | 31.0.1 | `MIT OR Apache-2.0` | wgpu-core [`cfg(target_vendor = "apple")`] |
| wgpu-core-deps-windows | 31.0.1 | `MIT OR Apache-2.0` | wgpu-core [`cfg(windows)`] |
| winapi-util | 0.1.11 | `Unlicense OR MIT` | same-file, termcolor, walkdir [`cfg(windows)`] |
| windows-version | 0.1.7 | `MIT OR Apache-2.0` | tauri-winrt-notification |
| windows_x86_64_gnu | 0.52.6 | `MIT OR Apache-2.0` | windows-targets [`cfg(all(target_arch = "x86_64", target_env = "gnu", not(target_abi = "llvm"), not(windows_raw_dylib)))`] |
| wio | 0.2.2 | `MIT/Apache-2.0` | dwrote |
| xml-rs | 0.8.29 | `MIT` | gl_generator |
