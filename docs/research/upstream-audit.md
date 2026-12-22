# Upstream audit and pinned reviewed versions

This document is the reference for `TASK.md` 2.2b: the upstream projects
that `TASK.md` section 2 asks us to audit, other than GPUI and rav1e. For
each one it records the release that was reviewed, the licence read at
that release, how the project handles security reports, how it is
maintained, and what role it has, or may have, in Open Record.

- **Read on:** 2026-12-13. Every value below comes from a source listed
  under [Sources](#sources), or from a command listed under
  [Commands run](#commands-run).
- **"Pinned reviewed version"** means the release tag and commit read
  here. It is a review record, not a dependency pin: this document adds
  no dependency, and none of the seven projects is a Cargo dependency of
  Open Record except wgpu, which GPUI pulls in on Linux.
- **Not legal advice.** The licence and patent notes are an analysis for
  the owner, not legal advice. The dependency and licence matrix over
  `Cargo.lock`, codec patent pools and redistribution terms belong to the
  licensing work of `TASK.md` 2.4, in
  [`docs/licensing/`](../licensing/dependency-license-matrix.md), which
  this document does not repeat.
- **Related ADRs:** the plugin sandbox is
  [ADR-0064](../adr/0064-plugin-abi-manifest-capabilities-and-isolation.md)
  and the hardware encoder backends are
  [ADR-0062](../adr/0062-hardware-encoder-backends-selection-probing-and-loading.md),
  both proposed; this document was written before either file existed.
- **Rust baseline:** `rust-toolchain.toml` pins Rust 1.100.1 and the
  workspace declares `rust-version = "1.100"` (ADR-0004).

## Summary

| Upstream | Reviewed tag | Released (UTC) | Commit | Licence at the tag | In `Cargo.lock` today | Role |
|---|---|---|---|---|---|---|
| OBS Studio | `33.0.3` | 2026-11-22 | `f2aa9ce69caa7239ef26660b5889de4f53d9880e` | GPL-2.0-or-later | no | behaviour reference only |
| FFmpeg | `n9.1` | 2026-11-20 | `74e4393595cf2b5857f0da925c4e0dd74ea306e5` | LGPL-2.1-or-later by default; GPL or non-redistributable with some configure flags | no | external test tool on Linux CI; never linked or shipped |
| wgpu | `v31.0.1` | 2026-12-05 | `c1581b33f57e9fa48a2fa9dcaa2f7d367abd4951` | MIT OR Apache-2.0 | yes, 31.0.1, built on Linux only, through GPUI | GPUI's Linux renderer; rejected for the Windows interop path (ADR-0017) |
| CPAL | `v0.18.2` | 2026-08-16 | `e1612d5d98152f8dc2a62e1b51ef7cbf4f7f26b7` | Apache-2.0 | no | candidate audio backend for Linux and macOS (ADR-0019) |
| openh264 | `v2.7.0` | 2026-10-22 | `1bca62311e447fd9c39fc93de2c4b96cd5ce971c` | BSD-2-Clause (source); Cisco's binary licence for Cisco's builds | no | none decided; distribution is an owner decision |
| wasmtime | `v51.0.1` | 2026-12-04 | `af889753ac9218cb98eb0ed3ffd5e26ee8650c3e` | Apache-2.0 WITH LLVM-exception | yes, 48.0.12, the long-term-support line | the sandbox of component plugins (ADR-0311) |
| sentry-rust | `0.49.6` | 2026-11-16 | `a852ff97dc6b6219942e772792618a2adfd8e8e3` | MIT | no | optional opt-in diagnostics, off by default (`TASK.md` 13.4); adoption is an owner decision |

Already audited elsewhere, not re-audited here:

- **GPUI:** `TASK.md` 2.2a and [ADR-0004](../adr/0004-gpui-version-pin.md)
  (`gpui` and `gpui_platform` 0.3.0, Apache-2.0, release commit
  `d68056de83980c92283bc9db0479ab0576e06b15`).
- **rav1e:** `TASK.md` 2.2c and
  [ADR-0009](../adr/0009-software-av1-encoder.md) (rav1e 0.8.1,
  BSD-2-Clause, default features off).

## Method

- The release tag is the newest stable release. For the Rust crates the
  crates.io `max_stable_version` was checked against GitHub's "Latest"
  label; they agree for wgpu, CPAL and sentry-rust, and differ for
  wasmtime (see its section).
- The commit is read from the GitHub API: `git/ref/tags/<tag>`, then
  `git/tags/<sha>` when the tag is an annotated tag object (OBS Studio,
  FFmpeg, wgpu), so the recorded SHA is always the commit, not the tag
  object.
- Dates are the API's `published_at` (release) or `tagger.date` (tag),
  in UTC; for wasmtime the date comes from its release notes and
  crates.io, and for FFmpeg from its download page and the tag. The HTML
  release pages show no year.
- Licence files are read raw at the tag, not on the default branch.
- `cargo tree` and a search of `Cargo.lock` show what is in the
  dependency graph today.

## OBS Studio

- **Repository:** <https://github.com/obsproject/obs-studio>
- **Latest stable release:** `33.0.3` ("OBS Studio 33.0.3"), published
  2026-11-22T02:06:35Z. The tag is an annotated tag object
  (`d4ec27c7db571599ba8057c918a327d4350b4da4`) pointing to commit
  `f2aa9ce69caa7239ef26660b5889de4f53d9880e`. A `33.1.0-beta1`
  pre-release followed on 4 December and is not a stable release.
- **Licence at the tag:**
  <https://raw.githubusercontent.com/obsproject/obs-studio/33.0.3/COPYING>
  holds the GNU GPL version 2 text. The README at the same tag
  (<https://raw.githubusercontent.com/obsproject/obs-studio/33.0.3/README.rst>)
  states GPL v2 or any later version, which gives GPL-2.0-or-later.
- **Security channel:** the repository's security policy
  (<https://github.com/obsproject/obs-studio/security/policy>) takes
  reports by email to the project's security address or through the
  project's Discord server, promises a first answer within 72 hours and
  asks for confidentiality for up to 120 days. It does not say which
  versions receive fixes.
- **Maintenance and cadence:** 32.0.0 was published 2025-09-22 and
  33.0.0 on 2026-10-23, followed by three hotfix releases (33.0.1,
  33.0.2, 33.0.3) within a month. Major releases go through public betas
  and release candidates.
- **MSRV:** not applicable (C and C++).
- **Role in Open Record:** a behaviour reference only. On the reading in
  [`codec-patents-and-redistribution.md`](../licensing/codec-patents-and-redistribution.md#gpl-incompatibilities)
  (analysis, not legal advice), its licence is incompatible with the
  Source Available draft. As project policy, no OBS code is copied,
  translated or adapted (`NOTICE`). OBS is never a dependency.
- **Where the repository already relies on OBS behaviour:**
  - [ADR-0023](../adr/0023-stream-output-transports-fan-out-and-failure-isolation.md):
    the congestion policy uses OBS's thresholds, 700 ms before
    disposable video is dropped and 900 ms before every non-key video
    frame is dropped, with the second at least 200 ms above the first.
    ADR-0023 read `plugins/obs-outputs/rtmp-stream.c` on the `master`
    branch, not at a tag. The same file was read at `33.0.3` for this
    audit (behaviour only): the three values are unchanged. The default
    RTMP chunk size of 4096, which ADR-0023 describes as what OBS uses,
    was not re-checked at `33.0.3`.
  - [ADR-0026](../adr/0026-scene-model-collections-undo-and-persistence.md):
    option B, groups stored as hidden scenes as OBS stores them, was
    rejected for inline groups. The fit modes follow the bounds types of
    OBS's scene API documentation
    (<https://docs.obsproject.com/reference-scenes>), and users'
    expectations of OBS (no group inside a group, the active scene saved)
    shaped the model.
  - [ADR-0029](../adr/0029-arranging-items-on-the-canvas.md): the canvas
    handles behave as streaming users expect from OBS Studio's preview
    (handles on the bounding box, Alt to crop, Shift to free the aspect
    ratio); no code was taken.
  - [`docs/benchmarks.md`](../benchmarks.md): OBS Studio is the reference
    application, with its version still "TBD (pinned when benchmarks
    start)". `33.0.3` is the reviewed version today; choosing the
    benchmark version is left to the benchmark work.
  - The opposite rule is on record too:
    [ADR-0014](../adr/0014-destinations-platform-catalog-and-credential-storage.md)
    never uses OBS's service list for the destination catalog.
- **Re-audit when:** a document is about to cite OBS behaviour from a
  release other than the one recorded here; a benchmark pins an OBS
  version; or OBS changes the licence of its source or of the files
  already read for behaviour.

## FFmpeg

- **Repository:** <https://git.ffmpeg.org/ffmpeg.git> is the main
  repository; <https://github.com/FFmpeg/FFmpeg> is the mirror the
  download page lists, and the one read here.
- **Latest stable release:** 9.1 "Gauss", released 2026-11-20 (download
  page). The tag `n9.1` is an annotated tag object
  (`9d106a4c5a139fac2a62c349817017191217a9d8`, tagged
  2026-11-20T00:03:36Z, message "FFmpeg 9.1 release") pointing to commit
  `74e4393595cf2b5857f0da925c4e0dd74ea306e5`. Older branches received
  point releases in the same weeks (9.0.3, 8.1.4, 8.0.4, 7.1.6, 6.1.7,
  5.1.11, 4.4.9).
- **Licence at the tag:**
  <https://raw.githubusercontent.com/FFmpeg/FFmpeg/n9.1/LICENSE.md>.
  The licence of a given FFmpeg binary depends on how it was configured:
  - by default, LGPL-2.1-or-later (some files are under MIT, X11 or BSD
    style terms);
  - `--enable-gpl` turns on optional GPL-2.0-or-later parts and external
    libraries (libx264, libx265 and others), and the whole build becomes
    GPL-2.0-or-later;
  - `--enable-version3` moves the build to LGPL-3.0 or GPL-3.0;
  - `--enable-nonfree` enables libraries whose licences conflict with the
    GPL and/or LGPL, such as Fraunhofer FDK AAC and OpenSSL; the result
    is not redistributable.
- **Security channel:** reports go to the project's security mailing
  address given on <https://ffmpeg.org/security.html>, which also lists
  the CVEs fixed per release. In the part of the page read, the newest
  release with listed fixes was 9.0; a "git master" section lists fixes
  not yet released.
- **Maintenance and cadence:** the download page says a major release
  comes about every six months, with point releases of bug fixes on the
  release branches in between.
- **MSRV:** not applicable (C).
- **Role in Open Record:** a test tool only. The Linux CI job installs
  the distribution's `ffmpeg` package (`.github/workflows/ci.yml`) and
  the tests run `ffprobe` and `ffmpeg` as external programs to decode
  our files and to act as an RTMP receiver
  ([ADR-0010](../adr/0010-fragmented-mp4-muxer.md),
  [ADR-0022](../adr/0022-multitrack-audio-encoding-and-output.md),
  [ADR-0023](../adr/0023-stream-output-transports-fan-out-and-failure-isolation.md)).
  Nothing of FFmpeg is linked, copied or shipped, and it is not in
  `Cargo.lock`. FFmpeg sources were read as a cross-check of formats and
  protocol order (ADR-0023, on `master`).
- **Earlier decisions:** ADR-0010 chose an in-house fragmented MP4 muxer
  over libavformat; ADR-0022 rejected FFmpeg's AAC encoder and FDK AAC
  for AAC (native libraries to download or build, LGPL or GPL terms, and
  a non-OSI FDK licence) in favour of Media Foundation.
- **Constraints:** the CI binary is whatever `ubuntu-latest` installs,
  not this tag; ADR-0010 recorded ffmpeg 8.0.1 on a CI run. Its build
  configuration does not matter while it is only run as a test tool. Any
  future link to FFmpeg libraries needs an ADR that names the configure
  flags and the resulting licence. On the reading in
  [`codec-patents-and-redistribution.md`](../licensing/codec-patents-and-redistribution.md#gpl-incompatibilities)
  (analysis, not legal advice), a GPL or non-free build cannot be
  combined with the Source Available draft (`NOTICE`).
- **Re-audit when:** anyone proposes linking or shipping FFmpeg; CI
  starts to depend on a feature of a specific FFmpeg version; or a
  document cites FFmpeg source from a release other than this one.

## wgpu

- **Repository:** <https://github.com/gfx-rs/wgpu>
- **Latest stable release:** `v31.0.1`, published 2026-12-05T00:35:19Z.
  The tag is an annotated tag object
  (`17c6516d88abdfc4ad156ff79041647312b17ca6`) pointing to commit
  `c1581b33f57e9fa48a2fa9dcaa2f7d367abd4951`. crates.io lists 31.0.1 as
  the highest version.
- **Licence at the tag:**
  <https://raw.githubusercontent.com/gfx-rs/wgpu/v31.0.1/LICENSE.MIT>
  (copyright "The gfx-rs developers") and
  <https://raw.githubusercontent.com/gfx-rs/wgpu/v31.0.1/LICENSE.APACHE>
  (Apache License 2.0). crates.io declares `MIT OR Apache-2.0`, which
  `deny.toml` allows.
- **Security channel:** the security policy
  (<https://github.com/gfx-rs/wgpu/security/policy>) asks for reports as
  security bugs in Mozilla's Bugzilla, component Core :: Graphics ::
  WebGPU. Fixes go to the most recent major release, and sometimes the
  previous one. RustSec advisories are checked by `cargo deny check`.
- **Maintenance and cadence:** the README at the tag says a breaking
  release comes about every three months. crates.io shows 30.0.0 on
  2026-07-01 and 31.0.0 on 2026-12-04, with patch releases in between.
- **MSRV:** 1.87 for `wgpu` and its core crates (README at the tag;
  crates.io `rust_version` 1.87.0); 1.95 for the rest of its workspace.
  The README treats an MSRV raise as a breaking change. Both are below
  1.100.1.
- **Role in Open Record:**
  - [ADR-0017](../adr/0017-gpu-texture-interop.md) rejected wgpu for the
    Windows interop path: its backends do not take WGC's Direct3D 11
    textures or give NVENC a Direct3D 11 texture without shared handles
    on a second device. That decision is not revisited here.
  - wgpu 31.0.1 is already in the graph on Linux, through GPUI's
    renderer: `cargo tree -i wgpu --target x86_64-unknown-linux-gnu`
    prints `wgpu v31.0.1 <- gpui_renderer_wgpu v0.3.0 <-
    gpui_platform_linux v0.3.0 <- gpui_platform v0.3.0 <- openrecord-ui
    <- openrecord-desktop`. On Linux it brings Vulkan bindings (`ash`)
    through `wgpu-hal`.
  - The same command prints nothing for `x86_64-pc-windows-msvc`,
    `aarch64-apple-darwin` and `wasm32-unknown-unknown`. Open Record does
    not build for the web, so the web path of `gpui_renderer_wgpu` was
    not confirmed in our graph.
  - The version follows GPUI: it changes only with a GPUI upgrade, which
    ADR-0004 requires to go through an ADR. The graphics backend per
    platform is decided in
    [ADR-0060](../adr/0060-graphics-backend-per-platform.md) (proposed,
    `TASK.md` 2.1b), not in this audit.
- **Re-audit when:** a GPUI upgrade changes the wgpu version; Open Record
  code starts to use wgpu directly; or a wgpu advisory appears in
  `cargo deny check`.

## CPAL

- **Repository:** <https://github.com/RustAudio/cpal>
- **Latest stable release:** `v0.18.2` ("cpal 0.18.2"), published
  2026-08-16T17:58:11Z, a lightweight tag on commit
  `e1612d5d98152f8dc2a62e1b51ef7cbf4f7f26b7`. crates.io lists 0.18.2 as
  the highest version. ADR-0019 evaluated the same version.
- **Licence at the tag:**
  <https://raw.githubusercontent.com/RustAudio/cpal/v0.18.2/LICENSE>
  (Apache License 2.0); `Cargo.toml` at the tag declares `Apache-2.0`.
- **Security channel:** the security policy
  (<https://github.com/RustAudio/cpal/security/policy>) prefers GitHub's
  private vulnerability reporting, else a direct message to a
  maintainer. Fixes go to `master` and the latest stable release only.
- **Maintenance and cadence:** crates.io shows 0.17.x releases in
  January and February 2026, 0.18.0 on 2026-06-06 and 0.18.2 on
  2026-08-16; nothing newer by the date of this audit.
- **MSRV:** `rust-version = "1.85"` in `Cargo.toml` at the tag. The
  README gives it per backend: 1.85 for most, 1.88 for PulseAudio, and
  nightly for CoreAudio on tvOS and the WebAssembly `audioworklet`
  backend. All stable values are below 1.100.1.
- **Backends (README at the tag):** WASAPI on Windows (ASIO and JACK
  optional); CoreAudio on macOS (JACK optional); ALSA on Linux (JACK,
  PipeWire and PulseAudio optional). On Linux the `alsa` crate is a
  required dependency and `pipewire`, `pulseaudio` and `jack` are
  optional features (`Cargo.toml` at the tag). The licences of the
  system libraries these bind to are for the licensing matrix.
- **Role in Open Record:** not a dependency.
  [ADR-0019](../adr/0019-real-time-audio-engine-and-threading.md) did
  not choose it for Windows, where the engine needs to see default-device
  switches, control the stream flags and buffers and own the drain loop;
  it remains a candidate for the Linux and macOS backends behind the
  same ports.
- **Re-audit when:** the Linux or macOS audio backend is designed; a new
  minor release (0.19) appears; or ADR-0019's open question (whether
  CPAL exposes the device position used to detect gaps) is answered.

## openh264

- **Repository:** <https://github.com/cisco/openh264>
- **Latest stable release:** `v2.7.0` ("Release Version 2.7.0"),
  published 2026-10-22T07:49:55Z, a lightweight tag on commit
  `1bca62311e447fd9c39fc93de2c4b96cd5ce971c`. Its notes list mostly
  memory-safety, bounds-check and threading fixes in the decoder,
  encoder and processing code, and signed binaries for Windows, macOS,
  Linux, Android and iOS under Cisco's binary licence.
- **Licence at the tag:**
  <https://raw.githubusercontent.com/cisco/openh264/v2.7.0/LICENSE> is
  the BSD 2-Clause licence, "Copyright (c) 2013, Cisco Systems". The
  README at the tag only says the project is under BSD.
- **Binary licence and patents (analysis, not legal advice):** the
  release page links Cisco's binary licence,
  <http://www.openh264.org/BINARY_LICENSE.txt>, and the FAQ
  (<https://www.openh264.org/faq.html>) explains it. As read:
  - Cisco's binaries are BSD-licensed and, separately, covered by Cisco's
    AVC/H.264 patent portfolio licence from MPEG LA at no cost to the
    user, only when Cisco's conditions are met.
  - The binary must be downloaded separately to the end user's device,
    not integrated or bundled with the application before download; the
    FAQ says products should download it when they are installed.
  - The user must be able to enable and disable it; the application must
    show "OpenH264 Video Codec provided by Cisco Systems, Inc." where the
    user controls it, and reproduce the full licence text where it
    presents licensing information.
  - The patent licence as summarised in that text covers personal,
    non-commercial uses (encoding by a consumer, or uses without
    remuneration). Content providers and broadcasters may need their own
    licence.
  - A build from source is not covered: whoever builds it owns the patent
    obligations.
- **Possible conflict for the owner:** the owner's decision 1.5b
  (`LICENSE` 0.2-DRAFT §3.5) permits commercial use of the software and
  its output, including monetized streaming and the sale of recordings.
  Cisco's patent coverage, as summarised above, does not appear to
  extend to remunerated use, so commercial streams or recordings encoded
  with Cisco's binary may need a separate H.264 licence. This is flagged,
  not decided; the patent-pool analysis belongs to the licensing work
  (`TASK.md` 2.4).
- **Security channel:** the security policy
  (<https://github.com/cisco/openh264/security/policy>) asks for a
  private email to the maintainer it names, describes maintenance as
  reasonable effort and asks for 90 days before disclosure. It does not
  list supported versions.
- **Maintenance and cadence:** v2.5.0 on 2024-11-08, v2.6.0 on
  2025-02-12, 2.5.1 on 2025-03-12, then v2.7.0 on 2026-10-22, nineteen
  months later.
- **MSRV:** not applicable (C++). A Rust binding crate was not reviewed.
- **Role in Open Record:** none decided, and not a dependency.
  [ADR-0009](../adr/0009-software-av1-encoder.md) set it aside for the
  patent question above and chose rav1e as the software fallback; H.264
  today comes from NVENC (ADR-0018). A software H.264 fallback
  (`TASK.md` 7.1c) would revisit it.
- **Re-audit when:** a software H.264 encoder is proposed; Cisco changes
  the binary licence or the FAQ; or the owner decides how, or whether,
  openh264 may be distributed.

## wasmtime

- **Repository:** <https://github.com/bytecodealliance/wasmtime>
- **Latest stable release:** `v51.0.1`, released 2026-12-04, a
  lightweight tag on commit `af889753ac9218cb98eb0ed3ffd5e26ee8650c3e`.
  crates.io lists 51.0.1 as `max_stable_version` (52.0.0-rc.1 is a
  release candidate).
  - GitHub's "Latest" label sits on `v48.0.11` instead. Four patch
    releases came out on 4 December (36.0.24, 50.0.4, 51.0.1 and
    48.0.11, in that order on crates.io), and 48.0.11 was published last
    on GitHub too (21:00 against 20:58 for 51.0.1), so the label follows
    publication time, not version order. 48 and 36 are long-term support
    lines.
  - The 51.0.1 release notes list 17 fixes, each linked to a GitHub
    security advisory: guest-triggered host panics, memory corruption in
    a component instantiation case, missing Spectre guards on bulk
    memory operations, Cranelift offset overflows, and fuel and stack
    limit issues.
- **Licence at the tag:**
  <https://raw.githubusercontent.com/bytecodealliance/wasmtime/v51.0.1/LICENSE>
  is Apache 2.0 with the LLVM exceptions (relief from the notice
  requirements for object code embedded by compilation, and a GPLv2
  compatibility clause). crates.io declares
  `Apache-2.0 WITH LLVM-exception`, which `deny.toml` already allows.
  The licences of its transitive dependencies were not checked.
- **Security channel:** the Bytecode Alliance policy
  (<https://bytecodealliance.org/security>, linked from
  <https://docs.wasmtime.dev/security-disclosure.html>): GitHub private
  vulnerability reporting, or the Alliance's security email; usually a
  72-hour embargo after a CVE; announcements on the `sec-announce`
  mailing list. Each fix in the 51.0.1 notes links a GitHub security
  advisory.
- **Maintenance and cadence:** <https://docs.wasmtime.dev/stability-release.html>:
  a new major version every month (released on the 20th); a normal
  release is supported for 2 months, an LTS release (major version a
  multiple of 12) for 24 months; security fixes are backported to every
  supported release.
- **MSRV:** crates.io `rust_version` 1.97.0 for 51.0.1, 1.95.0 for
  48.0.11, 1.86.0 for 36.0.24 and 1.98.0 for 52.0.0-rc.1. The
  release-process page says the MSRV of a given version does not rise
  during its lifetime, with one exception: an LTS branch may move to
  newer tooling when the tooling it was built with has fallen out of
  date (its example is a CI runner image that is no longer available).
  ADR-0064 picks an LTS line, so that exception is the one that applies;
  the page, read again on 2026-12-13, shows no version or date. The four
  MSRVs above are below 1.100.1. The values rise from line
  to line (1.86.0 for 36, 1.95.0 for 48, 1.97.0 for 51, 1.98.0 for the
  52 candidate), so a later line may need a newer toolchain than the
  one pinned.
- **Role in Open Record:** a candidate for the plugin sandbox of
  [ADR-0064](../adr/0064-plugin-abi-manifest-capabilities-and-isolation.md)
  (`TASK.md` 12.2, WASM sandbox for control-plane extensions). Not a
  dependency. Which release line to track is for ADR-0064, not for this
  audit; ADR-0064 (proposed) picks the LTS line, 48.x today.
- **Re-audit when:** ADR-0064 picks a version; every month while it is a
  dependency (a new major, and possibly advisories); the LTS line raises
  its MSRV; or the pinned Rust toolchain falls below the MSRV of the
  chosen line.

## sentry-rust

- **Repository:** <https://github.com/getsentry/sentry-rust>
- **Latest stable release:** `0.49.6`, published 2026-11-16T13:43:34Z,
  a lightweight tag on commit `a852ff97dc6b6219942e772792618a2adfd8e8e3`.
  crates.io lists 0.49.6 as the highest version.
- **Licence at the tag:**
  <https://raw.githubusercontent.com/getsentry/sentry-rust/0.49.6/LICENSE>
  is MIT, "Copyright (c) 2021 Functional Software, Inc. dba Sentry".
  The licence of the Sentry server, hosted or self-hosted, was not
  reviewed.
- **Security channel:** the security policy
  (<https://github.com/getsentry/sentry-rust/security/policy>) takes
  reports by email to Sentry's security address, with a PGP key. It
  does not list supported versions.
- **Maintenance and cadence:** 0.49.x patch releases about every month
  (2026-08-03, 08-26, 09-21, two on 10-28, 11-16). The MSRV policy in
  the README at the tag is to support a Rust release about six months
  old.
- **MSRV:** 1.89 (workspace `Cargo.toml` at the tag and the README);
  below 1.100.1.
- **Role in Open Record:** optional, opt-in diagnostics, off by default
  (`TASK.md` 13.4: optional consent-based telemetry, off by default, and
  crash logs with redaction). Not a dependency; `openrecord-telemetry`
  uses `tracing` and `tracing-subscriber` only.
- **Privacy implications** (from the 0.49.6 sources and Sentry's Rust
  data-collection page):
  - `send_default_pii` is off by default. With it off the SDK does not
    attach HTTP headers, cookies or the user's IP address in its server
    integrations, and sends no user identity unless the application sets
    one. Any upload still reaches the receiving server from the user's
    IP address; whether the server keeps it was not reviewed.
  - The default features still send data about the machine:
    `sentry-contexts` adds OS, device and Rust contexts and, when no
    server name is configured, sets it to the machine's hostname
    (`hostname::get()` in `sentry-contexts/src/utils.rs` at the tag); a
    hostname can identify a person. `debug-images` sends metadata about
    the loaded libraries and executables.
  - Log records can leave the machine too: the default `logs` feature
    and `enable_logs` (default true) let the `log` and `tracing`
    integrations capture them automatically, and up to 100 breadcrumbs
    travel with each event by default. Open Record's logs are meant to
    carry counts, states and error kinds, and stream keys are never
    logged (ADR-0014), but any adoption needs a `before_send` filter that
    strips paths, names and machine identifiers, and a test that proves
    it.
  - The DSN names the endpoint that receives the data: Sentry's hosted
    service (a third party, with its own region and retention terms) or
    a self-hosted server. This is the owner's decision.
  - The default `transport` feature brings `reqwest` and `native-tls`;
    the crate also offers `rustls`. The streaming client already uses
    rustls (ADR-0023); `native-tls` would add a second TLS stack, the
    platform's, to the graph.
- **Re-audit when:** the owner decides to adopt it; a breaking release
  (0.50) appears; or its data-collection documentation changes.

## Open for the owner

- **Sentry:** whether to adopt sentry-rust at all, and if so which
  endpoint (Sentry's hosted service and its region, a self-hosted
  server, or none), the consent flow and wording, what may be sent, and
  the retention period. Until then nothing is sent and no dependency is
  added (`TASK.md` 13.4).
- **openh264 distribution:** whether Open Record may offer openh264 at
  all and, if so, how: downloading Cisco's binary on the user's device at
  install or first use under Cisco's conditions (separate download, a
  switch to turn it off, the attribution text, the full licence text), or
  building from source with our own H.264 patent licence, or not at all.
  The commercial-use conflict noted in the openh264 section needs the
  owner's view, and legal review.

## Sources

All read on 2026-12-13 with a web fetch; nothing was downloaded or
cloned.

OBS Studio:

- <https://github.com/obsproject/obs-studio/releases/latest>,
  <https://github.com/obsproject/obs-studio/releases>
- <https://api.github.com/repos/obsproject/obs-studio/releases/latest>,
  <https://api.github.com/repos/obsproject/obs-studio/releases/tags/33.0.0>,
  <https://api.github.com/repos/obsproject/obs-studio/releases/tags/32.0.0>
- <https://api.github.com/repos/obsproject/obs-studio/git/ref/tags/33.0.3>,
  <https://api.github.com/repos/obsproject/obs-studio/git/tags/d4ec27c7db571599ba8057c918a327d4350b4da4>
- <https://raw.githubusercontent.com/obsproject/obs-studio/33.0.3/COPYING>,
  <https://raw.githubusercontent.com/obsproject/obs-studio/33.0.3/README.rst>
- <https://raw.githubusercontent.com/obsproject/obs-studio/33.0.3/plugins/obs-outputs/rtmp-stream.c>
  (the three congestion thresholds only)
- <https://github.com/obsproject/obs-studio/security/policy>

FFmpeg:

- <https://ffmpeg.org/download.html>, <https://ffmpeg.org/security.html>
- <https://api.github.com/repos/FFmpeg/FFmpeg/git/ref/tags/n9.1>,
  <https://api.github.com/repos/FFmpeg/FFmpeg/git/tags/9d106a4c5a139fac2a62c349817017191217a9d8>
- <https://raw.githubusercontent.com/FFmpeg/FFmpeg/n9.1/LICENSE.md>

wgpu:

- <https://github.com/gfx-rs/wgpu/releases/latest>,
  <https://api.github.com/repos/gfx-rs/wgpu/releases/latest>
- <https://api.github.com/repos/gfx-rs/wgpu/git/ref/tags/v31.0.1>,
  <https://api.github.com/repos/gfx-rs/wgpu/git/tags/17c6516d88abdfc4ad156ff79041647312b17ca6>
- <https://raw.githubusercontent.com/gfx-rs/wgpu/v31.0.1/LICENSE.MIT>,
  <https://raw.githubusercontent.com/gfx-rs/wgpu/v31.0.1/LICENSE.APACHE>,
  <https://raw.githubusercontent.com/gfx-rs/wgpu/v31.0.1/README.md>
- <https://github.com/gfx-rs/wgpu/security/policy>
- <https://crates.io/api/v1/crates/wgpu>

CPAL:

- <https://github.com/RustAudio/cpal/releases/latest>,
  <https://api.github.com/repos/RustAudio/cpal/releases/latest>,
  <https://api.github.com/repos/RustAudio/cpal/git/ref/tags/v0.18.2>
- <https://raw.githubusercontent.com/RustAudio/cpal/v0.18.2/LICENSE>,
  <https://raw.githubusercontent.com/RustAudio/cpal/v0.18.2/README.md>,
  <https://raw.githubusercontent.com/RustAudio/cpal/v0.18.2/Cargo.toml>
- <https://github.com/RustAudio/cpal/security/policy>
- <https://crates.io/api/v1/crates/cpal>

openh264:

- <https://github.com/cisco/openh264/releases/latest>,
  <https://github.com/cisco/openh264/releases>
- <https://api.github.com/repos/cisco/openh264/releases/latest>,
  <https://api.github.com/repos/cisco/openh264/releases/tags/v2.6.0>,
  <https://api.github.com/repos/cisco/openh264/releases/tags/v2.5.0>,
  <https://api.github.com/repos/cisco/openh264/releases/tags/2.5.1>,
  <https://api.github.com/repos/cisco/openh264/git/ref/tags/v2.7.0>
- <https://raw.githubusercontent.com/cisco/openh264/v2.7.0/LICENSE>,
  <https://raw.githubusercontent.com/cisco/openh264/v2.7.0/README.md>
- <http://www.openh264.org/BINARY_LICENSE.txt> (served over HTTPS),
  <https://www.openh264.org/faq.html>
- <https://github.com/cisco/openh264/security/policy>

wasmtime:

- <https://github.com/bytecodealliance/wasmtime/releases/latest>,
  <https://github.com/bytecodealliance/wasmtime/releases/tag/v51.0.1>,
  <https://api.github.com/repos/bytecodealliance/wasmtime/releases?per_page=15>
  (first entries only)
- <https://api.github.com/repos/bytecodealliance/wasmtime/git/ref/tags/v51.0.1>
- <https://raw.githubusercontent.com/bytecodealliance/wasmtime/v51.0.1/LICENSE>
- <https://docs.wasmtime.dev/security.html>,
  <https://docs.wasmtime.dev/security-disclosure.html>,
  <https://docs.wasmtime.dev/stability-release.html>,
  <https://bytecodealliance.org/security>
- <https://crates.io/api/v1/crates/wasmtime>

sentry-rust:

- <https://github.com/getsentry/sentry-rust/releases/latest>,
  <https://api.github.com/repos/getsentry/sentry-rust/releases/latest>,
  <https://api.github.com/repos/getsentry/sentry-rust/git/ref/tags/0.49.6>
- <https://raw.githubusercontent.com/getsentry/sentry-rust/0.49.6/LICENSE>,
  <https://raw.githubusercontent.com/getsentry/sentry-rust/0.49.6/README.md>,
  <https://raw.githubusercontent.com/getsentry/sentry-rust/0.49.6/sentry/Cargo.toml>,
  <https://github.com/getsentry/sentry-rust/blob/0.49.6/Cargo.toml>,
  <https://raw.githubusercontent.com/getsentry/sentry-rust/0.49.6/sentry-contexts/src/integration.rs>,
  <https://raw.githubusercontent.com/getsentry/sentry-rust/0.49.6/sentry-contexts/src/utils.rs>
- <https://github.com/getsentry/sentry-rust/security/policy>
- <https://docs.sentry.io/platforms/rust/data-management/data-collected/>
- <https://docs.rs/sentry/0.49.6/sentry/struct.ClientOptions.html>,
  <https://docs.rs/sentry-contexts/0.49.6/sentry_contexts/>
- <https://crates.io/api/v1/crates/sentry>

## Commands run

From the worktree, Rust 1.100.1:

- `cargo tree -i wgpu --target x86_64-unknown-linux-gnu`: `wgpu v31.0.1`
  through `gpui_renderer_wgpu`, `gpui_platform_linux`, `gpui_platform`,
  `openrecord-ui` and `openrecord-desktop`.
- `cargo tree -i wgpu --target x86_64-pc-windows-msvc`, `--target
  aarch64-apple-darwin` and `--target wasm32-unknown-unknown`: "nothing
  to print" for each.
- `cargo tree -i ash --target x86_64-unknown-linux-gnu -e normal`: `ash`
  through `gpu-allocator` and `wgpu-hal` under the same GPUI chain.
- `cargo tree -i cpal --target all` and `cargo tree -i openh264 --target
  all`: "did not match any packages".
- A search of `Cargo.lock` for `wgpu`, `wgpu-core`, `wgpu-hal`, `naga`,
  `cpal`, `wasmtime`, `sentry`, `openh264` and `ffmpeg`: only `naga`,
  `wgpu`, `wgpu-core` and `wgpu-hal` 31.0.1 are present.
