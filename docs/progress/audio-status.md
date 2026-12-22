# Section 6 (professional audio engine): status against the code

An audit of every item and sub-item of TASK.md section 6 against the
code on `v1/waves`, made on 2026-12-22 after four rounds of audio work.
TASK.md describes most items as they stood after round 2; rounds 3 and 4
closed several of the "left:" clauses written there, and this page says
which. It does not tick anything: the boxes in TASK.md stay the lead's
and the owner's.

How to read the evidence:

- **re-run** means the named tests were run again for this audit, with
  the commit and the result given in "Re-run for this audit" at the end.
- **present** means the test or the code was found in the tree and read,
  not run again here.
- A commit hash names the commit that brought the behaviour in.
- Nothing on this page was tried on a real audio device, in the app's
  window, or with another application (no window was opened and no
  device stream was started for this audit).

Every item ends in one of four verdicts:

- **Done in code**: code and tests cover the item; nothing is left.
- **Owner or hardware**: the code path exists up to the device or the
  screen, a test drives it with fakes or headless, and what is left is a
  look by the owner, a run on real hardware, or a decision only the owner
  can make.
- **Lacks code**: some of the item is not written yet. The gap is named.
- **Owner decision**: the item waits for a choice or a specification
  from the owner before code can be written.

## Summary

The table was brought up to date on 2026-12-22 after ADR-0254, ADR-0285
and ADR-0323; the sections below it still describe the audit as it was
made and name gaps that the table no longer has.

| Item | Verdict | What is left |
| --- | --- | --- |
| 6.1a routing matrix | Lacks code (small), then an owner look | a look at 100 and 150 %; the matrix's own strings are English only; no crosspoint mute control |
| 6.1b six tracks by default | Done in code | |
| 6.1c many-to-many | Done in code | |
| 6.1d names, order, colours, metadata | Done in code | |
| 6.1e Master Mix and default track | Done in code | |
| 6.1f layout per track | Lacks code | a layout picker, the issue shown beside the track |
| 6.1g per-bus gain, mute, effects | Done in code | |
| 6.1h pre/post fader | Done in code | |
| 6.1i separate monitoring, recording, stream, VOD | Done in code | the VOD track is chosen in Settings > Audio (ADR-0323); Twitch taking it is not verified |
| 6.1j mix per destination | Done in code | each channel's mix is chosen in Settings > Audio (ADR-0323); a run against a real server is part of section 9 |
| 6.1k multitrack in every container | Done in code | recordings into MP4 and MOV are finished in place (ADR-0264) |
| 6.1l encoder settings per track | Done in code | |
| 6.1m shared encoded packets | Done in code | |
| 6.1n sample-accurate sync | Done in code | |
| 6.1o routing presets | Done in code | |
| 6.1p persisted routing | Done in code | |
| 6.1q isolation, solo, meters | Done in code | solo is after-fader listen (ADR-0021); not looked at on screen |
| 6.1r Smart Recovery of every track | Done in code | |
| 6.1s six-track MP4 with ffprobe | Done in code | the CI run id was not checked again here |
| 6.1t DaVinci Resolve, Premiere Pro, VLC | Owner or hardware | the owner opens the files in those applications |
| 6.1u robustness tests | Owner or hardware | real devices |
| 6.1v benchmarks 1 to 16 tracks | Done | real devices and an idle machine not measured |
| 6.1w documentation | Done in code | |
| 6.1x real-time routing graph engine | Done in code | sidechain and conditional nodes, device outputs (physical or virtual) and network inputs are in the document and the interface (ADR-0323), and the app tells the engine when it records and streams; the sound of a plugin waits for a plugin protocol that carries samples (section 12); tap timestamps are not moved back by the common latency; no listening check |
| 6.1y node editor | Lacks code (small), then an owner look | a look on screen; link tap (pre/post) and alignment controls; colour names in English only |
| 6.1z Simple and Advanced modes | Done in code | sections 7 onwards of the owner's specification were never received |
| 6.2a WASAPI enumeration and loopback | Done in code | |
| 6.2b microphone capture | Owner or hardware | a microphone opened on a real device |
| 6.2c per-application audio, other platforms | Done in code on Windows | listed and added in Settings > Audio, captured through the engine (ADR-0323); never run on a real application; PipeWire/PulseAudio and CoreAudio are after V1 |
| 6.3a real-time thread | Done in code | |
| 6.4 parent, 6.4a SRC, layouts, drift, A/V sync | Done in code | the delay of a source is set in Settings > Audio (ADR-0323); no A/V offset measured against ground truth on hardware |
| 6.5 parent | Done in code | the app plays the Monitor bus since ADR-0254, never on a real device |
| 6.5a mixer strips | Owner or hardware | a look on screen, real devices |
| 6.6 buses, sends, matrix, tracks | Done in code | as 6.5 |
| 6.6' mixes per destination, VOD, labels, export | Done in code | Export stems (ADR-0204); no real server |
| 6.7 parent, 6.7a to 6.7g effects | Done in code | not heard on a real device, not looked at on screen |
| 6.8 VST3 and CLAP evaluation | Done (evaluation) | licence statements for the owner to check |
| 6.10a hotplug with fakes | Done in code | |
| 6.10b buffers, monitoring latency, feedback | Hardware | buffer sizes reach the streams (ADR-0285) and the monitor output is guarded (ADR-0254); hotplug on real hardware is left |
| 6.11 parent | Owner or hardware | 6.11b |
| 6.11a simulated coverage | Done in code | |
| 6.11b long sessions on real devices | Owner or hardware | real devices |

