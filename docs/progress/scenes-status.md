# Section 5 (scenes, sources and multi-canvas): status against the code

An audit of every item and sub-item of TASK.md section 5 against the
code on `v1/waves`, made on 2026-12-22 during the fifth round of the
design system lanes. TASK.md was last brought up to date for section 5
by `65f2e1ec` (rounds 5 and 6); a few commits after it closed some of
its "left:" clauses, and this page says which. It does not tick
anything: the boxes in TASK.md stay the lead's and the owner's.

The audit is pinned to `ec12eba1`, with `49942958` for the crates that
did not build there, and with the four commits this audit made (see
"Closed by this audit"). Other lanes were editing the tree at the same
time, and the shared working tree did not build `openrecord-ui` while
this was written (another lane's unfinished locale keys), so the tests
were run on a copy taken with `git archive` at a new path, not on the
shared tree.

How to read the evidence:

- **re-run** means the named tests were run again for this audit on
  that copy; the counts are in "Re-run for this audit" at the end.
- **present** means the test or the code was found in the tree and read,
  not run again here.
- A commit hash names the commit that brought the behaviour in.
- Nothing on this page was looked at in the app's window, on a real
  display, camera or capture card, or on Linux or macOS: no window was
  opened, no device was opened and no hardware GPU was used for this
  audit (Direct3D 11 tests ran on WARP only).

## Sorting rules

Every item is in exactly one of four lists, as in
`docs/progress/ui-status.md`. The parents of section 5 ("Implement ...")
name several things each; they are split by the nouns they name, and
each part is sorted on its own.

1. **Done in code**: the code and its tests cover the item, and nothing
   of it is drawn on screen, or what is drawn was already seen on
   Windows by the owner or the lead (the ticked sub-items).
2. **Done in code, waiting for a look, hardware or a platform**: the
   code and headless tests are there and the app reaches it; what is
   left is the owner's look at the running app, a real device or GPU,
   or Linux and macOS.
3. **Waiting for an owner decision**: code cannot go on, or must not,
   until the owner chooses. A proposed ADR alone does not put an item
   here; an ADR that reverses an accepted one, or a choice that needs a
   new dependency, does.
4. **Still lacking code**: some of the item is not written, or is
   written and not reached by the app. The gap is named.

Every ADR named here is Proposed.

## Summary

| Item | List | What is left |
| --- | --- | --- |
| 5.1 model, nesting, groups, order, visibility, lock, duplicate, rename, undo/redo, import/export | 1 | |
| 5.1 several collections and switching | 3 | ADR-0129 brings switching into V1 against ADR-0026: the owner's acceptance; then a look at the collection menu |
| 5.1a | 1 | |
| 5.2 display, image, color (5.2b) | 1 | Linux and macOS display capture belong to section 4 |
| 5.2 window | 2 | a look at a captured window in the app |
| 5.2 camera and capture card (5.2a) | 2 | a real camera or capture card seen in the preview and a recording (ADR-0271); Linux and macOS |
| 5.2 game | 3 | how to capture games (window capture or an injected hook, 4.1c): no ADR, the owner's choice |
| 5.2 slideshow | 4 | the preview does not read a folder (Record and Go Live do) |
| 5.2 video file | 4 | the preview does not play it; no sound |
| 5.2 audio file | 4 | in studio mode it follows the Preview's scene, not the Program's (ADR-0274); WAV only; heard on a device in the app |
| 5.2 text | 2 | a look in the preview and in a recording |
| 5.2 browser/widget | 3 | see 5.3 |
| 5.2 chat | 4 | the source is saved and its frame is drawn by the compositor, but the scene inputs do not feed it yet |
| 5.2 alerts | 4 | saved and edited from its menu (ADR-0239), but the scene inputs do not draw it yet |
| 5.2 media playlist | 4 | no sound, as a video file has none (ADR-0274); a look in the app |
| 5.2 network source | 3 | protocols and any SDK (NDI is proprietary) are the owner's choice |
| 5.2 plugin source | - | built (ADR-0306) |
| 5.2a | 2 | a real camera captured: the live test is ignored, for the owner |
| 5.2b | 1 | |
| 5.3 browser source isolation | 3 | an engine (WebView2, CEF or other) is a new dependency: the owner's choice |
| 5.4 source inspector | 2 | a look in the Production view |
| 5.4 filters | 2 | a look; drawn on the CPU preview and the NVENC program |
| 5.4 snapping, guides, transform handles (5.4b) | 1 | |
| 5.4 safe areas, rotation knob, item keys, source statuses | 2 | a look on screen |
| 5.4 context menus and shortcuts (5.4a) | 1 | |
| 5.4 numeric transform editor, moving several items | 2 | a look on screen; no per-item scale filter (ADR-0272) |
| 5.4a | 1 | |
| 5.4b | 1 | |
| 5.5 canvas modes and aspect presets | 4 | one program canvas only: a Mobile canvas is refused by Record |
| 5.6 shared captures, independent canvases | 4 | each destination sent to a canvas (9.4b); the canvas plan on the running pipeline |
| 5.7 per-canvas preview switch | 4 | `CanvasPreviews` is not used by the app |
| 5.7 fullscreen projector | 4 | the window and its host exist; the app does not open one yet (app wiring) |
| 5.7a studio mode | 4 | a Mobile Program view; each canvas pipeline beyond the first following its own Program; `{scene}` of a Mobile-only recording; a transition picker; the studio row's strings localized |
| 5.7b transitions | 4 | fades and wipes on Record and Go Live; a stinger setting; the preview's Direct3D 11 transitions in the app; then the idle-GPU timing |
| 5.7c studio shortcuts and both canvases | 1 | |
| 5.8 simultaneous and single canvases | 4 | the same checks on the running pipeline, then on hardware |

## 5.1 Scene collections and the scene model

### 5.1 model, nesting, groups, order, visibility, lock, duplicate, rename, undo/redo, import/export (list 1)

- Evidence (re-run): domain `scene` tests (77), among them
  `nested_scenes_never_form_a_cycle`,
  `nesting_is_at_most_eight_levels_deep`,
  `groups_hold_no_group_and_have_no_crop_bounds_or_anchor`,
  `a_refused_mutation_changes_nothing` and
  `mutators_return_what_restores_the_collection`; application
  `services::scene::` tests, among them
  `any_sequence_of_edits_undoes_and_redoes_exactly` (300 seeded random
  edit sequences); storage `scenes` tests, among them
  `a_corrupt_file_is_kept_aside_byte_for_byte`,
  `a_newer_format_is_refused_and_left_untouched` and
  `a_file_past_the_size_cap_is_refused_and_left_untouched`, and the
  `upgrade` test of every older scene file.
- The rail that edits them is 5.4a (ticked). Commits de337cd7,
  3bf8e13d, 70458914, 5872e206, 7d9256fa, a213cba5, 772600d9 (ADR-0026).
- Verdict: done in code.

### 5.1 several collections and switching (list 3)

- Evidence (re-run): application `services::scene::collections` tests
  (`switching_saves_the_open_collection_and_swaps_the_other_in`,
  `switching_to_an_unreadable_collection_changes_nothing`,
  `a_failed_save_keeps_the_open_collection_and_its_history`,
  `edits_made_while_the_switch_saves_reach_the_collection_they_were_made_in`,
  `only_a_collection_that_is_not_open_can_be_deleted`, and this audit's
  `only_a_switch_to_another_collection_counts_as_opened`); the rail's
  `views::production::scenes::collections_tests` (menu, new, duplicate,
  rename, remove, import, export, a menu or a drag left over a switch).
  The app opens the library and copies `scenes.json` in (04051058).
  Commits 041f70d2, 301da10e, 628ce371 (ADR-0129).
- Closed since TASK.md was written: "the canvas and stage across a
  switch". Scene and item identifiers are per collection, so a holder
  of identifiers could act on another scene of the new collection with
  the same number. This audit added `SceneService::opened` and guards
  in the studio (`e51bbd31`: both canvases cut to the new active scene;
  `a_collection_switch_puts_the_new_active_scene_on_air_on_both_canvases`),
  the PC canvas (`9415ff0e`: a drag or a held arrow key ends without
  another edit;
  `a_drag_begun_before_a_collection_switch_does_not_land_in_the_new_collection`)
  and the source inspector (`785c7f14`: it closes;
  `a_collection_switch_closes_the_inspector`).
- Gap (owner): ADR-0026 kept one collection for V1; ADR-0129 brings
  switching back into V1 against it and waits for the owner's
  acceptance. Then a look at the collection menu in the app.
- Not guarded: the service still takes raw identifiers; an inspector
  edit made in the same frame as a switch, before its notice arrives,
  could reach the new collection.

### 5.1a (list 1)

- As the first part above. TASK.md's "Nothing is drawn yet" is out of
  date: the scenes are drawn in the preview (ADR-0028) and composed by
  the NVENC program (ADR-0061).

## 5.2 Sources

The source kinds in the code are `Display`, `Window`, `VideoDevice`
(camera and capture card), `Image`, `Color`, `Text`, `Slideshow`,
`VideoFile`, `ChatWidget` and `AlertWidget`
(`crates/domain/src/source.rs`; the last was added by another lane
while this was written).
How each is opened is in
`crates/application/src/services/scene_sources/inputs.rs`.

### Display, image, color (5.2b, list 1)

- Evidence (present): ADR-0028; the display picker
  (`views::production::scenes::display_picker` tests, 40b8ed06,
  f613fede), the image file dialog (8e4693e2), the six colours and Fit to
  canvas; the image readers fed malformed files (7977fded). Display
  regions (6bc179cc, 2c112321, 09a82610).
- Windows 11 only; Linux and macOS display capture is section 4 work.

### Window (list 2)

- Evidence (present): a picker (4.1e) and capture through the scene
  inputs; a window found again by its identity and title (60cf9c30); a
  window that hides itself from capture is said (750580ba, ADR-0197).
- Gap (look): a captured window seen in the app.

### Camera and capture card (5.2a, list 2)

- Evidence (re-run): the device menu of sizes and rates and the saved
  mode, `views::production::scenes::device_settings_tests`
  (`the_chosen_device_offers_automatic_and_its_sizes_and_rates`,
  `a_device_that_is_gone_says_so_and_offers_no_format`), listed through
  Media Foundation in the app (b5c00676; ADR-0164).
- Evidence (over fakes): a capture session per device and mode, shared
  by the previews, Record, Go Live and the virtual camera, through the
  `VideoDeviceCapture` port and Media Foundation's source reader on
  Windows (ADR-0271): `video_devices::feeds::tests::*`,
  `scene_sources::inputs::device_tests::*`,
  `program_preview::tests::devices::*`,
  `program_canvas::device_tests::*`, the app's
  `preview_media::tests::*camera*` and
  `preview_media::devices::tests::*`. A busy device, a privacy refusal
  and an unplug are said in words; an unplugged camera is opened again
  when it is back, and Reconnect reaches it.
- Gap (look): no real camera or capture card was opened; the owner can
  run `cargo test -p openrecord-capture --test mf_video_device_capture_live -- --ignored --nocapture`.
  Linux and macOS have no camera capture.

### Game (list 3)

- Nothing in `SourceKind`. ADR-0006 names a `Game` capture kind "with
  special gating"; TASK.md 4.1c asks for a game capture adapter "with
  explicit permissions". Whether to capture games through window
  capture or through a hook injected in the game's process (which
  anti-cheat systems watch) has no ADR. The owner's choice.

