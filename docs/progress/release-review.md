# Release review: open tasks, issues, licensing and release gates

The review `TASK.md` section 16 asks for: every unchecked box of V1, the
open issues, the state of the licences, what each release needs before it
goes out, and nothing dropped in silence.

- **Read at** `4fd3d107` on `main`, 2026-12-23, with `TASK.md` as it stood
  there. It replaces the review read at `f02cd3ca` (198 open boxes), which
  stays in Git (`git show bc692764:docs/progress/release-review.md`).
- **Since then:** `92b7b8ae` ticked 2.6c.2, 2.6d and their two parents,
  which leaves 114 boxes, and `932a42ce` lets a `ci` run of `main` finish.
  The counts and rows below are those of `4fd3d107`.
- **How it was read:** the rows rest on the notes of `TASK.md`, the commits
  made since those notes and the decision records. The code behind each box
  was not read again; that is what "a second reading" waits for.
- **Decided by the owner** (2026-12-22): V1 is Windows first, with Linux
  and macOS under "After V1"; every decision record written until that day
  is accepted; Opus, wasmtime, SRT, WHIP, WebView2, ring and resvg may be
  dependencies; panels may open in their own window; one instance;
  Competitive Protection covers every public platform.

## Summary

| V1 boxes open in `TASK.md` | |
|---|---:|
| Parents, closed when their sub-items are | 38 |
| Something is left to write | 4 |
| Written since the box's note: a second reader ticks it or says what lacks | 27 |
| Waiting for the owner's machine, devices or eyes | 39 |
| Waiting for a decision, an account or counsel | 8 |
| Waiting for a published release | 2 |
| **Total** | **118** |

- **No box is dropped.** What moved out of V1 is under "After V1" in
  `TASK.md` (16 boxes), by the owner's decision, and stays required for
  Linux and macOS.
- **Most of what is left is the owner's**, in one ordered list:
  [`../owner-checks.md`](../owner-checks.md).
- **Two things stop any release today**, before every gate: no CI run on
  `main` has passed since `dc825184`, and the licence is a draft not in
  force.

## Open issues and pull requests

`gh issue list --state all` returns nothing, and no version was ever
released. Known problems are in documents only, and are part of the
release criteria:

- [`../security/threat-model.md`](../security/threat-model.md), section
  7: the gaps, most serious first;
- [`../security/fuzzing.md`](../security/fuzzing.md), "Not covered yet";
- the "Not run" lines of [`../progress.md`](../progress.md) and the "Not
  verified" part of each decision record;
- [`../testing/support-matrix.md`](../testing/support-matrix.md): the
  systems and backends nobody has run, and the release each one blocks.

GitHub's private vulnerability reporting is off, so the link of
`SECURITY.md` does not work until the owner turns it on.

## CI

- **`ci` is not green.** Of the last 400 runs on `main`, read on
  2026-12-23 at 01:05 UTC, 372 were cancelled by the next push, 27 failed
  and one was running; none passed. The last green one is still
  `dc825184` (2026-12-21, run 50914024962).
- The last two that finished, `1034a4cc` and `97e1c255`, stopped at a
  Clippy lint on the three systems, before any test. `0bb000e1` and
  `9ffec336` follow those lints.
- **The last run that reached the tests** is 51093168010, on `9e4e2502`
  (2026-12-22, 15:16 UTC). It failed: on the three systems on the check
  that no text bypasses the catalogue, and on macOS on the keys named in
  the delay's menu and on lossless tracks recorded sample for sample. The
  three are followed in `db90ac2f`, `edd7f0c3` and `1eb2dfba`. Whether the
  tests pass on the runners at `4fd3d107` is not known.
- `release.yml` starts from a green `ci` run of `main`, so nothing can be
  released until one passes. Since `932a42ce` a push no longer cancels the
  run in progress on `main`.
- `cargo-deny`, with cargo-audit beside it, passes. `credential-store`
  passed once (run 51110085398) and `desktop-session` three times
  (51195606437, 51207638929, 51212238962), on hosted Windows machines.

## Licensing

- **`LICENSE` is 0.2-DRAFT and says it is not in force.** Open: the
  holder's legal name, CLA or DCO, governing law, counsel on 3.6, a
  conversion with time, trademark policy (1.5a). The review of who owns
  what and of the agreements is
  [`../licensing/ownership-and-contributions.md`](../licensing/ownership-and-contributions.md).
