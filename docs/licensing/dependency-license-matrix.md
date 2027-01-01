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
- **Generated.** Every table and count, and the summary, are written from
  `Cargo.lock` by `python tools/licensing/matrix.py`, offline; the text
  around them is written by hand. **Run it whenever `Cargo.lock`
  changes**; `--check` says whether the files are stale.
- **What a release carries.** Every package holds the licence texts of
  its own commit's dependencies as `THIRD-PARTY-NOTICES.html` (ADR-0035),
  with a bill of materials beside it (ADR-0325). The notices also hold
  rav1e's AOMedia patent licence and say where the source of `option-ext`
  is (`tools/release/about.hbs`, `NOTICE`).
- **Upstreams that are not dependencies** (OBS Studio, FFmpeg, openh264,
  sentry-rust, CPAL): their licence texts and pinned reviewed versions
  are in
  [`docs/research/upstream-audit.md`](../research/upstream-audit.md) and
  are not repeated here.

## Summary

<!-- generated:summary -->

- Made from the `Cargo.lock` whose SHA-256 is `1ce0dc697f3ef401…` (line ends as LF).
- It holds 963 packages: 32 workspace crates and 931 third-party crates, 789 of them built for at least one of the six targets.
- **651 third-party crates are linked** into what ships on at least one target: 446 on win-x64, 446 on win-arm64, 572 on linux-x64, 569 on linux-arm64, 494 on mac-x64, 491 on mac-arm64.
- Crates whose only licence is a GPL, LGPL or AGPL one: none. Crates of the six targets that offer one beside another licence: `self_cell` 1.3.0.
- Built crates with no licence of the `deny.toml` allow-list: none.
- Linked crates under MPL-2.0: `option-ext` 0.2.0.
- 41 linked crates keep Apache-2.0 whatever the choice, 21 keep Unicode-3.0.

<!-- end:summary -->

`cargo deny check` runs in CI (`.github/workflows/deny.yml`) and fails
for a crate none of whose licences is in the `deny.toml` allow-list.

## C code of the script engines: QuickJS-NG and Lua

`rquickjs-sys` and `lua-src` carry the C sources of QuickJS-NG and of Lua 5.4,
which are linked into the `or` program, not into Open Record's (ADR-0454).
Both are under the MIT License, with copyright notices of their own
(`quickjs/LICENSE`; the end of `lua.h`), written by hand in the notices
(`tools/release/about.hbs`) and in `NOTICE`.

## C code a crate carries: libopus