## 6.1 Advanced audio track mapping

### 6.1a Native GPUI routing matrix

- Evidence (present): `crates/ui/src/views/routing_matrix/tests.rs`
  (9 headless GPUI tests, among them
  `clicking_a_crosspoint_connects_it_and_each_click_is_one_undo_step`,
  `the_keyboard_moves_connects_and_steps_the_gain_with_one_undo_step_per_held_key`,
  `a_large_matrix_scrolls_inside_its_bounds_with_its_headers_held_in_place`,
  `a_change_made_elsewhere_shows_on_reload_with_the_cursor_on_its_crosspoint`,
  `the_audio_settings_page_shows_the_matrix_and_its_clicks_reach_the_routing`)
  and 8 unit tests in `grid.rs` (17 in all, as TASK.md says). Commits
  a6911cc, 4f0ba89; the matrix is the Advanced side of the Simple and
  Advanced modes (42791d6).
- Closed since TASK.md was written: "following edits made elsewhere"
  is covered by `a_change_made_elsewhere_shows_on_reload_…`.
- Gap (code): a crosspoint's mute is drawn (`grid.rs` reads
  `Connection::muted`) but the matrix has no control to set it (a click
  connects or disconnects and clears the mute, `routing_matrix/mod.rs`); the
  gain buttons' tooltips and the cell descriptions in `draw.rs` (the
  "Raise the crosspoint's gain by 1 dB" family and the "connected at …,
  muted" line) are literal English, not locale keys. Both are UI work in
  files other lanes are editing now; not touched here.
- Gap (owner): a look at 100 and 150 %.

### 6.1b Six independent tracks by default, configurable count

- Evidence (present): `limits::DEFAULT_TRACKS = 6`, `MAX_TRACKS = 32`;
  `validate.rs` refuses a 33rd track with `RoutingIssue::TooMany`
  (domain test around `MAX_TRACKS + 1`); the container limits of ADR-0022
  in the recording plan; `recordings_with_sound_are_whole_with_every_track`
  writes 32 tracks.
- Verdict: done in code.

### 6.1c Many-to-many connections

- Evidence (present): connections are a list of (from, to, tap)
  (ADR-0021); `each_output_hears_exactly_its_own_mix` (output_mixes)
  feeds one input into several tracks.
- Verdict: done in code.

### 6.1d Names, order, colours, metadata

- Evidence (present): track names and languages in the MP4 and QuickTime
  boxes the way FFmpeg writes them (65edf9c), read back by
  `mono_stereo_and_surround_aac_tracks_read_back_in_every_container_that_takes_aac`
  and `the_default_track_need_not_be_the_first` (c42d83c); colours of
  buses, tracks and groups set from the patchbay menu (e0ca940).
- Verdict: done in code.

### 6.1e Master Mix and default playback track

- Evidence (present): `the_default_track_need_not_be_the_first`;
  `only_a_recorded_track_can_be_the_default_one` and
  `turning_a_track_off_moves_the_default_track_to_the_first_left`
  (Audio settings page).
- Verdict: done in code.

### 6.1f Mono, stereo and multichannel per track

