# Codec patents, redistribution terms and GPL incompatibilities

This document is the reference for `TASK.md` 2.4b. It covers the codecs
Open Record produces or names, the patent licensing published for each,
the redistribution terms of the platform and vendor binaries the encoders
load, and why, on our reading, GPL components cannot be combined with
the project licence. Crate licences are in
[`dependency-license-matrix.md`](dependency-license-matrix.md).

- **Not legal advice.** This is an analysis for the owner, built from
  the public pages and files listed under [Sources](#sources). It does
  not say whether any patent applies to Open Record, and it decides
  nothing: every choice is listed under
  [Owner decisions](#owner-decisions). Nothing here changes
  `LICENSE`.
- **Read on:** the pages of the pools and vendors on 2026-12-13; what
  Open Record produces, from the code, on 2026-12-22. Patent pools change
  their terms; every figure below is as the cited page showed it on
  2026-12-13, and none was read again since.
- **One source per fact.** Licence texts and reviewed versions of OBS
  Studio, FFmpeg, openh264, wasmtime, sentry-rust, CPAL and wgpu are in
  [`docs/research/upstream-audit.md`](../research/upstream-audit.md).
  Encoder SDK versions, how each backend is loaded and the "nothing is
  redistributed" decision are in
  [ADR-0062](../adr/0062-hardware-encoder-backends-selection-probing-and-loading.md)
  (sections 3, 10 and 11). Neither is repeated here.

## Summary

- **What the application produces today:** video in H.264 from the NVIDIA
  encoder when one is present, otherwise in AV1 from rav1e; audio in
  AAC-LC from Windows, in Opus from libopus, or in FLAC or PCM from Open
  Record's own code. It records to files and streams to destinations. (As read
  on 2026-12-22. Since then HEVC and VP9 can be chosen, and Linux and macOS
  record too: the encoder of each codec on each system is in
  [the formats page](../formats.md), kept up to date.)
- **H.264 and HEVC are covered by patent pools** (Via LA for AVC; Access
  Advance for HEVC, which also took over Via LA's HEVC programme). Their
  royalties attach to end products; Via LA's AVC terms also cover some
  content. The sources read do not support
  [ADR-0018](../adr/0018-nvenc-hardware-encoding.md)'s statement that
  the hardware encoder "is licensed with the GPU": NVIDIA's SDK licence
  says it grants no patent rights and that obtaining third-party licences
  for audio and video encoders is the developer's responsibility.
- **AV1 through rav1e** comes with the AOMedia Patent License 1.0, which
  asks a binary distributor to reproduce the licence in the
  documentation or legal notices, as every package now does.
  Sisvel also runs an AV1 pool; its page names consumer products, not
  software.
- **AAC** comes from the encoder that Windows provides, in recordings and
  in RTMP and SRT streams. Via LA's AAC programme charges for encoder products
  and nothing for content.
- **FLAC and PCM** are written by Open Record's own encoder; the FLAC
  project describes its format as unencumbered by patents. **Opus** is
  encoded by libopus, linked into the program (ADR-0310): BSD-3-Clause,
  with royalty-free patent licences. **VP8 and VP9** come only
  from an encoder the system has, which the application does not select;
  MP3 is absent. Lossy WebP images, which are VP8 key frames,
  are decoded when a user adds a still image.
- **Nothing is redistributed:** NVENC, AMF and Intel runtimes come with
  the drivers and Media Foundation with Windows (ADR-0062). Windows N
  editions lack Media Foundation until the user installs the Media
  Feature Pack.
- **On our reading, GPL code cannot be combined with `LICENSE`
  0.2-DRAFT**, the licence of the time. Open Record is under MIT since
  2026-12-25: a program that contained GPL code would have to be handed out
  under the GPL as a whole, which the owner does not want. §3.3 (no Commercial Sale) and §3.6 (no Competing
  Products) read as further restrictions that GPL-2.0 §6 and GPL-3.0
  §10 forbid. That reading rules out copying from OBS Studio, linking
  x264, x265, a GPL FFmpeg build or the GPL-3.0 Zed editor's crates;
  counsel to confirm (see "Not legal advice" above). GPUI, the
  Apache-2.0 part of Zed, is not affected. libfdk-aac is excluded for other reasons: no patent grant and
  a non-free FFmpeg build.

## What Open Record produces today

Three levels, from the code on 2026-12-22:

1. **Reachable in the application (Windows).**
   - Video: `VideoPath::choose` (`apps/desktop/src/recording/plan.rs`)
     picks `NvencH264` when the NVIDIA encoder is available and
     `SoftwareAv1` (rav1e) otherwise, for Record and for Go Live.
   - Audio: AAC-LC through the Media Foundation encoder
     (`crates/audio-codecs/src/mf.rs`); Opus from libopus
     (`src/opus.rs`) for recorded tracks and WHIP; FLAC and PCM from
     `src/flac.rs` and `src/pcm.rs` for tracks recorded in Matroska
     (ADR-0080, ADR-0226). RTMP and SRT streams carry AAC.
   - Containers: fragmented and classic MP4, MOV, Matroska and WebM.
   - Streaming over RTMP, RTMPS, SRT and WHIP (`crates/streaming`,
     ADR-0312).
   - Decoding, through Windows: the video files a user adds as sources,
     and AAC tracks for the stem export. Still images are decoded by the
     `image` crate (BMP, GIF, JPEG, PNG and WebP); lossy WebP is the VP8
     key-frame format (WebP container specification).
2. **Implemented, not reachable from the application.** HEVC through
   `crates/nvenc`, and H.264, HEVC, VP8 and VP9 through an encoder the
   system has (`crates/encoding/src/media_foundation.rs`, ADR-0237): the
   application selects none of them.
3. **Absent.** MP3 appears nowhere.

On Linux and macOS the application records nothing yet.

`audio-codec-algorithms` 0.8.1 (G.711 A-law and μ-law, IMA ADPCM) is
linked through `rubato`; no Open Record crate refers to it, and none of
these formats is produced.

## Codec by codec

| Codec | Patent licensing found (as read) | Open Record today | Who holds a licence on that path |
|---|---|---|---|
| H.264/AVC | Via LA AVC pool, royalties per encoder or decoder unit and on some content; bilateral licences also possible | shipped: NVENC | not established; see [H.264](#h264avc) |
| HEVC/H.265 | Access Advance (HEVC Advance), and the former Via LA HEVC/VVC programme now run by Access Advance | implemented (NVENC, Media Foundation), not selectable | not established; the application produces none |
| AV1 | AOMedia Patent License 1.0 (royalty-free, with conditions); Sisvel AV1 pool for consumer products | shipped: rav1e | AOMedia licensors to each licensee directly; Sisvel's scope for software not stated |
| VP8 / VP9 | Google's additional IP rights grant for its own WebM code; Sisvel VP9 pool for consumer products | VP8 key frames decoded for lossy WebP stills; encoders of the system implemented (Media Foundation), not selectable | not established for `image-webp` |
| AAC | Via LA AAC programme: encoder and decoder products; no fees on content | shipped: Media Foundation, recordings and streams | Media Foundation is part of Windows; Microsoft's terms not read |
| Opus | royalty-free licences from Xiph.Org, Broadcom and Microsoft/Skype, with conditions | shipped: libopus, recordings | the licensors to each user directly, by the notices in its `COPYING` |
| FLAC | the project describes the format as unencumbered by patents | shipped: Open Record's own encoder, Matroska recordings | not applicable |
| PCM | none looked up | shipped: Matroska recordings, stem export | not applicable |
| MP3 | Fraunhofer ended its MP3 licensing programme on 23 April 2017 | absent | not applicable |

### H.264/AVC

- **Pool terms** (Via LA, "AVC/H.264", page updated 1 November 2026):
  - A unit is an encoder, a decoder, or a product with both. Units 1 to
    100,000 carry no royalty, then USD 0.20 per unit up to 5 million and
    USD 0.10 beyond, with an enterprise cap of USD 9.75 million a year.
  - Content: titles of 12 minutes or less carry no royalty; longer
    titles sold to end users carry the lower of 2 % or USD 0.02. The page
    also lists royalties for subscription and free (FAST) streaming
    services. It does not state an exemption for free internet video;
    the full terms (Attachment 1, linked from the page) were not read.
  - On a PC, an end user may use a licensed product "for personal and
    consumer (including internal business) purposes without
    remuneration".
  - Licences are available from the pool or bilaterally from patent
    holders.
- **Open Record's path:** the `openrecord` executable sends frames to the
  NVIDIA encoder through `nvEncodeAPI64.dll`, loaded from System32
  (ADR-0018). Open Record does not contain an H.264 encoder.
- **What the sources say about who is licensed:**
  - NVIDIA's licence page in the Video Codec SDK 13.0 documentation
    ("NVIDIA DesignWorks SDK License", version of 10 May 2022) says that
    obtaining any third-party licences for audio and video encoders and
    decoders is the developer's sole responsibility, and that NVIDIA
    grants no necessary patent rights under that licence. The page does
    not name the Video Codec SDK explicitly. Open Record does not ship
    the SDK; its bindings come from the MIT crate `nvenc` 0.1.0
    (ADR-0018). Whether that licence binds Open Record was not
    determined.
  - No NVIDIA statement that a GPU carries an AVC patent licence for the
    applications that drive its encoder was found.
  - Microsoft's documentation of its own H.264 encoder (Media Foundation,
    `Mfh264enc.dll`) has no licensing statement. The backend that can
    drive it (ADR-0237) is not selected by the application.
- **Consequence for the owner:** who, if anyone, needs an AVC licence for
  Open Record's distribution is open. Users who sell content or run paid
  streams may fall under the pool's content terms whatever encoder
  produced the video. `LICENSE` §3.5 allows commercial use of the output
  but cannot grant patent rights it does not hold.

### HEVC/H.265

- **Access Advance, HEVC Advance** (programme overview of July 2026,
  patent list of 1 April 2026): licences are offered on FRAND terms. Scope
  and rates are on pages that were not read.
- **Via LA HEVC/VVC programme:** Access Advance acquired it on
  15 December 2025. The page lists royalties on end products sold: no
  royalty for units 1 to 100,000, then USD 0.30 (Region 1) or USD 0.20
  (Region 2) per unit, with a cap of USD 30 million a year.
- **Open Record's path:** none reachable. Exposing HEVC (through NVENC or
  Media Foundation, both implemented) brings the same questions as H.264,
  with two pools instead of one.

### AV1

- **AOMedia Patent License 1.0** (aomedia.org, identical to rav1e's
  `PATENTS` file in the crates.io package of 0.8.1):
  - §1.1: each licensor grants a royalty-free licence to its Necessary
    Claims for any Implementation (an Encoder or Decoder, §2.4 and §2.6).
  - §1.2.1: as a condition, the licensee makes its own Necessary Claims
    available under the same licence, and reproduces the licence with any
    Implementation; for a binary, "in the documentation, legal notices,
    and/or other written materials" provided with it.
  - §1.2.2: the licence runs directly from each licensor to each
    licensee, not through distributors.
  - §1.3: defensive termination if the licensee sues over an
    Implementation.
- **Duty for Open Record, on our reading:** the `openrecord` executable
  contains rav1e, an Encoder, on every target. Our reading of §1.2.1 is
  that a binary release must reproduce the AOMedia licence in its
  documentation or legal notices; counsel to confirm (see "Not legal
  advice" above). `THIRD-PARTY-NOTICES.html`, in every package,
  reproduces it (`tools/release/about.hbs`).
- **Sisvel AV1 pool** ("Video Coding Platform: AV1"): royalty-bearing
  licences for "any consumer product" using the AV1 specification, per
  device: EUR 0.32 for display devices (0.24 when compliant) and EUR 0.11
  for non-display devices (0.08), which include graphics cards and
  desktop PCs. The page names 64 licensees and 21 patent owners. It does
  not address software products or content.

### VP8 and VP9

- **Google, "Additional IP Rights Grant (Patents)"** (webmproject.org):
  a royalty-free patent licence for the implementation Google makes
  available as part of the WebM Project. It excludes further
  modifications and ends for anyone who brings patent litigation over
  it.
- **Sisvel VP9 pool** ("Video Coding Platform"): per-device royalties on
  consumer products, EUR 0.24 for display devices (0.18 when compliant)
  and EUR 0.08 for non-display devices (0.06). Software is not
  addressed. No VP8 pool was looked up.
- **Open Record's path:** the application produces no VP8 or VP9 video.
  The pure Rust
  `image-webp` 0.2.5, linked on all six targets through `image`, decodes
  lossy WebP stills, which are VP8 key frames. Google's grant covers
  Google's own code, so on its face it does not cover `image-webp`.

### AAC

- **Via LA AAC programme** (page dated 2025, patent list 26Q3):
  licences for end-user encoder and decoder products; components are not
  covered. Per-unit fees run from USD 0.98 down to USD 0.10, plus a
  one-time fee of USD 15,000 (USD 1,000 for small entities). No patent
  licence fees apply to AAC bit-streams, whether broadcast, streamed or
  on physical media.
- **Open Record's path:** `crates/audio-codecs` uses the AAC encoder
  that Windows provides (`Mfaacenc.dll`; Microsoft Learn: AAC-LC,
  44.1 and 48 kHz, mono, stereo or 5.1). Microsoft's page has no
  licensing statement, and the Windows licence terms could not be read
  (the pages tried returned 404). Whether an application that calls the
  operating system's encoder is itself an "encoder product" under the
  programme is open.
- **Not chosen:** FFmpeg's AAC encoder and Fraunhofer FDK AAC
  (ADR-0022; [GPL incompatibilities](#gpl-incompatibilities) below).

### Opus, FLAC, PCM and MP3

- **Opus** (opus-codec.org/license): the reference implementation is
  BSD-3-Clause. Xiph.Org and Broadcom grant royalty-free patent licences
  with defensive termination; a Microsoft/Skype licence dated 7 November
  2012 has its own conditions. The page lists IPR disclosures from
  Qualcomm, Huawei, Orange and Ericsson and reports that external counsel
  advised Opus can be implemented without them. The `opusinfo` tool is
  GPLv2 and is not used. The owner allowed Opus as a dependency on
  2026-12-22: since ADR-0310 the program links libopus, built from the
  sources in the `libopus_sys` crate. THIRD-PARTY-NOTICES.html, in every
  package, reproduces its `COPYING`: the copyright notice, the conditions,
  the disclaimer and the three patent licences it names (IETF IPR 1524,
  1526 and 1914).
- **FLAC** (xiph.org/flac): described as non-proprietary and
  "unencumbered by patents"; the format is RFC 9639 (December 2024). Open
  Record's encoder is its own code (ADR-0080, ADR-0226).
- **PCM:** uncompressed; no pool was looked up.
- **MP3:** Fraunhofer IIS states that its MP3 licensing programme was
  terminated on 23 April 2017. Open Record has no MP3 code.

## Redistribution terms

ADR-0062 section 11 decides that Open Record redistributes none of the
encoder runtimes. This section records what the vendors' own pages say.

| Component | How Open Record reaches it | Terms found |
|---|---|---|
| Media Foundation (`mfplat.dll`, encoder MFTs) | part of Windows | Windows N editions omit media technologies; the user installs the Media Feature Pack (Windows 11 N: Settings, Apps, Optional features). Microsoft's page does not address redistribution or name Media Foundation. Windows licence terms not read. |
| `nvEncodeAPI64.dll` | loaded from System32; ships with the NVIDIA driver (ADR-0018) | NVIDIA's SDK licence lets sample code be redistributed in object form inside an application and forbids redistributing the SDK on its own; no patent rights; codec licences are the developer's. Not redistributed by Open Record. |
| `amfrt64.dll` (AMF runtime) | ships with the AMD driver on Windows (AMF API reference at tag v1.5.3, as cited in ADR-0062) | AMF repository: MIT licence, "Copyright (c) 2016 Advanced Micro Devices, Inc."; a notice regarding standards says AMD licenses no rights in codec standards (MPEG-2, MPEG-4, AVC/H.264, HEVC/H.265, AAC, VC-1, MP3) and that the user pays any royalties due. The same file notes that the software uses FFmpeg libraries under LGPL 2.1. Not redistributed by Open Record. |
| Intel runtime (oneVPL) | through Media Foundation first; oneVPL deferred (ADR-0062) | libvpl dispatcher: MIT. Runtimes: Intel VPL GPU Runtime for Iris Xe and newer, Media SDK for older graphics. The repository page does not say how runtimes ship or address patents. Not redistributed by Open Record. |
| Cisco openh264 binaries | not a dependency | conditions in [the upstream audit](../research/upstream-audit.md#openh264): download to the user's device rather than bundling, a switch to turn it off, Cisco's attribution and licence text, patent coverage only for Cisco's own binary. |
| FFmpeg builds | test tool in CI only | licence depends on configure flags ([the upstream audit](../research/upstream-audit.md#ffmpeg)). A dynamically linked LGPL-2.1 build would require, under LGPL-2.1 §6, terms that allow users to modify the work for their own use and to reverse engineer it to debug those modifications, plus the library's notices; whether `LICENSE` 0.2-DRAFT meets that was not analysed. |
| wasmtime, sentry-rust | wasmtime is linked (ADR-0311, allowed by the owner on 2026-12-22); sentry-rust is not a dependency | `Apache-2.0 WITH LLVM-exception` and MIT respectively, both in the `deny.toml` allow-list ([the upstream audit](../research/upstream-audit.md#wasmtime)); the notices of a release hold the texts of the linked ones. |

### Media Foundation on Windows N editions

- The `openrecord` executable loads Media Foundation at run time for the
  virtual camera (`crates/virtual-camera/src/windows/system.rs`): on an
  N edition it starts, and the camera calls return an error.
- The camera media source DLL (`crates/virtual-camera-source`) imports
  `mfplat.dll` at load time (its `Cargo.toml` says so). Without the Media
  Feature Pack it cannot load, so the virtual camera needs the pack.
- `crates/audio-codecs` also imports `mfplat.dll` at load time
  (ADR-0022), and the application links it now. ADR-0022 says that such a
  program does not start on an N edition without the Media Feature Pack:
  Media Foundation would have to be loaded lazily first. This was not
  tried on an N edition.

## GPL incompatibilities

### Why GPL code cannot be combined with LICENSE 0.2-DRAFT

This section is our reading of the texts below, not legal advice:
counsel to confirm before the owner relies on it.

**Since 2026-12-25 `LICENSE` is the MIT License (ADR-0362).** The clauses
named below are those of the draft of before. The MIT License forbids
nothing the GPL allows, so the two can be combined, but the program made
that way must be distributed as a whole under the GPL. The project does
not want that, so GPL code still stays out.

- **GPL-2.0** (text read from the `LICENSE-GPLv2` file in the `self_cell`
  1.3.0 package):
  - §2(b): a work that contains or is derived from the Program must be
    licensed as a whole, at no charge, to all third parties under the
    GPL. Independent sections distributed as part of such a whole fall
    under it too. Mere aggregation on a storage medium does not.
  - §1 allows charging a fee for transferring a copy.
  - §6: "You may not impose any further restrictions on the recipients'
    exercise of the rights granted herein."
- **GPL-3.0** (SPDX text): §10 forbids further restrictions; §7 lists the
  only additional terms allowed (warranty and liability, preservation of
  legal notices or author attributions, marking of modified versions,
  limits on the use of names, trademarks, indemnification); any other
  term is a further restriction that a recipient may remove. §5 lets a
  covered work sit in an aggregate with separate works without the GPL
  applying to them.
- **The GPL FAQ** (gnu.org): modules in one executable, or designed to
  run in a shared address space, almost surely form one program; pipes,
  sockets and command-line arguments are normally used between separate
  programs, unless the exchange of complex internal data structures makes
  them one. The GPL draws no distinction between static and dynamic
  linking. A GPL program may ship next to a non-free one only when they
  stay separate programs.

Clause by clause, on our reading, for a binary that includes or links
GPL code:

| `LICENSE` 0.2-DRAFT | Effect against the GPL |
|---|---|
| §3.1 Attribution (keep the licence, `NOTICE`, a reference to the upstream project, and a statement of modifications) | Close to GPL-2.0 §1 (keep notices) and §2(a) (mark changed files), and to the additional terms GPL-3.0 §7 allows (preserving author attributions, marking modified versions). The required reference to the upstream repository and the name may go beyond what GPL-2.0 permits, which has no list of allowed additional terms. Not the blocking clause. |
| §3.2 Source of Modifications offered to binary recipients | Narrower than the GPL: GPL-2.0 §3 requires the complete corresponding source, meaning all the source code for all modules of the executable, with the binary or by a written offer valid for three years. Combining would extend the source duty to all of Open Record. |
| §3.3 No Commercial Sale | A further restriction: the GPL lets any recipient sell copies. Incompatible on this reading; for counsel to confirm. |
| §3.6 No Competing Products | A restriction on the field of use; Open Record's own field (capture, encoding, streaming) is the one forbidden to competitors. A further restriction under GPL-2.0 §6 and GPL-3.0 §10. Incompatible on this reading; for counsel to confirm. |
| §3.9 Preservation of third-party licences | Lets a component keep its own licence, but the GPL reaches the whole work based on the Program, not only the component (GPL-2.0 §2). On this reading, §3.9 cannot make the combination compatible. |

### Components

| Component | Licence (source) | Status in Open Record |
|---|---|---|
| OBS Studio | GPL-2.0-or-later ([upstream audit](../research/upstream-audit.md#obs-studio)) | Read for behaviour only; no code copied, translated or adapted (`NOTICE`). On our reading, any OBS code in Open Record would require the whole program under the GPL, against §3.3 and §3.6. |
| x264 | GNU GPL; VideoLAN also offers a commercial licence (videolan.org x264 page) | Rejected in ADR-0009. The commercial licence is a copyright route that would avoid the GPL; H.264 patents stay separate. |
| x265 | GPL (ADR-0009; the x265 pages could not be read: HTTP 429 and an empty page) | Rejected in ADR-0009. Whether a commercial licence is offered was not verified. |
| FFmpeg built with `--enable-gpl` | GPL-2.0-or-later; `--enable-nonfree` builds are not redistributable ([upstream audit](../research/upstream-audit.md#ffmpeg)) | Not linked; used as a CI test tool only. Running it as a separate program could be aggregation, but the GPL FAQ makes that depend on how the programs exchange data. |
| libfdk-aac | "Software License for The Fraunhofer FDK AAC Codec Library for Android" (`NOTICE` in the fdk-aac repository): free redistribution with conditions (licence text kept with source and binaries, the library's complete source with modifications offered free of charge to binary recipients, no copyright licence fees, modified versions renamed, no endorsement); no patent licence of any kind; AAC patent licences from Via LA or patent owners | Rejected in ADR-0022. Not a GPL licence; FFmpeg treats it as non-free, so an FFmpeg build with it is not redistributable. Against `LICENSE` 0.2-DRAFT: its source and no-fee conditions cover the library only and point the same way as §3.2 and §3.3; §3.1 and §3.9 would carry its notice and leave it under its own terms; whether it tolerates §3.6 on a larger work was not determined from the text as read. The blocker is the missing patent licence: using it would still need an AAC licence. |
| Zed editor | "primarily under GPL-3.0-or-later, with Apache-2.0 components where marked" (repository README); `LICENSE-GPL` and `LICENSE-APACHE` at the root | Not used. Open Record uses the GPUI crates from crates.io, declared `Apache-2.0` with `LICENSE-APACHE` in each package (ADR-0004, matrix). The `zed-*` crates in the graph are MIT or `MIT OR Apache-2.0`. No code from the Zed editor's GPL crates (its UI components, editor or themes, for example) may be copied. |

## Owner decisions

Decided by the owner on 2026-12-29. These are choices of what to ship, not an
opinion that no patent applies: that stays with a lawyer, to be asked before
Open Record is sold or handed out on a large scale. The MIT licence grants no
patent rights, and whoever distributes the program carries that risk.

1. **H.264 and HEVC:** kept, with a note for users. Open Record drives the
   encoder of the graphics card, the system or its driver, and ships none.
   [The formats page](../formats.md) says that H.264, HEVC and AAC content may
   carry obligations of its own.
2. **AAC:** Open Record's own encoder is removed on Linux. An encoder the
   computer already has, such as FFmpeg's, may be used. Windows and macOS use
   the system's.
3. **Libraries:** openh264 is not used, x264, x265, FFmpeg and fdk-aac are
   blocked by name in `deny.toml`, `option-ext` (MPL-2.0, unmodified) and CC0
   crates are accepted, and no code of OBS Studio is copied.

**Done to carry these out, and open to the owner's objection:**

- On Linux, FFmpeg is run as a program of its own, never linked. Without it,
  recordings take Opus, and RTMP and SRT streams are refused with the reason
  ([ADR-0424](../adr/0424-aac-on-linux-from-the-installed-ffmpeg.md)).
- Windows N editions without the Media Feature Pack get the same: sound in
  Opus, no RTMP or SRT stream.
- AOMedia's patent licence is reproduced in every package's notices.

**Left to a lawyer:** the AAC decoder used on Linux (`oxideav-aac`, MIT) is
shipped. It reads back the stream's own sound for Instant Delay and the sound of
clips. Whether the pool's terms reach a free decoder was not established here.

Not read, and each may change the analysis: the Windows licence terms,
the AVC Attachment 1, Access Advance's rates, Microsoft's HEVC Video
Extensions terms, the x265 licence pages and NVIDIA driver licence terms.
If an LGPL build of FFmpeg is ever linked, counsel should check LGPL-2.1
§6 against `LICENSE` §2 and §3.

## Sources

Read on 2026-12-13; the repository files on 2026-12-22.

Patent pools and codec licences:

- Via LA, "AVC/H.264" (updated 1 November 2026):
  <https://www.via-la.com/licensing-programs/avc-h-264/>; Attachment 1
  linked from it, not read:
  <https://www.via-la.com/wp-content/uploads/2026/11/Final-November-1-2026-AVC-Attachment-1.pdf>
- Access Advance, "HEVC Advance" (programme overview July 2026):
  <https://accessadvance.com/licensing-programs/hevc-advance/>
- Via LA, "HEVC/VVC": <https://www.via-la.com/licensing-programs/hevc-vvc/>
- Alliance for Open Media, "AOMedia Patent License 1.0":
  <https://aomedia.org/license/patent-license/>; the same text is the
  `PATENTS` file of the crates.io package `rav1e` 0.8.1.
- Sisvel, "Video Coding Platform: AV1":
  <https://www.sisvel.com/licensing-programmes/audio-and-video-coding-decoding/video-coding-platform-av1/>
- Sisvel, "Video Coding Platform" (VP9):
  <https://www.sisvel.com/licensing-programmes/audio-and-video-coding-decoding/video-coding-platform/>;
  found from <https://www.sisvel.com/licensing-programmes>. Two older
  addresses returned 404.
- WebM Project, "Additional IP Rights Grant (Patents)":
  <https://www.webmproject.org/license/additional/>
- Google, "WebP Container Specification":
  <https://developers.google.com/speed/webp/docs/riff_container>
- Via LA, "Advanced Audio Coding (AAC)":
  <https://www.via-la.com/licensing-programs/aac/>
- Opus licence: <https://opus-codec.org/license/>
- FLAC: <https://xiph.org/flac/>
- Fraunhofer IIS, MP3: <https://www.iis.fraunhofer.de/en/ff/amm/consumer-electronics/mp3.html>

Platform and vendor terms:

- Microsoft, "Media Feature Pack list for Windows N editions":
  <https://support.microsoft.com/en-us/topic/media-feature-pack-list-for-windows-n-editions-c1c6fffa-d052-8338-7a79-a4bb980a700a>
- Microsoft Learn, "H.264 Video Encoder" (updated 2021-08-19):
  <https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-encoder>
- Microsoft Learn, "AAC Encoder" (updated 2024-07-03):
  <https://learn.microsoft.com/en-us/windows/win32/medfound/aac-encoder>
- NVIDIA Video Codec SDK 13.0, read-me:
  <https://docs.nvidia.com/video-technologies/video-codec-sdk/13.0/read-me/index.html>;
  licence ("NVIDIA DesignWorks SDK License", v. 10 May 2022):
  <https://docs.nvidia.com/video-technologies/video-codec-sdk/13.0/license/index.html>
- AMD AMF repository: <https://github.com/GPUOpen-LibrariesAndSDKs/AMF>
  and its licence (branch `master`):
  <https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/AMF/master/LICENSE.txt>
- Intel libvpl repository: <https://github.com/intel/libvpl>
- openh264 FAQ: <https://www.openh264.org/faq.html> (the rest is in the
  upstream audit)

GPL and related licences:

- GPL-2.0: the `LICENSE-GPLv2` file of the crates.io package `self_cell`
  1.3.0 (§1, §2, §3, §6). The gnu.org page returned HTTP 429.
- GPL-3.0: <https://spdx.org/licenses/GPL-3.0-or-later.html> (§5, §7,
  §10)
- LGPL-2.1: <https://spdx.org/licenses/LGPL-2.1-or-later.html> (§6)
- GNU, "Frequently Asked Questions about the GNU Licenses":
  <https://www.gnu.org/licenses/gpl-faq.html> (MereAggregation,
  GPLInProprietarySystem, GPLStaticVsDynamic)
- x264: <https://www.videolan.org/developers/x264.html>
- Fraunhofer FDK AAC licence (branch `master`):
  <https://raw.githubusercontent.com/mstorsjo/fdk-aac/master/NOTICE>
- Zed repository: <https://github.com/zed-industries/zed> (README
  licensing section and root file list; no release shown)

Not read: the Windows 11 licence terms (two addresses returned 404), the
x265 site (HTTP 429) and repository page (no content returned), the AVC
Attachment 1, Access Advance's rate pages, Microsoft's HEVC Video
Extensions terms and NVIDIA's driver licence.

Repository files: `LICENSE` (0.2-DRAFT, §1 to §4), `NOTICE`,
`apps/desktop/src/main.rs`, `apps/desktop/src/recording/plan.rs` and
`windows.rs`, `crates/application/src/ports/encoding.rs`,
`crates/nvenc/src/backend.rs`, `crates/audio-codecs/src/mf.rs`,
`flac.rs` and `pcm.rs`, `crates/encoding/src/media_foundation.rs`,
`crates/capture/Cargo.toml` and `src/still_image.rs`,
`crates/virtual-camera/src/windows/system.rs`,
`crates/virtual-camera-source/Cargo.toml`, and ADR-0004, ADR-0009,
ADR-0018, ADR-0022, ADR-0023 and ADR-0062.