### Slideshow (list 4)

- Evidence (re-run): `services::scene_sources` tests (slideshow player),
  the capture `slideshow_folder` test (a folder of PNGs on the program
  canvas), `slideshow_settings_tests`; ADR-0165; c966fae6, 555f71ba,
  bc2e38ab.
- Gap (code): the program preview is built without a folder reader
  (`with_image_folders` is called for the program canvas only), so a
  folder shows nothing in the preview. The preview's builder belongs to
  the capture lane (`program_preview*`) and the app wiring.

### Video file (list 4)

- Evidence (present): ADR-0193; b84a27b8 (Media Foundation reader),
  49a03be8, ad65266e (played in Record and Go Live),
  `video_file_settings_tests`.
- Gap (code): the preview is not given a video file reader (only
  `apps/desktop/src/recording/windows.rs` calls `with_video_files`); the
  file's sound is not played.

### Audio file (list 4)

- Evidence (present): a WAV file played as an audio routing input
  (e680d67e, ADR-0173), `audio_routing/audio_files.rs`. Since
  ADR-0274, a source kind saved with the scene, added from the Add
  source menu with its own menu (`media_settings_tests`), linked to a
  routing input of its own and heard while the active scene places it
  (`audio_routing/scene_files_tests.rs`), followed by the app
  (`scene_audio_tests`).