- **Dependencies:** the
  [licence matrix](../licensing/dependency-license-matrix.md), made from
  `Cargo.lock` by a script, was run again with libopus, SRT, WHIP and
  wasmtime in: 586 third-party crates linked, none under a GPL-family
  licence alone (`8ed4851a`). CI refuses a licence that is not on the
  reviewed list.
- **In each package:** `THIRD-PARTY-NOTICES.html` with every licence text
  and the AV1 patent licence, `NOTICE`, `LICENSE`, and beside them a bill
  of materials, checksums and an attestation of where they were built.
- **For counsel or the owner:** the patent posture of H.264, HEVC and AAC
  (2.4c), each platform's brand rules for its mark, and the AppImage
  runtime's LGPL part, for the Linux file only.

## Release gates

`TASK.md` says to publish alpha, beta and stable only when their gates
pass and does not define them. **These are proposed; the owner accepts or
changes them** (they are listed in `../owner-checks.md`). A gate passes
when every line of it is true for the commit that sets the version, with
the evidence written in `../progress.md`.

**Every release.** `ci` and `cargo-deny` green on that commit; the
changelog section written; `docs/testing/support-matrix.md` read again and
its untested rows in the release notes; no row there still blocks this
release; `cargo run -p xtask -- check-secrets` clean.

### Alpha: someone else can try it on Windows

1. The licence text for testers is in force, with its holder named.
2. On the owner's machine, from the installer: install, start, record a
   display and a window with NVENC and play both files, record with a
   microphone, pause and resume, one Go Live to a test channel with a
   saved key, close while recording, uninstall
   ([`../owner-checks.md`](../owner-checks.md), sections 1 to 3).
3. The README has its screenshots and says what is not there.
4. The version is `0.1.0-alpha.1`; the notes say unsigned, and pre-alpha
   where it is.

### Beta: V1 is complete, and measured

1. Every box waiting for code or a second reading below is ticked, or
   moved out of V1 by the owner in `TASK.md`.
2. The owner's checks of `../owner-checks.md` are done, with a camera, a
   capture card and a second display.
3. `owner-run.ps1 harness` keeps every budget, the baseline is
   committed, and S-02, S-03, S-04 and S-07 have their three runs in both
   applications.
4. One recording on an AMD and one on an Intel GPU, and one session on
   Windows 10; or the release notes say NVIDIA and Windows 11 only.
5. An update from the alpha to the beta, and back.
6. The 8 h session with a delay (17.11b) ends with its memory flat.

### Stable: 1.0.0

1. The beta was used for two weeks without a recording lost, and every
   problem reported is closed or in the notes.
2. The final licence is approved by the owner and counsel; CLA or DCO in
   place if others contribute.
3. The Windows files are signed (`sign.ps1` waits for a certificate), or
   the owner records that 1.0.0 goes out unsigned.
4. `main` is protected (`tools/github/protect-main.sh --apply`).
5. The 24 h session, and S-08, end with their memory flat.
6. File formats and the plugin protocol are frozen under the rules of
   `CONTRIBUTING.md`.

Linux and macOS are not part of these gates: their files ship marked
untested, or not at all, until "After V1" is done.

## Every open box of V1

Parents are left out: they close with their sub-items. "A second reading"
means that commits made since the box's note answer what it says was left;
whether the box is met is for its reader to say. Everything written is
tested without a device, a platform or a window unless a row says so.

### 1. Repository and governance

| Box | What is left | Waits for |
|---|---|---|
| 1.5a Owner and legal approval of the final license | governing law (`LICENSE` 8.1), counsel on 3.6, CLA or DCO, conversion with time, trademark policy | a decision, an account or counsel |
| Identify actual copyright holder | the holder's legal name; the rest is reviewed in `docs/licensing/ownership-and-contributions.md` | a decision, an account or counsel |
| 1.7b Branch protection on `main` with the `ci` and `cargo-deny` checks required | `bash tools/github/protect-main.sh --apply`, once nobody pushes straight to `main` | a decision, an account or counsel |

### 2. Research and architecture

| Box | What is left | Waits for |
|---|---|---|
| 2.1d.2b.3c Wiring on NVENC, the Record note for a scene that shows nothing, … | the tests of `apps/desktop/src/recording/program_live.rs` on an idle NVIDIA card, and a recording in the app; the repair of `6c3a8b7b` was never run on NVENC | the owner's machine |
| 2.1e.2b Media Foundation, AMF, Quick Sync, VA-API and VideoToolbox backends | the app offers Media Foundation's encoders (`2bd7295a`, `d0532b1b`); a run on an AMD and an Intel card. VA-API and VideoToolbox are after V1 | the owner's machine |
| 2.4c Owner decisions listed in both documents | the questions at the end of both licensing documents | a decision, an account or counsel |
| 2.6c.2 Scene and streaming use cases | its sub-items are all ticked | a second reading |
| 2.6d Adapters for the storage, platform and plugin ports of ADR-0063 to … | keep-awake, notification permission and the library index have landed (`27b5f331`, `62a58e05`, `b6364855`); the recycle bins of macOS and Linux are after V1 | a second reading |