- Evidence (present): `AudioRoutingService::set_track_layout` and
  `recording_issues` (`recording_audio/track_layouts.rs`, 82916bf),
  `ead8320` (every up- and down-mix between layouts), the 7.1-to-5.1
  fold (594f163), `tests/tests/multitrack_layouts_recording.rs`.
- Closed since TASK.md was written: a running recording keeps the
  layouts it started with (ADR-0138, `AudioRecordingPlan::from_routing`),
  so "converting a changed layout in the tap" is settled by design: the
  tap keeps the layout it opened with.
- Gap (code): the Audio settings page has no layout edit
  (`AudioEdit` in `crates/ui/src/views/settings/audio_settings.rs` holds
  `Record`, `Bitrate`, `StreamMix` and `DefaultTrack` only), so no layout
  picker calls `set_track_layout`, and `recording_issues` is not shown
  beside the track.

### 6.1g Gain, mute, effects and routing per output bus

- Evidence (re-run): `a_bus_gain_mute_and_effects_change_only_what_the_bus_feeds`
  (output_mixes). Effect chains on any bus: `effects_chain`.
- Verdict: done in code.

### 6.1h Pre-fader and post-fader routing

- Evidence (re-run): `graph_swap`, `graph_crossfade`,
  `a_pre_fader_map_is_checked_against_the_signal_it_reads`
  (graph_validation).
- Verdict: done in code.

### 6.1i Separate monitoring, recording, streaming and VOD routing

- Evidence (re-run): `each_output_hears_exactly_its_own_mix`,
  `monitoring_changes_never_reach_recording_streaming_vod_or_destinations`
  (output_mixes); `monitor_only_reaches_no_recording_and_no_stream`
  (source_monitoring). Present: `separation_issues` in
  `crates/domain/src/audio_routing/outputs.rs`; the plan silences a Monitor
  bus that leaks into an output (`audio_plan.rs`, 10a0b61).
- Closed since TASK.md was written: the program pipeline encodes the
  stream's tracks and each destination's mix (8cb5888, ADR-0152).
- Gaps (code):
  - No playback stream exists: the device port opens capture and
    loopback streams only (`open_capture`, `open_loopback` in
    `crates/audio-devices/src/wasapi.rs`); the Monitor bus is mixed and
    metered but plays to no device.
  - Every transport declares `max_audio_tracks: 1`
    (`crates/streaming/src/transport.rs`), so the planned VOD track is
    never sent; `over_a_transport_of_one_track_each_destination_publishes_its_own_mix_alone`
    shows the fallback.
  - No editor shows a Monitor bus that feeds an output yet. Since
    ee1f9ca the routing service reports it
    (`AudioRoutingService::separation_issues`,
    `a_monitoring_bus_feeding_a_recorded_track_is_reported_apart_from_validation`).

### 6.1j An independent mix per streaming destination

- Evidence (present): `each_destination_publishes_its_own_mix_then_the_vod_track_each_mix_encoded_once`,
  `a_routed_stream_that_does_not_fit_its_plan_is_refused_before_anything_opens`
  (`program_output/destination_mix_tests.rs`);
  `go_live_encodes_each_destination_mix_once_and_selects_it_for_its_destination`
  and `mixes_past_the_engine_taps_fall_back_to_the_streaming_mix_for_everyone`
  (`apps/desktop/src/sound.rs`); commit 8cb5888, ADR-0152.
- Closed since TASK.md was written: `ProgramAudio` and the fan-out encode
  those tracks; Go Live calls `StreamingService::start_routed`
  (`crates/application/src/services/live.rs`) and hands each destination
  its own selection.
- Left (hardware): a run against a real ingest server. Only in-process
  receivers were used.

### 6.1k Multitrack audio in MP4, fMP4, MKV, MOV, WebM

- Evidence (present): `crates/muxing/tests/multitrack_layouts.rs` (4
  tests: AAC mono, stereo and 5.1 in every container that takes AAC; the
  default track; Matroska with six tracks in four codecs; WebM with
  Opus); `matroska_holds_the_picture_and_every_routed_track_in_aac` and
  `webm_refuses_aac_sound_by_name_before_any_file_is_created`
  (`apps/desktop/src/recording/sound_tests.rs`).
- Left (owner or hardware): Linux and macOS runs. Recordings into classic
  MP4 or MOV go through a remux (9f04185 adds Matroska and WebM to MP4);
  the lane that owns remuxing reports that.

