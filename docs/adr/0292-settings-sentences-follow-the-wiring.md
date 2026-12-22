# ADR-0292: Settings says what the wiring does, and offers nothing it ignores

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 11.7; ADR-0090 (Record and Go Live on one
  encoder), ADR-0130 and ADR-0276 (canvases), ADR-0178 (stream profiles),
  ADR-0208 (the line about a missing service), ADR-0245 and ADR-0263 (the
  encoder Settings > Output sets), ADR-0249 (the Recovery page).
- **Code:** `crates/application/src/services/encoder_settings/program_facts.rs`
  (`ProgramFacts`), `output_plan.rs` (`OutputEncoderSource::program_facts`),
  `apps/desktop/src/recording/windows/program_facts.rs`,
  `crates/ui/src/views/settings/program_facts.rs`, `info_pages.rs`
  (`Wiring`), `crates/ui/src/locale/coverage_tests.rs`
  (`the_general_page_names_what_is_still_in_english`).
- **Supersedes / superseded by:** none. Changes point 7 of ADR-0178.

## Context

Each Settings page lists what is true "In this build" and what is "Coming
later". Those lines were written by hand, once. Features landed and the
lines stayed: the pages denied canvases, containers, file splitting,
`{canvas}` and `{scene}` in file names and the monitoring output while the
app had them. Other lines were true on one video path only: with NVENC,
Record and Go Live compose the canvases and share an encoder; with the
software encoder they capture the primary display, each on its own.

Some controls did the opposite: they were saved and nothing read them. The
switch that turns the startup scan off (ADR-0249) was one. A destination's
frame rate, audio bitrate and audio channels were three more: ADR-0178
saves and checks them, and says that they are not streamed, while the form
said "Streams PC at 1920x1080, 30 fps, audio 96 kbit/s mono".

## Decision

1. **A sentence that depends on the wiring asks for it.** What Record and
   Go Live do on the video path in use is a value, `ProgramFacts`
   (`draws_canvases`, `shares_encoder`), answered by the source that
   already names the encoder to the Output page. It answers from the path
   the program chose and probes nothing. The Recording, Video and Output
   pages and the destination form pick their sentence from it; while it is
   not known they name the condition ("with NVENC") or say nothing. With
   the software encoder the Recording page also says that Mobile is not
   recorded and that a recording alone does not fill the replay, and
   Adaptive resources leaves out the settings of the stream's bitrate,
   which that encoder cannot change while it runs.
2. **`Wiring` covers what is sent and kept.** The Privacy page names the
   chat, the sign-in, plugins, the relay and the Instant Delay file when
   the services hold them; the General page says whether the look for
   unfinished recordings at startup is on.
3. **"Coming later" only lists what is missing**, and the panel is not
   drawn when nothing is.
4. **No control without a reader.** A saved choice nothing applies is
   wired or removed. The startup scan switch is wired
   (`recovery::start`). The destination's frame rate and audio choices are
   removed from the form: applying them needs an encoder per destination,
   which ADR-0276 does not build. The profile still holds the fields, so
   files and archives keep their format; a form that is saved resets them.
5. **The list of what is still in English is tested** against the files
   the catalog check does not cover, so a page moved onto the catalog
   fails the test until the General page's sentence follows.

## Options considered

- **Reading the recorder's setup sentence** for "NVENC". It is a text for
  the user and changes with its wording.
- **Greying the destination's three choices out with a reason.** Three
  disabled controls that no build applies teach nothing; the platform's
  limit is now said with what to change (the canvas's rate).

## Consequences

- A new video path must fill `ProgramFacts`; the pages follow.
- A destination that needs another frame rate or audio bitrate than its
  canvas's cannot have it, as before, and the form no longer says it can.
- A sentence can still be wrong about something no fact covers. The lines
  that stay fixed were checked against `apps/desktop` on the date above.

## Not verified

The pages were drawn in headless windows only. The NVENC answers of
`ProgramFacts` are tested on the path's value, not on a GPU.