### 4. Capture and GPU pipeline

| Box | What is left | Waits for |
|---|---|---|
| 4.1c Game capture adapter with explicit permissions and compatibility testing | the full-screen game is followed (`bc89bfa4`); a real game, and what an anti-cheat answers | the owner's machine |
| Verify protected content is handled according to platform restrictions | a protected picture is captured black (`4d4d2c82`); a window with a display affinity and a DRM video | the owner's machine |

### 5. Scenes, sources and multi-canvas

| Box | What is left | Waits for |
|---|---|---|
| Implement scene collections, nested scenes, groups, ordering, visibility, … | ADR-0129 is accepted; a look on screen | the owner's machine |
| 5.2a Source kinds as data for display, window, video device, image, color and … | a real camera or capture card opened | the owner's machine |
| Browser source must be isolated optional media component, not a web UI shell | written (`952363d4`, `526d912f`, `b359141f`, `806fe9b1`, `c7a8d67d`); WebView2 itself has never drawn a page: the ignored test `browser_source` | the owner's machine |
| Implement source inspector, filters, snapping, guides, safe areas, transform … | a look on screen | the owner's machine |
| Implement independent PC-only, mobile-only, dual-canvas and custom canvas modes | the canvases without NVENC have landed (`6b548722`); two canvases on a hardware encoder | the owner's machine |
| Share capture resources across canvases | a real display shared by two compositions, a real camera | the owner's machine |
| 5.7a Studio mode (owner request, 2026-12-21), as in OBS | the Mobile Program, the stinger folder and the canvases have landed (`99d7637b`, `87d1033e`); the look on screen | the owner's machine |
| 5.7b Transitions for studio mode and scene switches on both canvases | fades, wipes and stingers reach every canvas (`f2b1af2e`, `c052a430`); their time on an idle graphics card, and a look in a recording | the owner's machine |
| Test simultaneous canvases and single-canvas mode without unnecessary … | pipelines side by side are tested with rav1e and Microsoft's encoder; two hardware sessions | the owner's machine |

### 6. Professional audio engine