### 6.1l Encoder settings per track

- Evidence (present): `only_the_bitrates_of_the_layout_are_accepted`,
  `a_rate_the_encoder_does_not_take_is_named_and_not_selected` (Audio
  settings page); `encoding_issues` in the domain.
- Verdict: done in code.

### 6.1m Encoded packets shared between outputs

- Evidence (present): `a_recording_and_the_destination_that_follows_its_track_share_the_encoded_packets`;
  `program_output/shared_audio_tests` (ADR-0124).
- Verdict: done in code.

### 6.1n Sample-accurate synchronization

- Evidence (present): `engine_tracks_are_recorded_next_to_the_video`,
  `a_pause_cuts_the_same_span_out_of_the_video_and_every_track`,
  `sync_offsets_move_each_recorded_track_by_its_own_offset`
  (`tests/tests/av_multitrack_pipeline.rs`).
- Verdict: done in code.

### 6.1o Routing presets with import and export

- Evidence (re-run): `presets_export_and_import_alone`,
  `presets_export_and_import_through_the_service_with_a_new_id`.
- Verdict: done in code.

### 6.1p Routing persisted

- Evidence (re-run): `a_corrupt_file_is_set_aside_and_the_default_used`,
  `a_newer_file_is_neither_read_nor_written`,
  `a_failed_write_keeps_the_file_and_the_memory`, and one
  `…_round_trip_and_version_N_reads_…` test per format (formats 1 to 7).
- Verdict: done in code.

### 6.1q Track isolation, solo monitoring, real-time stereo meters

- Evidence (re-run): `solo_changes_the_monitor_only_and_leaves_every_output_bit_identical`,
  `every_node_kind_reads_the_levels_of_its_signal`,
  `a_clip_stays_latched_and_the_hold_falls_on_schedule_after_it`
  (meter_levels_solo); `processor_meters` (3 tests, a618fce);
  `each_channel_and_each_source_stays_isolated` (robustness).
- Left (owner decision): solo is after-fader listen on Monitor buses
  (ADR-0021, `audio_plan.rs`); TASK.md asks the owner to choose between
  that and solo-in-place. Then a look at the meters on screen.

### 6.1r Smart Recovery of every track

- Evidence (re-run): `crates/recovery/tests/multitrack.rs` (3 tests) and
  `a_killed_fragmented_mp4_recording_keeps_every_audio_track_in_sync`,
  `a_killed_matroska_recording_keeps_every_audio_track_in_sync`
  (`killed_multitrack.rs`, 0423de9: a child process killed mid-recording).
- Verdict: done in code.

### 6.1s Six-track MP4 checked with ffprobe

- Evidence (present): the committed six-track fixture and its ffprobe
  test. The CI run id quoted in TASK.md was not looked up again here.
- Verdict: done in code.

### 6.1t DaVinci Resolve, Premiere Pro, VLC

- Evidence (present): `docs/architecture/multitrack-compatibility.md`
  describes multitrack audio for editors and players (6395369). No file was opened in those
  applications.
- Left (owner): opening the files in each application.

### 6.1u Routing changes, disconnection, clipping, drift, crash recovery

- Evidence (re-run): `robustness` (8 tests, among them
  `a_failing_stream_is_reported_and_reopened_while_the_other_source_plays_on_unchanged`
  and `an_engine_rebuilt_from_its_plan_after_a_crash_puts_every_sample_back_in_place`),
  `drift_two_clocks` (5 minutes re-run, the hour not), `hotplug`,
  `clipping_meters`; crash recovery of recordings in `killed_multitrack.rs`.
- Closed since TASK.md was written: "crash recovery beyond an engine
  rebuilt from its plan" is covered for recordings by a killed process
  (0423de9).
- Limits stated by `killed_multitrack.rs` itself: its AAC packets are
  synthetic bytes that nothing decodes, and the app's own recording path
  above the mux loop is not part of it.
- Left (hardware): the same on real devices.

### 6.1v Benchmarks with 1, 2, 6, 8 and 16 tracks

- Evidence (present): `docs/benchmarks/audio-tracks.md` (latency per
  path, CPU, memory and encoding, 44d3799), `bench_track_paths`,
  `bench_track_encoding` (ignored benchmarks, not re-run here).