`libopus_sys` declares MIT for its binding and carries the C sources of
libopus, which are linked into the program under **BSD-3-Clause**
(`opus/COPYING`: Xiph.Org, Skype Limited, Octasic, Jean-Marc Valin, Timothy
B. Terriberry, CSIRO, Gregory Maxwell, Mark Borgerding, Erik de Castro
Lopo, Mozilla, Amazon). cargo-deny, cargo-about and the tables below read
the declared expression only, so this licence is written by hand here and
in the notices (`tools/release/about.hbs`). BSD-3-Clause is on the
allow-list. ADR-0310 (accepted) says why the crate was added; its patent
licences are in
[`codec-patents-and-redistribution.md`](codec-patents-and-redistribution.md#opus-flac-pcm-and-mp3).

## Scope and definitions

**What ships.** Two workspace crates produce artifacts that reach users:

- `openrecord-desktop`, the `openrecord` executable (`apps/desktop`);
- `openrecord-virtual-camera-source`, the camera media source DLL
  (`crate-type = ["cdylib", "rlib"]`; its dependencies are Windows-only,
  ADR-0016).

`xtask` (repository automation), `openrecord-tests` (integration tests)
and the test helper programs of the other crates do not ship. The script
says so when a crate that does not ship brings a dependency of its own.

**Targets.** The six `[graph] targets` of `deny.toml`:
`x86_64-pc-windows-msvc` (win-x64), `aarch64-pc-windows-msvc`
(win-arm64), `x86_64-unknown-linux-gnu` (linux-x64),
`aarch64-unknown-linux-gnu` (linux-arm64), `x86_64-apple-darwin`
(mac-x64) and `aarch64-apple-darwin` (mac-arm64). Nothing is compiled for
this document: every set is Cargo's resolution of the same lockfile for
each target.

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
up to four names. For a crate that is never built, it names the crates
that ask for it in the lockfile.

## Counts: from Cargo.lock to what ships

<!-- generated:counts -->

| Set | Third-party crates | Command |
|---|---:|---|
| `Cargo.lock` | 931 | `cargo metadata` without a platform filter |
| Union over the six targets | 879 | `cargo metadata --filter-platform` |
| Built for at least one target | 789 | `cargo tree`, and the build crates of a native macOS host |
| Linked on at least one target | 651 | `cargo tree -e normal,no-proc-macro` on the three shipped crates |
| cargo-deny's graph | 803 | `cargo deny list` |

<!-- end:counts -->

Per target (third-party crates only; the last row counts each crate once,
under its strongest kind):

<!-- generated:per-target -->

| Target | In `cargo metadata` | Linked | Proc-macro | Build | Build, native macOS host | Dev only | Not built |
|---|---:|---:|---:|---:|---:|---:|---:|
| win-x64 | 654 | 446 | 44 | 43 | 0 | 37 | 84 |
| win-arm64 | 652 | 446 | 43 | 43 | 0 | 38 | 82 |
| linux-x64 | 759 | 572 | 59 | 42 | 0 | 18 | 68 |
| linux-arm64 | 756 | 569 | 58 | 42 | 0 | 19 | 68 |
| mac-x64 | 688 | 494 | 48 | 37 | 9 | 18 | 82 |
| mac-arm64 | 685 | 491 | 47 | 37 | 9 | 19 | 82 |
| At least one target | 879 | 651 | 65 | 47 | 9 | 17 | 90 |

<!-- end:per-target -->

What separates the sets:

- **Cargo.lock to the six targets.** Crates for iOS, the web, Android,
  UEFI and other platforms are in no `cargo metadata --filter-platform`
  result for the six targets.
- **Metadata to built.** `cargo metadata` reports the lockfile resolve,
  which keeps optional dependencies that the feature resolver does not
  switch on for these targets ([Appendix B](#appendix-b-crates-that-are-never-built)).
- **cargo-deny's graph.** cargo-deny keeps an edge when its condition
  matches any listed target, so a crate reached through an edge for one
  target and then an edge for another is kept although no single target
  builds it ([Appendix C](#appendix-c-crates-only-in-cargo-denys-graph)).

<!-- generated:coverage -->

Linked and build-time crates that `cargo deny check licenses` does not see: none.

<!-- end:coverage -->

### Build-time crates depend on the build host

Cargo evaluates the platform condition of a build-dependency against the
host, not the target (Cargo reference, specifying dependencies). The
trees are resolved on the host that runs the script, a Windows x64 one
for the committed files, so the proc-macro and build sets for Linux and
macOS are what a cross build from Windows would compile. The build crates
a macOS host adds (`cbindgen` and its TOML stack) are found by following
the build edges of `cargo metadata --filter-platform`. Linked sets are
not affected: normal dependencies are evaluated against `--target`.

## Licence summary

Crates per declared licence expression and kind. Expressions are shown
as the crates declare them; `/` is the old crates.io separator, which
cargo-deny reads as `OR`.

<!-- generated:expressions -->

| Licence expression (as declared) | Linked | Proc-macro | Build | Build, native macOS host | Dev | Not built | Total |
|---|---:|---:|---:|---:|---:|---:|---:|
| `MIT OR Apache-2.0` | 276 | 25 | 19 | 7 | 8 | 40 | 375 |
| `MIT` | 139 | 20 | 16 | 1 | 2 | 22 | 200 |
| `Apache-2.0 OR MIT` | 66 | 5 | 1 |  |  | 6 | 78 |
| `MIT/Apache-2.0` | 21 | 2 | 2 |  | 3 | 5 | 33 |
| `Apache-2.0 WITH LLVM-exception` | 19 | 3 | 5 |  |  | 2 | 29 |
| `Apache-2.0` | 17 | 2 |  |  |  | 8 | 27 |
| `Zlib OR Apache-2.0 OR MIT` | 23 | 1 |  |  |  | 1 | 25 |
| `Unicode-3.0` | 19 | 3 |  |  |  |  | 22 |
| `Unlicense OR MIT` | 10 |  |  |  |  | 1 | 11 |
| `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | 5 |  | 3 |  | 2 |  | 10 |
| `BSD-3-Clause` | 6 |  |  |  |  | 2 | 8 |
| `Apache-2.0/MIT` | 4 |  |  |  | 2 |  | 6 |
| `MIT OR Apache-2.0 OR Zlib` | 6 |  |  |  |  |  | 6 |
| `BSD-2-Clause` | 5 |  |  |  |  |  | 5 |
| `ISC` | 4 |  |  |  |  | 1 | 5 |
| `BSD-2-Clause OR Apache-2.0 OR MIT` | 2 | 2 |  |  |  |  | 4 |
| `Unlicense/MIT` | 3 |  |  |  |  |  | 3 |
| `Zlib` | 2 |  |  |  |  | 1 | 3 |
| `(MIT OR Apache-2.0) AND Unicode-3.0` | 2 |  |  |  |  |  | 2 |
| `Apache-2.0 OR ISC OR MIT` | 2 |  |  |  |  |  | 2 |
| `Apache-2.0 OR MIT OR Zlib` | 1 | 1 |  |  |  |  | 2 |
| `BSD-3-Clause OR Apache-2.0` | 2 |  |  |  |  |  | 2 |
| `CC0-1.0` | 1 |  | 1 |  |  |  | 2 |
| `MIT OR Zlib OR Apache-2.0` | 2 |  |  |  |  |  | 2 |
| `MPL-2.0` | 1 |  |  | 1 |  |  | 2 |
| `Zlib OR MIT OR Apache-2.0` | 1 | 1 |  |  |  |  | 2 |
| `(Apache-2.0 OR MIT) AND BSD-3-Clause` | 1 |  |  |  |  |  | 1 |
| `0BSD OR Apache-2.0` | 1 |  |  |  |  |  | 1 |
| `0BSD OR MIT OR Apache-2.0` | 1 |  |  |  |  |  | 1 |
| `Apache-2.0 / MIT` | 1 |  |  |  |  |  | 1 |
| `Apache-2.0 AND ISC` | 1 |  |  |  |  |  | 1 |
| `Apache-2.0 OR BSL-1.0` | 1 |  |  |  |  |  | 1 |
| `Apache-2.0 OR GPL-2.0-only` | 1 |  |  |  |  |  | 1 |
| `BSD-2-Clause OR MIT OR Apache-2.0` | 1 |  |  |  |  |  | 1 |
| `CC0-1.0 OR Apache-2.0` |  |  |  |  |  | 1 | 1 |
| `CC0-1.0 OR MIT-0 OR Apache-2.0` | 1 |  |  |  |  |  | 1 |
| `ISC AND (Apache-2.0 OR ISC)` | 1 |  |  |  |  |  | 1 |
| `ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0)` | 1 |  |  |  |  |  | 1 |
| `MIT / Apache-2.0` | 1 |  |  |  |  |  | 1 |
| **Total** | **651** | **65** | **47** | **9** | **17** | **90** | **879** |

<!-- end:expressions -->

### Licences kept by the linked crates

When an expression offers alternatives, Open Record needs only one of
them. For planning the notices file, each `OR` is resolved to the
alternative from the `deny.toml` allow-list with the fewest duties for a
binary distribution, in this order: MIT, ISC, BSD-2-Clause,
BSD-3-Clause, Zlib, CC0-1.0, Apache-2.0, Apache-2.0 WITH LLVM-exception,
Unicode-3.0, MPL-2.0. This is a planning aid, not an election; electing
a licence is the owner's call. `AND` keeps every part, so a crate with
one is counted once per licence it keeps and the rows add up to more than
the linked total.

<!-- generated:kept -->

| Licence kept | win-x64 | win-arm64 | linux-x64 | linux-arm64 | mac-x64 | mac-arm64 | Union |
|---|---:|---:|---:|---:|---:|---:|---:|
| MIT | 374 | 374 | 493 | 490 | 419 | 416 | 569 |
| ISC | 6 | 6 | 7 | 7 | 7 | 7 | 7 |
| BSD-2-Clause | 4 | 4 | 5 | 5 | 5 | 5 | 5 |
| BSD-3-Clause | 10 | 10 | 10 | 10 | 9 | 9 | 10 |
| Zlib | 2 | 2 | 2 | 2 | 2 | 2 | 2 |
| CC0-1.0 | 1 | 1 | 1 | 1 | 1 | 1 | 2 |
| Apache-2.0 | 15 | 15 | 20 | 20 | 17 | 17 | 22 |
| Apache-2.0 WITH LLVM-exception | 19 | 19 | 19 | 19 | 19 | 19 | 19 |
| Unicode-3.0 | 21 | 21 | 21 | 21 | 21 | 21 | 21 |
| MPL-2.0 | 1 | 1 | 1 | 1 | 1 | 1 | 1 |
| **Linked crates** | **446** | **446** | **572** | **569** | **494** | **491** | **651** |

<!-- end:kept -->

Linked crates that keep something other than MIT alone:

<!-- generated:kept-other -->

| Crate | Version | Declared | Kept | Targets | Pulled in by |
|---|---|---|---|---|---|
| arrayref | 0.3.9 | `BSD-2-Clause` | BSD-2-Clause | all six | resvg, tiny-skia-path, usvg |
| audio-codec-algorithms | 0.8.1 | `0BSD OR Apache-2.0` | Apache-2.0 | all six | rubato |
| av1-grain | 0.2.5 | `BSD-2-Clause` | BSD-2-Clause | all six | rav1e |
| aws-lc-rs | 1.20.0 | `ISC AND (Apache-2.0 OR ISC)` | ISC | all six | str0m |
| aws-lc-sys | 0.48.0 | `ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0)` | Apache-2.0 AND BSD-3-Clause AND ISC AND MIT | all six | str0m |
| codespan-reporting | 0.13.1 | `Apache-2.0` | Apache-2.0 | all six | gpui_platform, naga, wgpu |
| cranelift-assembler-x64 | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | wasmtime |
| cranelift-bforest | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | wasmtime |
| cranelift-bitset | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | wasmtime |
| cranelift-codegen | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | wasmtime |
| cranelift-codegen-shared | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | wasmtime |
| cranelift-control | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | wasmtime |
| cranelift-entity | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | wasmtime |
| cranelift-frontend | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | wasmtime |
| cranelift-native | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | wasmtime |
| dunce | 1.0.5 | `CC0-1.0 OR MIT-0 OR Apache-2.0` | CC0-1.0 | Windows (build on Linux, macOS) | direct, str0m |
| encoding_rs | 0.8.44 | `(Apache-2.0 OR MIT) AND BSD-3-Clause` | BSD-3-Clause AND MIT | all six | gpui_platform, wasmtime |
| exr | 1.74.3 | `BSD-3-Clause` | BSD-3-Clause | all six | gpui_platform, image |
| flagset | 0.4.7 | `Apache-2.0` | Apache-2.0 | all six | str0m |
| foldhash | 0.2.0 | `Zlib` | Zlib | all six | accesskit_windows, gpui_http_client, gpui_platform, gpui_shared_string, +16 |
| gethostname | 1.1.0 | `Apache-2.0` | Apache-2.0 | Linux | gpui_platform, x11rb |
| glycin-ng-rav1d | 1.1.1 | `BSD-2-Clause` | BSD-2-Clause | Linux, macOS (dev on Windows) | direct |
| gpui_http_client | 0.3.0 | `Apache-2.0` | Apache-2.0 | all six | direct, gpui_platform |
| gpui_platform | 0.3.0 | `Apache-2.0` | Apache-2.0 | all six | direct |
| gpui_platform_apple | 0.3.0 | `Apache-2.0` | Apache-2.0 | macOS | gpui_platform |
| gpui_platform_linux | 0.3.0 | `Apache-2.0` | Apache-2.0 | Linux | gpui_platform |
| gpui_platform_macos | 0.3.0 | `Apache-2.0` | Apache-2.0 | macOS | gpui_platform |
| gpui_refineable | 0.3.0 | `Apache-2.0` | Apache-2.0 | all six | direct |
| gpui_renderer_wgpu | 0.3.0 | `Apache-2.0` | Apache-2.0 | Linux | gpui_platform |
| gpui_scheduler | 0.3.0 | `Apache-2.0` | Apache-2.0 | all six | direct, gpui_platform |
| gpui_shared_string | 0.3.0 | `Apache-2.0` | Apache-2.0 | all six | direct |
| gpui_sum_tree | 0.3.0 | `Apache-2.0` | Apache-2.0 | all six | direct |
| gpui_util | 0.3.0 | `Apache-2.0` | Apache-2.0 | all six | direct, gpui_platform |
| hmac-sha1-compact | 1.1.10 | `ISC` | ISC | all six | oxc_transformer |
| icu_collections | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| icu_locale_core | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| icu_locale_fallback | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | icu_segmenter, oxc_codegen, oxc_diagnostics, oxc_parser, +2 |
| icu_locale_fallback_data | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | icu_segmenter, oxc_codegen, oxc_diagnostics, oxc_parser, +2 |
| icu_normalizer | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | gpui_http_client, gpui_platform, srt-protocol, url |
| icu_normalizer_data | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | gpui_http_client, gpui_platform, srt-protocol, url |
| icu_properties | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | gpui_http_client, gpui_platform, srt-protocol, url |
| icu_properties_data | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | gpui_http_client, gpui_platform, srt-protocol, url |
| icu_provider | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| icu_segmenter | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | direct, oxc_codegen, oxc_diagnostics, oxc_parser, +2 |
| icu_segmenter_data | 2.4.0 | `Unicode-3.0` | Unicode-3.0 | all six | icu_segmenter, oxc_codegen, oxc_diagnostics, oxc_parser, +2 |
| lebe | 0.5.3 | `BSD-3-Clause` | BSD-3-Clause | all six | gpui_platform, image |
| libloading | 0.8.9 | `ISC` | ISC | Linux, macOS | direct, gpui_platform, wgpu |
| litemap | 0.8.3 | `Unicode-3.0` | Unicode-3.0 | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| moxcms | 0.8.2 | `BSD-3-Clause OR Apache-2.0` | BSD-3-Clause | all six | gpui_platform, image |
| option-ext | 0.2.0 | `MPL-2.0` | MPL-2.0 | all six | dirs, gpui_platform |
| potential_utf | 0.1.6 | `Unicode-3.0` | Unicode-3.0 | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| pulley-interpreter | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | wasmtime |
| pxfm | 0.2.1 | `BSD-3-Clause OR Apache-2.0` | BSD-3-Clause | all six | gpui_platform, image |
| rav1e | 0.8.1 | `BSD-2-Clause` | BSD-2-Clause | all six | direct |
| regalloc2 | 0.15.4 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | wasmtime |
| ring | 0.17.14 | `Apache-2.0 AND ISC` | Apache-2.0 AND ISC | all six | direct, rustls, rustls-platform-verifier, ureq |
| rustls-webpki | 0.103.17 | `ISC` | ISC | all six | rustls, rustls-platform-verifier, ureq |
| ryu | 1.0.23 | `Apache-2.0 OR BSL-1.0` | Apache-2.0 | all six | gpui_http_client, gpui_platform |
| self_cell | 1.3.0 | `Apache-2.0 OR GPL-2.0-only` | Apache-2.0 | all six | gpui_platform, oxc_codegen, oxc_semantic, oxc_transformer |
| sha1_smol | 1.0.1 | `BSD-3-Clause` | BSD-3-Clause | Windows, Linux | accesskit, accesskit_windows, ashpd, gpui_platform, +3 |
| slotmap | 1.1.1 | `Zlib` | Zlib | all six | direct, gpui_platform, resvg, taffy, +1 |
| spirv | 0.4.0+sdk-1.4.341.0 | `Apache-2.0` | Apache-2.0 | Linux | gpui_platform, naga, wgpu |
| srt-protocol | 0.5.1 | `Apache-2.0` | Apache-2.0 | all six | direct |
| subtle | 2.6.1 | `BSD-3-Clause` | BSD-3-Clause | all six | gpui_platform, rustls, rustls-platform-verifier, srt-protocol, +3 |
| target-lexicon | 0.13.6 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | wasmtime |
| tiny-skia | 0.12.0 | `BSD-3-Clause` | BSD-3-Clause | all six | resvg |
| tiny-skia-path | 0.12.0 | `BSD-3-Clause` | BSD-3-Clause | all six | direct, resvg, usvg |
| tinystr | 0.8.5 | `Unicode-3.0` | Unicode-3.0 | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| to_method | 1.1.0 | `CC0-1.0` | CC0-1.0 | Linux, macOS (dev on Windows) | glycin-ng-rav1d |
| unicode-id-start | 1.5.0 | `(MIT OR Apache-2.0) AND Unicode-3.0` | MIT AND Unicode-3.0 | all six | oxc_codegen, oxc_parser, oxc_semantic, oxc_transformer |
| unicode-ident | 1.0.27 | `(MIT OR Apache-2.0) AND Unicode-3.0` | MIT AND Unicode-3.0 | all six | ashpd, gpui_platform, naga, wgpu, +2 |
| unicode-linebreak | 0.1.5 | `Apache-2.0` | Apache-2.0 | Linux | gpui_platform |
| untrusted | 0.9.0 | `ISC` | ISC | all six | ring, rustls, rustls-platform-verifier, ureq |
| v_frame | 0.3.9 | `BSD-2-Clause` | BSD-2-Clause | all six | rav1e |
| wasmtime | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | direct |
| wasmtime-environ | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | wasmtime |
| wasmtime-internal-component-util | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | wasmtime |
| wasmtime-internal-core | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | wasmtime |
| wasmtime-internal-cranelift | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | wasmtime |
| wasmtime-internal-jit-icache-coherence | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | wasmtime |
| wasmtime-internal-unwinder | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | Apache-2.0 WITH LLVM-exception | all six | wasmtime |
| writeable | 0.6.4 | `Unicode-3.0` | Unicode-3.0 | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| yoke | 0.8.4 | `Unicode-3.0` | Unicode-3.0 | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| zerofrom | 0.1.8 | `Unicode-3.0` | Unicode-3.0 | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| zerotrie | 0.2.5 | `Unicode-3.0` | Unicode-3.0 | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| zerovec | 0.11.9 | `Unicode-3.0` | Unicode-3.0 | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |

<!-- end:kept-other -->

## Flags

### No GPL, LGPL or AGPL crate ships

The claim, and its scope: no linked or build-time crate declares a
licence expression whose only options are GPL-family licences. It rests
on declared crate licences; licence headers of individual files inside
crates were not audited, except for the files named in this document.
The allow-list of `deny.toml` holds no GPL, LGPL or AGPL identifier, so
`cargo deny check licenses` fails for a crate that offers nothing else.
Crates of the six targets whose expression mentions one:

<!-- generated:gpl -->

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| self_cell | 1.3.0 | `Apache-2.0 OR GPL-2.0-only` | linked | all six | gpui_platform, oxc_codegen, oxc_semantic, oxc_transformer |

<!-- end:gpl -->

<!-- generated:gpl-lock -->

In `Cargo.lock` but in none of the six targets, crates that offer a GPL-family licence beside another: `r-efi` 5.3.0, `r-efi` 7.2.0.

<!-- end:gpl-lock -->

`self_cell` is reached through `cosmic-text`, GPUI's Linux text stack.
Its package holds `LICENSE-APACHE` and `LICENSE-GPLv2`; Open Record
relies on the Apache-2.0 option.

### Licences outside the allow-list

These identifiers appear only as alternatives next to an allow-listed
licence, which is why `check licenses` passes.

<!-- generated:outside -->

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| adler2 | 2.0.1 | `0BSD OR MIT OR Apache-2.0` | linked | all six | backtrace, gpui_platform, gpui_scheduler, image, +4 |
| aho-corasick | 1.1.5 | `Unlicense OR MIT` | linked | all six | regex, srt-protocol, tracing-subscriber |
| audio-codec-algorithms | 0.8.1 | `0BSD OR Apache-2.0` | linked | all six | rubato |
| aws-lc-sys | 0.48.0 | `ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0)` | linked | all six | str0m |
| byteorder | 1.5.1 | `Unlicense OR MIT` | linked | all six | glycin-ng-rav1d, gpui_platform, gpui_sum_tree, heapless, +2 |
| byteorder-lite | 0.1.0 | `Unlicense OR MIT` | linked | all six | gpui_platform, image, resvg |
| dunce | 1.0.5 | `CC0-1.0 OR MIT-0 OR Apache-2.0` | linked | Windows (build on Linux, macOS) | direct, str0m |
| jiff | 0.2.46 | `Unlicense OR MIT` | linked | all six | direct |
| jiff-core | 0.1.8 | `Unlicense OR MIT` | linked | all six | jiff |
| jiff-static | 0.2.46 | `Unlicense OR MIT` | not built | all six | jiff |
| jiff-tzdb | 0.1.10 | `Unlicense OR MIT` | linked | Windows | jiff |
| jiff-tzdb-platform | 0.1.3 | `Unlicense OR MIT` | linked | Windows | jiff |
| memchr | 2.8.4 | `Unlicense OR MIT` | linked | all six | ashpd, backtrace, futures, gpui_http_client, +23 |
| ryu | 1.0.23 | `Apache-2.0 OR BSL-1.0` | linked | all six | gpui_http_client, gpui_platform |
| same-file | 1.0.6 | `Unlicense/MIT` | linked | Linux, macOS | gpui_platform |
| self_cell | 1.3.0 | `Apache-2.0 OR GPL-2.0-only` | linked | all six | gpui_platform, oxc_codegen, oxc_semantic, oxc_transformer |
| streaming-stats | 0.2.3 | `Unlicense/MIT` | linked | all six | srt-protocol |
| termcolor | 1.4.1 | `Unlicense OR MIT` | linked | all six | wasmtime |
| walkdir | 2.5.1 | `Unlicense/MIT` | linked | Linux, macOS | gpui_platform |
| winapi-util | 0.1.11 | `Unlicense OR MIT` | linked | Windows | wasmtime |

<!-- end:outside -->

### MPL-2.0: file-level copyleft

<!-- generated:mpl -->

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| cbindgen | 0.28.0 | `MPL-2.0` | build (native macOS host) | macOS | gpui_platform_apple |
| option-ext | 0.2.0 | `MPL-2.0` | linked | all six | dirs, gpui_platform |

<!-- end:mpl -->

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

Crates that keep Apache-2.0 whatever the choice among their alternatives
(proc-macros and build crates run at build time and do not ship):

<!-- generated:apache -->

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| audio-codec-algorithms | 0.8.1 | `0BSD OR Apache-2.0` | linked | all six | rubato |
| aws-lc-sys | 0.48.0 | `ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0)` | linked | all six | str0m |
| borsh-derive | 1.8.1 | `Apache-2.0` | not built | all six | borsh |
| ciborium | 0.2.2 | `Apache-2.0` | not built | all six | criterion |
| ciborium-io | 0.2.2 | `Apache-2.0` | not built | all six | ciborium, ciborium-ll |
| ciborium-ll | 0.2.2 | `Apache-2.0` | not built | all six | ciborium |
| codespan-reporting | 0.13.1 | `Apache-2.0` | linked | all six | gpui_platform, naga, wgpu |
| cranelift-assembler-x64 | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-assembler-x64-meta | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | build | all six | wasmtime |
| cranelift-bforest | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-bitset | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-codegen | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-codegen-meta | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | build | all six | wasmtime |
| cranelift-codegen-shared | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-control | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-entity | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-frontend | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-isle | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | build | all six | wasmtime |
| cranelift-native | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-srcgen | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | build | all six | wasmtime |
| flagset | 0.4.7 | `Apache-2.0` | linked | all six | str0m |
| gethostname | 1.1.0 | `Apache-2.0` | linked | Linux | gpui_platform, x11rb |
| gpui | 0.3.0 | `Apache-2.0` | not built | all six | gpui_platform, gpui_platform_apple, gpui_platform_linux, gpui_platform_macos, +5 |
| gpui-macros | 0.3.0 | `Apache-2.0` | proc-macro | all six | direct |
| gpui_bench_metrics | 0.3.0 | `Apache-2.0` | not built | all six | gpui |
| gpui_derive_refineable | 0.3.0 | `Apache-2.0` | proc-macro | all six | gpui_refineable |
| gpui_http_client | 0.3.0 | `Apache-2.0` | linked | all six | direct, gpui_platform |
| gpui_platform | 0.3.0 | `Apache-2.0` | linked | all six | direct |
| gpui_platform_apple | 0.3.0 | `Apache-2.0` | linked | macOS | gpui_platform |
| gpui_platform_linux | 0.3.0 | `Apache-2.0` | linked | Linux | gpui_platform |
| gpui_platform_macos | 0.3.0 | `Apache-2.0` | linked | macOS | gpui_platform |
| gpui_platform_windows | 0.3.0 | `Apache-2.0` | not built | Windows | gpui_platform |
| gpui_refineable | 0.3.0 | `Apache-2.0` | linked | all six | direct |
| gpui_renderer_d3d11 | 0.3.0 | `Apache-2.0` | not built | Windows | gpui_platform_windows |
| gpui_renderer_wgpu | 0.3.0 | `Apache-2.0` | linked | Linux | gpui_platform |
| gpui_scheduler | 0.3.0 | `Apache-2.0` | linked | all six | direct, gpui_platform |
| gpui_shared_string | 0.3.0 | `Apache-2.0` | linked | all six | direct |
| gpui_sum_tree | 0.3.0 | `Apache-2.0` | linked | all six | direct |
| gpui_util | 0.3.0 | `Apache-2.0` | linked | all six | direct, gpui_platform |
| pulley-interpreter | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| pulley-macros | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | proc-macro | all six | wasmtime |
| regalloc2 | 0.15.4 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| ring | 0.17.14 | `Apache-2.0 AND ISC` | linked | all six | direct, rustls, rustls-platform-verifier, ureq |
| ryu | 1.0.23 | `Apache-2.0 OR BSL-1.0` | linked | all six | gpui_http_client, gpui_platform |
| self_cell | 1.3.0 | `Apache-2.0 OR GPL-2.0-only` | linked | all six | gpui_platform, oxc_codegen, oxc_semantic, oxc_transformer |
| spirv | 0.4.0+sdk-1.4.341.0 | `Apache-2.0` | linked | Linux | gpui_platform, naga, wgpu |
| srt-protocol | 0.5.1 | `Apache-2.0` | linked | all six | direct |
| target-lexicon | 0.13.6 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| unicode-linebreak | 0.1.5 | `Apache-2.0` | linked | Linux | gpui_platform |
| wasmtime | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | direct |
| wasmtime-environ | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| wasmtime-internal-component-macro | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | proc-macro | all six | wasmtime |
| wasmtime-internal-component-util | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| wasmtime-internal-core | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| wasmtime-internal-cranelift | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| wasmtime-internal-fiber | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | not built | all six | wasmtime |
| wasmtime-internal-jit-debug | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | not built | all six | wasmtime |
| wasmtime-internal-jit-icache-coherence | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| wasmtime-internal-unwinder | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| wasmtime-internal-versioned-export-macros | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | proc-macro | all six | wasmtime |
| wasmtime-internal-wit-bindgen | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | build | all six | wasmtime |

<!-- end:apache -->

- **What Apache-2.0 §4 asks** for a redistribution in object form (text
  read from `gpui`'s `LICENSE-APACHE`): give recipients a copy of the
  licence (a); mark modified files (b); keep copyright, patent, trademark
  and attribution notices in source form (c); and, if the work ships a
  `NOTICE` file, include its attribution notices in the distribution (d).
- **Patent grant:** Apache-2.0 §3 grants a patent licence from each
  contributor and ends it for anyone who sues claiming the work
  infringes. It does not cover codec patents of third parties
  ([codec analysis](codec-patents-and-redistribution.md)).

<!-- generated:notice-files -->

Linked crates whose crates.io package has a file named `NOTICE…` at its root: none.

<!-- end:notice-files -->

Open Record's own `NOTICE` carries GPUI's attribution (ADR-0004).

### Unicode-3.0, CC0-1.0 and Zlib

**Unicode-3.0** (text read from `icu_properties`' `LICENSE`): the
copyright and permission notice must appear with all copies of the data
files or software, or in associated documentation.

<!-- generated:unicode -->

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| icu_collections | 2.4.0 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| icu_locale_core | 2.4.0 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| icu_locale_fallback | 2.4.0 | `Unicode-3.0` | linked | all six | icu_segmenter, oxc_codegen, oxc_diagnostics, oxc_parser, +2 |
| icu_locale_fallback_data | 2.4.0 | `Unicode-3.0` | linked | all six | icu_segmenter, oxc_codegen, oxc_diagnostics, oxc_parser, +2 |
| icu_normalizer | 2.4.0 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, srt-protocol, url |
| icu_normalizer_data | 2.4.0 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, srt-protocol, url |
| icu_properties | 2.4.0 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, srt-protocol, url |
| icu_properties_data | 2.4.0 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, srt-protocol, url |
| icu_provider | 2.4.0 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| icu_segmenter | 2.4.0 | `Unicode-3.0` | linked | all six | direct, oxc_codegen, oxc_diagnostics, oxc_parser, +2 |
| icu_segmenter_data | 2.4.0 | `Unicode-3.0` | linked | all six | icu_segmenter, oxc_codegen, oxc_diagnostics, oxc_parser, +2 |
| litemap | 0.8.3 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| potential_utf | 0.1.6 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| tinystr | 0.8.5 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| unicode-id-start | 1.5.0 | `(MIT OR Apache-2.0) AND Unicode-3.0` | linked | all six | oxc_codegen, oxc_parser, oxc_semantic, oxc_transformer |
| unicode-ident | 1.0.27 | `(MIT OR Apache-2.0) AND Unicode-3.0` | linked | all six | ashpd, gpui_platform, naga, wgpu, +2 |
| writeable | 0.6.4 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| yoke | 0.8.4 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| yoke-derive | 0.8.4 | `Unicode-3.0` | proc-macro | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| zerofrom | 0.1.8 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| zerofrom-derive | 0.1.8 | `Unicode-3.0` | proc-macro | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| zerotrie | 0.2.5 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| zerovec | 0.11.9 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| zerovec-derive | 0.11.7 | `Unicode-3.0` | proc-macro | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |

<!-- end:unicode -->

**CC0-1.0** (text read from `tiny-keccak`'s `LICENSE`): no notice is
required, but §4(a) states that no patent rights of the affirmer are
waived or licensed.

<!-- generated:cc0 -->

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| dunce | 1.0.5 | `CC0-1.0 OR MIT-0 OR Apache-2.0` | linked | Windows (build on Linux, macOS) | direct, str0m |
| imgref | 1.12.3 | `CC0-1.0 OR Apache-2.0` | not built | all six | loop9, ravif |
| tiny-keccak | 2.0.2 | `CC0-1.0` | build | Linux | gpui_platform |
| to_method | 1.1.0 | `CC0-1.0` | linked | Linux, macOS (dev on Windows) | glycin-ng-rav1d |

<!-- end:cc0 -->

**Zlib** (text read from `foldhash`'s `LICENSE`): altered source versions
must be marked, the notice may not be removed from source distributions,
and an acknowledgement in product documentation is appreciated but not
required.

<!-- generated:zlib -->

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| bytemuck | 1.25.2 | `Zlib OR Apache-2.0 OR MIT` | linked | all six | gpui_platform, image, naga, nanomp3, +6 |
| bytemuck_derive | 1.12.1 | `Zlib OR Apache-2.0 OR MIT` | proc-macro | all six | gpui_platform, image, naga, nanomp3, +6 |
| dispatch2 | 0.3.1 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct, gpui_platform, objc2-app-kit, objc2-av-foundation, +7 |
| foldhash | 0.2.0 | `Zlib` | linked | all six | accesskit_windows, gpui_http_client, gpui_platform, gpui_shared_string, +16 |
| glow | 0.18.0 | `MIT OR Apache-2.0 OR Zlib` | linked | Linux | gpui_platform, wgpu |
| macro_rules_attribute | 0.2.3 | `Apache-2.0 OR MIT OR Zlib` | linked | Linux, macOS | gpui_platform, wgpu |
| macro_rules_attribute-proc_macro | 0.2.3 | `Apache-2.0 OR MIT OR Zlib` | proc-macro | Linux, macOS | gpui_platform, wgpu |
| maybe-dangling | 0.1.2 | `Zlib OR MIT OR Apache-2.0` | linked | all six | mlua |
| miniz_oxide | 0.8.9 | `MIT OR Zlib OR Apache-2.0` | linked | all six | gpui_platform, image, png, resvg |
| miniz_oxide | 0.9.1 | `MIT OR Zlib OR Apache-2.0` | linked | all six | backtrace, gpui_platform, gpui_scheduler, image, +4 |
| objc2-app-kit | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct, gpui_platform, objc2-web-kit |
| objc2-audio-toolbox | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct |
| objc2-av-foundation | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct |
| objc2-avf-audio | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct |
| objc2-core-audio | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct |
| objc2-core-audio-types | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct, objc2-audio-toolbox, objc2-core-audio |
| objc2-core-foundation | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct, gpui_platform, objc2-app-kit, objc2-audio-toolbox, +13 |
| objc2-core-graphics | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct, gpui_platform, objc2-app-kit, objc2-screen-capture-kit, +2 |
| objc2-core-media | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct, objc2-av-foundation, objc2-screen-capture-kit, objc2-video-toolbox |
| objc2-core-text | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| objc2-core-video | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct, gpui_platform, objc2-av-foundation, objc2-core-media, +2 |
| objc2-io-surface | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | not built | macOS | objc2-core-graphics, objc2-core-video |
| objc2-metal | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct, gpui_platform, objc2-app-kit, objc2-av-foundation, +6 |
| objc2-quartz-core | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform, objc2-app-kit, objc2-web-kit, wgpu |
| objc2-screen-capture-kit | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct |
| objc2-security | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| objc2-uniform-type-identifiers | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform, objc2-app-kit, objc2-web-kit |
| objc2-user-notifications | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct, gpui_platform |
| objc2-video-toolbox | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct |
| objc2-web-kit | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct |
| raw-window-handle | 0.6.2 | `MIT OR Apache-2.0 OR Zlib` | linked | all six | direct, gpui_platform, wgpu |
| slotmap | 1.1.1 | `Zlib` | linked | all six | direct, gpui_platform, resvg, taffy, +1 |
| tinyvec | 1.13.3 | `Zlib OR Apache-2.0 OR MIT` | linked | all six | gpui_platform, resvg, usvg |
| visibility | 0.1.1 | `Zlib OR MIT OR Apache-2.0` | proc-macro | all six | rubato |
| wide | 1.8.0 | `Zlib OR Apache-2.0 OR MIT` | linked | Linux, macOS (dev on Windows) | nanomp3 |
| xkeysym | 0.2.1 | `MIT OR Apache-2.0 OR Zlib` | linked | Linux | gpui_platform |
| zlib-rs | 0.6.9 | `Zlib` | not built | all six | flate2 |
| zune-core | 0.5.4 | `MIT OR Apache-2.0 OR Zlib` | linked | all six | gpui_platform, image, resvg |
| zune-inflate | 0.2.54 | `MIT OR Apache-2.0 OR Zlib` | linked | all six | gpui_platform, image |
| zune-jpeg | 0.5.15 | `MIT OR Apache-2.0 OR Zlib` | linked | all six | gpui_platform, image, resvg |

<!-- end:zlib -->

### ring

`ring` 0.17.14 is linked on all six targets through `rustls`
(`openrecord-streaming`, RTMPS, ADR-0023; the update check, ADR-0036). It
declares `Apache-2.0 AND ISC`, and both apply. Its `LICENSE` (read from
the package) says new code is under an ISC-style licence
(`LICENSE-other-bits`), code taken from BoringSSL is under Apache-2.0
(`LICENSE-BoringSSL`), some BoringSSL code is under ISC, and a polyfill
taken from `once_cell` is under MIT or Apache-2.0; `third_party/fiat`
carries Apache-2.0. The package has no `NOTICE` file. On our reading, a
binary distribution therefore needs the ISC notice and the Apache-2.0
text.

### AND and WITH expressions

<!-- generated:and-with -->

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| aws-lc-rs | 1.20.0 | `ISC AND (Apache-2.0 OR ISC)` | linked | all six | str0m |
| aws-lc-sys | 0.48.0 | `ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0)` | linked | all six | str0m |
| cranelift-assembler-x64 | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-assembler-x64-meta | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | build | all six | wasmtime |
| cranelift-bforest | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-bitset | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-codegen | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-codegen-meta | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | build | all six | wasmtime |
| cranelift-codegen-shared | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-control | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-entity | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-frontend | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-isle | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | build | all six | wasmtime |
| cranelift-native | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-srcgen | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | build | all six | wasmtime |
| encoding_rs | 0.8.44 | `(Apache-2.0 OR MIT) AND BSD-3-Clause` | linked | all six | gpui_platform, wasmtime |
| linux-raw-sys | 0.12.1 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | linked | Linux | async-io, fs4, gpui_platform, rustix, +3 |
| pulley-interpreter | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| pulley-macros | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | proc-macro | all six | wasmtime |
| regalloc2 | 0.15.4 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| ring | 0.17.14 | `Apache-2.0 AND ISC` | linked | all six | direct, rustls, rustls-platform-verifier, ureq |
| rustix | 1.1.6 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | linked | Linux, macOS | direct, async-io, fs4, gpui_platform, +3 |
| target-lexicon | 0.13.6 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| unicode-id-start | 1.5.0 | `(MIT OR Apache-2.0) AND Unicode-3.0` | linked | all six | oxc_codegen, oxc_parser, oxc_semantic, oxc_transformer |
| unicode-ident | 1.0.27 | `(MIT OR Apache-2.0) AND Unicode-3.0` | linked | all six | ashpd, gpui_platform, naga, wgpu, +2 |
| wasm-encoder | 0.254.2 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | linked | all six | wasmtime |
| wasm-metadata | 0.254.2 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | build | all six | wasmtime |
| wasmparser | 0.254.2 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | linked | all six | wasmtime |
| wasmprinter | 0.254.2 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | linked | all six | wasmtime |
| wasmtime | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | direct |
| wasmtime-environ | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| wasmtime-internal-component-macro | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | proc-macro | all six | wasmtime |
| wasmtime-internal-component-util | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| wasmtime-internal-core | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| wasmtime-internal-cranelift | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| wasmtime-internal-fiber | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | not built | all six | wasmtime |
| wasmtime-internal-jit-debug | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | not built | all six | wasmtime |
| wasmtime-internal-jit-icache-coherence | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| wasmtime-internal-unwinder | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| wasmtime-internal-versioned-export-macros | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | proc-macro | all six | wasmtime |
| wasmtime-internal-wit-bindgen | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | build | all six | wasmtime |
| wast | 254.0.2 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | dev | all six | wat |
| wat | 1.254.2 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | dev | all six | direct |
| wit-component | 0.254.2 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | build | all six | wasmtime |
| wit-parser | 0.254.2 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | build | all six | wasmtime |

<!-- end:and-with -->

- **`Apache-2.0 WITH LLVM-exception`** is the licence of wasmtime and its
  crates (ADR-0311). The exception drops Apache-2.0's notice duties for
  code a compiler embeds in a program; wasmtime itself is linked, so its
  licence text ships with the notices like the others.
- **`aws-lc-sys`** (through `str0m`, WHIP, ADR-0312) compiles the C and
  assembly of AWS-LC, a fork of BoringSSL. Its `LICENSE` keeps ISC,
  Apache-2.0, MIT and BSD-3-Clause parts side by side, as it declares; all
  are in the allow-list.
- `encoding_rs`: its `COPYRIGHT` file says the code
  is Apache-2.0 or MIT and that data derived from the WHATWG Encoding
  Standard is under BSD-3-Clause (`LICENSE-WHATWG`); both notices apply.
- `unicode-ident` is linked on Linux, through `naga` and the D-Bus crates,
  and keeps its Unicode-3.0 part.
- `ring`: see above.

### Old `/` separators

cargo-deny reads `/` as `OR`. These crates need no action, but an SBOM
tool that requires strict SPDX expressions may reject them.

<!-- generated:slash -->

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| arraydeque | 0.5.1 | `MIT/Apache-2.0` | linked | all six | srt-protocol |
| asn1-rs-impl | 0.2.0 | `MIT/Apache-2.0` | not built | all six | asn1-rs |
| assert_matches | 1.5.0 | `MIT/Apache-2.0` | linked | Linux, macOS (dev on Windows) | glycin-ng-rav1d |
| atomic | 0.5.3 | `Apache-2.0/MIT` | dev | all six | postage |
| atomig | 0.4.3 | `MIT/Apache-2.0` | linked | Linux, macOS (dev on Windows) | glycin-ng-rav1d |
| atomig-macro | 0.4.0 | `MIT/Apache-2.0` | proc-macro | Linux, macOS (dev on Windows) | glycin-ng-rav1d |
| bitstream-io | 4.10.0 | `MIT/Apache-2.0` | linked | all six | rav1e |
| bytecount | 0.6.9 | `Apache-2.0/MIT` | linked | all six | oxc_codegen, oxc_diagnostics, oxc_parser, oxc_semantic, +1 |
| core_detect | 1.0.0 | `MIT/Apache-2.0` | linked | Windows x64, Linux x64, macOS x64 (dev on Windows arm64, Linux arm64, macOS arm64) | gpui_platform, wasmtime |
| downcast-rs | 1.2.1 | `MIT/Apache-2.0` | linked | Linux | gpui_platform |
| etagere | 0.2.15 | `MIT/Apache-2.0` | linked | all six | direct, gpui_platform |
| float-ord | 0.3.2 | `MIT / Apache-2.0` | linked | Linux, macOS | gpui_platform |
| flume | 0.12.0 | `Apache-2.0/MIT` | linked | all six | gpui_platform, gpui_scheduler |
| fnv | 1.0.7 | `Apache-2.0 / MIT` | linked | all six | wasmtime |
| foreign-types | 0.5.0 | `MIT/Apache-2.0` | linked | macOS | gpui_platform |
| foreign-types-macros | 0.2.4 | `MIT/Apache-2.0` | proc-macro | macOS | gpui_platform |
| foreign-types-shared | 0.3.1 | `MIT/Apache-2.0` | linked | macOS | gpui_platform |
| id-arena | 2.3.0 | `MIT/Apache-2.0` | build | all six | wasmtime |
| khronos-egl | 6.0.0 | `MIT/Apache-2.0` | linked | Linux | gpui_platform, wgpu |
| minimal-lexical | 0.2.1 | `MIT/Apache-2.0` | not built | all six | nom |
| num-bigint-dig | 0.9.1 | `MIT/Apache-2.0` | linked | Linux | gpui_platform |
| opus2 | 0.4.0 | `MIT/Apache-2.0` | linked | all six | direct |
| page_size | 0.6.0 | `MIT/Apache-2.0` | not built | all six | criterion |
| pathfinder_geometry | 0.5.1 | `MIT/Apache-2.0` | linked | Linux, macOS | gpui_platform |
| pollster | 0.2.5 | `Apache-2.0/MIT` | dev | all six | postage |
| pollster | 0.4.0 | `Apache-2.0/MIT` | linked | all six | direct |
| qoi | 0.4.1 | `MIT/Apache-2.0` | linked | all six | gpui_platform, image |
| quick-error | 1.2.3 | `MIT/Apache-2.0` | dev | all six | proptest |
| quick-error | 2.0.1 | `MIT/Apache-2.0` | linked | all six | gpui_platform, image, resvg |
| rangemap | 1.9.0 | `MIT/Apache-2.0` | linked | Linux | gpui_platform |
| rustc-demangle | 0.1.28 | `MIT/Apache-2.0` | linked | all six | backtrace, gpui_platform, gpui_scheduler |
| rustc-hash | 1.1.0 | `Apache-2.0/MIT` | linked | all six | gpui_platform, naga, wgpu |
| rusticata-macros | 4.1.0 | `MIT/Apache-2.0` | not built | all six | asn1-rs, der-parser, x509-parser |
| rusty-fork | 0.3.1 | `MIT/Apache-2.0` | dev | all six | proptest |
| same-file | 1.0.6 | `Unlicense/MIT` | linked | Linux, macOS | gpui_platform |
| scoped-tls | 1.0.1 | `MIT/Apache-2.0` | linked | Linux | gpui_platform |
| serde_urlencoded | 0.7.1 | `MIT/Apache-2.0` | linked | all six | gpui_http_client, gpui_platform |
| streaming-stats | 0.2.3 | `Unlicense/MIT` | linked | all six | srt-protocol |
| svg_fmt | 0.4.5 | `MIT/Apache-2.0` | linked | all six | etagere, gpui_platform |
| unicode-vo | 0.1.0 | `MIT/Apache-2.0` | linked | all six | resvg, usvg |
| version_check | 0.9.5 | `MIT/Apache-2.0` | build | all six | gpui_platform, resvg, slotmap, srt-protocol, +4 |
| wait-timeout | 0.2.1 | `MIT/Apache-2.0` | dev | all six | proptest |
| walkdir | 2.5.1 | `Unlicense/MIT` | linked | Linux, macOS | gpui_platform |
| winapi | 0.3.9 | `MIT/Apache-2.0` | not built | Windows | ntapi, page_size |

<!-- end:slash -->

### Several versions of the windows crates

<!-- generated:windows -->

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| windows | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | direct |
| windows | 0.57.0 | `MIT OR Apache-2.0` | not built | Windows | sysinfo |
| windows | 0.61.3 | `MIT OR Apache-2.0` | not built | Windows | windows-capture, zed-scap |
| windows | 0.62.2 | `MIT OR Apache-2.0` | linked | Windows | direct, accesskit_windows |
| windows-core | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | direct, windows |
| windows-core | 0.57.0 | `MIT OR Apache-2.0` | not built | Windows | windows |
| windows-core | 0.61.2 | `MIT OR Apache-2.0` | not built | Windows | windows, windows-collections, windows-future, windows-numerics |
| windows-core | 0.62.2 | `MIT OR Apache-2.0` | linked | Windows | direct, accesskit_windows, windows, windows-numerics |
| windows-sys | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | direct, dirs, fs4 |
| windows-sys | 0.52.0 | `MIT OR Apache-2.0` | linked | Windows arm64 | ring, rustls, rustls-platform-verifier, ureq |
| windows-sys | 0.61.2 | `MIT OR Apache-2.0` | linked | Windows | rustls-platform-verifier, tracing-subscriber, ureq, wasmtime, +1 |
| windows-targets | 0.52.6 | `MIT OR Apache-2.0` | linked | Windows arm64 | ring, rustls, rustls-platform-verifier, ureq |

<!-- end:windows -->

- `windows` 0.101.0 is Open Record's own, one version for every crate that
  shares Direct3D 11 objects (ADR-0017); 0.62.2 is GPUI's. COM wrappers
  of the two are distinct types, so GPUI's Direct3D objects and Open
  Record's cannot be passed to each other directly.
- 0.57.0 and 0.61.3 are never built: they come with GPUI's optional
  `zed-scap`.

### Direct dependencies of the shipped crates

<!-- generated:direct -->

| Direct dependency | Version | Licence | Declared by | Targets | Linked crates reached through it | Only through it |
|---|---|---|---|---|---:|---:|
| accesskit | 0.24.1 | `MIT OR Apache-2.0` | `gpui`, `gpui_platform_windows` | all six | 8 | 0 |
| accesskit_windows | 0.34.0 | `MIT OR Apache-2.0` | `gpui_platform_windows` | Windows | 21 | 1 |
| anyhow | 1.0.105 | `MIT OR Apache-2.0` | `gpui`, `gpui_platform_windows`, `gpui_renderer_d3d11` | all six | 1 | 0 |
| apple-native-keyring-store | 1.0.3 | `MIT OR Apache-2.0` | `openrecord-storage` | macOS | 10 | 1 |
| ashpd | 0.14.3 | `MIT` | `openrecord-capture`, `openrecord-platform` | Linux | 35 | 0 |
| async-channel | 2.5.0 | `Apache-2.0 OR MIT` | `gpui` | all six | 8 | 0 |
| async-io | 2.6.0 | `Apache-2.0 OR MIT` | `openrecord-platform` | Linux | 15 | 0 |
| async-task | 4.8.0 | `Apache-2.0 OR MIT` | `gpui` | all six | 1 | 0 |
| backtrace | 0.3.77 | `MIT OR Apache-2.0` | `gpui` | all six | 12 | 0 |
| base64 | 0.23.1 | `MIT OR Apache-2.0` | `openrecord-platform` | all six | 1 | 0 |
| bitflags | 2.13.2 | `MIT OR Apache-2.0` | `gpui` | all six | 1 | 0 |
| block2 | 0.6.2 | `MIT` | `openrecord-audio-devices`, `openrecord-capture`, `openrecord-platform` | macOS | 3 | 0 |
| bytes | 1.12.2 | `MIT` | `openrecord-application`, `openrecord-audio-codecs`, `openrecord-capture`, `openrecord-encoding`, `openrecord-muxing`, `openrecord-nvenc`, `openrecord-streaming` | all six | 1 | 0 |
| crc32fast | 1.5.6 | `MIT OR Apache-2.0` | `openrecord-recovery` | all six | 2 | 0 |
| crossbeam-channel | 0.5.17 | `MIT OR Apache-2.0` | `openrecord-application`, `openrecord-audio`, `openrecord-audio-devices`, `openrecord-capture`, `openrecord-virtual-camera` | all six | 2 | 1 |
| derive_more | 2.1.1 | `MIT` | `gpui` | all six | 1 | 1 |
| dirs | 6.0.0 | `MIT OR Apache-2.0` | `openrecord-platform`, `openrecord-storage` | all six | 6 | 0 |
| dispatch2 | 0.3.1 | `Zlib OR Apache-2.0 OR MIT` | `openrecord-capture`, `openrecord-platform` | macOS | 5 | 0 |
| dunce | 1.0.5 | `CC0-1.0 OR MIT-0 OR Apache-2.0` | `gpui_platform_windows` | Windows (build on Linux, macOS) | 1 | 1 |
| etagere | 0.2.15 | `MIT/Apache-2.0` | `gpui`, `gpui_renderer_d3d11` | all six | 5 | 0 |
| fs4 | 1.1.1 | `MIT OR Apache-2.0` | `openrecord-recovery`, `openrecord-storage` | all six | 8 | 1 |
| futures | 0.3.34 | `MIT OR Apache-2.0` | `gpui`, `gpui_platform_windows`, `openrecord-application`, `openrecord-capture`, `openrecord-desktop`, `openrecord-platform` | all six | 11 | 0 |
| glycin-ng-rav1d | 1.1.1 | `BSD-2-Clause` | `openrecord-capture` | Linux, macOS (dev on Windows) | 27 | 9 |
| gpui_http_client | 0.3.0 | `Apache-2.0` | `gpui` | all six | 59 | 0 |
| gpui_platform | 0.3.0 | `Apache-2.0` | `openrecord-ui` | all six | 357 | 82 |
| gpui_refineable | 0.3.0 | `Apache-2.0` | `gpui` | all six | 1 | 1 |
| gpui_scheduler | 0.3.0 | `Apache-2.0` | `gpui`, `gpui_platform_windows` | all six | 40 | 0 |
| gpui_shared_string | 0.3.0 | `Apache-2.0` | `gpui` | all six | 16 | 1 |
| gpui_sum_tree | 0.3.0 | `Apache-2.0` | `gpui` | all six | 11 | 1 |
| gpui_util | 0.3.0 | `Apache-2.0` | `gpui`, `gpui_platform_windows`, `gpui_renderer_d3d11` | all six | 6 | 1 |
| heapless | 0.9.4 | `MIT OR Apache-2.0` | `gpui` | all six | 4 | 0 |
| icu_segmenter | 2.4.0 | `Unicode-3.0` | `gpui` | all six | 21 | 0 |
| image | 0.25.10 | `MIT OR Apache-2.0` | `gpui`, `gpui_platform_windows`, `openrecord-capture`, `openrecord-ui` | all six | 44 | 0 |
| inventory | 0.3.25 | `MIT OR Apache-2.0` | `gpui` | all six | 1 | 1 |
| itertools | 0.14.0 | `MIT OR Apache-2.0` | `gpui`, `gpui_platform_windows`, `gpui_renderer_d3d11` | all six | 2 | 0 |
| jiff | 0.2.46 | `Unlicense OR MIT` | `gpui` | all six | 5 | 4 |
| keyring-core | 1.1.0 | `MIT OR Apache-2.0` | `openrecord-storage` | all six | 3 | 0 |
| libc | 0.2.191 | `MIT OR Apache-2.0` | `gpui`, `openrecord-audio-devices`, `openrecord-capture`, `openrecord-encoding`, `openrecord-platform`, `openrecord-telemetry`, `openrecord-virtual-camera` | all six | 1 | 0 |
| libloading | 0.8.9 | `ISC` | `openrecord-capture`, `openrecord-encoding`, `openrecord-nvenc`, `openrecord-platform` | Linux, macOS | 2 | 0 |
| log | 0.4.35 | `MIT OR Apache-2.0` | `gpui`, `gpui_platform_windows`, `gpui_renderer_d3d11` | all six | 2 | 0 |
| lyon_path | 1.0.19 | `MIT OR Apache-2.0` | `gpui` | all six | 6 | 2 |
| mach2 | 0.6.0 | `BSD-2-Clause OR MIT OR Apache-2.0` | `openrecord-platform` | macOS | 1 | 0 |
| mlua | 0.12.3 | `MIT` | `openrecord-plugin-scripts` | all six | 19 | 4 |
| naga | 31.0.1 | `MIT OR Apache-2.0` | `openrecord-gpu` | all six | 26 | 0 |
| nanomp3 | 0.2.0 | `MIT OR Apache-2.0` | `openrecord-capture` | Linux, macOS (dev on Windows) | 4 | 3 |
| num_cpus | 1.17.0 | `MIT OR Apache-2.0` | `gpui` | all six | 2 | 1 |
| objc2 | 0.6.5 | `MIT` | `openrecord-audio-devices`, `openrecord-capture`, `openrecord-platform` | macOS | 2 | 0 |
| objc2-app-kit | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | `openrecord-platform` | macOS | 13 | 0 |
| objc2-audio-toolbox | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | `openrecord-audio-codecs`, `openrecord-audio-devices` | macOS | 8 | 1 |
| objc2-av-foundation | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | `openrecord-capture` | macOS | 11 | 1 |
| objc2-avf-audio | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | `openrecord-platform` | macOS | 7 | 1 |
| objc2-core-audio | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | `openrecord-audio-devices` | macOS | 6 | 1 |
| objc2-core-audio-types | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | `openrecord-audio-codecs`, `openrecord-audio-devices` | macOS | 4 | 0 |
| objc2-core-foundation | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | `gpui`, `openrecord-audio-devices`, `openrecord-capture`, `openrecord-encoding`, `openrecord-platform` | macOS | 4 | 0 |
| objc2-core-graphics | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | `openrecord-capture`, `openrecord-platform` | macOS | 6 | 0 |
| objc2-core-media | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | `openrecord-capture`, `openrecord-encoding` | macOS | 10 | 0 |
| objc2-core-video | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | `gpui`, `openrecord-capture`, `openrecord-encoding` | macOS | 9 | 0 |
| objc2-foundation | 0.3.2 | `MIT` | `openrecord-audio-devices`, `openrecord-capture`, `openrecord-platform` | macOS | 6 | 0 |
| objc2-metal | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | `openrecord-capture` | macOS | 8 | 0 |
| objc2-screen-capture-kit | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | `openrecord-capture` | macOS | 13 | 1 |
| objc2-user-notifications | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | `openrecord-platform` | macOS | 7 | 0 |
| objc2-video-toolbox | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | `openrecord-capture`, `openrecord-encoding` | macOS | 11 | 1 |
| objc2-web-kit | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | `openrecord-platform` | macOS | 14 | 1 |
| opus2 | 0.4.0 | `MIT/Apache-2.0` | `openrecord-audio-codecs`, `openrecord-capture` | all six | 2 | 2 |
| oxc_allocator | 0.165.1 | `MIT` | `openrecord-cli` | all six | 8 | 0 |
| oxc_codegen | 0.165.1 | `MIT` | `openrecord-cli` | all six | 69 | 1 |
| oxc_diagnostics | 0.165.1 | `MIT` | `openrecord-cli` | all six | 41 | 0 |
| oxc_parser | 0.165.1 | `MIT` | `openrecord-cli` | all six | 66 | 1 |
| oxc_semantic | 0.165.1 | `MIT` | `openrecord-cli` | all six | 68 | 0 |
| oxc_span | 0.165.1 | `MIT` | `openrecord-cli` | all six | 10 | 0 |
| oxc_transformer | 0.165.1 | `MIT` | `openrecord-cli` | all six | 83 | 5 |
| oxideav-aac | 0.2.0 | `MIT` | `openrecord-audio-codecs`, `openrecord-capture` | Linux, macOS (dev on Windows) | 14 | 1 |
| oxideav-core | 0.1.45 | `MIT` | `openrecord-capture` | Linux, macOS (dev on Windows) | 13 | 0 |
| parking | 2.2.1 | `Apache-2.0 OR MIT` | `gpui` | all six | 1 | 0 |
| parking_lot | 0.12.5 | `MIT OR Apache-2.0` | `gpui`, `gpui_platform_windows`, `gpui_renderer_d3d11` | all six | 10 | 0 |
| pin-project | 1.2.0 | `Apache-2.0 OR MIT` | `gpui` | all six | 1 | 1 |
| png | 0.18.1 | `MIT OR Apache-2.0` | `openrecord-platform` | all six | 10 | 0 |
| pollster | 0.4.0 | `Apache-2.0/MIT` | `gpui`, `openrecord-gpu` | all six | 1 | 1 |
| profiling | 1.0.18 | `MIT OR Apache-2.0` | `gpui` | all six | 1 | 0 |
| pulseaudio | 0.3.2 | `MIT` | `openrecord-audio-devices`, `openrecord-platform` | Linux | 21 | 2 |
| rand | 0.9.5 | `MIT OR Apache-2.0` | `gpui`, `gpui_platform_windows` | all six | 8 | 0 |
| rav1e | 0.8.1 | `BSD-2-Clause` | `openrecord-encoding` | all six | 36 | 13 |
| raw-window-handle | 0.6.2 | `MIT OR Apache-2.0 OR Zlib` | `gpui`, `gpui_platform_windows`, `openrecord-ui` | all six | 1 | 0 |
| regex | 1.13.2 | `MIT OR Apache-2.0` | `gpui` | all six | 5 | 0 |
| resvg | 0.49.0 | `Apache-2.0 OR MIT` | `gpui`, `openrecord-compositor` | all six | 58 | 3 |
| ring | 0.17.14 | `Apache-2.0 AND ISC` | `openrecord-plugins`, `openrecord-updates` | all six | 8 | 0 |
| rquickjs | 0.15.0 | `MIT` | `openrecord-plugin-scripts` | all six | 9 | 4 |
| rtrb | 0.4.1 | `MIT OR Apache-2.0` | `openrecord-audio` | all six | 1 | 1 |
| rubato | 5.1.1 | `MIT OR Apache-2.0` | `openrecord-audio` | all six | 9 | 6 |
| rustix | 1.1.6 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | `openrecord-audio-devices`, `openrecord-platform`, `openrecord-plugins`, `openrecord-storage` | Linux, macOS | 5 | 0 |
| rustls | 0.23.49 | `Apache-2.0 OR ISC OR MIT` | `openrecord-capture`, `openrecord-streaming`, `openrecord-updates` | all six | 16 | 0 |
| rustls-platform-verifier | 0.7.1 | `MIT OR Apache-2.0` | `openrecord-streaming` | all six | 26 | 0 |
| schemars | 1.2.3 | `MIT` | `gpui` | all six | 14 | 0 |
| seahash | 4.1.0 | `MIT` | `gpui` | all six | 1 | 1 |
| serde | 1.0.230 | `MIT OR Apache-2.0` | `gpui`, `openrecord-platform`, `openrecord-plugin-kit`, `openrecord-plugins`, `openrecord-recovery`, `openrecord-storage`, `openrecord-updates` | all six | 2 | 0 |
| serde_json | 1.0.157 | `MIT OR Apache-2.0` | `gpui`, `openrecord-cli`, `openrecord-platform`, `openrecord-plugin-kit`, `openrecord-plugin-scripts`, `openrecord-plugins`, `openrecord-recovery`, `openrecord-storage`, `openrecord-updates` | all six | 10 | 0 |
| slotmap | 1.1.1 | `Zlib` | `gpui` | all six | 1 | 0 |
| smallvec | 1.16.6 | `MIT OR Apache-2.0` | `gpui`, `gpui_platform_windows` | all six | 3 | 0 |
| spin | 0.10.1 | `MIT` | `gpui` | all six | 3 | 1 |
| srt-protocol | 0.5.1 | `Apache-2.0` | `openrecord-streaming` | all six | 78 | 21 |
| str0m | 0.26.0 | `MIT OR Apache-2.0` | `openrecord-streaming` | all six | 74 | 33 |
| strum | 0.28.0 | `MIT` | `gpui` | all six | 1 | 0 |
| taffy | 0.16.1 | `MIT` | `gpui` | all six | 6 | 1 |
| thiserror | 1.0.69 | `MIT OR Apache-2.0` | `openrecord-application`, `openrecord-capture`, `openrecord-domain`, `openrecord-gpu`, `openrecord-media-core`, `openrecord-plugin-kit`, `openrecord-plugin-scripts`, `openrecord-plugins`, `openrecord-storage` | all six | 1 | 0 |
| thiserror | 2.0.21 | `MIT OR Apache-2.0` | `gpui` | all six | 1 | 0 |
| tiny-skia-path | 0.12.0 | `BSD-3-Clause` | `gpui` | all six | 5 | 0 |
| tracing | 0.1.44 | `MIT` | `openrecord-application`, `openrecord-audio`, `openrecord-audio-codecs`, `openrecord-audio-devices`, `openrecord-capture`, `openrecord-compositor`, `openrecord-desktop`, `openrecord-encoding`, `openrecord-gpu`, `openrecord-muxing`, `openrecord-nvenc`, `openrecord-platform`, `openrecord-plugins`, `openrecord-recovery`, `openrecord-storage`, `openrecord-streaming`, `openrecord-telemetry`, `openrecord-ui`, `openrecord-updates`, `openrecord-virtual-camera` | all six | 5 | 0 |
| tracing-subscriber | 0.3.23 | `MIT` | `openrecord-desktop`, `openrecord-telemetry` | all six | 22 | 6 |
| ttf-parser | 0.25.1 | `MIT OR Apache-2.0` | `gpui` | all six | 3 | 0 |
| unicode-segmentation | 1.14.0 | `MIT OR Apache-2.0` | `gpui`, `openrecord-ui` | all six | 1 | 0 |
| ureq | 3.6.0 | `MIT OR Apache-2.0` | `openrecord-capture`, `openrecord-updates` | all six | 35 | 4 |
| url | 2.5.9 | `MIT OR Apache-2.0` | `gpui` | all six | 26 | 0 |
| usvg | 0.49.0 | `Apache-2.0 OR MIT` | `gpui` | all six | 44 | 0 |
| uuid | 1.29.3 | `Apache-2.0 OR MIT` | `gpui`, `gpui_platform_windows` | all six | 7 | 0 |
| waker-fn | 1.2.0 | `Apache-2.0 OR MIT` | `gpui` | all six | 1 | 1 |
| wasmtime | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | `openrecord-plugins` | all six | 76 | 32 |
| wgpu | 31.0.1 | `MIT OR Apache-2.0` | `openrecord-gpu` | Linux, macOS | 68 | 2 |
| windows | 0.101.0 | `MIT OR Apache-2.0` | `openrecord-audio-codecs`, `openrecord-audio-devices`, `openrecord-capture`, `openrecord-encoding`, `openrecord-gpu`, `openrecord-nvenc`, `openrecord-platform`, `openrecord-virtual-camera`, `openrecord-virtual-camera-source` | Windows | 11 | 7 |
| windows | 0.62.2 | `MIT OR Apache-2.0` | `gpui`, `gpui_platform_windows`, `gpui_renderer_d3d11` | Windows | 9 | 0 |
| windows-core | 0.101.0 | `MIT OR Apache-2.0` | `openrecord-audio-devices`, `openrecord-capture`, `openrecord-platform`, `openrecord-virtual-camera-source` | Windows | 4 | 0 |
| windows-core | 0.62.2 | `MIT OR Apache-2.0` | `gpui_platform_windows` | Windows | 4 | 0 |
| windows-native-keyring-store | 1.1.0 | `MIT OR Apache-2.0` | `openrecord-storage` | Windows | 8 | 1 |
| windows-numerics | 0.3.1 | `MIT OR Apache-2.0` | `gpui_platform_windows` | Windows | 5 | 0 |
| windows-registry | 0.6.1 | `MIT OR Apache-2.0` | `gpui_platform_windows` | Windows | 4 | 1 |
| windows-sys | 0.101.0 | `MIT OR Apache-2.0` | `openrecord-telemetry` | Windows | 2 | 0 |
| x11rb | 0.13.2 | `MIT OR Apache-2.0` | `openrecord-capture`, `openrecord-platform` | Linux | 9 | 0 |
| zbus | 6.11.0 | `MIT` | `openrecord-platform` | Linux | 28 | 0 |
| zbus-secret-service-keyring-store | 1.0.1 | `MIT OR Apache-2.0` | `openrecord-storage` | Linux | 89 | 2 |

<!-- end:direct -->

"Only through it" counts linked crates that no other direct dependency
reaches; crates that both `gpui` and `gpui_platform` reach are therefore
counted for neither.

## Owner decisions

Decided by the owner on 2026-12-29:

1. **MPL-2.0:** accepted for `option-ext`, unmodified, with the pointer to its
   source that the shipped notices hold.
2. **CC0-1.0:** accepted (`tiny-keccak`, build-only on Linux, and `to_method`,
   with the AV1 decoder).
3. **A ban list in `deny.toml`:** yes. It names the wrappers of x264, x265,
   FFmpeg, FDK AAC, openh264 and OBS. Several declare MIT for the wrapper
   alone, so the allow-list would let them in.
4. **The project's licence stays MIT.** No code of OBS Studio, or of any GPL
   program, is copied.

Done since these questions were written, and not yet answered by the owner:
each package holds the full `THIRD-PARTY-NOTICES.html`, and `NOTICE` points to
it.

The patent questions (H.264, HEVC, AAC, openh264) are in the
[codec analysis](codec-patents-and-redistribution.md#owner-decisions).

## How the matrix is made

`python tools/licensing/matrix.py`, from any folder, needs Cargo,
cargo-deny and the packages of `Cargo.lock` in Cargo's local registry
cache. It reads `cargo metadata`, `cargo tree` and `cargo deny list`, all
with `--offline` and the lockfile locked: nothing is downloaded or
compiled. Per target:

1. linked = the crates of the `-e normal,no-proc-macro` tree of the two
   shipped crates;
2. proc-macro and build = the crates of the workspace's `-e normal,build`
   tree that are not linked (proc-macro when the crate has a `proc-macro`
   target);
3. dev = the crates of the workspace's `-e normal,build,dev` tree that are
   in neither;
4. build (native macOS host) = from `cargo metadata --filter-platform`,
   the targets of build edges with a platform condition, declared by a
   crate built for the target, and their normal and build dependencies,
   kept when `cargo deny list` lists them and no other kind but dev
   applies;
5. not built = in `cargo metadata --filter-platform` and none of the
   above.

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

Web page, read on 2026-12-13:

- Cargo reference, specifying dependencies (build dependencies and
  platform conditions):
  <https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html>

## Appendix A: per-crate table

Every third-party crate built for at least one of the six targets.
[`dependencies.csv`](dependencies.csv) holds the crates of the six
targets (Appendices A and B) with one kind column per target, `-` where
the crate is not in `cargo metadata` for that target. In its
`pulled_in_by` column, a crate's own name means it is a direct
dependency (the tables say "direct"). `in_cargo_deny_graph` says whether
`cargo deny list` lists the crate.

<!-- generated:appendix-a -->

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| accesskit | 0.24.1 | `MIT OR Apache-2.0` | linked | all six | direct, accesskit_windows, gpui_platform |
| accesskit_atspi_common | 0.19.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| accesskit_consumer | 0.38.0 | `MIT OR Apache-2.0` | linked | all six | accesskit_windows, gpui_platform |
| accesskit_macos | 0.26.3 | `MIT OR Apache-2.0` | linked | macOS | gpui_platform |
| accesskit_unix | 0.22.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| accesskit_windows | 0.34.0 | `MIT OR Apache-2.0` | linked | Windows | direct |
| addr2line | 0.27.1 | `Apache-2.0 OR MIT` | linked | Linux, macOS | backtrace, gpui_platform, gpui_scheduler |
| adler2 | 2.0.1 | `0BSD OR MIT OR Apache-2.0` | linked | all six | backtrace, gpui_platform, gpui_scheduler, image, +4 |
| aead | 0.5.2 | `MIT OR Apache-2.0` | linked | all six | srt-protocol |
| aead | 0.6.1 | `MIT OR Apache-2.0` | linked | all six | str0m |
| aes | 0.8.4 | `MIT OR Apache-2.0` | linked | all six | srt-protocol |
| aes | 0.9.4 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, str0m, zbus-secret-service-keyring-store |
| aes-gcm | 0.10.3 | `Apache-2.0 OR MIT` | linked | all six | srt-protocol |
| ahash | 0.8.17 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| aho-corasick | 1.1.5 | `Unlicense OR MIT` | linked | all six | regex, srt-protocol, tracing-subscriber |
| aligned | 0.4.3 | `MIT OR Apache-2.0` | linked | all six | rav1e |
| aligned-vec | 0.6.4 | `MIT` | linked | all six | rav1e |
| allocator-api2 | 0.2.21 | `MIT OR Apache-2.0` | linked | all six | gpui_http_client, gpui_platform, gpui_shared_string, naga, +15 |
| anyhow | 1.0.105 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_http_client, gpui_platform, gpui_util, +2 |
| apple-native-keyring-store | 1.0.3 | `MIT OR Apache-2.0` | linked | macOS | direct |
| arbitrary | 1.5.0 | `MIT OR Apache-2.0` | linked | all six | wasmtime |
| arg_enum_proc_macro | 0.3.4 | `MIT` | proc-macro | all six | rav1e |
| array-init | 2.1.0 | `MIT OR Apache-2.0` | linked | all six | srt-protocol |
| arraydeque | 0.5.1 | `MIT/Apache-2.0` | linked | all six | srt-protocol |
| arrayref | 0.3.9 | `BSD-2-Clause` | linked | all six | resvg, tiny-skia-path, usvg |
| arrayvec | 0.7.9 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, lyon_path, naga, rav1e, +4 |
| as-raw-xcb-connection | 1.0.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, x11rb |
| as-slice | 0.2.1 | `MIT OR Apache-2.0` | linked | all six | rav1e |
| ash | 0.38.0+1.3.281 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, wgpu |
| ashpd | 0.13.13 | `MIT` | linked | Linux | gpui_platform |
| ashpd | 0.14.3 | `MIT` | linked | Linux | direct, gpui_platform |
| assert_matches | 1.5.0 | `MIT/Apache-2.0` | linked | Linux, macOS (dev on Windows) | glycin-ng-rav1d |
| async-broadcast | 0.7.2 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| async-channel | 2.5.0 | `Apache-2.0 OR MIT` | linked | all six | direct, gpui_platform, zbus-secret-service-keyring-store |
| async-executor | 1.14.1 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| async-fs | 2.3.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| async-io | 2.6.0 | `Apache-2.0 OR MIT` | linked | Linux | direct, gpui_platform, zbus-secret-service-keyring-store |
| async-lock | 3.5.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| async-net | 2.0.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| async-process | 2.6.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| async-recursion | 1.2.0 | `MIT OR Apache-2.0` | proc-macro | Linux | gpui_platform, zbus-secret-service-keyring-store |
| async-signal | 0.2.15 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| async-task | 4.8.0 | `Apache-2.0 OR MIT` | linked | all six | direct, gpui_platform, gpui_scheduler, zbus-secret-service-keyring-store |
| async-trait | 0.1.92 | `MIT OR Apache-2.0` | proc-macro | all six | direct, ashpd, gpui_platform, wasmtime, +2 |
| atomic | 0.5.3 | `Apache-2.0/MIT` | dev | all six | postage |
| atomic-waker | 1.1.2 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| atomig | 0.4.3 | `MIT/Apache-2.0` | linked | Linux, macOS (dev on Windows) | glycin-ng-rav1d |
| atomig-macro | 0.4.0 | `MIT/Apache-2.0` | proc-macro | Linux, macOS (dev on Windows) | glycin-ng-rav1d |
| atspi | 0.29.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| atspi-common | 0.13.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| atspi-proxies | 0.13.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| audio-codec-algorithms | 0.8.1 | `0BSD OR Apache-2.0` | linked | all six | rubato |
| audioadapter | 5.0.0 | `MIT OR Apache-2.0` | linked | all six | rubato |
| audioadapter-buffers | 5.2.0 | `MIT OR Apache-2.0` | linked | all six | rubato |
| audioadapter-sample | 5.2.0 | `MIT OR Apache-2.0` | linked | all six | rubato |
| autocfg | 1.5.1 | `Apache-2.0 OR MIT` | build | all six | async-io, etagere, glycin-ng-rav1d, gpui_platform, +14 |
| av-data | 0.4.4 | `MIT` | linked | Linux, macOS (dev on Windows) | glycin-ng-rav1d |
| av-scenechange | 0.14.1 | `MIT` | linked | all six | rav1e |
| av1-grain | 0.2.5 | `BSD-2-Clause` | linked | all six | rav1e |
| aws-lc-rs | 1.20.0 | `ISC AND (Apache-2.0 OR ISC)` | linked | all six | str0m |
| aws-lc-sys | 0.48.0 | `ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0)` | linked | all six | str0m |
| backtrace | 0.3.77 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_platform, gpui_scheduler |
| base16ct | 1.0.0 | `Apache-2.0 OR MIT` | linked | all six | str0m |
| base64 | 0.23.1 | `MIT OR Apache-2.0` | linked | all six | direct, oxc_transformer, resvg, ureq, +1 |
| base64ct | 1.8.3 | `Apache-2.0 OR MIT` | linked | all six | str0m |
| bit-set | 0.11.1 | `Apache-2.0 OR MIT` | linked | all six | gpui_platform, naga, wgpu |
| bit-vec | 0.10.2 | `Apache-2.0 OR MIT` | linked | all six | gpui_platform, naga, wgpu |
| bit_field | 0.10.4 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, image |
| bitflags | 2.13.2 | `MIT OR Apache-2.0` | linked | all six | direct, apple-native-keyring-store, ashpd, async-io, +39 |
| bitstream-io | 4.10.0 | `MIT/Apache-2.0` | linked | all six | rav1e |
| block-buffer | 0.10.4 | `MIT OR Apache-2.0` | linked | all six | srt-protocol, wasmtime |
| block-buffer | 0.12.2 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, str0m, zbus-secret-service-keyring-store |
| block-padding | 0.4.2 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, str0m, zbus-secret-service-keyring-store |
| block2 | 0.6.2 | `MIT` | linked | macOS | direct, dispatch2, gpui_platform, objc2-app-kit, +12 |
| blocking | 1.7.0 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| bstr | 1.14.0 | `MIT OR Apache-2.0` | linked | all six | mlua |
| built | 0.8.1 | `MIT` | build | all six | rav1e |
| bumpalo | 3.20.4 | `MIT OR Apache-2.0` | linked | all six | wasmtime |
| byte-slice-cast | 1.2.3 | `MIT` | linked | Linux, macOS (dev on Windows) | glycin-ng-rav1d |
| bytecount | 0.6.9 | `Apache-2.0/MIT` | linked | all six | oxc_codegen, oxc_diagnostics, oxc_parser, oxc_semantic, +1 |
| bytemuck | 1.25.2 | `Zlib OR Apache-2.0 OR MIT` | linked | all six | gpui_platform, image, naga, nanomp3, +6 |
| bytemuck_derive | 1.12.1 | `Zlib OR Apache-2.0 OR MIT` | proc-macro | all six | gpui_platform, image, naga, nanomp3, +6 |
| byteorder | 1.5.1 | `Unlicense OR MIT` | linked | all six | glycin-ng-rav1d, gpui_platform, gpui_sum_tree, heapless, +2 |
| byteorder-lite | 0.1.0 | `Unlicense OR MIT` | linked | all six | gpui_platform, image, resvg |
| bytes | 1.12.2 | `MIT` | linked | all six | direct, glycin-ng-rav1d, gpui_http_client, gpui_platform, +3 |
| calloop | 0.14.5 | `MIT` | linked | Linux | gpui_platform |
| calloop-wayland-source | 0.4.2 | `MIT` | linked | Linux | gpui_platform |
| castaway | 0.2.4 | `MIT` | linked | all six | oxc_codegen, oxc_parser, oxc_semantic, oxc_transformer |
| cbc | 0.2.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| cbindgen | 0.28.0 | `MPL-2.0` | build (native macOS host) | macOS | gpui_platform_apple |
| cc | 1.14.0 | `MIT OR Apache-2.0` | build | all six | embed-resource, glycin-ng-rav1d, gpui_platform, mlua, +9 |
| ccm | 0.6.1 | `Apache-2.0 OR MIT` | linked | all six | str0m |
| cfg-if | 1.0.5 | `MIT OR Apache-2.0` | linked | all six | accesskit, accesskit_windows, ashpd, async-io, +32 |
| cfg_aliases | 0.2.2 | `MIT` | build | all six | gpui_platform, naga, wgpu |
| chacha20 | 0.10.2 | `MIT OR Apache-2.0` | linked | all six | str0m |
| cipher | 0.4.4 | `MIT OR Apache-2.0` | linked | all six | srt-protocol |
| cipher | 0.5.2 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, str0m, zbus-secret-service-keyring-store |
| cmake | 0.1.58 | `MIT OR Apache-2.0` | build | all six | opus2, str0m |
| cmov | 0.5.4 | `Apache-2.0 OR MIT` | linked | all six | gpui_platform, str0m, zbus-secret-service-keyring-store |
| cobs | 0.3.0 | `MIT OR Apache-2.0` | linked | all six | oxc_transformer, wasmtime |
| codespan-reporting | 0.13.1 | `Apache-2.0` | linked | all six | gpui_platform, naga, wgpu |
| color_quant | 1.1.0 | `MIT` | linked | all six | gpui_platform, image, resvg |
| combine | 4.6.10 | `MIT` | linked | all six | str0m |
| compact_str | 0.10.0 | `MIT` | linked | all six | oxc_codegen, oxc_parser, oxc_semantic, oxc_transformer |
| concurrent-queue | 2.5.0 | `Apache-2.0 OR MIT` | linked | all six | async-channel, async-io, gpui_platform, wgpu, +1 |
| const-oid | 0.10.3 | `Apache-2.0 OR MIT` | linked | all six | gpui_platform, str0m, zbus-secret-service-keyring-store |
| const-random | 0.1.20 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| const-random-macro | 0.1.18 | `MIT OR Apache-2.0` | proc-macro | Linux | gpui_platform |
| convert_case | 0.10.0 | `MIT` | build | all six | derive_more |
| convert_case | 0.11.0 | `MIT` | dev | all six | proptest |
| convert_case | 0.4.0 | `MIT` | build | all six | srt-protocol |
| core-foundation | 0.10.1 | `MIT OR Apache-2.0` | linked | macOS | apple-native-keyring-store, gpui_platform, rustls-platform-verifier, ureq |
| core-foundation-sys | 0.8.7 | `MIT OR Apache-2.0` | linked | macOS | apple-native-keyring-store, gpui_platform, rustls-platform-verifier, ureq |
| core-graphics | 0.24.0 | `MIT OR Apache-2.0` | linked | macOS | gpui_platform |
| core-graphics-types | 0.2.0 | `MIT OR Apache-2.0` | linked | macOS | gpui_platform |
| core-text | 21.0.0 | `MIT OR Apache-2.0` | linked | macOS | gpui_platform |
| core_detect | 1.0.0 | `MIT/Apache-2.0` | linked | Windows x64, Linux x64, macOS x64 (dev on Windows arm64, Linux arm64, macOS arm64) | gpui_platform, wasmtime |
| core_maths | 0.1.1 | `MIT` | linked | Linux | gpui_platform, ttf-parser |
| cosmic-text | 0.19.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| cow-utils | 0.1.3 | `MIT` | linked | all six | oxc_codegen, oxc_diagnostics, oxc_parser, oxc_semantic, +1 |
| cpubits | 0.1.1 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, str0m, zbus-secret-service-keyring-store |
| cpufeatures | 0.2.17 | `MIT OR Apache-2.0` | linked | all six | srt-protocol, wasmtime |
| cpufeatures | 0.3.2 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, str0m, zbus-secret-service-keyring-store |
| cranelift-assembler-x64 | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-assembler-x64-meta | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | build | all six | wasmtime |
| cranelift-bforest | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-bitset | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-codegen | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-codegen-meta | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | build | all six | wasmtime |
| cranelift-codegen-shared | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-control | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-entity | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-frontend | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-isle | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | build | all six | wasmtime |
| cranelift-native | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| cranelift-srcgen | 0.135.12 | `Apache-2.0 WITH LLVM-exception` | build | all six | wasmtime |
| crc | 3.4.0 | `MIT OR Apache-2.0` | linked | all six | str0m |
| crc-catalog | 2.5.0 | `MIT OR Apache-2.0` | linked | all six | str0m |
| crc32fast | 1.5.6 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_platform, image, png, +3 |
| crossbeam-channel | 0.5.17 | `MIT OR Apache-2.0` | linked | all six | direct |
| crossbeam-deque | 0.8.8 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, gpui_sum_tree, image, rav1e |
| crossbeam-epoch | 0.9.21 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, gpui_sum_tree, image, rav1e |
| crossbeam-queue | 0.3.14 | `MIT OR Apache-2.0` | dev | all six | postage |
| crossbeam-utils | 0.8.23 | `MIT OR Apache-2.0` | linked | all six | async-channel, async-io, crossbeam-channel, gpui_platform, +5 |
| crunchy | 0.2.4 | `MIT` | build | Linux | gpui_platform |
| crypto-common | 0.1.7 | `MIT OR Apache-2.0` | linked | all six | srt-protocol, wasmtime |
| crypto-common | 0.2.2 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, str0m, zbus-secret-service-keyring-store |
| ctor | 1.0.14 | `Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| ctr | 0.10.1 | `MIT OR Apache-2.0` | linked | all six | str0m |
| ctr | 0.9.2 | `MIT OR Apache-2.0` | linked | all six | srt-protocol |
| ctutils | 0.4.9 | `Apache-2.0 OR MIT` | linked | all six | gpui_platform, str0m, zbus-secret-service-keyring-store |
| data-url | 0.3.2 | `MIT OR Apache-2.0` | linked | all six | resvg, usvg |
| der | 0.8.3 | `Apache-2.0 OR MIT` | linked | all six | str0m |
| der_derive | 0.8.0 | `Apache-2.0 OR MIT` | proc-macro | all six | str0m |
| deranged | 0.5.9 | `MIT OR Apache-2.0` | linked | all six | str0m |
| derive_more | 0.99.20 | `MIT` | proc-macro | all six | srt-protocol |
| derive_more | 2.1.1 | `MIT` | linked | all six | direct |
| derive_more-impl | 2.1.1 | `MIT` | proc-macro | all six | derive_more |
| digest | 0.10.7 | `MIT OR Apache-2.0` | linked | all six | srt-protocol, wasmtime |
| digest | 0.11.3 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| dimpl | 0.9.0 | `MIT OR Apache-2.0` | linked | all six | str0m |
| dirs | 6.0.0 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_platform |
| dirs-sys | 0.5.0 | `MIT OR Apache-2.0` | linked | all six | dirs, gpui_platform |
| dispatch2 | 0.3.1 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct, gpui_platform, objc2-app-kit, objc2-av-foundation, +7 |
| displaydoc | 0.2.7 | `MIT OR Apache-2.0` | proc-macro | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| dlib | 0.5.3 | `MIT` | linked | Linux | gpui_platform, wgpu |
| document-features | 0.2.12 | `MIT OR Apache-2.0` | proc-macro | Linux, macOS | gpui_platform, wgpu |
| downcast-rs | 1.2.1 | `MIT/Apache-2.0` | linked | Linux | gpui_platform |
| dunce | 1.0.5 | `CC0-1.0 OR MIT-0 OR Apache-2.0` | linked | Windows (build on Linux, macOS) | direct, str0m |
| dyn-clone | 1.0.20 | `MIT OR Apache-2.0` | linked | all six | gpui_shared_string, schemars |
| either | 1.19.0 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, gpui_sum_tree, image, itertools, +6 |
| embed-resource | 3.0.12 | `MIT` | build | Windows | direct |
| encoding_rs | 0.8.44 | `(Apache-2.0 OR MIT) AND BSD-3-Clause` | linked | all six | gpui_platform, wasmtime |
| endi | 1.1.1 | `MIT` | linked | Linux | ashpd, gpui_platform, zbus, zbus-secret-service-keyring-store |
| enum-primitive-derive | 0.3.0 | `MIT` | proc-macro | Linux | pulseaudio |
| enumflags2 | 0.7.12 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| enumflags2_derive | 0.7.12 | `MIT OR Apache-2.0` | proc-macro | Linux | gpui_platform, zbus-secret-service-keyring-store |
| enumn | 0.1.14 | `MIT OR Apache-2.0` | proc-macro | all six | accesskit, accesskit_windows, gpui_platform |
| equator | 0.4.2 | `MIT` | linked | all six | rav1e |
| equator-macro | 0.4.2 | `MIT` | proc-macro | all six | rav1e |
| equivalent | 1.0.3 | `Apache-2.0 OR MIT` | linked | all six | gpui_http_client, gpui_platform, gpui_shared_string, naga, +15 |
| errno | 0.3.15 | `MIT OR Apache-2.0` | linked | Linux, macOS | fs4, gpui_platform, rustix, wasmtime, +1 |
| etagere | 0.2.15 | `MIT/Apache-2.0` | linked | all six | direct, gpui_platform |
| euclid | 0.22.14 | `MIT OR Apache-2.0` | linked | all six | etagere, gpui_platform, lyon_path |
| event-listener | 5.4.2 | `Apache-2.0 OR MIT` | linked | all six | async-channel, gpui_platform, zbus-secret-service-keyring-store |
| event-listener-strategy | 0.5.4 | `Apache-2.0 OR MIT` | linked | all six | async-channel, gpui_platform, zbus-secret-service-keyring-store |
| exr | 1.74.3 | `BSD-3-Clause` | linked | all six | gpui_platform, image |
| fastrand | 2.5.0 | `Apache-2.0 OR MIT` | linked | all six | async-io, gpui_platform, str0m, zbus-secret-service-keyring-store |
| fax | 0.2.7 | `MIT` | linked | all six | gpui_platform, image |
| fdeflate | 0.3.7 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, image, png, resvg |
| filedescriptor | 0.8.3 | `MIT` | linked | Linux | gpui_platform |
| find-msvc-tools | 0.1.18 | `MIT OR Apache-2.0` | build | all six | direct, embed-resource, glycin-ng-rav1d, gpui_platform, +11 |
| fixedbitset | 0.5.9 | `MIT OR Apache-2.0` | dev | all six | futures-concurrency |
| flagset | 0.4.7 | `Apache-2.0` | linked | all six | str0m |
| flate2 | 1.1.11 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, image, png, resvg, +1 |
| float-cmp | 0.9.0 | `MIT` | linked | all six | resvg, tiny-skia-path, usvg |
| float-ord | 0.3.2 | `MIT / Apache-2.0` | linked | Linux, macOS | gpui_platform |
| flume | 0.12.0 | `Apache-2.0/MIT` | linked | all six | gpui_platform, gpui_scheduler |
| fnv | 1.0.7 | `Apache-2.0 / MIT` | linked | all six | wasmtime |
| foldhash | 0.2.0 | `Zlib` | linked | all six | accesskit_windows, gpui_http_client, gpui_platform, gpui_shared_string, +16 |
| font-types | 0.11.3 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| font-types | 0.12.7 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, resvg, usvg |
| fontconfig-parser | 0.5.9 | `MIT` | linked | Linux | gpui_platform, resvg, usvg |
| fontdb | 0.23.0 | `MIT` | linked | Linux | gpui_platform |
| fontdb | 0.24.0 | `MIT` | linked | all six | resvg, usvg |
| foreign-types | 0.5.0 | `MIT/Apache-2.0` | linked | macOS | gpui_platform |
| foreign-types-macros | 0.2.4 | `MIT/Apache-2.0` | proc-macro | macOS | gpui_platform |
| foreign-types-shared | 0.3.1 | `MIT/Apache-2.0` | linked | macOS | gpui_platform |
| form_urlencoded | 1.2.3 | `MIT OR Apache-2.0` | linked | all six | gpui_http_client, gpui_platform, srt-protocol, url |
| freetype-sys | 0.20.1 | `MIT` | linked | Linux | gpui_platform |
| fs4 | 1.1.1 | `MIT OR Apache-2.0` | linked | all six | direct |
| futures | 0.3.34 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_http_client, gpui_platform, gpui_scheduler, +1 |
| futures-channel | 0.3.34 | `MIT OR Apache-2.0` | linked | all six | ashpd, futures, gpui_http_client, gpui_platform, +3 |
| futures-concurrency | 7.7.1 | `MIT OR Apache-2.0` | dev | all six | direct |
| futures-core | 0.3.34 | `MIT OR Apache-2.0` | linked | all six | ashpd, async-channel, async-io, futures, +6 |
| futures-executor | 0.3.34 | `MIT OR Apache-2.0` | linked | all six | futures, gpui_http_client, gpui_platform, gpui_scheduler, +1 |
| futures-io | 0.3.34 | `MIT OR Apache-2.0` | linked | all six | ashpd, async-io, futures, gpui_http_client, +5 |
| futures-lite | 2.7.0 | `Apache-2.0 OR MIT` | linked | Linux (dev on Windows, macOS) | async-io, futures-concurrency, gpui_platform, zbus-secret-service-keyring-store |
| futures-macro | 0.3.34 | `MIT OR Apache-2.0` | proc-macro | all six | ashpd, futures, gpui_http_client, gpui_platform, +3 |
| futures-sink | 0.3.34 | `MIT OR Apache-2.0` | linked | all six | ashpd, futures, gpui_http_client, gpui_platform, +3 |
| futures-task | 0.3.34 | `MIT OR Apache-2.0` | linked | all six | ashpd, futures, gpui_http_client, gpui_platform, +3 |
| futures-util | 0.3.34 | `MIT OR Apache-2.0` | linked | all six | ashpd, futures, gpui_http_client, gpui_platform, +3 |
| generic-array | 0.14.7 | `MIT` | linked | all six | srt-protocol, wasmtime |
| gethostname | 1.1.0 | `Apache-2.0` | linked | Linux | gpui_platform, x11rb |
| getrandom | 0.2.17 | `MIT OR Apache-2.0` | linked | all six | ring, rustls, rustls-platform-verifier, srt-protocol, +2 |
| getrandom | 0.3.4 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, gpui_scheduler, rand, str0m |
| getrandom | 0.4.4 | `MIT OR Apache-2.0` | linked | all six | accesskit, accesskit_windows, ashpd, gpui_platform, +4 |
| ghash | 0.5.1 | `Apache-2.0 OR MIT` | linked | all six | srt-protocol |
| gif | 0.14.2 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, image, resvg |
| gimli | 0.33.0 | `MIT OR Apache-2.0` | linked | all six | wasmtime |
| gimli | 0.34.1 | `MIT OR Apache-2.0` | linked | Linux, macOS | backtrace, gpui_platform, gpui_scheduler |
| glow | 0.18.0 | `MIT OR Apache-2.0 OR Zlib` | linked | Linux | gpui_platform, wgpu |
| glycin-ng-rav1d | 1.1.1 | `BSD-2-Clause` | linked | Linux, macOS (dev on Windows) | direct |
| gpu-allocator | 0.28.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, wgpu |
| gpui-macros | 0.3.0 | `Apache-2.0` | proc-macro | all six | direct |
| gpui_derive_refineable | 0.3.0 | `Apache-2.0` | proc-macro | all six | gpui_refineable |
| gpui_http_client | 0.3.0 | `Apache-2.0` | linked | all six | direct, gpui_platform |
| gpui_platform | 0.3.0 | `Apache-2.0` | linked | all six | direct |
| gpui_platform_apple | 0.3.0 | `Apache-2.0` | linked | macOS | gpui_platform |
| gpui_platform_linux | 0.3.0 | `Apache-2.0` | linked | Linux | gpui_platform |
| gpui_platform_macos | 0.3.0 | `Apache-2.0` | linked | macOS | gpui_platform |
| gpui_refineable | 0.3.0 | `Apache-2.0` | linked | all six | direct |
| gpui_renderer_wgpu | 0.3.0 | `Apache-2.0` | linked | Linux | gpui_platform |
| gpui_scheduler | 0.3.0 | `Apache-2.0` | linked | all six | direct, gpui_platform |
| gpui_shared_string | 0.3.0 | `Apache-2.0` | linked | all six | direct |
| gpui_sum_tree | 0.3.0 | `Apache-2.0` | linked | all six | direct |
| gpui_util | 0.3.0 | `Apache-2.0` | linked | all six | direct, gpui_platform |
| half | 2.7.1 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, image, naga, wgpu |
| harfrust | 0.12.0 | `MIT` | linked | all six | resvg, usvg |
| harfrust | 0.5.2 | `MIT` | linked | Linux | gpui_platform |
| hash32 | 0.3.1 | `MIT OR Apache-2.0` | linked | all six | gpui_sum_tree, heapless |
| hashbrown | 0.14.5 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| hashbrown | 0.16.1 | `MIT OR Apache-2.0` | linked | all six | accesskit_windows, gpui_platform, wasmtime, wgpu |
| hashbrown | 0.17.2 | `MIT OR Apache-2.0` | linked | all six | gpui_http_client, gpui_platform, gpui_shared_string, naga, +15 |
| heapless | 0.9.4 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_sum_tree |
| heck | 0.4.1 | `MIT OR Apache-2.0` | build (native macOS host) | macOS | cbindgen |
| heck | 0.5.0 | `MIT OR Apache-2.0` | build | all six | glycin-ng-rav1d, gpui-macros, gpui_platform, strum, +1 |
| hex | 0.4.3 | `MIT OR Apache-2.0` | linked | all six | ashpd, gpui_platform, srt-protocol, zbus, +1 |
| hkdf | 0.13.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| hmac | 0.12.1 | `MIT OR Apache-2.0` | linked | all six | srt-protocol |
| hmac | 0.13.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| hmac-sha1-compact | 1.1.10 | `ISC` | linked | all six | oxc_transformer |
| http | 1.6.0 | `MIT OR Apache-2.0` | linked | all six | gpui_http_client, gpui_platform, ureq |
| http-body | 1.1.0 | `MIT` | linked | all six | gpui_http_client, gpui_platform |
| httparse | 1.10.1 | `MIT OR Apache-2.0` | linked | all six | ureq |
| hybrid-array | 0.4.16 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, str0m, zbus-secret-service-keyring-store |
| icu_collections | 2.4.0 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| icu_locale_core | 2.4.0 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| icu_locale_fallback | 2.4.0 | `Unicode-3.0` | linked | all six | icu_segmenter, oxc_codegen, oxc_diagnostics, oxc_parser, +2 |
| icu_locale_fallback_data | 2.4.0 | `Unicode-3.0` | linked | all six | icu_segmenter, oxc_codegen, oxc_diagnostics, oxc_parser, +2 |
| icu_normalizer | 2.4.0 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, srt-protocol, url |
| icu_normalizer_data | 2.4.0 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, srt-protocol, url |
| icu_properties | 2.4.0 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, srt-protocol, url |
| icu_properties_data | 2.4.0 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, srt-protocol, url |
| icu_provider | 2.4.0 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| icu_segmenter | 2.4.0 | `Unicode-3.0` | linked | all six | direct, oxc_codegen, oxc_diagnostics, oxc_parser, +2 |
| icu_segmenter_data | 2.4.0 | `Unicode-3.0` | linked | all six | icu_segmenter, oxc_codegen, oxc_diagnostics, oxc_parser, +2 |
| id-arena | 2.3.0 | `MIT/Apache-2.0` | build | all six | wasmtime |
| idna | 1.1.0 | `MIT OR Apache-2.0` | linked | all six | gpui_http_client, gpui_platform, srt-protocol, url |
| idna_adapter | 1.2.2 | `Apache-2.0 OR MIT` | linked | all six | gpui_http_client, gpui_platform, srt-protocol, url |
| image | 0.25.10 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_platform |
| image-webp | 0.2.5 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, image, resvg |
| imagesize | 0.15.0 | `MIT` | linked | all six | resvg, usvg |
| indexmap | 2.15.0 | `Apache-2.0 OR MIT` | linked | all six | gpui_http_client, gpui_platform, gpui_shared_string, naga, +8 |
| inout | 0.1.4 | `MIT OR Apache-2.0` | linked | all six | srt-protocol |
| inout | 0.2.6 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, str0m, zbus-secret-service-keyring-store |
| inventory | 0.3.25 | `MIT OR Apache-2.0` | linked | all six | direct |
| is | 0.12.1 | `MIT OR Apache-2.0` | linked | all six | str0m |
| is-docker | 0.2.0 | `MIT` | linked | Linux | gpui_platform |
| is-wsl | 0.4.0 | `MIT` | linked | Linux | gpui_platform |
| itertools | 0.14.0 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_platform, rav1e, wasmtime |
| itertools | 0.16.0 | `MIT OR Apache-2.0` | linked | all six | oxc_codegen, oxc_semantic, oxc_transformer |
| itoa | 1.0.19 | `MIT OR Apache-2.0` | linked | all six | gpui_http_client, gpui_platform, gpui_shared_string, oxc_codegen, +9 |
| jiff | 0.2.46 | `Unlicense OR MIT` | linked | all six | direct |
| jiff-core | 0.1.8 | `Unlicense OR MIT` | linked | all six | jiff |
| jiff-tzdb | 0.1.10 | `Unlicense OR MIT` | linked | Windows | jiff |
| jiff-tzdb-platform | 0.1.3 | `Unlicense OR MIT` | linked | Windows | jiff |
| jobserver | 0.1.35 | `MIT OR Apache-2.0` | build | all six | embed-resource, glycin-ng-rav1d, gpui_platform, mlua, +9 |
| keyed_priority_queue | 0.4.2 | `MIT` | linked | all six | srt-protocol |
| keyring-core | 1.1.0 | `MIT OR Apache-2.0` | linked | all six | direct, apple-native-keyring-store, windows-native-keyring-store, zbus-secret-service-keyring-store |
| khronos-egl | 6.0.0 | `MIT/Apache-2.0` | linked | Linux | gpui_platform, wgpu |
| kurbo | 0.13.1 | `Apache-2.0 OR MIT` | linked | all six | resvg, usvg |
| lazy_static | 1.5.1 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, tracing-subscriber |
| leb128fmt | 0.1.0 | `MIT OR Apache-2.0` | linked | all six | wasmtime |
| lebe | 0.5.3 | `BSD-3-Clause` | linked | all six | gpui_platform, image |
| libc | 0.2.191 | `MIT OR Apache-2.0` | linked | all six | direct, accesskit, apple-native-keyring-store, ashpd, +33 |
| libloading | 0.8.9 | `ISC` | linked | Linux, macOS | direct, gpui_platform, wgpu |
| libm | 0.2.16 | `MIT` | linked | all six | etagere, glycin-ng-rav1d, gpui_platform, image, +15 |
| libopus_sys | 0.3.3 | `MIT` | linked | all six | opus2 |
| linebender_resource_handle | 0.1.1 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| link-section | 0.19.4 | `Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| linktime-proc-macro | 0.2.3 | `Apache-2.0 OR MIT` | proc-macro | macOS | gpui_platform |
| linux-raw-sys | 0.12.1 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | linked | Linux | async-io, fs4, gpui_platform, rustix, +3 |
| litemap | 0.8.3 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| litrs | 1.1.0 | `MIT OR Apache-2.0` | build | Linux, macOS | gpui_platform, wgpu |
| lock_api | 0.4.14 | `MIT OR Apache-2.0` | linked | all six | glycin-ng-rav1d, gpui_http_client, gpui_platform, gpui_scheduler, +4 |
| log | 0.4.35 | `MIT OR Apache-2.0` | linked | all six | direct, apple-native-keyring-store, ashpd, gpui_platform, +19 |
| lua-src | 551.1.1 | `MIT` | build | all six | mlua |
| luajit-src | 210.7.5+63c8f1a | `MIT` | build | all six | mlua |
| lyon_geom | 1.0.20 | `MIT OR Apache-2.0` | linked | all six | lyon_path |
| lyon_path | 1.0.19 | `MIT OR Apache-2.0` | linked | all six | direct |
| mach2 | 0.6.0 | `BSD-2-Clause OR MIT OR Apache-2.0` | linked | macOS | direct, gpui_platform, wasmtime |
| macro_rules_attribute | 0.2.3 | `Apache-2.0 OR MIT OR Zlib` | linked | Linux, macOS | gpui_platform, wgpu |
| macro_rules_attribute-proc_macro | 0.2.3 | `Apache-2.0 OR MIT OR Zlib` | proc-macro | Linux, macOS | gpui_platform, wgpu |
| matchers | 0.2.0 | `MIT` | linked | all six | tracing-subscriber |
| maybe-dangling | 0.1.2 | `Zlib OR MIT OR Apache-2.0` | linked | all six | mlua |
| maybe-rayon | 0.1.1 | `MIT` | linked | all six | rav1e |
| md-5 | 0.11.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| memchr | 2.8.4 | `Unlicense OR MIT` | linked | all six | ashpd, backtrace, futures, gpui_http_client, +23 |
| memfd | 0.6.6 | `MIT OR Apache-2.0` | linked | Linux | wasmtime |
| memmap2 | 0.9.12 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, resvg, usvg |
| miniz_oxide | 0.8.9 | `MIT OR Zlib OR Apache-2.0` | linked | all six | gpui_platform, image, png, resvg |
| miniz_oxide | 0.9.1 | `MIT OR Zlib OR Apache-2.0` | linked | all six | backtrace, gpui_platform, gpui_scheduler, image, +4 |
| mio | 1.2.6 | `MIT` | linked | Linux | pulseaudio |
| mlua | 0.12.3 | `MIT` | linked | all six | direct |
| mlua-sys | 0.14.0 | `MIT` | linked | all six | mlua |
| moxcms | 0.8.2 | `BSD-3-Clause OR Apache-2.0` | linked | all six | gpui_platform, image |
| multiversion | 0.8.1 | `MIT OR Apache-2.0` | linked | Windows x64, Linux x64, macOS x64 | gpui_platform, image |
| multiversion-macros | 0.8.1 | `MIT OR Apache-2.0` | proc-macro | Windows x64, Linux x64, macOS x64 | gpui_platform, image |
| multiversion_no_op | 1.0.0 | `Apache-2.0 OR MIT` | proc-macro | all six | gpui_platform, wasmtime |
| naga | 31.0.1 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_platform, wgpu |
| naga-types | 31.0.1 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, naga, wgpu |
| nanomp3 | 0.2.0 | `MIT OR Apache-2.0` | linked | Linux, macOS (dev on Windows) | direct |
| nanomp3-core | 0.2.0 | `MIT OR Apache-2.0` | linked | Linux, macOS (dev on Windows) | nanomp3 |
| nasm-rs | 0.3.2 | `MIT OR Apache-2.0` | build | Linux, macOS (dev on Windows) | glycin-ng-rav1d, rav1e |
| new_debug_unreachable | 1.0.6 | `MIT` | linked | all six | rav1e |
| no_std_io2 | 0.9.4 | `Apache-2.0 OR MIT` | linked | all six | rav1e |
| nom | 8.0.0 | `MIT` | linked | all six | rav1e, str0m |
| nonmax | 0.5.5 | `MIT OR Apache-2.0` | linked | all six | oxc_codegen, oxc_parser, oxc_semantic, oxc_transformer |
| noop_proc_macro | 0.3.0 | `MIT` | proc-macro | all six | rav1e |
| notify-rust | 4.19.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| nu-ansi-term | 0.50.3 | `MIT` | linked | all six | tracing-subscriber |
| num | 0.4.3 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| num-bigint | 0.4.8 | `MIT OR Apache-2.0` | linked | all six | glycin-ng-rav1d, gpui_platform, rav1e, zbus-secret-service-keyring-store |
| num-bigint | 0.5.1 | `MIT OR Apache-2.0` | linked | all six | oxc_codegen, oxc_parser, oxc_semantic, oxc_transformer |
| num-bigint-dig | 0.9.1 | `MIT/Apache-2.0` | linked | Linux | gpui_platform |
| num-complex | 0.4.6 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| num-conv | 0.2.2 | `MIT OR Apache-2.0` | linked | all six | str0m |
| num-derive | 0.4.2 | `MIT OR Apache-2.0` | proc-macro | all six | glycin-ng-rav1d, rav1e |
| num-integer | 0.1.47 | `MIT OR Apache-2.0` | linked | all six | glycin-ng-rav1d, gpui_platform, oxc_codegen, oxc_parser, +5 |
| num-iter | 0.1.46 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| num-rational | 0.4.2 | `MIT OR Apache-2.0` | linked | all six | glycin-ng-rav1d, gpui_platform, rav1e, zbus-secret-service-keyring-store |
| num-traits | 0.2.19 | `MIT OR Apache-2.0` | linked | all six | etagere, glycin-ng-rav1d, gpui_platform, image, +13 |
| num_cpus | 1.17.0 | `MIT OR Apache-2.0` | linked | all six | direct |
| objc-sys | 0.3.5 | `MIT` | linked | macOS | gpui_platform |
| objc2 | 0.5.3 | `MIT` | linked | macOS | gpui_platform |
| objc2 | 0.6.5 | `MIT` | linked | macOS | direct, block2, dispatch2, gpui_platform, +17 |
| objc2-app-kit | 0.2.2 | `MIT` | linked | macOS | gpui_platform |
| objc2-app-kit | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct, gpui_platform, objc2-web-kit |
| objc2-audio-toolbox | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct |
| objc2-av-foundation | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct |
| objc2-avf-audio | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct |
| objc2-core-audio | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct |
| objc2-core-audio-types | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct, objc2-audio-toolbox, objc2-core-audio |
| objc2-core-foundation | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct, gpui_platform, objc2-app-kit, objc2-audio-toolbox, +13 |
| objc2-core-graphics | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct, gpui_platform, objc2-app-kit, objc2-screen-capture-kit, +2 |
| objc2-core-media | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct, objc2-av-foundation, objc2-screen-capture-kit, objc2-video-toolbox |
| objc2-core-text | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| objc2-core-video | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct, gpui_platform, objc2-av-foundation, objc2-core-media, +2 |
| objc2-encode | 4.1.0 | `MIT` | linked | macOS | block2, dispatch2, gpui_platform, objc2, +17 |
| objc2-foundation | 0.2.2 | `MIT` | linked | macOS | gpui_platform |
| objc2-foundation | 0.3.2 | `MIT` | linked | macOS | direct, gpui_platform, objc2-app-kit, objc2-audio-toolbox, +10 |
| objc2-metal | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct, gpui_platform, objc2-app-kit, objc2-av-foundation, +6 |
| objc2-quartz-core | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform, objc2-app-kit, objc2-web-kit, wgpu |
| objc2-screen-capture-kit | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct |
| objc2-security | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform |
| objc2-uniform-type-identifiers | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | gpui_platform, objc2-app-kit, objc2-web-kit |
| objc2-user-notifications | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct, gpui_platform |
| objc2-video-toolbox | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct |
| objc2-web-kit | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | linked | macOS | direct |
| object | 0.39.1 | `Apache-2.0 OR MIT` | linked | all six | wasmtime |
| object | 0.40.0 | `Apache-2.0 OR MIT` | linked | Linux, macOS | backtrace, gpui_platform, gpui_scheduler |
| once_cell | 1.21.4 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, naga, resvg, rustls, +8 |
| oo7 | 0.7.3 | `MIT` | linked | Linux | gpui_platform |
| opaque-debug | 0.3.1 | `MIT OR Apache-2.0` | linked | all six | srt-protocol |
| open | 5.4.5 | `MIT` | linked | Linux | gpui_platform |
| openssl-probe | 0.2.2 | `MIT OR Apache-2.0` | linked | Linux | rustls-platform-verifier, ureq |
| option-ext | 0.2.0 | `MPL-2.0` | linked | all six | dirs, gpui_platform |
| opus2 | 0.4.0 | `MIT/Apache-2.0` | linked | all six | direct |
| ordered-float | 5.5.1 | `MIT` | linked | Linux | gpui_platform, wgpu |
| ordered-stream | 0.2.0 | `MIT OR Apache-2.0` | linked | Linux | ashpd, gpui_platform, zbus, zbus-secret-service-keyring-store |
| oxc-browserslist | 5.0.2 | `MIT` | linked | all six | oxc_transformer |
| oxc_allocator | 0.165.1 | `MIT` | linked | all six | direct, oxc_codegen, oxc_diagnostics, oxc_parser, +3 |
| oxc_ast | 0.165.1 | `MIT` | linked | all six | oxc_codegen, oxc_parser, oxc_semantic, oxc_transformer |
| oxc_ast_macros | 0.165.1 | `MIT` | proc-macro | all six | oxc_codegen, oxc_diagnostics, oxc_parser, oxc_semantic, +2 |
| oxc_ast_visit | 0.165.1 | `MIT` | linked | all six | oxc_codegen, oxc_parser, oxc_semantic, oxc_transformer |
| oxc_codegen | 0.165.1 | `MIT` | linked | all six | direct |
| oxc_compat | 0.165.1 | `MIT` | linked | all six | oxc_transformer |
| oxc_data_structures | 0.165.1 | `MIT` | linked | all six | oxc_allocator, oxc_codegen, oxc_diagnostics, oxc_parser, +3 |
| oxc_diagnostics | 0.165.1 | `MIT` | linked | all six | direct, oxc_codegen, oxc_parser, oxc_semantic, +1 |
| oxc_ecmascript | 0.165.1 | `MIT` | linked | all six | oxc_codegen, oxc_parser, oxc_semantic, oxc_transformer |
| oxc_estree | 0.165.1 | `MIT` | linked | all six | oxc_codegen, oxc_diagnostics, oxc_parser, oxc_semantic, +2 |
| oxc_index | 5.0.1 | `MIT` | linked | all six | oxc_codegen, oxc_parser, oxc_semantic, oxc_transformer |
| oxc_parser | 0.165.1 | `MIT` | linked | all six | direct |
| oxc_regular_expression | 0.165.1 | `MIT` | linked | all six | oxc_codegen, oxc_parser, oxc_semantic, oxc_transformer |
| oxc_semantic | 0.165.1 | `MIT` | linked | all six | direct, oxc_codegen, oxc_transformer |
| oxc_span | 0.165.1 | `MIT` | linked | all six | direct, oxc_codegen, oxc_diagnostics, oxc_parser, +2 |
| oxc_str | 0.165.1 | `MIT` | linked | all six | oxc_codegen, oxc_parser, oxc_semantic, oxc_transformer |
| oxc_syntax | 0.165.1 | `MIT` | linked | all six | oxc_codegen, oxc_parser, oxc_semantic, oxc_transformer |
| oxc_transformer | 0.165.1 | `MIT` | linked | all six | direct |
| oxc_traverse | 0.165.1 | `MIT` | linked | all six | oxc_transformer |
| oxideav-aac | 0.2.0 | `MIT` | linked | Linux, macOS (dev on Windows) | direct |
| oxideav-core | 0.1.45 | `MIT` | linked | Linux, macOS (dev on Windows) | direct, oxideav-aac |
| parking | 2.2.1 | `Apache-2.0 OR MIT` | linked | all six | direct, async-channel, async-io, gpui_platform, +1 |
| parking_lot | 0.12.5 | `MIT OR Apache-2.0` | linked | all six | direct, glycin-ng-rav1d, gpui_http_client, gpui_platform, +3 |
| parking_lot_core | 0.9.12 | `MIT OR Apache-2.0` | linked | all six | glycin-ng-rav1d, gpui_http_client, gpui_platform, gpui_scheduler, +3 |
| paste | 1.0.15 | `MIT OR Apache-2.0` | proc-macro | all six | glycin-ng-rav1d, rav1e |
| pastey | 0.1.1 | `MIT OR Apache-2.0` | proc-macro | all six | rav1e |
| pastey | 0.2.3 | `MIT OR Apache-2.0` | proc-macro | Linux, macOS | gpui_platform, wgpu |
| pathfinder_geometry | 0.5.1 | `MIT/Apache-2.0` | linked | Linux, macOS | gpui_platform |
| pathfinder_simd | 0.5.7 | `MIT OR Apache-2.0` | linked | Linux, macOS | gpui_platform |
| pbkdf2 | 0.12.2 | `MIT OR Apache-2.0` | linked | all six | srt-protocol |
| pbkdf2 | 0.13.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| pem-rfc7468 | 1.0.0 | `Apache-2.0 OR MIT` | linked | all six | str0m |
| percent-encoding | 2.3.2 | `MIT OR Apache-2.0` | linked | all six | gpui_http_client, gpui_platform, oxc_codegen, oxc_diagnostics, +6 |
| phf | 0.13.1 | `MIT` | linked | Linux | gpui_platform |
| phf | 0.14.0 | `MIT` | linked | all six | oxc_codegen, oxc_parser, oxc_semantic, oxc_transformer |
| phf_generator | 0.13.1 | `MIT` | build | Linux | gpui_platform |
| phf_generator | 0.14.0 | `MIT` | build | all six | oxc_codegen, oxc_diagnostics, oxc_parser, oxc_semantic, +2 |
| phf_macros | 0.13.1 | `MIT` | proc-macro | Linux | gpui_platform |
| phf_macros | 0.14.0 | `MIT` | proc-macro | all six | oxc_codegen, oxc_diagnostics, oxc_parser, oxc_semantic, +2 |
| phf_shared | 0.13.1 | `MIT` | linked | Linux | gpui_platform |
| phf_shared | 0.14.0 | `MIT` | linked | all six | oxc_codegen, oxc_parser, oxc_semantic, oxc_transformer |
| pico-args | 0.5.0 | `MIT` | linked | all six | resvg, usvg |
| pin-project | 1.2.0 | `Apache-2.0 OR MIT` | linked | all six | direct |
| pin-project-internal | 1.2.0 | `Apache-2.0 OR MIT` | proc-macro | all six | pin-project |
| pin-project-lite | 0.2.19 | `Apache-2.0 OR MIT` | linked | all six | ashpd, async-channel, async-io, futures, +9 |
| piper | 0.2.5 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| pkcs8 | 0.11.0 | `Apache-2.0 OR MIT` | linked | all six | str0m |
| pkg-config | 0.3.34 | `MIT OR Apache-2.0` | build | all six | gpui_platform, mlua, opus2, wgpu |
| png | 0.18.1 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_platform, image, resvg |
| polling | 3.12.0 | `Apache-2.0 OR MIT` | linked | Linux | async-io, gpui_platform, zbus-secret-service-keyring-store |
| pollster | 0.2.5 | `Apache-2.0/MIT` | dev | all six | postage |
| pollster | 0.4.0 | `Apache-2.0/MIT` | linked | all six | direct |
| polycool | 0.4.0 | `MIT OR Apache-2.0` | linked | all six | resvg, usvg |
| polyval | 0.6.2 | `Apache-2.0 OR MIT` | linked | all six | srt-protocol |
| postage | 0.5.0 | `MIT` | dev | all six | direct |
| postcard | 1.2.0 | `MIT OR Apache-2.0` | linked | all six | oxc_transformer, wasmtime |
| potential_utf | 0.1.6 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| powerfmt | 0.2.1 | `MIT OR Apache-2.0` | linked | all six | str0m |
| ppv-lite86 | 0.2.21 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, gpui_scheduler, rand, srt-protocol, +1 |
| presser | 0.3.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, wgpu |
| proc-macro-crate | 3.5.0 | `MIT OR Apache-2.0` | build | Linux | gpui_platform, zbus-secret-service-keyring-store |
| proc-macro2 | 1.0.107 | `MIT OR Apache-2.0` | linked | Linux (build on Windows, macOS) | accesskit, accesskit_windows, ashpd, async-trait, +49 |
| profiling | 1.0.18 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_platform, rav1e, wgpu |
| profiling-procmacros | 1.0.18 | `MIT OR Apache-2.0` | proc-macro | all six | gpui_platform, profiling, rav1e, wgpu |
| proptest | 1.12.0 | `MIT OR Apache-2.0` | dev | all six | direct |
| proptest-macro | 0.6.0 | `MIT OR Apache-2.0` | dev | all six | proptest |
| pulley-interpreter | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| pulley-macros | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | proc-macro | all six | wasmtime |
| pulseaudio | 0.3.2 | `MIT` | linked | Linux | direct |
| pxfm | 0.2.1 | `BSD-3-Clause OR Apache-2.0` | linked | all six | gpui_platform, image |
| qoi | 0.4.1 | `MIT/Apache-2.0` | linked | all six | gpui_platform, image |
| quick-error | 1.2.3 | `MIT/Apache-2.0` | dev | all six | proptest |
| quick-error | 2.0.1 | `MIT/Apache-2.0` | linked | all six | gpui_platform, image, resvg |
| quick-xml | 0.41.0 | `MIT` | build | Linux | gpui_platform |
| quote | 1.0.47 | `MIT OR Apache-2.0` | linked | Linux (build on Windows, macOS) | accesskit, accesskit_windows, ashpd, async-trait, +49 |
| rand | 0.10.5 | `MIT OR Apache-2.0` | linked | all six | str0m |
| rand | 0.8.8 | `MIT OR Apache-2.0` | linked | all six | srt-protocol |
| rand | 0.9.5 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_platform, gpui_scheduler, str0m |
| rand_chacha | 0.3.1 | `MIT OR Apache-2.0` | linked | all six | srt-protocol |
| rand_chacha | 0.9.0 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, gpui_scheduler, rand, str0m |
| rand_core | 0.10.1 | `MIT OR Apache-2.0` | linked | all six | accesskit, accesskit_windows, ashpd, gpui_platform, +4 |
| rand_core | 0.6.4 | `MIT OR Apache-2.0` | linked | all six | srt-protocol, wasmtime |
| rand_core | 0.9.5 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, gpui_scheduler, rand, str0m |
| rand_xorshift | 0.5.0 | `MIT OR Apache-2.0` | dev | all six | proptest |
| rangemap | 1.9.0 | `MIT/Apache-2.0` | linked | Linux | gpui_platform |
| rav1e | 0.8.1 | `BSD-2-Clause` | linked | all six | direct |
| raw-cpuid | 11.6.0 | `MIT` | linked | Linux, macOS (dev on Windows) | glycin-ng-rav1d |
| raw-window-handle | 0.6.2 | `MIT OR Apache-2.0 OR Zlib` | linked | all six | direct, gpui_platform, wgpu |
| raw-window-metal | 1.1.0 | `MIT OR Apache-2.0` | linked | macOS | wgpu |
| rayon | 1.12.0 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, gpui_sum_tree, image, rav1e |
| rayon-core | 1.13.0 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, gpui_sum_tree, image, rav1e |
| rcgen | 0.14.12 | `MIT OR Apache-2.0` | linked | all six | str0m |
| read-fonts | 0.37.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| read-fonts | 0.41.0 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, resvg, usvg |
| ref-cast | 1.0.27 | `MIT OR Apache-2.0` | linked | all six | gpui_shared_string, schemars |
| ref-cast-impl | 1.0.27 | `MIT OR Apache-2.0` | proc-macro | all six | gpui_shared_string, schemars |
| regalloc2 | 0.15.4 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| regex | 1.13.2 | `MIT OR Apache-2.0` | linked | all six | direct, srt-protocol |
| regex-automata | 0.4.19 | `MIT OR Apache-2.0` | linked | all six | regex, srt-protocol, tracing-subscriber |
| regex-syntax | 0.8.12 | `MIT OR Apache-2.0` | linked | all six | regex, srt-protocol, tracing-subscriber |
| relative-path | 2.1.0 | `MIT OR Apache-2.0` | linked | all six | rquickjs |
| renderdoc-sys | 1.1.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, wgpu |
| resvg | 0.49.0 | `Apache-2.0 OR MIT` | linked | all six | direct |
| rgb | 0.8.53 | `MIT` | linked | all six | resvg |
| ring | 0.17.14 | `Apache-2.0 AND ISC` | linked | all six | direct, rustls, rustls-platform-verifier, ureq |
| roxmltree | 0.21.3 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, resvg, usvg |
| rquickjs | 0.15.0 | `MIT` | linked | all six | direct |
| rquickjs-core | 0.15.0 | `MIT` | linked | all six | rquickjs |
| rquickjs-sys | 0.15.0 | `MIT` | linked | all six | rquickjs |
| rtrb | 0.4.1 | `MIT OR Apache-2.0` | linked | all six | direct |
| rubato | 5.1.1 | `MIT OR Apache-2.0` | linked | all six | direct |
| rustc-demangle | 0.1.28 | `MIT/Apache-2.0` | linked | all six | backtrace, gpui_platform, gpui_scheduler |
| rustc-hash | 1.1.0 | `Apache-2.0/MIT` | linked | all six | gpui_platform, naga, wgpu |
| rustc-hash | 2.1.4 | `Apache-2.0 OR MIT` | linked | all six | gpui_platform, gpui_util, mlua, oxc_allocator, +9 |
| rustc_version | 0.4.1 | `MIT OR Apache-2.0` | build | all six | derive_more, embed-resource, gpui_platform, srt-protocol |
| rustix | 1.1.6 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | linked | Linux, macOS | direct, async-io, fs4, gpui_platform, +3 |
| rustls | 0.23.49 | `Apache-2.0 OR ISC OR MIT` | linked | all six | direct, rustls-platform-verifier, ureq |
| rustls-native-certs | 0.8.5 | `Apache-2.0 OR ISC OR MIT` | linked | Linux | rustls-platform-verifier, ureq |
| rustls-pki-types | 1.16.0 | `MIT OR Apache-2.0` | linked | all six | rustls, rustls-platform-verifier, str0m, ureq |
| rustls-platform-verifier | 0.7.1 | `MIT OR Apache-2.0` | linked | all six | direct, ureq |
| rustls-webpki | 0.103.17 | `ISC` | linked | all six | rustls, rustls-platform-verifier, ureq |
| rustversion | 1.0.23 | `MIT OR Apache-2.0` | proc-macro | all six | gpui_platform, oxc_codegen, oxc_parser, oxc_semantic, +2 |
| rusty-fork | 0.3.1 | `MIT/Apache-2.0` | dev | all six | proptest |
| ryu | 1.0.23 | `Apache-2.0 OR BSL-1.0` | linked | all six | gpui_http_client, gpui_platform |
| same-file | 1.0.6 | `Unlicense/MIT` | linked | Linux, macOS | gpui_platform |
| schemars | 1.2.3 | `MIT` | linked | all six | direct, gpui_shared_string |
| schemars_derive | 1.2.3 | `MIT` | proc-macro | all six | gpui_shared_string, schemars |
| scoped-tls | 1.0.1 | `MIT/Apache-2.0` | linked | Linux | gpui_platform |
| scopeguard | 1.2.0 | `MIT OR Apache-2.0` | linked | all six | glycin-ng-rav1d, gpui_http_client, gpui_platform, gpui_scheduler, +5 |
| sctp-proto | 0.10.9 | `MIT OR Apache-2.0` | linked | all six | str0m |
| seahash | 4.1.0 | `MIT` | linked | all six | direct |
| sec1 | 0.8.1 | `Apache-2.0 OR MIT` | linked | all six | str0m |
| secret-service | 5.2.0 | `MIT OR Apache-2.0` | linked | Linux | zbus-secret-service-keyring-store |
| security-framework | 3.7.0 | `MIT OR Apache-2.0` | linked | macOS | apple-native-keyring-store, rustls-platform-verifier, ureq |
| security-framework-sys | 2.17.0 | `MIT OR Apache-2.0` | linked | macOS | apple-native-keyring-store, rustls-platform-verifier, ureq |
| self_cell | 1.3.0 | `Apache-2.0 OR GPL-2.0-only` | linked | all six | gpui_platform, oxc_codegen, oxc_semantic, oxc_transformer |
| semver | 1.0.28 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, wasmtime |
| seq-macro | 0.3.6 | `MIT OR Apache-2.0` | proc-macro | all six | oxc_parser |
| serde | 1.0.230 | `MIT OR Apache-2.0` | linked | all six | direct, ashpd, glycin-ng-rav1d, gpui_http_client, +25 |
| serde_bytes | 0.11.19 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| serde_core | 1.0.230 | `MIT OR Apache-2.0` | linked | all six | accesskit, accesskit_windows, apple-native-keyring-store, ashpd, +46 |
| serde_derive | 1.0.230 | `MIT OR Apache-2.0` | proc-macro | all six | ashpd, glycin-ng-rav1d, gpui_http_client, gpui_platform, +25 |
| serde_derive_internals | 0.30.0 | `MIT OR Apache-2.0` | build | all six | gpui_shared_string, schemars |
| serde_json | 1.0.157 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_http_client, gpui_platform, gpui_shared_string, +4 |
| serde_repr | 0.1.21 | `MIT OR Apache-2.0` | proc-macro | Linux | ashpd, gpui_platform, zbus, zbus-secret-service-keyring-store |
| serde_spanned | 0.6.9 | `MIT OR Apache-2.0` | build (native macOS host) | macOS | toml, toml_edit |
| serde_spanned | 1.1.3 | `MIT OR Apache-2.0` | build | Windows | embed-resource |
| serde_urlencoded | 0.7.1 | `MIT/Apache-2.0` | linked | all six | gpui_http_client, gpui_platform |
| sha-1 | 0.10.1 | `MIT OR Apache-2.0` | linked | all six | srt-protocol |
| sha1_smol | 1.0.1 | `BSD-3-Clause` | linked | Windows, Linux | accesskit, accesskit_windows, ashpd, gpui_platform, +3 |
| sha2 | 0.10.9 | `MIT OR Apache-2.0` | linked | all six | wasmtime |
| sha2 | 0.11.3 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| sharded-slab | 0.1.7 | `MIT` | linked | all six | tracing-subscriber |
| shlex | 2.0.1 | `MIT OR Apache-2.0` | build | all six | embed-resource, glycin-ng-rav1d, gpui_platform, mlua, +9 |
| signal-hook-registry | 1.4.9 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| signature | 3.0.0 | `Apache-2.0 OR MIT` | linked | all six | str0m |
| simd-adler32 | 0.3.10 | `MIT` | linked | all six | backtrace, gpui_platform, gpui_scheduler, image, +4 |
| simd_helpers | 0.1.1 | `MIT` | proc-macro | all six | rav1e |
| simdutf8 | 0.1.5 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, oxc_parser, wasmtime |
| simplecss | 0.2.2 | `Apache-2.0 OR MIT` | linked | all six | resvg, usvg |
| siphasher | 1.0.5 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, oxc_codegen, oxc_parser, oxc_semantic, +4 |
| skrifa | 0.40.0 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| skrifa | 0.44.0 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, resvg, usvg |
| slab | 0.4.12 | `MIT` | linked | all six | ashpd, async-io, futures, gpui_http_client, +5 |
| slotmap | 1.1.1 | `Zlib` | linked | all six | direct, gpui_platform, resvg, taffy, +1 |
| smallvec | 1.16.6 | `MIT OR Apache-2.0` | linked | all six | direct, glycin-ng-rav1d, gpui_http_client, gpui_platform, +18 |
| smallvec | 2.0.0 | `MIT` | linked | all six | oxc_codegen, oxc_diagnostics, oxc_parser, oxc_semantic, +1 |
| smawk | 0.3.3 | `MIT` | linked | all six | oxc_codegen, oxc_diagnostics, oxc_parser, oxc_semantic, +1 |
| smol | 2.0.2 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| smol_str | 0.3.7 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, gpui_shared_string |
| socket2 | 0.6.7 | `MIT OR Apache-2.0` | dev | all six | direct |
| spin | 0.10.1 | `MIT` | linked | all six | direct |
| spin | 0.9.9 | `MIT` | linked | all six | gpui_platform, gpui_scheduler |
| spirv | 0.4.0+sdk-1.4.341.0 | `Apache-2.0` | linked | Linux | gpui_platform, naga, wgpu |
| spki | 0.8.1 | `Apache-2.0 OR MIT` | linked | all six | str0m |
| srt-protocol | 0.5.1 | `Apache-2.0` | linked | all six | direct |
| stable_deref_trait | 1.2.1 | `MIT OR Apache-2.0` | linked | all six | gpui_http_client, gpui_platform, gpui_sum_tree, heapless, +9 |
| static_assertions | 1.1.0 | `MIT OR Apache-2.0` | linked | all six | accesskit_windows, glycin-ng-rav1d, gpui_platform, oxc_codegen, +4 |
| str0m | 0.26.0 | `MIT OR Apache-2.0` | linked | all six | direct |
| str0m-aws-lc-rs | 0.7.0 | `MIT OR Apache-2.0` | linked | all six | str0m |
| str0m-proto | 0.8.0 | `MIT OR Apache-2.0` | linked | all six | str0m |
| streaming-stats | 0.2.3 | `Unlicense/MIT` | linked | all six | srt-protocol |
| strict-num | 0.1.1 | `MIT` | linked | all six | resvg, tiny-skia-path, usvg |
| strum | 0.27.2 | `MIT` | linked | Linux, macOS (dev on Windows) | glycin-ng-rav1d |
| strum | 0.28.0 | `MIT` | linked | all six | direct, gpui_platform |
| strum_macros | 0.27.2 | `MIT` | proc-macro | Linux, macOS (dev on Windows) | glycin-ng-rav1d |
| strum_macros | 0.28.0 | `MIT` | proc-macro | all six | gpui_platform, strum |
| subtle | 2.6.1 | `BSD-3-Clause` | linked | all six | gpui_platform, rustls, rustls-platform-verifier, srt-protocol, +3 |
| svg_fmt | 0.4.5 | `MIT/Apache-2.0` | linked | all six | etagere, gpui_platform |
| svgtypes | 0.16.2 | `Apache-2.0 OR MIT` | linked | all six | resvg, usvg |
| swash | 0.2.10 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| syn | 2.0.119 | `MIT OR Apache-2.0` | build | all six | accesskit, accesskit_windows, derive_more, glycin-ng-rav1d, +30 |
| syn | 3.0.10 | `MIT OR Apache-2.0` | linked | Linux (build on Windows, macOS) | ashpd, async-trait, futures, glycin-ng-rav1d, +37 |
| synstructure | 0.14.0 | `MIT` | build | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| sys-locale | 0.3.2 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform |
| taffy | 0.16.1 | `MIT` | linked | all six | direct |
| take-until | 0.2.0 | `MIT` | linked | all six | srt-protocol |
| target-features | 0.1.6 | `MIT OR Apache-2.0` | linked | Windows x64, Linux x64, macOS x64 | gpui_platform, image |
| target-lexicon | 0.13.6 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| tempfile | 3.27.0 | `MIT OR Apache-2.0` | build (native macOS host) | macOS (dev on Windows, Linux) | proptest |
| termcolor | 1.4.1 | `Unlicense OR MIT` | linked | all six | wasmtime |
| textwrap | 0.16.4 | `MIT` | linked | all six | oxc_codegen, oxc_diagnostics, oxc_parser, oxc_semantic, +1 |
| thiserror | 1.0.69 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_platform, pulseaudio, srt-protocol |
| thiserror | 2.0.21 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_platform, naga, oxc_transformer, +6 |
| thiserror-impl | 1.0.69 | `MIT OR Apache-2.0` | proc-macro | all six | gpui_platform, pulseaudio, srt-protocol, thiserror |
| thiserror-impl | 2.0.21 | `MIT OR Apache-2.0` | proc-macro | all six | gpui_platform, naga, oxc_transformer, oxideav-aac, +6 |
| thread_local | 1.1.10 | `MIT OR Apache-2.0` | linked | all six | tracing-subscriber |
| tiff | 0.11.3 | `MIT` | linked | all six | gpui_platform, image |
| time | 0.3.55 | `MIT OR Apache-2.0` | linked | all six | str0m |
| time-core | 0.1.9 | `MIT OR Apache-2.0` | linked | all six | str0m |
| tiny-keccak | 2.0.2 | `CC0-1.0` | build | Linux | gpui_platform |
| tiny-skia | 0.12.0 | `BSD-3-Clause` | linked | all six | resvg |
| tiny-skia-path | 0.12.0 | `BSD-3-Clause` | linked | all six | direct, resvg, usvg |
| tinystr | 0.8.5 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| tinyvec | 1.13.3 | `Zlib OR Apache-2.0 OR MIT` | linked | all six | gpui_platform, resvg, usvg |
| to_method | 1.1.0 | `CC0-1.0` | linked | Linux, macOS (dev on Windows) | glycin-ng-rav1d |
| toml | 0.8.23 | `MIT OR Apache-2.0` | build (native macOS host) | macOS | cbindgen |
| toml | 1.2.3+spec-1.1.0 | `MIT OR Apache-2.0` | build | Windows | embed-resource |
| toml_datetime | 0.6.11 | `MIT OR Apache-2.0` | build (native macOS host) | macOS | toml, toml_edit |
| toml_datetime | 1.1.3+spec-1.1.0 | `MIT OR Apache-2.0` | build | Windows, Linux | embed-resource, gpui_platform, zbus-secret-service-keyring-store |
| toml_edit | 0.22.27 | `MIT OR Apache-2.0` | build (native macOS host) | macOS | toml |
| toml_edit | 0.25.21+spec-1.1.0 | `MIT OR Apache-2.0` | build | Linux | gpui_platform, zbus-secret-service-keyring-store |
| toml_parser | 1.1.7+spec-1.1.0 | `MIT OR Apache-2.0` | build | Windows, Linux | embed-resource, gpui_platform, zbus-secret-service-keyring-store |
| toml_write | 0.1.2 | `MIT OR Apache-2.0` | build (native macOS host) | macOS | toml_edit |
| toml_writer | 1.2.0+spec-1.1.0 | `MIT OR Apache-2.0` | build | Windows | embed-resource |
| tracing | 0.1.44 | `MIT` | linked | all six | direct, ashpd, gpui_platform, str0m, +3 |
| tracing-attributes | 0.1.32 | `MIT` | proc-macro | all six | ashpd, gpui_platform, str0m, tracing, +3 |
| tracing-core | 0.1.37 | `MIT` | linked | all six | ashpd, gpui_platform, str0m, tracing, +3 |
| tracing-log | 0.2.0 | `MIT` | linked | all six | tracing-subscriber |
| tracing-subscriber | 0.3.23 | `MIT` | linked | all six | direct |
| ttf-parser | 0.25.1 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_platform |
| typenum | 1.20.1 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, srt-protocol, str0m, wasmtime, +1 |
| unarray | 0.1.4 | `MIT OR Apache-2.0` | dev | all six | proptest |
| unicode-bidi | 0.3.18 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, resvg, usvg |
| unicode-id-start | 1.5.0 | `(MIT OR Apache-2.0) AND Unicode-3.0` | linked | all six | oxc_codegen, oxc_parser, oxc_semantic, oxc_transformer |
| unicode-ident | 1.0.27 | `(MIT OR Apache-2.0) AND Unicode-3.0` | linked | all six | ashpd, gpui_platform, naga, wgpu, +2 |
| unicode-linebreak | 0.1.5 | `Apache-2.0` | linked | Linux | gpui_platform |
| unicode-script | 0.5.9 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, resvg, usvg |
| unicode-segmentation | 1.14.0 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_platform, oxc_codegen, oxc_diagnostics, +3 |
| unicode-vo | 0.1.0 | `MIT/Apache-2.0` | linked | all six | resvg, usvg |
| unicode-width | 0.2.3 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, naga, oxc_codegen, oxc_diagnostics, +4 |
| universal-hash | 0.5.1 | `MIT OR Apache-2.0` | linked | all six | srt-protocol |
| untrusted | 0.9.0 | `ISC` | linked | all six | ring, rustls, rustls-platform-verifier, ureq |
| ureq | 3.6.0 | `MIT OR Apache-2.0` | linked | all six | direct |
| ureq-proto | 0.7.2 | `MIT OR Apache-2.0` | linked | all six | ureq |
| url | 2.5.9 | `MIT OR Apache-2.0` | linked | all six | direct, gpui_http_client, gpui_platform, srt-protocol |
| usvg | 0.49.0 | `Apache-2.0 OR MIT` | linked | all six | direct, resvg |
| utf8-zero | 0.8.1 | `MIT OR Apache-2.0` | linked | all six | ureq |
| utf8_iter | 1.1.0 | `Apache-2.0 OR MIT` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| utf_types | 1.0.0 | `Apache-2.0 OR MIT` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| uuid | 1.29.3 | `Apache-2.0 OR MIT` | linked | all six | direct, accesskit, accesskit_windows, ashpd, +3 |
| v_frame | 0.3.9 | `BSD-2-Clause` | linked | all six | rav1e |
| version_check | 0.9.5 | `MIT/Apache-2.0` | build | all six | gpui_platform, resvg, slotmap, srt-protocol, +4 |
| visibility | 0.1.1 | `Zlib OR MIT OR Apache-2.0` | proc-macro | all six | rubato |
| vswhom | 0.1.0 | `MIT` | build | Windows | embed-resource |
| vswhom-sys | 0.1.3 | `MIT` | build | Windows | embed-resource |
| wait-timeout | 0.2.1 | `MIT/Apache-2.0` | dev | all six | proptest |
| waker-fn | 1.2.0 | `Apache-2.0 OR MIT` | linked | all six | direct |
| walkdir | 2.5.1 | `Unlicense/MIT` | linked | Linux, macOS | gpui_platform |
| wasm-encoder | 0.254.2 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | linked | all six | wasmtime |
| wasm-metadata | 0.254.2 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | build | all six | wasmtime |
| wasmparser | 0.254.2 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | linked | all six | wasmtime |
| wasmprinter | 0.254.2 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | linked | all six | wasmtime |
| wasmtime | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | direct |
| wasmtime-environ | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| wasmtime-internal-component-macro | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | proc-macro | all six | wasmtime |
| wasmtime-internal-component-util | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| wasmtime-internal-core | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| wasmtime-internal-cranelift | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| wasmtime-internal-jit-icache-coherence | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| wasmtime-internal-unwinder | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | linked | all six | wasmtime |
| wasmtime-internal-versioned-export-macros | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | proc-macro | all six | wasmtime |
| wasmtime-internal-wit-bindgen | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | build | all six | wasmtime |
| wast | 254.0.2 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | dev | all six | wat |
| wat | 1.254.2 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | dev | all six | direct |
| wayland-backend | 0.3.17 | `MIT` | linked | Linux | gpui_platform |
| wayland-client | 0.31.15 | `MIT` | linked | Linux | gpui_platform |
| wayland-cursor | 0.31.14 | `MIT` | linked | Linux | gpui_platform |
| wayland-protocols | 0.32.13 | `MIT` | linked | Linux | gpui_platform |
| wayland-protocols-plasma | 0.3.12 | `MIT` | linked | Linux | gpui_platform |
| wayland-protocols-wlr | 0.3.12 | `MIT` | linked | Linux | gpui_platform |
| wayland-scanner | 0.31.11 | `MIT` | proc-macro | Linux | gpui_platform |
| wayland-sys | 0.31.11 | `MIT` | linked | Linux | gpui_platform, wgpu |
| web-time | 1.1.0 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, gpui_scheduler |
| weezl | 0.1.12 | `MIT OR Apache-2.0` | linked | all six | gpui_platform, image, resvg |
| wgpu | 31.0.1 | `MIT OR Apache-2.0` | linked | Linux, macOS | direct, gpui_platform |
| wgpu-core | 31.0.1 | `MIT OR Apache-2.0` | linked | Linux, macOS | gpui_platform, wgpu |
| wgpu-core-deps-apple | 31.0.1 | `MIT OR Apache-2.0` | linked | macOS | wgpu |
| wgpu-core-deps-linux-android-bsd | 31.0.1 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, wgpu |
| wgpu-hal | 31.0.1 | `MIT OR Apache-2.0` | linked | Linux, macOS | gpui_platform, wgpu |
| wgpu-naga-bridge | 31.0.1 | `MIT OR Apache-2.0` | linked | Linux, macOS | gpui_platform, wgpu |
| wgpu-sync | 31.0.1 | `MIT OR Apache-2.0` | linked | Linux, macOS | gpui_platform, wgpu |
| wgpu-types | 31.0.1 | `MIT OR Apache-2.0` | linked | Linux, macOS | gpui_platform, wgpu |
| which | 8.0.7 | `MIT` | linked | Windows (build on Linux, macOS) | gpui_util, mlua |
| wide | 1.8.0 | `Zlib OR Apache-2.0 OR MIT` | linked | Linux, macOS (dev on Windows) | nanomp3 |
| winapi-util | 0.1.11 | `Unlicense OR MIT` | linked | Windows | wasmtime |
| windowfunctions | 0.1.1 | `MIT` | linked | all six | rubato |
| windows | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | direct |
| windows | 0.62.2 | `MIT OR Apache-2.0` | linked | Windows | direct, accesskit_windows |
| windows-collections | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | windows |
| windows-collections | 0.3.2 | `MIT OR Apache-2.0` | linked | Windows | accesskit_windows, windows |
| windows-core | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | direct, windows |
| windows-core | 0.62.2 | `MIT OR Apache-2.0` | linked | Windows | direct, accesskit_windows, windows, windows-numerics |
| windows-future | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | windows |
| windows-future | 0.3.2 | `MIT OR Apache-2.0` | linked | Windows | accesskit_windows, windows |
| windows-implement | 0.101.0 | `MIT OR Apache-2.0` | proc-macro | Windows | windows, windows-core |
| windows-implement | 0.60.2 | `MIT OR Apache-2.0` | proc-macro | Windows | accesskit_windows, windows, windows-core, windows-numerics |
| windows-interface | 0.101.0 | `MIT OR Apache-2.0` | proc-macro | Windows | windows, windows-core |
| windows-interface | 0.59.3 | `MIT OR Apache-2.0` | proc-macro | Windows | accesskit_windows, windows, windows-core, windows-numerics |
| windows-link | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | dirs, fs4, windows, windows-core, +1 |
| windows-link | 0.2.1 | `MIT OR Apache-2.0` | linked | Windows | accesskit_windows, backtrace, gpui_http_client, gpui_scheduler, +12 |
| windows-native-keyring-store | 1.1.0 | `MIT OR Apache-2.0` | linked | Windows | direct |
| windows-numerics | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | windows |
| windows-numerics | 0.3.1 | `MIT OR Apache-2.0` | linked | Windows | direct, accesskit_windows, windows |
| windows-reference | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | windows |
| windows-registry | 0.6.1 | `MIT OR Apache-2.0` | linked | Windows | direct |
| windows-result | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | windows, windows-core |
| windows-result | 0.4.1 | `MIT OR Apache-2.0` | linked | Windows | accesskit_windows, windows, windows-core, windows-numerics, +1 |
| windows-strings | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | windows, windows-core |
| windows-strings | 0.5.1 | `MIT OR Apache-2.0` | linked | Windows | accesskit_windows, windows, windows-core, windows-numerics, +1 |
| windows-sys | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | direct, dirs, fs4 |
| windows-sys | 0.52.0 | `MIT OR Apache-2.0` | linked | Windows arm64 | ring, rustls, rustls-platform-verifier, ureq |
| windows-sys | 0.61.2 | `MIT OR Apache-2.0` | linked | Windows | rustls-platform-verifier, tracing-subscriber, ureq, wasmtime, +1 |
| windows-targets | 0.52.6 | `MIT OR Apache-2.0` | linked | Windows arm64 | ring, rustls, rustls-platform-verifier, ureq |
| windows-threading | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | windows |
| windows-threading | 0.2.1 | `MIT OR Apache-2.0` | linked | Windows | accesskit_windows, windows |
| windows-time | 0.101.0 | `MIT OR Apache-2.0` | linked | Windows | windows |
| windows_aarch64_msvc | 0.52.6 | `MIT OR Apache-2.0` | linked | Windows arm64 | ring, rustls, rustls-platform-verifier, ureq |
| winnow | 0.7.15 | `MIT` | build (native macOS host) | macOS | toml_edit |
| winnow | 1.0.5 | `MIT` | linked | Linux (build on Windows) | ashpd, embed-resource, gpui_platform, zbus, +1 |
| winreg | 0.56.0 | `MIT` | build | Windows | embed-resource |
| winresource | 0.1.34 | `MIT` | build | all six | direct |
| wit-component | 0.254.2 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | build | all six | wasmtime |
| wit-parser | 0.254.2 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | build | all six | wasmtime |
| writeable | 0.6.4 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| x11rb | 0.13.2 | `MIT OR Apache-2.0` | linked | Linux | direct, gpui_platform |
| x11rb-protocol | 0.13.2 | `MIT OR Apache-2.0` | linked | Linux | gpui_platform, x11rb |
| x509-cert | 0.3.2 | `Apache-2.0 OR MIT` | linked | all six | str0m |
| xcursor | 0.3.12 | `MIT` | linked | Linux | gpui_platform, x11rb |
| xkbcommon | 0.8.0 | `MIT` | linked | Linux | gpui_platform |
| xkeysym | 0.2.1 | `MIT OR Apache-2.0 OR Zlib` | linked | Linux | gpui_platform |
| xmlwriter | 0.1.0 | `MIT` | linked | all six | resvg, usvg |
| y4m | 0.8.0 | `MIT` | linked | all six | rav1e |
| yasna | 0.6.0 | `MIT OR Apache-2.0` | linked | all six | str0m |
| yazi | 0.2.2 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| yeslogic-fontconfig-sys | 6.0.2 | `MIT` | linked | Linux | gpui_platform |
| yoke | 0.8.4 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| yoke-derive | 0.8.4 | `Unicode-3.0` | proc-macro | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| zbus | 5.19.2 | `MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| zbus | 6.11.0 | `MIT` | linked | Linux | direct, ashpd, gpui_platform |
| zbus-lockstep | 0.5.2 | `MIT` | linked | Linux | gpui_platform |
| zbus-lockstep-macros | 0.5.2 | `MIT` | proc-macro | Linux | gpui_platform |
| zbus-secret-service-keyring-store | 1.0.1 | `MIT OR Apache-2.0` | linked | Linux | direct |
| zbus_macros | 5.19.2 | `MIT` | proc-macro | Linux | gpui_platform, zbus-secret-service-keyring-store |
| zbus_macros | 6.11.0 | `MIT` | proc-macro | Linux | ashpd, gpui_platform, zbus |
| zbus_names | 4.3.5 | `MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| zbus_utils | 6.2.1 | `MIT` | linked | Linux | ashpd, gpui_platform, zbus |
| zbus_xml | 5.2.1 | `MIT` | linked | Linux | gpui_platform |
| zcheapstr | 1.4.0 | `MIT` | linked | Linux | ashpd, gpui_platform, zbus, zbus-secret-service-keyring-store |
| zed-font-kit | 0.3.0 | `MIT OR Apache-2.0` | linked | Linux, macOS | gpui_platform |
| zed-xim | 0.3.0 | `MIT` | linked | Linux | gpui_platform |
| zed-xim-ctext | 0.3.0 | `MIT` | linked | Linux | gpui_platform |
| zed-xim-parser | 0.3.0 | `MIT` | linked | Linux | gpui_platform |
| zeno | 0.3.3 | `Apache-2.0 OR MIT` | linked | Linux | gpui_platform |
| zerocopy | 0.7.35 | `BSD-2-Clause OR Apache-2.0 OR MIT` | linked | Linux, macOS (dev on Windows) | glycin-ng-rav1d |
| zerocopy | 0.8.66 | `BSD-2-Clause OR Apache-2.0 OR MIT` | linked | all six | gpui_platform, gpui_scheduler, image, naga, +4 |
| zerocopy-derive | 0.7.35 | `BSD-2-Clause OR Apache-2.0 OR MIT` | proc-macro | Linux, macOS (dev on Windows) | glycin-ng-rav1d |
| zerocopy-derive | 0.8.66 | `BSD-2-Clause OR Apache-2.0 OR MIT` | proc-macro | all six | gpui_platform, gpui_scheduler, image, naga, +4 |
| zerofrom | 0.1.8 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| zerofrom-derive | 0.1.8 | `Unicode-3.0` | proc-macro | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| zeroize | 1.9.2 | `Apache-2.0 OR MIT` | linked | all six | gpui_platform, rustls, rustls-platform-verifier, str0m, +3 |
| zeroize_derive | 1.5.0 | `Apache-2.0 OR MIT` | proc-macro | Linux | gpui_platform, rustls, rustls-platform-verifier, str0m, +2 |
| zerotrie | 0.2.5 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| zerovec | 0.11.9 | `Unicode-3.0` | linked | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| zerovec-derive | 0.11.7 | `Unicode-3.0` | proc-macro | all six | gpui_http_client, gpui_platform, icu_segmenter, oxc_codegen, +6 |
| zgvariant | 2.0.0 | `MIT` | linked | Linux | gpui_platform |
| zgvariant_derive | 2.0.0 | `MIT` | proc-macro | Linux | gpui_platform |
| zmij | 1.0.23 | `MIT` | linked | all six | gpui_http_client, gpui_platform, gpui_shared_string, oxc_codegen, +7 |
| zmij_ecma | 1.0.23 | `MIT` | linked | all six | oxc_codegen, oxc_parser, oxc_semantic, oxc_transformer |
| zocket | 0.3.0 | `MIT` | linked | Linux | ashpd, gpui_platform, zbus |
| zruntime | 0.3.1 | `MIT` | linked | Linux | ashpd, gpui_platform, zbus |
| zune-core | 0.5.4 | `MIT OR Apache-2.0 OR Zlib` | linked | all six | gpui_platform, image, resvg |
| zune-inflate | 0.2.54 | `MIT OR Apache-2.0 OR Zlib` | linked | all six | gpui_platform, image |
| zune-jpeg | 0.5.15 | `MIT OR Apache-2.0 OR Zlib` | linked | all six | gpui_platform, image, resvg |
| zvariant | 5.15.2 | `MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |
| zvariant_derive | 5.15.1 | `MIT` | proc-macro | Linux | gpui_platform, zbus-secret-service-keyring-store |
| zvariant_utils | 4.2.1 | `MIT` | linked | Linux | gpui_platform, zbus-secret-service-keyring-store |

