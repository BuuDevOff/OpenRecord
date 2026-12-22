# Sections 7, 8 and 9 (encoding and output, recording and Smart Recovery, multistream and accounts): status against the code

An audit of every item and sub-item of TASK.md section 7 (encoding and
media output), section 8 (recording and Smart Recovery) and section 9
(multistream and accounts) against the code on `v1/waves`, made on
2026-12-22 during the cross-section round 9. TASK.md describes most
items as they stood after the rounds that wrote them; later rounds closed
several of the "left:" clauses written there, and this page says which.
It does not tick anything: the boxes in TASK.md stay the lead's and the
owner's.

The audit is pinned to `9c9780b6` (HEAD when it started). Other lanes
were editing the tree at the same time, so the tests were run on a copy
of `9c9780b6` taken with `git archive`, not on the shared working tree.
Five lanes were working on features of these sections while this audit
was written (transitions on the outputs, low space on every path, one
encoder for Record and Go Live, encoder controls, MP4 and MOV
recordings); their items are sorted as they stood at `9c9780b6` and
marked **in flight**.

How to read the evidence:

- **re-run** means the named tests were run again for this audit on that
  copy; the results are in "Re-run for this audit" at the end.
- **present** means the test or the code was found in the tree and read,
  not run again here (NVENC, the hardware GPU, the OS credential store
  and anything needing an account were never run for this audit).
- A commit hash names the commit that brought the behaviour in; every
  hash on this page was checked to exist with `git log`.
- Nothing on this page was looked at in the app's window, on a real
  streaming platform, with a real camera consumer or on Linux or macOS:
  no window was opened and no device was opened for this audit.

## Sorting rules

Every item and sub-item is in exactly one of five lists:

1. **Done in code**: the code and its tests cover the item, and what of
   it needs a run on hardware was already run (by the lead or the owner,
   as TASK.md records).
2. **Done in code, waiting for hardware, a live run or a platform**: the
   code and its tests are there; what is left is a run on real hardware,
   a look at the running app, a disk filling up for real, Linux or macOS.
3. **Waiting for an owner decision or an account**: code cannot go on, or
   must not, until the owner chooses, registers an application or signs
   in to a platform.
4. **Still lacking code**: some of the item is not written. The gap is
   named.
5. **Built, not reached by the app**: the code and its tests are there,
   but the shipped app does not use it yet. The missing wiring is named.

An item with done and left parts is sorted by what is left. When several
kinds of work are left, the item goes to the first that applies in this
order: 4, 5, 3, 2. A parent item ("Implement ...", "Verify ...") is
sorted by its own sentence, its lettered sub-items each on their own.

## Summary