- Left (hardware): real devices and an idle machine (the document says
  the machine was loaded). The latency compensation columns were
  computed by the planner when the tables were made; the engine runs
  those delays since ADR-0200 (see 6.1x), and the tables were not run
  again since.

### 6.1w Documentation

- Evidence (present): ADR-0019 to ADR-0022, `docs/benchmarks.md`,
  `docs/benchmarks/audio-tracks.md`.
- Verdict: done in code.

### 6.1x Real-time routing graph engine

- Evidence (re-run): `no_alloc`, `effects_no_alloc`,
  `graph_fade_no_alloc`; `graph_validation` (7 tests, among them
  `a_refused_graph_leaves_the_running_one_playing_sample_for_sample`);
  `graph_crossfade`.
- Closed in round 6 (ADR-0200): the engine port's `NodeKind` has
  `Splitter` and `Merger` (channel splitter and merger, explicit maps
  on disjoint channels), `Sidechain { target }` (keys the compressors
  of the target's chain), `Conditional { condition, pass_when }` (a gate
  that follows `Recording` or `Live` through
  `AudioEnginePort::set_condition`, without a new graph), and
  `NetworkInput`, `PhysicalOutput`, `VirtualOutput`, refused by
  validation as "not available yet" until ADR-0323 made them a source
  behind the device port and a bus played on a device. The engine plans the latency
  compensation before every graph it compiles and runs it as delay
  lines on connections and on the outputs (tracks and destination
  mixes, padded to the slowest for their taps only), kept across graph
  swaps without a copy. Tests: `node_kinds_latency` (9: a bus summing a
  limited and a dry copy lands 240 samples late and one sample off
  already shows; a padded track bit for bit, and a track a destination
  mix follows; a ring kept across a new graph; merger and splitter bit
  for bit; a sidechain ducking by about
  5.7 dB; a conditional gate ramped over one block with no swap; the
  refused kinds), `node_kinds_no_alloc` (1), `node_kinds` unit tests in
  the port (10), two compiled-graph check tests;
  `bench_track_paths::every_path_lands_where_its_chains_put_it` now
  checks the compensated landing places.
- Gaps (code): the new kinds are not in the routing document
  (`ProcessorKind`), its storage or the editor, so a user cannot place
  one; nothing in the app calls `set_condition`; the tap timestamps are
  not moved back by the outputs' common latency (ADR-0200,
  Consequences); the Monitor path latency shown in Settings
  (`monitor_path_latencies`) does not count the compensation delays
  into the Monitor bus; a gate keyed by a sidechain; no capture-card
  input kind.
- Left (hardware): a listening check on real devices.

### 6.1y Native GPUI node editor

- Evidence (present): the domain model's tests under
  `crates/domain/src/audio_routing/node_editor/` (39 tests); the
  patchbay's `patchbay/tests.rs` (20), `menu_tests.rs` (9) and the
  dock's `dock_tests.rs` (8), among them
  `the_mounted_patchbay_takes_the_pointer_the_keys_and_the_meters` and
  `in_simple_mode_the_dock_has_no_patchbay_tab`.
- Closed since TASK.md was written: mounted in a tab of the mixer dock
  (667099c, ADR-0151); link gain stepped from the patchbay (e0bbc46);
  groups, find and the node menu (29f3f46); context menus with rename,
  mute and colour (e0ca940, c5be9ab, ADR-0169); activity from live
  meters, processors included (55ab449, c90ac7f).
- Gaps (code): no control for a link's tap (pre- or post-fader) or for
  aligning the selection; the colour swatch names in
  `patchbay/menu.rs` (`SWATCHES`) are English only.
- Left (owner): a look in the app's window.

### 6.1z Simple and Advanced modes

- Evidence (present): `crates/ui/src/views/routing_modes/tests.rs` (15
  tests, among them
  `a_box_ticked_in_simple_mode_is_the_matrix_crosspoint_and_undoes_there`
  and `switching_modes_back_and_forth_changes_nothing_in_the_routing`),
  42791d6, ADR-0153; the mode is kept in preferences format 10 (4437f1f).
- Left (owner decision): the specification stops in its section 6; the
  rest is pending from the owner.

## 6.2 Capture of microphones, system, application and external audio

- **6.2a** (present): `wasapi_enumerate` (3 tests; they enumerate real
  endpoints and were not run for this audit). Done in code.
- **6.2b** (owner or hardware): the capture path (`open_capture`) is the
  same stream code as loopback; no microphone has been opened.