<!-- end:appendix-a -->

## Appendix B: crates that are never built

In `cargo metadata --filter-platform` for at least one of the six
targets, and in none of the trees.

<!-- generated:appendix-b -->

| Crate | Version | Licence (declared) | Kind | Targets | Pulled in by |
|---|---|---|---|---|---|
| addr2line | 0.26.1 | `Apache-2.0 OR MIT` | not built | all six | wasmtime |
| alloca | 0.4.0 | `MIT` | not built | all six | criterion |
| anes | 0.1.6 | `MIT OR Apache-2.0` | not built | all six | criterion |
| anstyle | 1.0.14 | `MIT OR Apache-2.0` | not built | all six | clap_builder |
| asn1-rs | 0.7.2 | `MIT OR Apache-2.0` | not built | all six | der-parser, oid-registry, x509-parser |
| asn1-rs-derive | 0.6.0 | `MIT OR Apache-2.0` | not built | all six | asn1-rs |
| asn1-rs-impl | 0.2.0 | `MIT/Apache-2.0` | not built | all six | asn1-rs |
| avif-serialize | 0.8.9 | `BSD-3-Clause` | not built | all six | ravif |
| bit-vec | 0.9.1 | `Apache-2.0 OR MIT` | not built | all six | yasna |
| block2 | 0.5.1 | `MIT` | not built | macOS | objc2-app-kit, objc2-core-data, objc2-core-image, objc2-foundation, +2 |
| borsh | 1.8.1 | `MIT OR Apache-2.0` | not built | all six | bit-vec |
| borsh-derive | 1.8.1 | `Apache-2.0` | not built | all six | borsh |
| c-enum | 0.2.3 | `MIT OR Apache-2.0` | not built | Linux | perf-event-data, perf-event2 |
| cast | 0.3.0 | `MIT OR Apache-2.0` | not built | all six | criterion, criterion-plot |
| ciborium | 0.2.2 | `Apache-2.0` | not built | all six | criterion |
| ciborium-io | 0.2.2 | `Apache-2.0` | not built | all six | ciborium, ciborium-ll |
| ciborium-ll | 0.2.2 | `Apache-2.0` | not built | all six | ciborium |
| clap | 4.6.7 | `MIT OR Apache-2.0` | not built | all six | criterion |
| clap_builder | 4.6.7 | `MIT OR Apache-2.0` | not built | all six | clap |
| clap_lex | 1.1.1 | `MIT OR Apache-2.0` | not built | all six | clap_builder |
| cpp_demangle | 0.5.1 | `MIT OR Apache-2.0` | not built | all six | wasmtime-environ |
| criterion | 0.8.2 | `Apache-2.0 OR MIT` | not built | all six | gpui_bench_metrics |
| criterion-plot | 0.8.2 | `Apache-2.0 OR MIT` | not built | all six | criterion |
| data-encoding | 2.11.1 | `MIT` | not built | all six | x509-parser |
| der-parser | 10.0.0 | `MIT OR Apache-2.0` | not built | all six | x509-parser |
| embedded-io | 0.4.0 | `MIT OR Apache-2.0` | not built | all six | postcard |
| embedded-io | 0.6.1 | `MIT OR Apache-2.0` | not built | all six | postcard |
| gpui | 0.3.0 | `Apache-2.0` | not built | all six | gpui_platform, gpui_platform_apple, gpui_platform_linux, gpui_platform_macos, +5 |
| gpui_bench_metrics | 0.3.0 | `Apache-2.0` | not built | all six | gpui |
| gpui_platform_windows | 0.3.0 | `Apache-2.0` | not built | Windows | gpui_platform |
| gpui_renderer_d3d11 | 0.3.0 | `Apache-2.0` | not built | Windows | gpui_platform_windows |
| imgref | 1.12.3 | `CC0-1.0 OR Apache-2.0` | not built | all six | loop9, ravif |
| itertools | 0.13.0 | `MIT OR Apache-2.0` | not built | all six | criterion, criterion-plot |
| jiff-static | 0.2.46 | `Unlicense OR MIT` | not built | all six | jiff |
| loop9 | 0.1.5 | `MIT` | not built | all six | ravif |
| memoffset | 0.9.1 | `MIT` | not built | Linux | perf-event-open-sys2 |
| minimal-lexical | 0.2.1 | `MIT/Apache-2.0` | not built | all six | nom |
| nom | 7.1.3 | `MIT` | not built | all six | asn1-rs, der-parser, rusticata-macros, x509-parser |
| ntapi | 0.4.3 | `Apache-2.0 OR MIT` | not built | Windows | sysinfo |
| objc2-core-data | 0.2.2 | `MIT` | not built | macOS | objc2-app-kit |
| objc2-core-image | 0.2.2 | `MIT` | not built | macOS | objc2-app-kit |
| objc2-io-surface | 0.3.2 | `Zlib OR Apache-2.0 OR MIT` | not built | macOS | objc2-core-graphics, objc2-core-video |
| objc2-metal | 0.2.2 | `MIT` | not built | macOS | objc2-core-image, objc2-quartz-core |
| objc2-quartz-core | 0.2.2 | `MIT` | not built | macOS | objc2-app-kit |
| oid-registry | 0.8.1 | `MIT OR Apache-2.0` | not built | all six | x509-parser |
| oorandom | 11.1.5 | `MIT` | not built | all six | criterion |
| page_size | 0.6.0 | `MIT/Apache-2.0` | not built | all six | criterion |
| perf-event-data | 0.1.8 | `MIT OR Apache-2.0` | not built | Linux | perf-event2 |
| perf-event-open-sys2 | 5.0.6 | `MIT OR Apache-2.0` | not built | Linux | perf-event-data, perf-event2 |
| perf-event2 | 0.7.4 | `MIT OR Apache-2.0` | not built | Linux | gpui_bench_metrics |
| plotters | 0.3.7 | `MIT` | not built | all six | criterion |
| plotters-backend | 0.3.7 | `MIT` | not built | all six | plotters, plotters-svg |
| plotters-svg | 0.3.7 | `MIT` | not built | all six | plotters |
| ravif | 0.13.0 | `BSD-3-Clause` | not built | all six | image |
| rusticata-macros | 4.1.0 | `MIT/Apache-2.0` | not built | all six | asn1-rs, der-parser, x509-parser |
| synstructure | 0.13.2 | `MIT` | not built | all six | asn1-rs-derive |
| sysinfo | 0.31.4 | `MIT` | not built | Windows, Linux | zed-scap |
| time-macros | 0.2.32 | `MIT OR Apache-2.0` | not built | all six | time |
| tinytemplate | 1.2.1 | `Apache-2.0 OR MIT` | not built | all six | criterion |
| tokio | 1.54.2 | `MIT` | not built | Linux | zbus |
| untrusted | 0.7.1 | `ISC` | not built | all six | aws-lc-rs |
| wasm-bindgen | 0.2.130 | `MIT OR Apache-2.0` | not built | all six | rav1e |
| wasm-bindgen-macro | 0.2.130 | `MIT OR Apache-2.0` | not built | all six | wasm-bindgen |
| wasm-bindgen-macro-support | 0.2.130 | `MIT OR Apache-2.0` | not built | all six | wasm-bindgen-macro |
| wasm-bindgen-shared | 0.2.130 | `MIT OR Apache-2.0` | not built | all six | wasm-bindgen, wasm-bindgen-macro-support |
| wasmtime-internal-fiber | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | not built | all six | wasmtime |
| wasmtime-internal-jit-debug | 48.0.12 | `Apache-2.0 WITH LLVM-exception` | not built | all six | wasmtime |
| winapi | 0.3.9 | `MIT/Apache-2.0` | not built | Windows | ntapi, page_size |
| windows | 0.57.0 | `MIT OR Apache-2.0` | not built | Windows | sysinfo |
| windows | 0.61.3 | `MIT OR Apache-2.0` | not built | Windows | windows-capture, zed-scap |
| windows-capture | 1.5.0 | `MIT` | not built | Windows | zed-scap |
| windows-collections | 0.2.0 | `MIT OR Apache-2.0` | not built | Windows | windows |
| windows-core | 0.57.0 | `MIT OR Apache-2.0` | not built | Windows | windows |
| windows-core | 0.61.2 | `MIT OR Apache-2.0` | not built | Windows | windows, windows-collections, windows-future, windows-numerics |
| windows-future | 0.2.1 | `MIT OR Apache-2.0` | not built | Windows | windows, windows-capture |
| windows-implement | 0.57.0 | `MIT OR Apache-2.0` | not built | Windows | windows-core |
| windows-interface | 0.57.0 | `MIT OR Apache-2.0` | not built | Windows | windows-core |
| windows-link | 0.1.3 | `MIT OR Apache-2.0` | not built | Windows | windows, windows-core, windows-future, windows-numerics, +3 |
| windows-numerics | 0.2.0 | `MIT OR Apache-2.0` | not built | Windows | windows |
| windows-result | 0.1.2 | `MIT OR Apache-2.0` | not built | Windows | windows-core |
| windows-result | 0.3.4 | `MIT OR Apache-2.0` | not built | Windows | windows-core |
| windows-strings | 0.4.2 | `MIT OR Apache-2.0` | not built | Windows | windows-core |
| windows-threading | 0.1.0 | `MIT OR Apache-2.0` | not built | Windows | windows-future |
| windows_x86_64_msvc | 0.52.6 | `MIT OR Apache-2.0` | not built | Windows x64 | windows-targets |
| x11 | 2.21.0 | `MIT` | not built | Linux | xcb, zed-scap |
| x509-parser | 0.18.1 | `MIT OR Apache-2.0` | not built | all six | rcgen |
| xcb | 1.7.1 | `MIT` | not built | Linux | zed-scap |
| zed-scap | 0.3.0 | `MIT` | not built | Windows, Linux | gpui, gpui_platform_linux |
| zlib-rs | 0.6.9 | `Zlib` | not built | all six | flate2 |
| zoter | 0.3.1 | `MIT` | not built | Linux | zbus |

