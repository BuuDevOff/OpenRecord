# Release review: open tasks, issues, licensing and release gates

The review `TASK.md` section 16 asks for: every unchecked box of V1, the
open issues, the state of the licences, what each release needs before it
goes out, and nothing dropped in silence.

- **Read at** `432df511` on `main`, 2026-12-23, with `TASK.md` as it stood
  there. It replaces the review read at `4fd3d107` (118 open boxes), which
  stays in Git (`git show ec7197f4:docs/progress/release-review.md`).
- **Since that one:** 60 boxes were ticked, checked by a second reader,
  in `92b7b8ae`, `8b3c42b2`, `0e37b0f3`, `52e6bb8e`,
  `b6459689` and `fd7deb4a`. No box waits for a second reading any more.
- **On 2026-12-30** the owner said that all the tests by hand were done. The
  boxes that waited for them were ticked on that word, which each one says:
  protected video, Streamlabs Desktop collections, other editors, audio devices,
  the virtual camera, viewer counts on a real stream and a real Medal folder.
  The boxes that need figures or code stay open.
- **How it was read:** the rows rest on the notes of `TASK.md`, the commits
  made since those notes and the decision records. Several notes of
  `TASK.md` are older than the code; where they differ, the row follows
  the commit it names.
- **Decided by the owner** (2026-12-22): V1 is Windows first, with Linux
  and macOS under "After V1"; every decision record written until that day
  is accepted; Opus, wasmtime, SRT, WHIP, WebView2, ring and resvg may be
  dependencies; panels may open in their own window; one instance;
  Competitive Protection covers every public platform. Records written
  since stay proposed: 0342, 0343, 0345 to 0349 and 0351.

## Summary

| V1 boxes open in `TASK.md` | |
|---|---:|
| Parents, closed when their sub-items are | 23 |
| Something is left to write, or to leave out | 1 |
| Waiting for the owner's machine, devices or eyes | 26 |
| Waiting for a decision, an account or counsel | 5 |
| Waiting for a published release | 2 |
| Long sessions under way | 1 |
| **Total** | **58** |

- **No box is dropped.** What moved out of V1 is under "After V1" in
  `TASK.md` (17 boxes), by the owner's decision, and stays required for
  Linux and macOS.
- **Most of what is left is the owner's**, in one ordered list:
  [`../owner-checks.md`](../owner-checks.md).