- **6.2c** (lacks code): `WasapiBackend::applications()` lists sessions
  (778baae) and builds the process loopback parameters
  (`app_audio.rs`), and `process_loopback_documented` checks a build
  number against `PROCESS_LOOPBACK_MIN_BUILD = 20_348`; but nothing
  calls `ActivateAudioInterfaceAsync`, nothing calls that build check
  before offering an application, and no PipeWire, PulseAudio or
  CoreAudio backend exists (`unsupported.rs` on other systems).

## 6.3 Real-time audio thread

- **6.3a** (re-run): `no_alloc`, `effects_no_alloc`, `graph_fade_no_alloc`.
  Done in code.

## 6.4 Sample-rate conversion, layouts, channel maps, drift, A/V sync

- **6.4a** (re-run): `drift_sim`, `drift_two_clocks` (five minutes;
  the hour is ignored by default and was not re-run);
  present: the resampler click test (22b9c67).
- Since TASK.md: a per-input sync offset (ADR-0155, format 6), tested by
  `sync_offset` (4 tests, re-run) and
  `sync_offsets_move_each_recorded_track_by_its_own_offset`.
- Left (hardware): an A/V offset measured against ground truth on real
  devices. Owner or hardware for the parent item.

## 6.5 Mixer strips

- **6.5a** (present): `crates/ui/src/views/production/mixer/tests.rs` (26
  tests), `ui_mixer_meters`.
- Since TASK.md: per-input monitoring modes (5732ddb, 1247c6f, b4907db,
  ADR-0154), tested by `source_monitoring` (3 tests, re-run) and the
  mixer's monitor tests.
- Gap (code): the parent item's "monitoring" plays nowhere until a
  playback stream exists (see 6.1i).

## 6.6 Buses, monitoring, sends, routing matrix, recording and stream tracks

- Present: Master, Submix, Group, Aux and Monitor buses (`BusKind`),
  sends as pre- or post-fader connections, the routing matrix (6.1a),
  recorded and streamed tracks (6.1i, 6.1l).
- Gap (code): the Monitor playback output, as in 6.1i.

## 6.6' Mixes per destination, VOD track, track labels, multitrack export

