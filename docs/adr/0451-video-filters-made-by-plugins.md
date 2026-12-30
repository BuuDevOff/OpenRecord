# ADR-0451: Video filters made by plugins, on the sources of a scene

- **Status:** Proposed
- **Date:** 2026-12-30
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 12.9g; ADR-0064 (capabilities), ADR-0127 (source
  filters), ADR-0306 (the messages), ADR-0429 (a picture sent again),
  ADR-0430 (reading textures back), ADR-0449 (audio effects), ADR-0450 (scene
  file version 20).
- **Code:** `crates/domain/src/scene/effects.rs`;
  `crates/application/src/ports/plugin_filters.rs`,
  `services/filtered_sources.rs`,
  `services/scene_sources/inputs/filtered.rs`;
  `crates/plugins/src/media/filters.rs`, `video_filters.rs`;
  `crates/ui/src/views/production/inspector/plugin_filters.rs`;
  `apps/desktop/src/plugin_filters.rs`; `templates/plugins/video-filter`.
- **Tests:** `crates/plugins/tests/filter_on_a_source.rs`,
  `crates/application/src/services/filtered_sources/tests.rs`,
  `crates/application/src/services/program_canvas/filtered_tests.rs`,
  `crates/ui/src/views/production/inspector/plugin_filters_tests.rs`.
- **Supersedes / superseded by:** none.

## Context

A plugin could hold `video-filter` since ADR-0064, and no message existed for
it. A picture is large, crosses two pipes, and must hold up neither what draws
nor the user's processor.

## Decision

1. **A filter of a plugin stands in the filters of a source**, named by the
   plugin's identifier in the scene file, version 20. One that is not installed
   keeps its place.
2. **It applies to the picture of the source, before Open Record's own
   filters**, wherever it stands among them. Those run on the graphics card
   while a scene is drawn: a plugin between two of them would need a readback
   in the middle. The card of the filter says so.
3. **Only pictures that arrive in memory are filtered**: cameras, images, texts
   and videos decoded there. A picture kept on the graphics card, as the
   captures of displays and windows on Windows, is shown without the filter,
   and the inspector says so.
4. **What draws never waits.** Each source filtered has a thread, which copies
   the picture, hands it over and takes the answer. The views take the last
   filtered picture at each round.
5. **One picture on its way for each source.** Nothing is queued: the next one
   taken is the newest there is then. A picture that does not change is
   filtered once.
6. **The views share one filtered picture.** The view on air chooses which
   pictures are filtered; the previews show the same.
7. **At most 1920 x 1080**, either way up. A larger picture is made smaller
   first.
8. **Late, off or stopped.** The last filtered picture stays for half a second,
   then the source is shown as it is until the plugin answers, and that is
   counted. Falling back at once would make a filter slower than a frame
   flicker; never falling back would freeze the source. A plugin that is off or
   stopped is left out at once. The card of the filter says which it is.
9. **Host API 0.1.3** gains `filter-frame`, `filtered-frame` and `end-filter`.
   A plugin filters 8 sources at most, and one that keeps a picture for 2
   seconds is stopped.

## Measured

On Windows 11, debug builds, 200 pictures each, while other builds ran on the
same computer:

| | 1280 x 720 | 1920 x 1080 |
|---|---|---|
| There and back, the pixels unchanged: median | 2.0 ms | 7.4 ms |
| The same, 99th percentile | 5.3 ms | 15.2 ms |
| The template in gray, confined as in the app: median | 19.7 ms | 52.9 ms |
| The same, 99th percentile | 34.2 ms | 114.4 ms |

`cargo test -p openrecord-plugins --test media_speed -- --ignored --nocapture`
and the same with `--test filter_on_a_source`. The second pair is mostly the
template's own loop, not optimised in a debug build. A release build was not
measured.

## Options considered

- **Reading the graphics card back.** `TextureReader` (ADR-0430) can do it off
  the thread that draws. Left for later: it needs trying on real captures. The
  port for it, `CardPictures`, is there and nothing implements it.
- **Waiting for the filter while drawing.** One slow plugin would slow the
  whole program.
- **A queue of pictures.** More memory, and an older picture on screen.

## Consequences

- Without such a filter in a scene nothing is asked, copied or started.
- A source filtered holds up to three pictures of 8.3 MB in Open Record, for 10
  seconds after it was last shown: the one handed over, its answer and the last
  filtered. The plugin has its own.
- Each filtered picture is uploaded to the graphics card again by each view.
- A filtered source is shown later than the others by the time its filter
  takes. The sound is not moved for it.
- A recording can begin with a source not filtered yet.
- A filter must not be counted on to hide something: the source is shown
  without it when the plugin fails.
- A plugin that also holds `audio-effect` has its blocks of sound behind the
  pictures on the same pipe.
- **Not verified:** a filter in the app itself, on a real camera, in a real
  recording or on the virtual camera; Linux and macOS.