| Item | List | What is left |
| --- | --- | --- |
| 7.1 encoder abstraction and codecs | 4 | VP8/VP9 encoders; H.264/HEVC off NVIDIA (see 7.1c.2) |
| 7.1a abstraction and capability negotiation | 1 | |
| 7.1b software AV1 (rav1e) | 1 | |
| 7.1c H.264, HEVC, VP8/VP9 backends | 4 | see 7.1c.2 |
| 7.1c.1 H.264 and HEVC through NVENC | 1 | |
| 7.1c.2 VP8/VP9, H.264/HEVC on other GPUs and platforms | 4 | VP8/VP9 encoders, Linux and macOS backends; the Media Foundation backend is built and not reached (ADR-0237) |
| 7.2 hardware encoders | 4 | see 7.2b |
| 7.2a NVENC on Windows | 1 | |
| 7.2b AMF, Quick Sync/oneVPL, VA-API, VideoToolbox | 4 | VA-API and VideoToolbox; AMF and Quick Sync only as Media Foundation hardware MFTs, never run, not reached |
| 7.3 rate control, presets, GOP, B-frames, latency | 4 | AMF, QSV, VA-API, VideoToolbox; the Output page's settings applied by Record and Go Live (**in flight**, encoder controls) |
| 7.3a latency mode drives pacing | 1 | |
| 7.3b adaptive quantization | 1 | the quality gain is not measured |
| 7.3c every preset with every latency mode | 1 | |
| 7.4 audio codecs | 4 | Opus; AAC off Windows |
| 7.4a AAC-LC through Media Foundation | 1 | |
| 7.4b Opus, FLAC, PCM, AAC off Windows | 4 | Opus encoder; AAC off Windows; no control in the app chooses FLAC or PCM for a track |
| 7.5 muxing and compatibility matrix | 4 | see 7.5j |
| 7.5a fMP4 with AV1 | 1 | |
| 7.5b classic MP4, MKV, WebM, MOV; matrix | 1 | |
| 7.5c H.264 and HEVC in fMP4 | 1 | |
| 7.5d up to 32 AAC tracks in fMP4 | 1 | |
| 7.5e fMP4 writer efficiency | 1 | |
| 7.5f H.264 and HEVC next to AAC in fMP4 | 1 | |
| 7.5g classic MP4 and MOV | 2 | QuickTime Player, VLC, editors; files past 4 GiB; Linux and macOS |
| 7.5h Matroska and WebM | 2 | seeking with the Cues in a player; VP8, VP9 and Opus read by a real decoder |
| 7.5i codec and container matrix | 1 | |
| 7.5j recordings into MP4, MOV, MKV or WebM | 4 | recordings into classic MP4 and MOV (**in flight**, MP4/MOV recordings); NVENC files of each container through ffprobe |
| 7.6 encoder profiles, shared packets, fan-out, timestamps | 4 | the app's recording report and UI counts; **in flight** (one encoder for Record and Go Live) |
| 7.6a shared audio encoder hub | 1 | |
| 7.7 output lifecycle | 3 | whether a stream ends on its own when every destination failed for good (Retry keeps them today) |
| 7.8 ffprobe, playback, seeking, A/V sync, metadata | 2 | a Linux CI run with 7.8b's tests |
| 7.8a ffprobe on the Linux CI runner | 1 | |
| 7.8b seeking, A/V sync, metadata, playback | 2 | a Linux CI run (the workflow requires ffprobe there) |
| 7.8c six-track fixture on Linux CI | 1 | |
| 7.9 virtual camera | 4 | macOS (7.9f); the studio Program (7.9g) |
| 7.9a frame ring protocol | 1 | |
| 7.9b Windows media source DLL | 2 | Frame Server loading it on a real system |
| 7.9c app-side Windows backend | 2 | a real `MFCreateVirtualCamera` call |
| 7.9d owner verification of the installation | 2 | the owner's test plans of ADR-0033 and ADR-0016 |
| 7.9e Linux v4l2loopback | 2 | a run against a v4l2loopback device |
| 7.9f macOS camera extension | 4 | not written |
| 7.9g camera fed from the program | 4 | the feed shows the active scene, not the studio Program; then the owner's check |
| 7.9h in-app installation and camera name | 2 | the elevated step and the real registry and file writes |
| 8.1 start, pause, naming, folder, splitting, selection | 4 | see 8.1f |
| 8.1a start and stop | 1 | |
| 8.1b pause and resume | 2 | pressed in the window; NVENC and real devices; macOS, Linux |
| 8.1c Record button | 2 | macOS and Linux (no launcher there) |
| 8.1d output directory | 2 | Choose…, Use default and Open folder pressed; macOS, Linux |
| 8.1e Show in folder | 2 | the moved-or-deleted case in the app; macOS, Linux |
| 8.1f naming, splitting, canvas and track selection | 4 | the Mobile canvas and both canvases; split parts converted by the remux |
| 8.2 crash-resistant recording | 2 | a real power cut |
| 8.2a time-based fragment flush | 1 | |
| 8.2b checkpoints and journal | 1 | |
| 8.2c syncs off the mux thread | 2 | a real power cut |
| 8.3 15-second replay buffer | 3 | ADR-0121's three questions; then a run with real encoders |
| 8.4 disk space monitoring and reserve | 2 | see 8.4b |
| 8.4a monitor and reserve | 1 | |
| 8.4b wiring in the app | 2 | a real disk filling up in the app; the owner's look (**in flight**, low space on every path) |
| 8.5 stop safely on low space | 2 | a real disk filling up (**in flight**, low space on every path) |
| 8.6 recovery scanner, repair, report | 3 | see 8.6g |
| 8.6a to 8.6e | 1 | |
| 8.6f report follow-ups | 2 | Check again tried in the app while recording |
| 8.6g Dismiss and confirmed-part repair | 3 | the owner's approval of the `.ordismissed` format |
| 8.7 replay save, screenshot, library, remux | 2 | the owner's checks with real recordings, delete and restore through the Recycle Bin |
| 8.8 fault injection | 4 | file-level faults on the multitrack mux loop; then a real power cut and unplug |
| 9.1 destination registry and capability matrix | 1 | |
| 9.1a platform catalog | 1 | |
| 9.1b DestinationService | 1 | the live OS store is 9.3a |
| 9.2 RTMP/RTMPS, SRT, WHIP, TLS, reconnect | 4 | SRT and WHIP |
| 9.2a RTMP and RTMPS | 3 | a real platform (an account) |
| 9.2b bounded reconnect | 1 | |
| 9.2c SRT and WHIP | 4 | not written (deferred in ADR-0023) |
| 9.3 OAuth, keys, credential storage, redaction | 5 | a sign-in in Settings (**in flight**, OAuth wiring); then the owner's registrations and a real sign-in |
| 9.3a stream keys in the OS credential store | 2 | the live OS-store tests (ignored; they write to the user's store) |
| 9.3b SRT passphrase credential | 1 | |
| 9.3c stream key entry in Settings | 1 | |
| 9.3d passphrase field in Settings | 2 | seen on screen |
| 9.4 activation, canvas, profiles, status | 4 | see 9.4b |
| 9.4a StreamingService and Go Live | 3 | a real platform (an account) |
| 9.4b canvas and profiles per destination | 4 | each destination's canvas, frame rate and audio profile streamed; a stream with sound to a real server |
| 9.5 configuration in Settings, compact Production | 2 | see 9.5a |
| 9.5a Channels panel | 2 | looked at on screen |
| 9.6 fan-out, relay, upload estimate | 4 | a Settings page for the upload and the relay |
| 9.6a local direct fan-out | 1 | |
| 9.6b one copy into RTMP chunks | 1 | |
| 9.6c Record and Go Live on one encoder | 2 | the owner's run in the window (**in flight**, one encoder for Record and Go Live) |
| 9.7 isolate slow or failed destinations | 2 | seen on screen |
| 9.7a per-destination isolation | 1 | |
| 9.8 titles, categories, platform terms | 4 | an HTTPS exchange with a sign-in; then the owner's check of each API and each platform's terms |
| 9.9 local receivers | 4 | SRT and WHIP receivers |
| 9.9a local RTMP receiver | 1 | |

## 1. Done in code

### Section 7

- **7.1a** encoder abstraction and capability negotiation (ADR-0005):
  the `EncodingPort` and the settings check of ADR-0097 with their
  application tests (re-run: `openrecord-application`).
- **7.1b** rav1e AV1 (ADR-0009): `av1_fmp4` (re-run) and the encoding
  crate's unit tests (present). Since `8f1b8353` rav1e also holds a
  constant bitrate over its buffer (ADR-0245), and since `8e6c1fb6` every
  packet of its slower presets is timed.
- **7.1c.1**, **7.2a** NVENC H.264 and HEVC on Windows (ADR-0018):
  `crates/nvenc/tests/nvenc_live.rs`, `nvenc_records_fmp4`,
  `nvenc_clips_live` (present, not run here: hardware). Run by the lead on
  an RTX 3090 Ti as TASK.md records. Since `8f81e9be` NVENC describes the
  output encoder controls it offers (ADR-0245).
- **7.3a** latency mode drives pacing (ADR-0050): pacer unit tests in the
  application (re-run).
- **7.3b**, **7.3c** adaptive quantization and lookahead (ADR-0052):
  checked live on an RTX 3090 Ti as TASK.md records (present). The
  quality gain of AQ is not measured.
- **7.4a** AAC-LC through Media Foundation (ADR-0022):
  `crates/audio-codecs/tests/mf_aac_roundtrip.rs` (present).
- **7.5a**, **7.5c**, **7.5d**, **7.5e**, **7.5f** fragmented MP4:
  `av1_fmp4`, `fmp4_writer_allocations` (re-run); `hw_codec_fixtures`
  (re-run with ffprobe required: ffprobe 9.1 decodes the committed NVENC
  clips on this machine), the NVENC tests (present).
- **7.5b**, **7.5i** classic MP4, MKV, WebM, MOV and the matrix
  (ADR-0070): `open_refuses_every_codec_the_matrix_refuses_before_writing`
  and the matrix tests in `openrecord-muxing` (re-run), `classic_mp4`
  and `matroska` in `openrecord-tests` (re-run; Media Foundation decodes
  through a source reader without a device manager, so in software).
  Since `ffc9b824` and `fc75ab2c` every writer can stamp the file's
  creation time (ADR-0227); the app's muxers ask for it since this
  audit (see "Closed by this audit").
- **7.6a** shared audio encoder hub (ADR-0022): `audio_encode_hub` unit
  tests (re-run: `openrecord-application`). Recordings use it
  (`recording_audio`); the stream's audio goes through the program
  outputs (ADR-0075).
- **7.8a**, **7.8c** ffprobe on the Linux CI runner: `.github/workflows/ci.yml`
  sets `OPENRECORD_REQUIRE_FFPROBE=1` on Linux; GitHub Actions runs
  49011673119 and 49068722273 as TASK.md records (not checked again).

### Section 7, the virtual camera

- **7.9a** frame ring protocol v1: `openrecord-virtual-camera` unit tests
  and `fuzz_frame_ring` (re-run: 104 and 1 passed).

### Section 8

- **8.1a** start and stop (ADR-0011): `recording_pipeline` (re-run) and
  the recorder service tests (re-run: `openrecord-application`).
- **8.2a**, **8.2b** fragment flush, checkpoints and journal (ADR-0012,
  ADR-0013): `av1_fmp4` (re-run), the recovery crate's `scan`, `repair`
  and `checksums` tests (re-run).
- **8.4a** disk space monitor and reserve (ADR-0084): `recorder_space`
  and `emergency_reserve` unit tests (re-run: `openrecord-application`),
  `low_space_reserve` (re-run).
- **8.6a**, **8.6b**, **8.6c**, **8.6e** scanner, repair, recovery use case,
  salvage (ADR-0025, ADR-0073): `openrecord-recovery` (re-run: 107 unit
  tests, `scan` 12, `repair` 19, `salvage` 4, `checksums` 4, `progress` 3,
  `matroska` 5, `multitrack` 3, `upgrade` 3), `recovery_repair` and
  `recovery_matroska` (re-run).
- **8.6d** startup wiring and report (ADR-0031): checked in the debug app
  by the lead as TASK.md records; `apps/desktop/src/recovery.rs` tests
  (present).

### Section 9

- **9.1**, **9.1a**, **9.1b** destination registry, catalog and
  `DestinationService` (ADR-0014): catalog invariant tests and the
  destination service tests (re-run: `openrecord-application`); the
  Settings editor and the Channels panel use the service (11.7e). The
  live OS store behind it is 9.3a.
- **9.2b** bounded reconnect (ADR-0023): `rtmps_reconnect` (re-run: 2),
  the reconnect unit tests (re-run: `openrecord-streaming` 135).
- **9.3b**, **9.3c** SRT passphrase kind and stream key entry: mock-store
  tests (re-run: `openrecord-application`), the Settings form tests
  (present).
- **9.6a** local direct fan-out (ADR-0023): `StreamingService` sends one
  encoded stream to every destination through one bounded queue and one
  worker per destination, payloads shared; `fanout` (re-run: 2,
  `one_stream_reaches_a_healthy_destination_whatever_the_others_do`) and
  `going_live` (re-run: 3). Go Live uses it for every enabled destination
  (9.4a). The box is not ticked in TASK.md; nothing of its sentence is
  left.
- **9.6b** one copy into RTMP chunks (ADR-0051):
  `length_prefixed_frames_go_out_as_annex_b_frames_do` (`rtmp_publish`,
  re-run: 17) and `parts_give_the_chunks_of_their_concatenation`
  (`openrecord-streaming` unit tests, re-run).
- **9.7a** per-destination isolation: `live_pipeline` (re-run: 2) and
  `soak` (re-run: 3, the two long ones ignored); since `46ebd916` a
  recording that stalls never costs the RTMP stream a frame (ADR-0246).
- **9.9a** local RTMP receiver: `receiver_e2e` (re-run: 20, with ffmpeg
  9.1 on this machine; required on the Linux CI runner).

## 2. Done in code, waiting for hardware, a live run or a platform

- **7.5g** classic MP4 and MOV: tested as in list 1 (`classic_mp4`,
  re-run). Left: QuickTime Player, VLC and editors; files past 4 GiB;
  Linux and macOS.
- **7.5h** Matroska and WebM: `matroska` (re-run), `lossless_mkv_ffmpeg`
  (re-run: 3, ffmpeg decodes FLAC and PCM bit for bit). Left: seeking
  with the Cues in a player; VP8, VP9 and Opus tracks read by a real
  decoder (no encoder here writes them).
- **7.8**, **7.8b** seeking, A/V sync, metadata, playback:
  `playback_ffprobe` (re-run: 5) and `playback_markers` (re-run: 5, a
  marker in every picture after a seek, `4844a866`) with ffmpeg 9.1 on
  Windows; the creation time read back with ffprobe (`2402ef08`). The CI
  workflow requires ffprobe on Linux, so the next Linux run covers them;
  no Linux run was checked for this audit.
- **7.9b** media source DLL: `crates/virtual-camera-source/tests/in_process.rs`
  (present). Left: Frame Server loading it.
- **7.9c** app-side backend: `openrecord-virtual-camera` unit tests over
  fakes (re-run). Left: a real `MFCreateVirtualCamera` call.
- **7.9d** owner verification: the installer ships the camera component
  since `76a13ff1` (`tools/release/windows/openrecord.iss`, the release
  workflow builds it with `xtask camera-source`). Left: the owner's test
  plans of ADR-0033 and ADR-0016.
- **7.9e** Linux v4l2loopback: compiled on CI only.
- **7.9h** in-app installation and camera name: fakes only; the elevated
  step and the real registry and file writes have never run.
- **8.1b** pause and resume: application and headless UI tests (re-run:
  `openrecord-application`). Left: pressed in the window, NVENC and real
  devices, macOS and Linux.
- **8.1c**, **8.1d**, **8.1e** Record, the folder, Show in folder: run
  on Windows by the lead as TASK.md records. Left: macOS and Linux, and
  the controls TASK.md names as not pressed.
- **8.2**, **8.2c** syncs off the mux thread (ADR-0051): mux loop tests
  (re-run: `openrecord-application`), `av1_fmp4`, `recording_pipeline`
  and `av_multitrack_pipeline` (re-run). Left: a real power cut.
- **8.4**, **8.4b** wiring in the app: the space watch stops a recording
  whose volume fills up (`a_full_volume_gives_the_reserve_back_and_the_watch_stops_the_recording`,
  `apps/desktop`, present), NVENC recordings through the same valve
  (`6463d538`), free space in the transport bar (`3974fd6d`), and since
  `43482584` a hook told when the watch stops a recording. Left: a real
  disk filling up and the owner's look. **In flight**: low space on
  every path.
- **8.5** stop safely on low space: `low_space_reserve` (re-run),
  `faults` (re-run: 10). Left: a real disk filling up. **In flight**.
- **8.6f** recovery report follow-ups: headless tests (present). Left:
  Check again tried in the app while recording.
- **8.7** replay save, screenshot, library, remux (ADR-0122, ADR-0148,
  ADR-0177, ADR-0204, ADR-0228, ADR-0241): `replay_buffer` (re-run: 3),
  `stems` (re-run: 6), `library` (re-run: 4), the remux tests in
  `openrecord-muxing` (re-run); the library's sort, filter and Recycle
  Bin delete (`8166e676`, `eabbcff6`, `09211470`, `9f14b428`). Left: the
  owner's checks with real recordings, a delete and a restore through the
  Recycle Bin, and a file that cannot be recycled.
- **9.3a** stream keys in the OS credential store:
  `crates/storage/tests/os_credential_store_live.rs` (present, ignored:
  it writes to the user's credential store and was not run).
- **9.3d** passphrase field: `an_srt_passphrase_is_saved_kept_on_edit_and_dropped_when_srt_is_left`
  and `a_saved_srt_passphrase_can_be_removed_from_the_form`
  (`crates/ui/src/views/settings/destinations/tests_background.rs`,
  present). Left: seen on screen.
- **9.5**, **9.5a** Channels panel (ADR-0072): headless GPUI tests
  (present). Left: looked at on screen.
- **9.6c** Record and Go Live on one encoder (ADR-0090): the program
  recorder's tests (present) and the lead's headless run with NVENC as
  TASK.md records. Left: the owner's run in the window. **In flight**:
  one encoder for Record and Go Live (`encoder_place`, ADR-0262, not
  committed at `9c9780b6`).
- **9.7** congestion and dropped frames shown: `stream_status` tests in
  `openrecord-ui` (present). Left: seen on screen.

## 3. Waiting for an owner decision or an account

- **7.7** output lifecycle: a recording that ends on its own is stopped
  with its file kept on the program pipeline (`ended_tests`, re-run) and,
  since this audit, on a pipeline of its own (see "Closed by this
  audit"); a recording that stalls is cut off so the stream goes on
  (`1d137c09`, ADR-0246, `stall_tests` re-run). Left, and a choice: TASK.md
  asks for "a stream ending when every destination failed for good", but
  the Channels panel offers Retry for every failed channel (`transport.rs`,
  `the_bars_retry_connects_every_failed_channel_and_nothing_else`), and
  ending the stream on its own would take Retry away. The owner chooses
  whether a stream whose destinations have all failed for good ends, or
  waits for Retry as it does now. The review of flush and cancellation is
  not code.
- **8.3** replay buffer (ADR-0121, revised as a cursor of the packet
  store in `dc7ba085`, `37b42938`): `replay_buffer` (re-run: 3) and the
  application tests (re-run). Left: the owner's answers to ADR-0121's
  three questions; then a run with real encoders.
- **8.6**, **8.6g** Dismiss and the confirmed part (ADR-0126): `dismiss`
  (re-run: 9). Left: the owner's approval of the `.ordismissed` marker
  format, then a look at the buttons.
- **9.2a** RTMP and RTMPS (ADR-0023): `rtmp_publish` 17, `rtmps_publish`
  3, `receiver_e2e` 20 (re-run, loopback only). Left: a real platform,
  which needs an account.
- **9.4a** StreamingService and Go Live (ADR-0023, ADR-0072): `going_live`
  3, `one_destination` 1 (`3255ddc9`, a destination stopped and started
  alone, ADR-0234), `live_pipeline` 2 (re-run). Left: a real platform.

## 4. Still lacking code

- **7.1**, **7.1c**, **7.1c.2** VP8/VP9, H.264/HEVC off NVIDIA: no VP8 or
  VP9 encoder exists in the workspace; the Media Foundation H.264 and
  HEVC backend (`a0616daa`, `5baef68e`, ADR-0237;
  `crates/encoding/tests/mf_video_software.rs`, present) is built but
  not reached: `windows_encoders` in `apps/desktop/src/recording.rs`
  lists NVENC and rav1e only, and the recording and streaming paths
  (`VideoPath`) launch only those two. Offering it to the stream profile
  check alone would let a profile pass that no pipeline can encode, so
  its wiring belongs with a `VideoPath` for it. Nothing for Linux or
  macOS.
- **7.2**, **7.2b** AMF, Quick Sync, VA-API, VideoToolbox: AMF and Quick
  Sync exist only as Media Foundation hardware MFTs behind the backend of
  ADR-0237, whose asynchronous path no test runs; VA-API and VideoToolbox
  are not written.
- **7.3** rate control and presets: output encoder settings per backend
  (`a4b29333`, ADR-0245), kept in the preferences and in memory
  (`eae8a4fd`, `c23b629e`, `a1ed678b`), edited on Settings > Output
  (`3d9073a9`, `873b8cf6`), and the controls NVENC and rav1e offer
  (`8f81e9be`, `8f1b8353`). Left: Record and Go Live applying the saved
  settings, which are built and not reached (`services.output_encoder`
  is not set and `recording/plan.rs` does not read them at `9c9780b6`;
  **in flight**, encoder controls, ADR-0263); AMF, QSV, VA-API and
  VideoToolbox.
- **7.4**, **7.4b** Opus and AAC off Windows: not written. FLAC and PCM:
  LPC and a FLAC decoder in Rust (`5ce09067`), the domain's choice
  (`46702ddb`), the planning (`ec267f47`), the app's encoders for those
  tracks (`bea20b50`) and a recording read back exactly (`b436af6f`,
  `lossless_tracks_recording`, re-run), ADR-0226. No control in the app
  chooses FLAC or PCM for a track: the routing file holds the choice, the
  Audio settings page edits only the bitrate.
- **7.5**, **7.5j** recordings into MP4 and MOV: fMP4, MKV and WebM are
  recorded (ADR-0123, ADR-0149, ADR-0177); `Recording::start` refuses
  classic MP4 and MOV. **In flight**: MP4/MOV recordings
  (`crates/muxing/src/finish.rs`, not committed at `9c9780b6`). Left as
  well: NVENC files of each container through ffprobe.
- **7.6** encoder profiles and packet sharing: the hub and fan-out
  (ADR-0124), the stream's guard (ADR-0146), the stall limit and the
  sharing check (`1d137c09`, `976430e0`, `716df301`, ADR-0246). Left: the
  guard's counts in the app's recording report and UI. **In flight**:
  one encoder for Record and Go Live.
- **7.9**, **7.9f** macOS virtual camera: not written (needs an app
  bundle, entitlements and signing).
- **7.9g** camera fed from the program (ADR-0180, `502e79ec`): the feed
  composes the active scene (`apps/desktop/src/recording/windows/camera.rs`),
  so in studio mode it does not show the studio Program with its
  transitions. Then the owner's check in other applications.
- **8.1**, **8.1f** naming, splitting, selection (ADR-0082, ADR-0083,
  ADR-0176, ADR-0191): `split_parts` (re-run: 4), the split tests in
  `openrecord-application` (re-run). Left: the Mobile canvas and both
  canvases (`ONLY_PC_CANVAS` refuses them; no Mobile launcher); split
  parts converted by the remux; NVENC split runs on hardware.
- **8.8** fault injection: `faults` (re-run: 10) on the single-track mux
  loop and real writers, `killed_multitrack` (re-run: 3) kills a child
  recording with sound; the multitrack loop's write error is a unit test
  (`a_write_error_or_a_cancel_stops_the_loop`). Left: the file-level
  faults of `faults.rs` on the multitrack loop; then a real power cut and
  unplug. The box is ticked in TASK.md.
- **9.2**, **9.2c**, **9.9** SRT and WHIP: evaluated and deferred in
  ADR-0023; no sender and no receiver test. The SRT passphrase (9.3b,
  9.3d) waits for it.
- **9.4**, **9.4b** per-destination profiles (ADR-0075, ADR-0178): each
  destination's mix and its saved profile, of which Go Live applies the
  bitrate cap and the codec (`bdcfc22a`). Left: each destination's own
  canvas, frame rate and audio profile streamed; a stream with sound to a
  real server.
- **9.6** relay and upload estimate (ADR-0179): the estimate and the
  relay run at Go Live (`91cedf46`, `upload.json` read by
  `apps/desktop/src/main.rs`). Left: a Settings page for the upload and
  the relay: nothing in `crates/ui` edits them, so the user cannot set
  either.
- **9.8** titles, categories, terms (ADR-0190): a title and category per
  destination in Settings (`11d2126f`), the request builders of Twitch,
  YouTube and Kick (`d5ad6be4`, `provider_metadata` re-run: 5, loopback
  only) and a terms check at Go Live whose table is empty (`1ee0ca2c`).
  Left: an HTTPS exchange with a sign-in (9.3), then the owner's check of
  each API against its official page and each platform's terms.

## 5. Built, not reached by the app

- **9.3** OAuth sign-in with PKCE (ADR-0189, `0aba3367`, `397dbf28`,
  `99747710`): tested against a fake server (re-run: `openrecord-application`).
  `apps/desktop/src/main.rs` builds no sign-in at `9c9780b6`. **In
  flight**: the OAuth wiring lane. Then the owner's registrations and a
  real sign-in.

## In flight in other lanes at `9c9780b6`

| Lane (inferred from the files) | Items | Files seen modified, not committed |
| --- | --- | --- |
| encoder controls | 7.3 | `crates/application/src/services/encoder_profiles.rs` |
| MP4/MOV recordings | 7.5j | `crates/muxing/src/finish.rs`, `classic.rs`, `remux.rs` |
| one encoder for Record and Go Live | 7.6, 9.6c | `apps/desktop/src/recording/program_record/encoder_place.rs` |
| low space on every path | 8.4b, 8.5 | `crates/application/src/services/recorder_space.rs` |
| transitions on outputs | 7.9g (studio Program) | `apps/desktop/src/recording/windows/camera.rs` |
| OAuth wiring | 9.3 | `apps/desktop/src/main.rs` |

## Closed by this audit

- **7.7** (the rav1e path): a recording on a pipeline of its own (rav1e,
  or NVENC when its settings do not match the stream's) now says why it
  ended on its own, so the recorder stops it at once with its file kept,
  as the program pipeline does. `Recording::ended` joins each of the
  three pipeline threads once it has finished and reads their exits from
  the last stage back: a failed write is `RecordingEnd::Write`, a capture
  or an encoder that ended is `RecordingEnd::Pipeline`, and a stage that
  ended only because the next one went away waits for that one to say
  why. Commits `e7c0077d` and `a279c217` (the second fixed a window in
  the first, where a full disk could be named a failed encoder). Tests:
  `a_recording_whose_disk_fills_up_says_its_file_could_not_be_written`,
  `a_recording_whose_encoder_fails_says_its_pipeline_ended`,
  `a_recording_that_runs_has_not_ended_and_stops_cleanly`
  (`crates/application/src/services/recording/ended/tests.rs`), which
  assert on the first answer the recorder would read; 300 runs in a row
  passed, with the application's clippy clean. The app's
  `LiveRecording::ended` (`apps/desktop/src/recording/launch.rs`) passes
  it on, and the recorder's own test
  (`a_stop_after_the_recording_ended_says_why_it_ended`) shows what it
  does with it. Not verified: no test drives a recording of the app's
  launcher onto a failing file without the space valve (the test file
  that has the rig, `sound_tests.rs`, was being edited by another lane).
  The desktop tests that record through the launcher and the app's
  muxers were run with both changes (`recording::sound_tests::`,
  `recording::program_record_tests::`, `media_tests::`, `recovery::`,
  `recording::stamp`: 40 tests); one, `a_recording_holds_the_picture_and_every_routed_track_in_aac`,
  failed once under load (1.9 s of video encoded by a debug rav1e for a
  bound of 2.0 s) and passed when run alone.

- **7.8b** (metadata in the app's files): the muxer stamps each file
  with the time it is opened since ADR-0227, but the app opened every
  file with `Muxer::default()`, so its recordings said "unknown". Every
  muxer the app writes with is now `stamped_muxer()`
  (`apps/desktop/src/recording/stamp.rs`): the program outputs, the
  replay saver, a recording on a pipeline of its own and each later part
  of a split recording (the reserved lines of the recording-verification
  lane). Test: `each_file_the_app_writes_carries_the_time_it_was_opened`
  (two Matroska files in a row, a `DateUTC` within a second of each
  open), with the desktop crate's clippy clean, on a copy of `e7c0077d`
  plus the change; commit `fa27f8fb`. The test rig `program_live.rs` keeps an
  unstamped muxer.

## Re-run for this audit

On a `git archive` copy of `9c9780b6`, Windows 11, debug build, with
`CARGO_BUILD_JOBS=4` under the load of the other lanes:

| Crate and target | Result |
| --- | --- |
| `openrecord-muxing` unit tests | 141 passed |
| `openrecord-muxing` `fuzz_readers`, `lossless_mkv_ffmpeg`, `multitrack_layouts` | 7, 3, 4 passed |
| `openrecord-muxing` `playback_ffprobe`, `playback_markers` (ffmpeg 9.1) | 5, 5 passed |
| `openrecord-muxing` `replay_buffer`, `split_parts`, `stems` | 3, 4, 6 passed |
| `openrecord-recovery` unit tests | 107 passed |
| `openrecord-recovery` `checksums`, `dismiss`, `faults`, `fuzz_recovery`, `killed_multitrack`, `library` | 4, 9, 10, 5, 3, 4 passed |
| `openrecord-recovery` `matroska`, `multitrack`, `progress`, `repair`, `salvage`, `scan`, `upgrade` | 5, 3, 3, 19, 4, 12, 3 passed |
| `openrecord-streaming` unit tests | 135 passed |
| `openrecord-streaming` `delayed_lane`, `delayed_multistream`, `fanout`, `going_live`, `live_pipeline` | 1, 1, 2, 3, 2 passed |
| `openrecord-streaming` `multitrack_audio`, `one_destination`, `provider_metadata`, `receiver_e2e` | 3, 1, 5, 20 passed |
| `openrecord-streaming` `rtmp_publish`, `rtmps_publish`, `rtmps_reconnect`, `secrets`, `twitch_chat` | 17, 3, 2, 1, 9 passed |
| `openrecord-streaming` `soak` | 3 passed, 2 ignored (long runs) |
| `openrecord-virtual-camera` unit tests, `fuzz_frame_ring`, `scripts` | 104, 1, 4 passed |
| `openrecord-domain` unit tests, `fuzz_text_parsers` | 475, 3 passed |
| `openrecord-tests` `av1_fmp4`, `av_multitrack_pipeline` | 3 passed; 5 passed, 1 ignored |
| `openrecord-tests` `classic_mp4`, `fmp4_writer_allocations`, `hw_codec_fixtures` | 2, 2, 2 passed |
| `openrecord-tests` `lossless_tracks_recording`, `low_space_reserve`, `matroska` | 2, 4, 8 passed |
| `openrecord-tests` `multitrack_fixture`, `multitrack_layouts_recording`, `recording_pipeline` | 2, 2, 5 passed |
| `openrecord-tests` `recovery_matroska`, `recovery_repair` | 1, 1 passed |
| `openrecord-application` unit tests | 1625 passed, 1 failed (see below) |
| `openrecord-storage` unit tests, `delay_ring_alloc`, `fuzz_stored_files`, `upgrade` | 317, 1, 11, 11 passed |
| `openrecord-storage` `os_credential_store_live` | 3 ignored (not run: they write to the user's store) |
| `openrecord-audio-codecs` `flac_pcm_ffmpeg` | 2 passed |

The one failure, `services::program_canvas::tests::an_empty_scene_still_gives_a_frame_every_slot`
(section 5, not these sections), failed once in the full run of the
crate under load and passed when run alone on the same copy. Since the
library failed, cargo did not run the crate's three integration test
files (`delay_fault_injection`, `packet_store_alloc`, `track_labels`),
none of which these sections cite.

The tests that decode with ffprobe or ffmpeg skip that check when the
tool is missing, unless `OPENRECORD_REQUIRE_FFPROBE=1` and
`OPENRECORD_REQUIRE_FFMPEG=1` are set; the runs above did not set them.
They were run again with both set (ffmpeg 9.1 on this machine), on a
copy of `e7c0077d`: `playback_ffprobe` 6, `playback_markers` 5,
`lossless_mkv_ffmpeg` 3 (`openrecord-muxing`); `av1_fmp4` 3,
`classic_mp4` 2, `hw_codec_fixtures` 2, `matroska` 8 (`openrecord-tests`);
`receiver_e2e` 20 (`openrecord-streaming`); `flac_pcm_ffmpeg` 2
(`openrecord-audio-codecs`); all passed. `playback_ffprobe` has 6 tests
at `e7c0077d` against 5 at `9c9780b6`.

Not run for this audit: anything of `openrecord-nvenc`, `openrecord-gpu`,
`openrecord-encoding` (its `mf_video_software` opens Media Foundation
encoders), `openrecord-capture`, `openrecord-compositor`,
`openrecord-desktop` (but for the modules named under "Closed by this
audit") and `openrecord-ui`, the NVENC and live tests of
`openrecord-tests`, the OS credential store, and anything on a real
platform, device, disk or screen.

## Closed in cross-section round 12 (list A of sections 7 to 9)

Written after this audit, from the list A entries of
`docs/progress/release-review.md` for sections 7, 8 and 9. The lists
above are not rewritten; these entries say what changed.

- **9.6** Settings page for the upload and the relay: Settings >
  Destinations has an Upload and relay section over the `UploadService`
  Go Live reads, handed to the views as `UiServices::upload` by the
  composition root (`9cc36120`, `1c52ad0c`): the upload speed, and the
  relay's URL, key, switch and removal, in English and French, found by
  the Settings search. Tests: `views::settings::destinations::upload`
  (`openrecord-ui`, headless) and `upload_tests` (`openrecord-desktop`,
  one service for Settings and Go Live, kept in `upload.json`). Left:
  a real relay (D); the section seen on screen.
- **8.1f** split parts converted by the remux: the automatic remux now
  converts the first file, then each part the recording created, in
  order, as one job, and never a file whose name the recording found
  taken (`ede11541`; ADR-0176 "Consequences"; desktop
  `recording::auto_remux` tests). Left: the Mobile canvas and both
  canvases (the canvas lane), NVENC split runs (D).
- **7.5j** ffprobe checks of the program recorder's files: Matroska and
  WebM recordings written on the program pipeline by the app's launcher
  and stamped muxer are read by ffprobe and decoded by ffmpeg 9.1, every
  picture counted, the creation time read (`8925600b`,
  `recording::program_record_tests::ffprobe`). Classic MP4 and MOV were
  checked the same way by `baf99422`. Left: NVENC files of each
  container (D).
