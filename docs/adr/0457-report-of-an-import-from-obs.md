# ADR-0457: The report of an import from OBS Studio

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0425 (scenes of OBS Studio and Streamlabs), ADR-0428
  (settings and clips from other programs), ADR-0320 (the plugin registry),
  ADR-0290 (the review of a plugin).
- **Code:** `crates/storage/src/scenes/import/table.rs`, `lines.rs`,
  `crates/application/src/ports/scene_report.rs`,
  `crates/application/src/services/import_report.rs`,
  `crates/ui/src/views/import_report.rs`.
- **Tests:** `crates/storage/src/scenes/import/report_tests.rs`,
  `crates/ui/src/views/shell/import_report_tests.rs`.
- **Supersedes / superseded by:** none.

## Context

An import named what it left out in one sentence, four names for each reason.
Much was lost without a word: sources no scene shows, items whose source is
missing, filters on scenes and groups, the blend mode of a nested scene, the
font of a text, a crop that was off. The kind of an unknown source was not kept,
so nobody could tell which plugin it came from.

## Decision

1. **Everything met has a line**, brought or not: scenes, groups, sources, the
   devices of sound of the collection, and every filter. A line keeps the name,
   the identifier as the file writes it, and one of five states.

   | State | Meaning |
   |---|---|
   | Compatible | Brought as it was |
   | Converted | Brought, the same result by another way |
   | Partly brought | Brought without something, which is named |
   | Plugin needed | Not brought; a plugin the registry offers is made for it |
   | Not supported | Not brought; the reason is given |

2. **One table knows the identifiers** (`table.rs`). It says what stands for each
   kind and which of its settings are read. The code that converts never compares
   an identifier.
3. **A setting that is not read is named**, as the file writes it, never with its
   value. One that is off or empty says nothing.
4. **A plugin is named only when the registry offers it.** The table holds the
   permanent identifiers `org.openrecord.<name>` of planned plugins. The last list
   accepted is read from memory; without the plugin in it, the line is *Not
   supported* and says that there is no equivalent yet.
5. **Nothing is installed from the report.** Its button opens the page of the
   plugin in the Marketplace, and the review of ADR-0290 follows. The import does
   not place the plugin in the scenes afterwards.
6. **Shortcuts, transitions and scripts are told as not imported**, when the file
   holds some. Every file has empty places for them, which are not told. A script
   is named by its file, without its folder.
7. **No path, address or value is in a line.** Names and identifiers are cut to
   100 characters, without control characters. Nothing is logged.

## Where the identifiers come from

No code of OBS Studio or of its plugins was read, nor any file of an
installation. An identifier is in the table when a log of OBS Studio that a user
pasted in a public issue on GitHub holds it, as in `filter: 'Blur' (id)`. Such a
log is neither the documentation of a plugin nor a collection file: whether it is
enough is for the owner to say. A test cannot check it. Those of plugins:

| Identifier | Stands for it | Seen in |
|---|---|---|
| `ndi_source` | network | Andersama/obs-asio#99 |
| `background_removal` | background-ai | glikely/obs-ptz#262 |
| `input-overlay` | input-overlay | nowrep/obs-vkcapture#65 |
| `input-history` | input-overlay | univrsal/input-overlay#75 |
| `obs_composite_blur` | blur | glikely/obs-ptz#262 |
| `obs-stream-effects-filter-blur` | blur | obsproject/obs-studio#3517 |
| `droidcam_obs` | mobile-camera | kounoike/obs-virtualbg#95 |
| `advanced_masks_filter` (as `_v2`) | advanced-masks | Macro-Deck-App/Macro-Deck#981 |
| `phandasm_waveform_source` | spectrum | nowrep/obs-vkcapture#198 |
| `spectralizer` | spectrum | obsproject/loganalyzer#56 |
| `obs_glow_filter` | glow | nowrep/obs-vkcapture#233 |
| `obs-stream-effects-filter-transform` | perspective | Andersama/obs-asio#99 |
| `shader_filter` | shader | glikely/obs-ptz#262 |

`ndi_filter` and `ndi_audiofilter` (obsproject/obs-studio#3569,
DistroAV/DistroAV#536) send a source out: nothing is said to stand for them.
Those of OBS Studio itself were seen the same way. The names of the fields for
shortcuts, transitions, scripts and the first microphone are in collection files
users pasted (exeldro/obs-move-transition#120, obsproject/obs-studio#10682).

## Limits

- No identifier was found for freeze, gradient, countdown, now-playing and
  mascot, nor for the later names of StreamFX. Those plugins are in no row, and
  what they made is shown with its own identifier as not supported.
- What a filled list of scripts holds, and the numbers of the other devices of
  sound, were not seen in a public file. If they differ, a script is told without
  its name and such a device is not told.
- A setting that is off although it is on by default is not told.
- Some settings are held to change nothing of the picture, such as the method of
  a capture. That is a judgement, not something measured.
- Shortcuts of quick transitions, docks and the data of plugins are not told.
- Of Streamlabs, whose format is assumed (ADR-0425), only scenes, folders,
  sources and their filters are told.

## Consequences

`SceneImport` gains `lines`; its `notes`, which the sentence after an import
uses, are made from them. They now also name the devices of sound of the
collection. The scene file format does not change.