- Gap (code): in studio mode it is heard while the Preview shows its
  scene, not the Program; files other than WAV. Gap (look): heard on a
  device in the app.

### Text (list 2)

- Evidence (present): ADR-0139; c692fc3b, 407a8984 (preview), bc2e38ab
  (program); `text_edit_tests`; the text parsers fed malformed input
  (04e70463).
- Gap (look): text seen in the preview and in a recording.

### Browser/widget (list 3)

- See 5.3.

### Chat (list 4)

- Evidence (present): the chat widget source saved with the scene
  (99f8c0e9, ADR-0232), its renderer in `openrecord-compositor`
  (`chat_widget` tests), `widget_settings_tests`.
- Gap (code): `inputs.rs` answers it with "The chat widget is not drawn
  on the canvas yet."; feeding it from the chat service and redrawing it
  on a new message is the next step named in ADR-0232.

### Alerts (list 4)

- Evidence (present): ADR-0239; c72d4929 (settings), cc682f39
  (renderer port), 4caefc2c (the source, saved with the scene), 5f9ec28b
  and 1cdcf54f (edited and tested from its item's menu), all made by
  another lane while this was written.
- Gap (code): `inputs.rs` answers it with "The alert widget is not
  drawn on the canvas yet."

### Media playlist (list 4)

- Evidence (present): ADR-0274; the settings and play order
  (`media_playlist` tests in the domain), file version 11
  (`schema/media_tests.rs`), the input through the video file reader
  with a fake reader (`inputs/playlist_tests.rs`), two generated clips
  played one after the other by Media Foundation on the program canvas
  (`video_file_source`), the board both canvases write to
  (`scene/playlists.rs`), the item's menu (`media_settings_tests`).
- Gap (code): the videos' sound, as for a video file. Gap (look): seen
  in the app.

### Network source (list 3)

- Not started. NDI needs a proprietary SDK; SRT, RIST or RTMP ingest
  need a demuxer and a network stack choice. New dependencies are the
  owner's call.

### Plugin source (list 4)

- Built (ADR-0306): a Plugin source shows the pictures or the text of an
  installed plugin that holds `video-source`, in the previews, Record, Go
  Live and the virtual camera. Application `plugin_tests`, plugins
  `plugin_source`, UI `plugin_settings_tests`. Not seen on screen, and
  tried with the template plugins only.

## 5.3 Browser source (list 3)

- `docs/security/threat-model.md` section 5.5: "No browser source
  exists." An isolated browser source needs an engine (WebView2 on
  Windows, CEF, or another), which is a new dependency and a security
  boundary the owner must choose. No ADR yet.