<!-- end:appendix-b -->

## Appendix C: crates only in cargo-deny's graph

In `cargo deny list` but in no `cargo metadata --filter-platform` result
for the six targets, so neither in the tables above nor in the CSV, and
never built.

<!-- generated:appendix-c -->

| Crate | Version | Licence (declared) | Named as a dependency by |
|---|---|---|---|
| dwrote | 0.11.5 | `MPL-2.0` | zed-font-kit |
| gl_generator | 0.14.0 | `Apache-2.0` | glutin_wgl_sys |
| glutin_wgl_sys | 0.6.1 | `Apache-2.0` | wgpu-hal |
| khronos_api | 3.1.0 | `Apache-2.0` | gl_generator |
| mac-notification-sys | 0.6.16 | `MIT/Apache-2.0` | notify-rust |
| range-alloc | 0.1.5 | `MIT OR Apache-2.0` | wgpu-hal |
| schannel | 0.1.31 | `MIT` | rustls-native-certs |
| tauri-winrt-notification | 0.8.1 | `MIT OR Apache-2.0` | notify-rust |
| uds_windows | 1.2.1 | `MIT` | async-io, smol, zbus, zruntime |
| wgpu-core-deps-windows | 31.0.1 | `MIT OR Apache-2.0` | wgpu-core |
| windows-version | 0.1.7 | `MIT OR Apache-2.0` | tauri-winrt-notification |
| windows_x86_64_gnu | 0.52.6 | `MIT OR Apache-2.0` | windows-targets |
| wio | 0.2.2 | `MIT/Apache-2.0` | dwrote |
| xml-rs | 0.8.29 | `MIT` | gl_generator |

<!-- end:appendix-c -->