| Box | What is left | Waits for |
|---|---|---|
| 6.1t Compatibility checked with DaVinci Resolve, Adobe Premiere Pro, VLC and … | the checks in DaVinci Resolve, Premiere Pro and VLC | the owner's machine |
| 6.1x Real-time routing graph engine | keyed and conditional nodes, network inputs, device outputs and the sound of a plugin have landed (`0c275a23`, `4fab04e9`, `d2dc8ca0`, `48dc99a9`, `777a49eb`) | a third reading, from the [table node by node](audio-status.md#61x-node-by-node): a link cannot be taken before the effects of a strip |
| 6.2b Microphone capture | a recording with a microphone | the owner's machine |
| 6.10b Buffer size configuration, monitoring latency and feedback prevention | buffer sizes are kept and applied (`50f6cf6d`, `e9e3f971`); the live tests on real devices, and a hotplug | the owner's machine |
| 6.11b Long sessions on real devices | an hour or more on real devices | the owner's machine |

### 7. Encoding and media output

| Box | What is left | Waits for |
|---|---|---|
| 7.1c.2 VP8/VP9, and H.264/HEVC on other GPUs and platforms | H.264 is offered through Media Foundation (`2bd7295a`); VP8 and VP9 are written (`b6a095a6`) and the app does not offer them; no graphics card's encoder was opened | code |
| 7.2b AMF, Intel Quick Sync/oneVPL, VA-API and VideoToolbox | one recording on an AMD and one on an Intel card | the owner's machine |
| Implement bitrate control, quality presets, CBR/VBR/CQP or equivalent, … | rav1e's rate controls are decoded in ffmpeg (`dde0af0f`); an encode on NVENC with saved settings | the owner's machine |
| 7.4b Opus, FLAC and PCM, and AAC off Windows | Opus, and a codec per track in Settings, have landed (`2de78d41`, `3450d461`, `e6cd0083`); AAC off Windows is after V1 | a second reading |
| 7.5j Recordings into MP4, MOV, MKV or WebM | MKV and WebM of the program are read by ffprobe (`8925600b`), and the Linux runner passed the playback checks (`3981fd60`, run 51093168010); a file finished in the running app | the owner's machine |
| Implement independent recording/stream encoder profiles, shared encoded … | a recording and a stream on two encoders of the NVIDIA card | the owner's machine |
| Implement output lifecycle, flush, cancellation, reconnect and error … | a stream whose every channel failed ends (`49055a2e`), and its stop no longer waits for a recording's disk (`f76c8c6c`) | a second reading |
| 7.8b Seeking, A/V sync, metadata and playback tests | the pass on the Linux runner, its last clause, is made (`3981fd60`: `playback_ffprobe` 6 of 6 and `playback_markers` 5 of 5 in run 51093168010, which failed on another test) | a second reading |
| 7.9d Owner verification of the in-app installation (ADR-0033) | the permission prompt, and the camera seen in another application | the owner's machine |
| 7.9g Feed the virtual camera from the program output once the scene … | the camera's canvas filters and mixes fades (`0bb49c0c`, `f2b1af2e`); another application watching it | the owner's machine |

### 9. Multistream and accounts

| Box | What is left | Waits for |
|---|---|---|
| Implement provider metadata/title/category where official APIs permit | titles are sent and the platforms' rules were read on their pages (`978ae3b1`, `aad39cc8`); a registered application and a real account | a decision, an account or counsel |

### 10. Global chat and widgets

| Box | What is left | Waits for |
|---|---|---|
| Implement provider chat adapters using authorized APIs | YouTube and Kick, writing and alerts have landed (`b681a290`, `e2af23d0`, `f02cd3ca`); the platforms' pages to check, and a real account | a decision, an account or counsel |
| Implement unified Chat Global with per-message platform badge, timestamps, … | avatars, emote pictures and badges have landed (`4213fa57`, `97488c44`) | a second reading |
| Rename chat to provider-specific title only when exactly that provider is … | a target can be chosen now that chats are written to (`b681a290`) | a second reading |
| Implement detachable, dockable, resizable chat dialog, pinning and optional hide | the chat opens in a window of its own (`3520b82c`) | a second reading |
| Implement native chat widget editor | animations, tall-canvas places, the platform filter and the drawing on every canvas have landed (`049a9084`, `5d8d92b2`, `e3c1bc3c`, `5ccca7f9`) | a second reading |
| Implement alert widgets and preview/test events | drawn on every canvas (`988cb389`), fed by the chats, with the stream keys withheld (`f02cd3ca`) | a second reading |

### 13. Performance, reliability and security

| Box | What is left | Waits for |
|---|---|---|
| 13.2e Not verified live | the three cases were run on a hosted Windows machine (`6aed9311`, `42005597`) | a second reading |

### 14. Testing and CI/CD

| Box | What is left | Waits for |
|---|---|---|
| 14.8b SBOM | the bill of materials is made; an upgrade and a rollback between two published releases | a published release |

### 15. Benchmarks and acceptance

| Box | What is left | Waits for |
|---|---|---|
| Measure idle, preview-only, 1080p60, 1440p60, 4K60, mobile-only, dual canvas, … | `tools\bench\owner-run.ps1 harness`, then `app` and `obs` for each scenario, on an idle machine | the owner's machine |
| Measure output quality using suitable objective metrics (VMAF/SSIM/PSNR) and … | the software encoder is measured; `tools\bench\owner-run.ps1 quality` for NVENC, and a visual review | the owner's machine |
| Run repeated trials, record duration, variance, OS, hardware, driver, … | the runs on an idle machine and the hardware card | the owner's machine |
| Proposed initial goals (not guarantees) | the first idle run, which the budgets are read against | the owner's machine |

### 16. Documentation and release readiness

| Box | What is left | Waits for |
|---|---|---|
| Complete professional README with actual capabilities, screenshots, … | the eight screenshots | the owner's machine |
| Publish alpha, beta and stable only when their respective acceptance gates pass | the [gates above](#release-gates) | a published release |

### 17. Instant Delay Engine

| Box | What is left | Waits for |
|---|---|---|
| 17.1a ADR-0089 accepted by the owner, with answers to its open questions … | ADR-0089 is accepted; whether each open question is answered in the later records | a second reading |
| 17.2c Program pipeline hook | the replay holds the store too (`edbb49bc`); the cost of a woken store on the fan-out (17.11a) | the owner's machine |
| 17.2d The replay buffer of 8.3 delivered as a cursor of the store (save the … | the replay reads the shared store (`edbb49bc`) | a second reading |
| 17.3b Windows I/O chosen by benchmark (overlapped I/O or an I/O thread, … | frame times of a game and of the app, on an idle machine | the owner's machine |
| 17.3e Folder choice, size estimate and free-space check before activation … | the size is shown before activation (`58325723`) and a test keeps the file out of recordings and crash reports; no low-space warning shows while a delay runs | code |
| 17.4a Output timeline per cursor | packets of rav1e and of Microsoft's H.264 go through (`080cf146`), and 120 frames a second is simulated for a day; NVENC's packets | the owner's machine |
| 17.4b Splice rules | a real platform's ingest | a decision, an account or counsel |
| 17.5b Activation and increase | in the app, with what plays meanwhile (`18e04466`, `dadfd5b5`) | a second reading |
| 17.5c Decrease | in the app, with the skipped part saved (`18e04466`, `dc92e5bf`) | a second reading |
| 17.5d Return to live, immediate or gradual, behind a configurable confirmation | in the app (`18e04466`) | a second reading |
| 17.5e Stopping with content pending | in the app, for the stream and each channel (`dc92e5bf`) | a second reading |
| 17.6a Leak guard between cursor and lane, independent of the scheduler | numbered pictures decoded at the receivers through reconnects and settings changes (`7a734e6a`) | a second reading |
| 17.6b Fail-closed fallback order (valid delayed data, allowed flashback, … | replays and the slate are prepared on the app's path (`18e04466`, `dadfd5b5`) | a second reading |
| 17.6c Emergency slate and silent AAC frames prepared when the stream profile … | the slate comes from the stream's own encoder settings (`dc92e5bf`, `4cb20e82`); NVENC's and a graphics card's headers | the owner's machine |
| 17.7a Smart Flashback | in the app, with the REPLAY sign and the marks (`dadfd5b5`, `c6b9f388`) | a second reading |
| 17.7b Custom Media and a BRB scene as filler, pre-encoded to the stream … | a picture, a video or a scene as filler (`e6825bcd`, `dadfd5b5`) | a second reading |
| 17.7c Smart Skip of marked or detected spans (menus, matchmaking, loading, BRB) | marked spans are jumped over (`dadfd5b5`, `c6b9f388`); none is detected by itself | a second reading |
| 17.7d Slow motion and time-stretched catch-up (x1.05 to x2) with … | in the app with the Cinematic profile (`7496e5d9`, `dadfd5b5`); its cost on an idle machine | the owner's machine |
| 17.8a A delay and a cursor per destination over one store per compatible … | in the app (`ac4a8d7f`, `24dbb245`) | a second reading |
| 17.8b Competitive Protection | in the app, each channel covered or left out (`09c1942f`) | a second reading |
| 17.8c Isolation | two channels whole beside a stalled and a refused one, from a real ring (`814098ac`) | a second reading |
| 17.9a Every routed source delayed with the video by default (the streamed AAC … | measured on real encoder packets (`080cf146`); at a platform | a decision, an account or counsel |
| 17.9b Sources kept live (microphone, music, alerts), per bus or per … | the rules and the mixing lane are built; nothing in the app keeps a source live past the delay | code |
| 17.10a Quick control in the transport bar | in the app, with a controller behind it; a look on screen | the owner's machine |
| 17.10b Settings | channels, storage, budgets, profile and what plays are in Settings (`24dbb245`, `58325723`, `c6b9f388`); the sources kept live wait for 17.9b | code |
| 17.10c User presets | a shortcut per preset (`804c401c`) | a second reading |
| 17.10d Shortcuts | they change a running stream (`18e04466`); a global shortcut on a real desktop | the owner's machine |
| 17.10e Keyboard navigation, screen reader labels and a confirmation before a … | a real screen reader | the owner's machine |
| 17.11a Benchmark protocol of the specification (§ 15, scenarios B1 to B13) … | B1 to B13 on an idle machine, with a game | the owner's machine |
| 17.11b Long sessions of 2, 8 and 24 h with a 20-minute delay | 2, 8 and 24 hours; one run of 8 was made on a loaded machine and refused (`f389c220`) | the owner's machine |
| 17.11c Linux and macOS, and NVIDIA, AMD, Intel and software encoders, each … | rows exist for each system and encoder; a hardware encoder behind a delay | the owner's machine |

## Doing this review again

Before each gate: list the unchecked boxes of `TASK.md`, look for each
one's evidence in the code and not in its note, run `gh issue list`,
`gh run list --workflow ci --branch main` and `cargo deny check`, and pin
the page to the commit read. A box may leave this page ticked, or moved
by the owner; never otherwise.