## 5.4 Inspector, filters, arranging, menus and keys

### Source inspector (list 2)

- Evidence (re-run): `views::production::inspector` tests, among them
  `presses_edit_the_scene_through_the_service_and_undo_restores_each_step`,
  `every_control_is_reached_with_tab_and_works_from_the_keyboard`,
  `the_production_tab_opens_the_inspector_on_the_selected_item` and
  this audit's `a_collection_switch_closes_the_inspector`.
- Closed since TASK.md was written: "the inspector in the app". It is
  mounted in the Production view by af5815cd (after `65f2e1ec`).
- Gap (look): the inspector seen in the app.

### Filters (list 2)

- Evidence (re-run, present): filter switches and undoable effect edits
  (ADR-0144, ADR-0127); drawn in the preview (bdc6e202) and on the NVENC
  program canvas (5c286829); the compositor's WARP parity of filtered
  scenes (e617bb43, not re-run here); the inspector's filters in the
  chosen language (1fda99f8).
- Gap (look): filters seen in the app.

### Snapping, guides and transform handles (5.4b, list 1)

- Evidence (re-run): `views::production::arrange` and
  `views::production::stage` tests (handles, Shift and Alt drags,
  snapping, nudges, one undo entry per gesture), ADR-0029.

### Safe areas, rotation knob, item keys, source statuses (list 2)

