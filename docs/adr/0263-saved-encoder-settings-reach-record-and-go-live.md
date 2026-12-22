# ADR-0263: Saved encoder settings reach Record and Go Live

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.3; ADR-0245 (the Output page's settings and
  their check), ADR-0097 (the shared settings check), ADR-0090 (Record
  and Go Live on one NVENC pipeline, the rate switch), ADR-0072 (the
  stream's bitrate and the platforms' limits), ADR-0130 (the canvas set
  the program is fed at), ADR-0062 and ADR-0237 (Media Foundation).

## Context

ADR-0245 built the model of Settings > Output (`EncoderControls`,
`OutputVideoSettings`, `OutputForm`) and the page, and left four things
undone: the preferences file did not keep the settings, the composition
root named no encoder (`UiServices::output_encoder` was `None`), the
recorder and Go Live opened their encoder with the constants of
`apps/desktop/src/recording/plan.rs`, and Media Foundation had no
controls.

Two facts shape how the settings reach the encoders:

- **One set, two outputs.** The page keeps one set for the encoder Record
  and Go Live open. With NVENC both run on one pipeline, which starts at
  the rate of the output that started it and switches its rate control
  when the other joins (ADR-0090). A recording wants a quality mode; a
  stream needs a bitrate a platform takes.
- **The encoder is known only after a probe.** NVENC's controls come from
  its probe of the GPU, and nothing new may probe a GPU at startup. The
  program pipeline probes once, lazily, at the first setup or launch.

## Decision

1. **The preferences file keeps the settings** in format version 23,
   field `output_video` (`null` until saved; names for the rate control
   and preset; settings that are not valid make the file corrupt, like
   every other field). Version 22 reads it as `null`.
2. **Nothing saved: nothing changes.** Each output keeps what it always
   had (a recording at constant quality, a stream at NVENC's constant
   bitrate or rav1e's average bitrate, the presets of `plan.rs`). The
   page shows the stream default of ADR-0245 until the user saves; once
   saved, both outputs use the saved set.
3. **Saved settings per output** (`OutputEncoder::config`,
   `services::encoder_settings::output_plan`):
   - They are first fitted to the encoder in use at the frame rate it is
     fed (`OutputVideoSettings::fit`), and every field the fit changed is
     named in the log (`OutputEncoder::fitted`).
   - A recording takes the picked rate control as it is.
   - A stream always runs at a bitrate: a picked constant or variable
     bitrate held to the lowest limit its destinations' platforms
     document (the peak, and the average at most the peak); a picked
     constant quality or QP streams at a constant bitrate of the saved
     bitrate (a variable one with that peak where the encoder has no
     constant bitrate), held the same way. The page keeps the bitrate
     field's saved value while a quality mode is picked, so there is
     always one.
   - The GOP (keyframe seconds times the fed frame rate, rounded up),
     B-frames, preset and latency are the saved ones; the codec, picture
     and frame rate are the plan's, after the canvas set's shape.
   - The NVENC rate switch of a running pipeline uses the same rule.
4. **Refused by name, not opened.** The config is checked with the
   backend's own settings check (`video_setting_refusals`) before
   anything opens. A refused setting stops the start: the log names
   every refused setting and the backend, and Record or Go Live says
   "The encoder refuses a setting." Fitted settings are never refused
   for their own fields; the check catches a picture or a codec the
   encoder does not take.
5. **The encoder is named without a startup probe.**
   `UiServices::output_encoder` becomes an `OutputEncoderSource` the page
   asks at each use. The desktop's `ProgramEncoder` answers from the
   program pipeline's choice once made (NVENC's controls are kept from
   the probe that chose the path; rav1e's are its own) at the frame rate
   the program is fed (the canvas set's when a scene is composed, 30 fps
   on the display path). Asked before any start, it starts the choice on
   a thread of its own and answers at a later look. The in-memory
   services name none.
6. **Encoder latency while it runs.** The program pipeline runs its
   encode loop metered (`EncodeMeter`): the loop publishes its
   feed-to-packet histogram each time a drain timed a packet, and
   `ProgramOutputs::pipeline_encode_latency` reads the running
   pipeline's without waiting (`None` while a start, a stop or a rate
   switch holds the outputs). The Stats panel's reader adds it to the
   stopped pipelines' figures at each sample without keeping it
   (`MediaMeterReader::with_live_encode`); the stop report adds the
   same packets for good once the running reading has ended, so none is
   counted twice. The desktop hands it over with the panel's other
   producers (ADR-0267).