- **One thing stops any release today**, before every gate: the licence is
  a draft not in force. A release also starts from a commit whose `ci` run
  passed, and `main` has moved since the last one that did ([CI](#ci)).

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

GitHub's private vulnerability reporting is off. `SECURITY.md` gives an
email address instead since 2026-12-27.

## CI

- **`ci` passed on `main` on 2026-12-23**, on `d7bbd08a` (run
  51240547159, started by a push): lints and every test, on Windows,
  Linux and macOS. It is the first since `dc825184` (2026-12-21, run
  50914024962). A run started by hand had passed just before, on
  `20867992` (run 51239945938); its counts are in
  [`../progress.md`](../progress.md).
- **Seven runs of `main` finished after it and failed.** The fifth, on
  `2544b1ec` (run 51251503058), passed every test on the three systems and
  stopped at the lints. The two after it, on `4bb1cb5e` and `deaa5646`,
  fail tests, four of them in both. The runs and the tests are listed in
  [`../progress.md`](../progress.md), under "CI" in its newest entry.
- `release.yml` starts from a green `ci` run of `main`. It followed this
  one (run 51244215742) and published nothing, because the workspace
  version is still `0.0.0`. Since `932a42ce` a push no longer cancels the
  run in progress on `main`.
- `cargo-deny`, with cargo-audit beside it, passes. `credential-store`
  passed once (run 51110085398) and `desktop-session` three times
  (51195606437, 51207638929, 51212238962), on hosted Windows machines.

## Licensing

- **`LICENSE` is the MIT License** since 2026-12-25, by the owner's
  decision (ADR-0362): contributors keep their copyright, no CLA. Open:
  there is no policy for the name and the logo. The review of who owns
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
4. The notes say that it is unsigned and an alpha.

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
6. The 8 h session with a delay (17.11b): accepted by the owner on 2026-12-30,
   without a published result.

### Stable: 1.0.0

1. The beta was used for two weeks without a recording lost, and every
   problem reported is closed or in the notes.
2. The final licence is approved by the owner and counsel; CLA or DCO in
   place if others contribute.
3. The Windows files are signed (SignPath must accept the project first, ADR-0434), or
   the owner records that 1.0.0 goes out unsigned.
4. `main` is protected (`tools/github/protect-main.sh --apply`).
5. The 24 h session, and S-08, end with their memory flat.
6. File formats and the plugin protocol are frozen under the rules of
   `CONTRIBUTING.md`.

**The owner published `0.1.0-alpha.1` before this gate passed** (decision of
2026-12-24): the checks of point 2 were not done from the installer, and the
README has no screenshots yet. The release notes say what was not tried.
On 2026-12-27 the owner decided to call the app an alpha from
`0.1.0-alpha.3` on, with the checks of point 2 still open.
On 2026-12-30 the owner decided to call the next version a beta, and on
2026-12-31 to publish it as `1.0.0-beta.1`. Points
1 to 4 of its gate are still open in part: boxes that wait for code or a check, a
capture card, the budgets, a recording with Intel's encoder and a session on
Windows 10. The release notes name what was not verified on hardware.

Linux and macOS are not part of these gates: their files ship marked
untested, or not at all, until "After V1" is done.

## Every open box of V1

Parents are left out: they close with their sub-items. Everything written
is tested without a device, a platform or a window unless a row says so.
Sections 3 and 8 to 13 have no open box.

### 1. Repository and governance

| Box | What is left | Waits for |
|---|---|---|
| Identify actual copyright holder | the holder's legal name; the rest is reviewed in `docs/licensing/ownership-and-contributions.md` | a decision, an account or counsel |
| 1.7b Branch protection on `main` with the `ci` and `cargo-deny` checks required | `bash tools/github/protect-main.sh --apply`, once nobody pushes straight to `main`; it asks for cargo-audit too since `a24aa959` | a decision, an account or counsel |

### 2. Research and architecture

| Box | What is left | Waits for |
|---|---|---|
| 2.1d.2b.3c Wiring on NVENC, the Record note for a scene that shows nothing, … | the tests of `apps/desktop/src/recording/program_live.rs` on an idle NVIDIA card, and a recording in the app; the repair of `6c3a8b7b` was never run on NVENC | the owner's machine |
| 2.1e.2b Media Foundation, AMF and Quick Sync backends | the app offers the driver's H.264 encoders (`2bd7295a`, `d0532b1b`); a run on an AMD or Intel card, for which there is a test by hand (`3236547c`) | the owner's machine |
| 2.4c Owner decisions listed in both documents | the questions at the end of both licensing documents | a decision, an account or counsel |

### 4. Capture and GPU pipeline

| Box | What is left | Waits for |
|---|---|---|
| 4.1c Game capture adapter with explicit permissions and compatibility testing | the full-screen game is followed (`bc89bfa4`); a real game, and what an anti-cheat answers | the owner's machine |
| Verify protected content is handled according to platform restrictions | a protected picture is captured black (`4d4d2c82`), a window Windows refuses is said (`0fce997f`); a window with a display affinity and a DRM video | the owner's machine |

### 5. Scenes, sources and multi-canvas

| Box | What is left | Waits for |
|---|---|---|
| Implement scene collections, nested scenes, groups, ordering, visibility, … | ADR-0129 is accepted; a look on screen | the owner's machine |
| 5.2a Source kinds as data for display, window, video device, image, color and … | a real camera or capture card opened | the owner's machine |
| Browser source must be isolated optional media component, not a web UI shell | written (`952363d4`, `526d912f`, `b359141f`, `806fe9b1`, `c7a8d67d`, `0d08baff`); WebView2 itself has never drawn a page: the ignored test `browser_source` | the owner's machine |
| Implement source inspector, filters, snapping, guides, safe areas, transform … | a look on screen | the owner's machine |
| Implement independent PC-only, mobile-only, dual-canvas and custom canvas modes | both canvases run at once on WARP, each with its scene, size and colour (`6b548722`, `d26accf0`, `ccbd1d7f`); two canvases on a hardware encoder | the owner's machine |
| Share capture resources across canvases | a real display shared by two compositions, a real camera | the owner's machine |
| 5.7a Studio mode (owner request, 2026-12-21), as in OBS | the Mobile Program, the stinger folder and the canvases are in the app (`99d7637b`, `87d1033e`); the look on screen | the owner's machine |
| 5.7b Transitions for studio mode and scene switches on both canvases | fades, wipes and stingers reach every canvas and the virtual camera (`f2b1af2e`, `c052a430`, `ccbd1d7f`); their time on an idle graphics card, and a look in a recording | the owner's machine |
| Test simultaneous canvases and single-canvas mode without unnecessary … | a canvas nothing reads stays idle on running pipelines, with WARP and rav1e (`61ed6cf6`); two hardware sessions | the owner's machine |

### 6. Professional audio engine

| Box | What is left | Waits for |
|---|---|---|
| 6.1t Compatibility checked with DaVinci Resolve, Adobe Premiere Pro, VLC and … | the checks in DaVinci Resolve, Premiere Pro and VLC | the owner's machine |
| 6.1x Real-time routing graph engine | the code is complete since ADR-0352, proposed ([node by node](audio-status.md#61x-node-by-node)); nothing was heard on a real device | the owner's machine |
| 6.2b Microphone capture | a recording with a microphone | the owner's machine |
| 6.10b Buffer size configuration, monitoring latency and feedback prevention | buffer sizes are kept and applied (`50f6cf6d`, `e9e3f971`); the live tests on real devices, and a hotplug | the owner's machine |
| 6.11b Long sessions on real devices | an hour or more on real devices | the owner's machine |

### 7. Encoding and media output

| Box | What is left | Waits for |
|---|---|---|
| 7.1c.2 VP8/VP9, and H.264/HEVC on other GPUs and platforms | recordings can be in VP9 (`3dc2c7ea`, `ee804120`; ADR-0343, proposed, which leaves VP8 out); no graphics card's encoder was opened through Media Foundation | the owner's machine |
| 7.2b AMF, Intel Quick Sync/oneVPL, VA-API and VideoToolbox | one recording on an AMD and one on an Intel card; VA-API and VideoToolbox are after V1 | the owner's machine |
| 7.9d Owner verification of the in-app installation (ADR-0033) | the component is installed on the owner's machine; how the permission prompt went is not written down, and no application has shown the camera | the owner's machine |

### 14. Testing and CI/CD

| Box | What is left | Waits for |
|---|---|---|
| 14.8b SBOM; upgrade and rollback from one published release to the next | the bill of materials is made; an upgrade and a rollback between two published releases | a published release |

### 15. Benchmarks and acceptance

| Box | What is left | Waits for |
|---|---|---|
| Measure idle, preview-only, 1080p60, 1440p60, 4K60, mobile-only, dual canvas, … | `tools\bench\owner-run.ps1 harness`, then `app` and `obs` for each scenario, on an idle machine | the owner's machine |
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
| 17.1a ADR-0089 accepted by the owner, with answers to its open questions … | the record is accepted and each question has an answer in the code; the owner confirms the four marked "to confirm" in [section 18](../architecture/instant-delay.md#18-the-open-questions-of-adr-0089-as-built) of the design | a decision, an account or counsel |
| 17.11a Benchmark protocol of the specification (§ 15, scenarios B1 to B13) … | B1 to B13 on an idle machine, with a game | the owner's machine |

## Doing this review again

Before each gate: list the unchecked boxes of `TASK.md`, look for each
one's evidence in the code and not in its note, run `gh issue list`,
`gh run list --workflow ci --branch main` and `cargo deny check`, and pin
the page to the commit read. A box may leave this page ticked, or moved
by the owner; never otherwise.