- Evidence (re-run): `the_canvas_menu_shows_and_hides_the_safe_areas`,
  `a_drag_snaps_to_title_safe_only_while_the_safe_areas_are_shown`,
  `dragging_the_knob_turns_the_item_about_its_centre_as_one_entry`
  (ADR-0119); `the_item_keys_fit_reset_hide_and_lock_the_selected_item_from_the_canvas`
  (ADR-0168); `source_status_tests` (ADR-0197).
- Gap (look): seen in the app at 100 and 150 %.

### Context menus and shortcuts (5.4a, list 1)

- Evidence (re-run): `views::production::scenes::keyboard_tests`
  (`the_scene_list_is_walked_renamed_moved_and_edited_from_the_keyboard_alone`,
  `the_source_tree_is_walked_folded_renamed_and_edited_from_the_keyboard_alone`),
  `the_menu_keys_open_the_menu_of_the_selected_item_or_of_the_canvas`.
- The modifier shortcuts are unit-tested, not pressed in the app.

### Numeric transform editor, moving several items (list 2)

- Evidence (cross-section round 10, run on a `git archive` copy):
  `services::scene::tests::transforms` (4: one batch edit per step,
  a 40-move gesture as one entry, refusals that change nothing),
  `views::production::arrange::many_tests` (6),
  `views::production::stage::herding_tests` (3) and the updated
  `arrange_tests`, `views::production::transform::model_tests` (6) and
  `tests` (10, through the headless Production window: Ctrl+E and the
  item menu's "Edit transform…", typing, Tab, Enter, held arrow keys,
  Escape, the undo keys, several items, alignment, bounds, align and
  Reset presses, French decimal commas, the editor closed with no fields
  made at startup); ADR-0272 (`c41b3f51`, `db822ade`, `7374fdff`).
- Gap (code): no per-item scale filter; the scene model and the
  compositors have none (ADR-0272, decision 6). Handles still resize one
  item; several are resized from the editor's extent fields.
- Gap (look): the editor seen in the app at 100 and 150 %.

## 5.5 Canvas modes (list 4)

- Evidence (re-run): domain `canvas` tests (37:
  `every_preset_size_is_valid_and_has_the_preset_shape`,
  `custom_setups_come_from_the_enabled_canvases`,
  `refused_changes_leave_the_set_as_it_was`), Settings > Video
  (`views::settings::video` tests), saved in preferences format 9
  (35833286); the NVENC program composes the first enabled canvas of the
  saved set (`scene_shape_tests`, b238574a, a484e60f).