(TASK.md's bullet after 6.6, without a number.)

- Present: destination mixes (6.1j), track labels (6.1d), multitrack
  files (6.1k).
- Gap (code): the VOD track is planned but no transport sends a second
  audio track (6.1i).

## 6.7 Effects

- **6.7a to 6.7g** (re-run): `effects` (13), `effects_chain` (24),
  `effects_engine` (7), `effects_routing` (2), `effects_timing` (4),
  `effects_no_alloc`; present: the mixer's effects editor tests.
- Left (owner or hardware): effects on a real device stream, and the
  editor looked at on screen.

## 6.8 VST3 and CLAP evaluation

- Present: `docs/architecture/audio-plugins.md`, ADR-0156. Done as an
  evaluation; licence statements are for the owner to check.

## 6.10 Hotplug, buffer sizes, monitoring latency, feedback prevention

- **6.10a** (re-run): `hotplug`, `engine_fake`, the lost-device tests of
  `robustness`. Done in code with fakes.
- **6.10b** (re-run): `monitoring` (3 tests:
  `a_click_reaches_the_monitor_after_the_reported_latency`,
  `the_drift_corrected_resampler_adds_no_latency_to_the_path`,
  `feedback_sources_are_muted_on_the_monitor_and_follow_the_default_device`);
  present: `audio_plan/monitoring/tests.rs` (16 tests).
  Gaps (code): the WASAPI stream asks for a fixed 100 ms buffer
  (`BUFFER_DURATION_HNS` in `crates/audio-devices/src/wasapi/stream.rs`),
  so a chosen buffer size is checked but not applied; the Monitor
  playback output (6.1i). Left (hardware): `wasapi_details_live` (ignored)
  on real endpoints, and hotplug on real hardware.

## 6.11 Silence, clipping, isolation, drift, rate changes, long sessions

- **6.11a** (re-run): `robustness`, `clipping_meters`, `long_session`
  (six minutes re-run; the three-hour run is ignored by default and was
  not re-run). Done in code.
- **6.11b** (hardware): long sessions on real devices.

## ADR index

ADR-0169 and ADR-0173 exist as files but have no row in
`docs/adr/README.md`. No file exists for 0114, 0134, 0171 or 0172.

## Done in code, waiting only for the owner or hardware

Each item below has its code and its tests; what is left is a look by
the owner, a run on real hardware or with other software, or an owner's
decision.

- 6.1j: a run against a real ingest server.
- 6.1k: runs on Linux and macOS.
- 6.1q: the owner's choice of solo mode, then a look at the meters.
- 6.1t: the files opened in DaVinci Resolve, Premiere Pro and VLC.
- 6.1u: the same tests on real devices.
- 6.1v: the benchmarks on real devices and an idle machine.
- 6.1z: the rest of the specification from the owner.
- 6.2b: a microphone opened on a real device.
- 6.4 and 6.4a: an A/V offset measured against ground truth.
- 6.5a: a look on screen and real devices.
- 6.7 and 6.7a to 6.7g: effects on a real device stream, the editor on
  screen.
- 6.11 and 6.11b: long sessions on real devices.

## Still lacking code

Items that also wait for a look are listed here only.

- 6.1a: a crosspoint mute control; the matrix's strings in the locale
  catalogue. Then a look at 100 and 150 %.
- 6.1f: the layout picker and the issue shown beside the track.
- 6.1i, 6.5, 6.6, 6.10b: a playback stream for the Monitor bus.
- 6.1i, 6.6': a transport that sends a second audio track (VOD).
- 6.1i: an editor showing a Monitor bus that feeds an output.
- 6.1x: the new node kinds in the routing document, its storage and
  the editor; `set_condition` called by the recording and Go Live
  paths; tap timestamps moved back by the common latency. Then a
  listening check.
- 6.1y: link tap and alignment controls; localized colour names. Then a
  look in the app's window.
- 6.2c: process loopback activated, the build check called,
  PipeWire/PulseAudio and CoreAudio.
- 6.10b: a buffer size applied to a stream. Then hotplug on real
  hardware.

Done in code with nothing left: 6.1b to 6.1e, 6.1g, 6.1h, 6.1l to 6.1p,
6.1r, 6.1s, 6.1w, 6.2a, 6.3a, 6.8, 6.10a, 6.11a.

## Re-run for this audit

Run on Windows 11, on `v1/waves` from 1619f8e to f703fa9 (other lanes
committed during the runs), in a checkout shared with other lanes whose
uncommitted edits were in the build. Simulated devices only. Every run
passed:

| Command | Passed | Ignored |
| --- | --- | --- |
| `cargo test -p openrecord-domain audio_routing` | 95 | 0 |
| `cargo test -p openrecord-storage audio_routing` | 32 | 0 |
| `cargo test -p openrecord-application audio` | 165 (with ee1f9ca's new test) | 0 |
| `cargo test -p openrecord-audio --lib` | 117 | 0 |
| `--release --test no_alloc`, `effects_no_alloc`, `graph_fade_no_alloc` | 1, 1, 1 | 0 |
| `--release --test robustness` | 8 | 0 |
| `--release --test drift_sim` | 24 (8 `#[test]` items, cases made by a macro; `-- --list` gives 24) | 0 |
| `--release --test drift_two_clocks` | 1 | 1 (the hour) |
| `--release --test long_session` | 1 | 1 (the three hours) |
| `--release --test output_mixes`, `monitoring`, `source_monitoring` | 3, 3, 3 | 0 |
| `--release --test sync_offset`, `meter_levels_solo`, `processor_meters` | 4, 3, 3 | 0 |
| `--release --test graph_validation`, `graph_swap`, `graph_crossfade` | 7, 6, 6 | 0 |
| `--release --test routing_scenarios`, `engine_fake`, `hotplug`, `input_trim`, `clipping_meters` | 6, 8, 1, 1, 2 | 0 |
| `--release --test effects`, `effects_chain`, `effects_engine`, `effects_routing`, `effects_timing` | 13, 24, 7, 2, 4 | 0 |
| `--release --test audio_file`, `audio_file_rt` | 12, 3 | 0 |
| `cargo test -p openrecord-recovery --test multitrack --test killed_multitrack` | 3, 3 | 0 |

Not re-run here: the ignored hour and three-hour runs above, the
benchmarks (`bench_*`), the GPUI tests of `openrecord-ui`, the desktop
app's tests, the workspace `tests/` crate, `openrecord-muxing`, and the
`openrecord-audio-devices` tests, which enumerate real endpoints.