7. **Media Foundation's controls** (`openrecord_encoding::media_foundation::controls`):
   its descriptor, the bounds every MFT takes, two B-frames where the
   backend reorders frames (the count the software H.264 tests decode),
   and each preset as its `CODECAPI_AVEncCommonQualityVsSpeed` value. The
   app does not open Media Foundation for Record or Go Live yet; its
   builder (`mapping::plan`) is tested with the form's settings.

## Options considered

### Option A: probe the encoders at startup to fill `UiServices`

Simple, and the field could stay an `Option`. It probes the GPU at every
launch, which startup must not do. Rejected.

### Option B: separate settings for Record and Go Live

What advanced users of other tools have. The page and the preferences
hold one set (ADR-0245), and the NVENC pipeline is shared by both
outputs, whose GOP and B-frames cannot differ. Left for a later page.

### Option C: stream with a picked quality mode as it is

Honest to the pick, but a platform refuses or drops a stream without a
bitrate bound, and the destinations' documented limit could not be held.
Rejected; the stream takes the saved bitrate instead.

### Option D: apply the stream default when nothing is saved

The page and the outputs would agree before any save, but recordings
would move from constant quality to 6000 kbit/s and rav1e streams from
its fastest preset at 1000 kbit/s to the balanced preset at 6000 kbit/s
without the user asking. Rejected.

## Consequences

- Saving on the Output page changes the next start of Record and Go
  Live; a running output keeps what it opened with, except the NVENC
  rate switch, which reads the settings when it happens.
- Settings kept on another encoder are fitted, and the log says which
  fields changed.
- `Prepared` (the desktop's chosen path) keeps NVENC's controls from the
  probe that chose it: no second probe.
- The Stats panel's encode latency moves while a stream or a recording
  on the program pipeline runs. A recording on a pipeline of its own
  (rav1e, Record alone) still adds its encode latency at its stop only.
- Not done: Media Foundation as an encoder the app opens, AMF, Quick
  Sync, VA-API and VideoToolbox (`TASK.md` 7.2b); moving NVENC's own
  validation onto the shared check (its controls and refusals agree,
  tested).

## Compliance and license notes

No new dependency. Media Foundation's values follow `codecapi.h` as
ADR-0237 records them.

## References

- Storage: `preferences::output_video` (3 tests), the version 22 and
  encoder-corrupt tests in `preferences`, and the upgrade fixture
  `preferences/v22.json`.
- Application: `services::encoder_settings::output_plan` (8 tests): a
  recording takes the pick, a stream is held to its limit, a quality
  mode streams at the saved bitrate, the fit names its fields, the
  config carries every setting, 360 fitted cases open on three backends
  at three frame rates for four outputs, a lacked setting is refused by
  name, the sources.
- Encoding: `media_foundation::controls` (4 tests, no MFT opened): 160
  form cases reach the `ICodecAPI` values, a stream's limit, B-frames
  refused on the hardware backend.
- Encode latency: `encode_loop` (a metered loop publishes while it runs
  and ends equal to its report), `program_output::stats_feed_tests`
  (a recording's latency read while it runs, none once stopped),
  telemetry `media::reader` (the running figure added, unchanged on a
  second read, equal once the report replaced it).
- UI: the Output section names an encoder once its source knows it.
- Desktop: `recording::windows::output_settings_tests` (7 tests, no GPU):
  nothing saved changes nothing, rav1e opens with saved settings, NVENC's
  parameter builder (`config::settings`, never opened) gets them for a
  stream, the rate switch, a refused setting named and not opened, the
  store read, and the program naming its encoder after its choice.
- Not verified: an encode on NVENC or a Media Foundation MFT with saved
  settings; the page drawn in a window; a stream to a real platform.