- Gap (code): one program canvas. A Mobile canvas is refused before
  anything opens (`a_choice_of_no_track_records_the_program_picture_alone`).
  Then the owner's look at the Dual default.

## 5.6 Shared captures and independent canvases (list 4)

- Evidence (re-run): `services::multi_canvas` tests
  (`both_canvases_share_one_display_capture`,
  `each_canvas_keeps_its_own_size_and_rate_and_the_capture_follows_the_fastest`,
  `outputs_are_refused_rather_than_moved`); `SharedCapturePort` opens
  each source once for the Preview and Program views (91a17174,
  0a99f333; ADR-0194).
- Gap (code): the canvas plan is not run by the pipeline; each
  destination sent to a canvas is 9.4b. A camera opens once per device
  and mode for every view (ADR-0271); two modes of one device would
  open it twice.

## 5.7 Previews, projectors, studio mode and transitions

### Per-canvas preview switch (list 4)

- Evidence (re-run): `services::canvas_previews` tests
  (`a_switched_off_preview_never_calls_its_port`,
  `a_hidden_well_stops_its_preview_and_a_still_size_does_not_restart_it`),
  866991ee (ADR-0166).
- Gap (code): no view or app wiring uses `CanvasPreviews`.

### Fullscreen projector (list 4)

- Evidence (re-run): domain `projector` tests, `services::projectors`
  tests, `views::projector` tests
  (`a_projector_opens_a_fullscreen_window_and_draws_its_feed_at_the_picture_size`,
  `escape_closes_the_window_and_stops_the_feed_once`), 8240e672,
  93df2708.
- Gap (code): `UiServices` has no projector service yet, so no menu
  opens one; the app-wiring lane is adding it.

### 5.7a Studio mode (list 4)

- Evidence (re-run): domain `studio` tests (31), `services::studio`
  tests (`transition_by_default_switches_both_canvases_to_their_own_previews`,
  `leaving_keeps_every_program_and_drops_the_previews`,
  `set_preview_reaches_its_targets_and_never_the_program`, this audit's
  `a_collection_switch_puts_the_new_active_scene_on_air_on_both_canvases`
  and `the_scene_on_air_is_the_pc_program`), the Program view
  (`the_program_view_stands_beside_the_preview_in_studio_mode_only`), the
  desktop's `the_program_view_draws_the_program_of_the_shared_studio`;
  Record and Go Live compose the PC Program (e1c4c9bd).
- Closed in part by this audit: `StudioService` now answers
  `SceneOnAir` with the PC Program's scene (`cb7f1458`).
- Closed (ADR-0273): a recording's `{scene}` names the PC Program in the
  app (8326cef0, `a_recording_names_the_scene_on_air_on_the_pc_canvas`);
  each Program is composed from a copy of the scenes taken at its last
  transition, so edits made in the Preview stay off recordings, streams
  and the Program view until the next one (01523cc1, 54f819b8, 829c1f9c;
  `frozen_tests`,
  `an_edit_made_in_the_preview_reaches_the_program_with_the_transition_only`,
  `an_edit_made_in_the_preview_shows_in_the_program_with_the_transition_only`);
  studio mode, each canvas's Program, Preview and transition are kept in
  `studio.json` and put back on the same collection (38eaf448,
  b055c42d, dae7bd09; `saved_tests`, `studio_state` tests,
  `studio_mode_comes_back_after_a_restart_and_opens_nothing_at_startup`,
  `a_studio_put_back_in_studio_mode_shows_its_program_view_at_once`);
  the program composing a Mobile canvas follows the Mobile Program
  (42de89e3, `a_mobile_canvas_composes_the_mobile_program`); the
  virtual camera shows the Program, the Mobile one for a portrait
  picture (7380e553, on WARP:
  `the_camera_shows_the_studio_program_rather_than_the_active_scene`).
- Gap (code): no Mobile Program view beside the Preview; the canvas
  pipelines beyond the first (ADR-0276) do not follow their own canvas's
  Program yet; `{scene}` names the PC Program even when only the Mobile
  canvas records; `studio.json` is not in the settings archive; the
  studio row offers no transition choice (no caller of `set_transition`
  in `crates/ui`); the studio row's strings are English only (listed in
  the locale coverage test's `NOT_COVERED`).

### 5.7b Transitions (list 4)

- Evidence (re-run): compositor `cpu_transitions`, `cpu_stinger`,
  `preview_transitions`, `studio_program`, and on WARP `d3d11_stinger`
  and `d3d11_preview_transitions`; capture `stinger_folder`. Not re-run:
  `d3d11_transitions` and `scene_composer`, which also open the hardware
  adapter. ADR-0079, ADR-0141, ADR-0195; the NVENC program plays the
  stinger over a Program change (e3a0b630).
- Gap (code): fades and wipes on Record and Go Live (a cut there
  today); a setting to choose the stinger's folder; the preview's
  Direct3D 11 transitions in the app (the Program view mixes on the
  CPU).
- Gap (hardware): the frame time measured again on an idle GPU.

### 5.7c Studio shortcuts and both canvases (list 1)

- Evidence (re-run):
  `the_shortcuts_run_studio_mode_on_both_canvases_and_open_nothing`,
  `tab_and_enter_reach_the_studio_switch_and_transition`;
  `studio_mode_on_both_canvases_draws_the_programs_and_their_transitions`
  (compositor, CPU).
- Left as TASK.md says: the macOS keys compiled, and the check on the
  running pipeline once both canvases run.

## 5.8 Simultaneous and single canvases (list 4)

- Evidence (re-run): `services::multi_canvas` tests
  (`pc_only_runs_the_pc_canvas_and_nothing_of_the_mobile_one`,
  `mobile_only_runs_the_mobile_canvas_alone`,
  `an_enabled_canvas_nothing_reads_draws_and_encodes_nothing`,
  `a_canvas_that_only_previews_encodes_nothing`,
  `sessions_track_the_running_canvases_through_setup_changes`), over
  fakes.
- Gap (code): the same on the running pipeline, which composes one
  canvas; then on hardware.

## 1. Done in code

5.1 model and editing, 5.1a, 5.2 display, image and color (5.2b), 5.4
snapping, guides and handles (5.4b), 5.4 context menus and shortcuts
(5.4a), 5.7c.

## 2. Done in code, waiting for a look, hardware or a platform

- 5.2 window: a captured window seen in the app.
- 5.2 text: seen in the preview and in a recording.
- 5.2a and 5.2 camera and capture card: a real device seen in the
  preview and a recording, unplugged and plugged back.
- 5.4 source inspector and filters: seen in the app.
- 5.4 safe areas, rotation knob, item keys, source statuses: seen at
  100 and 150 %.

## 3. Waiting for an owner decision

- 5.1 several collections: accept ADR-0129 (switching in V1, against
  ADR-0026).
- 5.2 game: window capture or an injected hook (4.1c).
- 5.2 network source: protocols and any SDK.
- 5.2 browser/widget and 5.3: the engine, a new dependency.

## 4. Still lacking code

- 5.2 slideshow: a folder in the preview. 5.2 video file: the preview
  and the sound. 5.2 chat and alerts: drawn through the scene inputs.
  5.2 audio file: the Program's scene in studio mode. 5.2 media
  playlist: the videos' sound.
- 5.4 per-item scale filter (ADR-0272, decision 6).
- 5.5 and 5.8: more than one program canvas on the running pipeline.
- 5.6: the canvas plan on the pipeline, destinations per canvas (9.4b).
- 5.7 preview switch and projector: reached by the app.
- 5.7a: the Mobile Program, the virtual camera following the Program,
  `{scene}` following the Program in the app (the port is ready, the
  wiring is not), studio state saved, Preview edits kept off the
  Program, a transition picker, the studio row in the locale catalogue.
- 5.7b: fades and wipes on Record and Go Live, a stinger setting, the
  preview's Direct3D 11 transitions in the app; then the idle-GPU
  timing.

## Closed by this audit

| Commit | What |
| --- | --- |
| `e51bbd31` | the studio puts the new active scene on air on both canvases after a collection switch; `SceneService::opened` |
| `9415ff0e` | the PC canvas ends a drag or a held arrow key begun before a collection switch |
| `785c7f14` | the source inspector closes after a collection switch |
| `cb7f1458` | `StudioService` answers `SceneOnAir` with the PC Program's scene |

## Re-run for this audit

Run on Windows 11 on a copy of `ec12eba1` with the changes of
`785c7f14` and `cb7f1458`, at a new path so that nothing was reused
from an earlier build of another copy. `openrecord-ui` did not build at
`ec12eba1` (another lane's locale keys), so the copy was brought to
`49942958` for the runs marked (b). The first application run at
`ec12eba1` failed to compile once (`SourceKind::AlertWidget` not found,
in a build folder other lanes were using at the same time) while the
next application runs of the same copy built and passed; it was run
again at `49942958`. Direct3D 11 tests on WARP only. Every run
passed:

| Command | Passed | Ignored |
| --- | --- | --- |
| `cargo test -p openrecord-domain --lib scene` | 77 | 0 |
| `cargo test -p openrecord-domain --lib source` | 41 | 0 |
| `cargo test -p openrecord-domain --lib canvas` | 37 | 0 |
| `cargo test -p openrecord-domain --lib studio` | 31 | 0 |
| `cargo test -p openrecord-domain --lib projector` | 9 | 0 |
| `cargo test -p openrecord-application --lib services::scene::` (b) | 72 | 0 |
| `... services::multi_canvas` | 15 | 0 |
| `... services::studio` (b) | 37 | 0 |
| `... services::canvas_previews` | 8 | 0 |
| `... services::projectors` | 7 | 0 |
| `... services::scene_sources` | 33 | 0 |
| `... services::source_status` (b) | 10 | 0 |
| `... services::program_canvas` | 23 | 0 |
| `... services::video_devices` (b) | 60 | 0 |
| `... services::display_pictures` | 7 | 0 |
| `... services::recorder::canvases` | 12 | 0 |
| `cargo test -p openrecord-storage --lib scenes` (b) | 70 | 0 |
| `cargo test -p openrecord-storage --test upgrade` | 11 | 0 |
| `cargo test -p openrecord-ui --lib views::production::scenes` (b) | 132 | 0 |
| `... views::production::stage` (b) | 45 | 0 |
| `... views::production::arrange` (b) | 38 | 0 |
| `... views::production::inspector` (b) | 14 | 0 |
| `... views::production::studio` (b) | 5 | 0 |
| `... views::projector` (b) | 10 | 0 |
| `... views::settings::video` (b) | 10 | 0 |
| `cargo test -p openrecord-compositor --test cpu_transitions`, `cpu_stinger` | 7, 7 | 0 |
| `... --test preview_transitions`, `studio_program` | 2, 1 | 0 |
| `... --test d3d11_stinger`, `d3d11_preview_transitions` (WARP) | 2, 2 | 0 |
| `cargo test -p openrecord-capture --test slideshow_folder`, `stinger_folder` | 1, 1 | 0 |
| `cargo test -p openrecord-desktop --bin openrecord the_program_view_draws_the_program_of_the_shared_studio` (b) | 1 | 0 |
| `... scene_shape_tests` (b) | 5 | 0 |
| `... a_choice_of_no_track_records_the_program_picture_alone` (b) | 1 | 0 |

Not re-run here: `d3d11_transitions`, `scene_composer` and the other
compositor tests that also open the hardware adapter; the compositor's
`chat_widget` tests; the NVENC program canvas tests; the live capture
tests (`wgc_*`, `dxgi_dup_live`, `mf_video_devices_live`), which open
real displays and devices.
