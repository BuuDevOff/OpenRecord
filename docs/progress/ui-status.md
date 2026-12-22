# Sections 3 and 11 (native platform, GPUI design system): status against the code

An audit of every item and sub-item of TASK.md section 3 (native platform
foundation) and section 11 (GPUI design system and workspace) against the
code on `v1/waves`, made on 2026-12-22 after the round 1 to round 3 design
system lanes and during round 4. TASK.md describes most items as they
stood after round 1; later rounds closed several of the "left:" clauses
written there, and this page says which. It does not tick anything: the
boxes in TASK.md stay the lead's and the owner's.

The audit is pinned to `3ffb66e` (HEAD when it started). Other lanes were
editing the tree at the same time, so the tests were run on a copy of
`3ffb66e` taken with `git archive`, not on the shared working tree (whose
`openrecord-ui` did not build at that moment because of another lane's
unfinished file).

How to read the evidence:

- **re-run** means the named test was run again for this audit on that
  copy; the results are in "Re-run for this audit" at the end. Test
  names are given without their `views::` prefix.
- **present** means the test or the code was found in the tree and read,
  not run again here.
- A commit hash names the commit that brought the behaviour in.
- Nothing on this page was looked at in the app's window, on a real
  display, with a screen reader or on Linux or macOS: no window was opened
  for this audit.

## Sorting rules

Every item is in exactly one of four lists. Items without a letter in
TASK.md (3.2, 3.3, 3.5 and the "Implement ..." parents) are split by the
nouns they name, and each part is sorted on its own.

1. **Done in code**: the code and its tests cover the item, and nothing
   of it is drawn on screen, or what is drawn was already seen on Windows
   by the owner or the lead.
2. **Done in code, waiting for a look or a platform**: the code and
   headless tests are there; what is left is the owner's look at the
   running app, a screen reader, a real display, or Linux and macOS.
3. **Waiting for an owner decision**: code cannot go on, or must not, until
   the owner chooses. A proposed ADR alone does not put an item here.
4. **Still lacking code**: some of the item is not written, or is written
   and not reached by the app. The gap is named, with the exact lines the
   composition root needs where that is all that is missing.

"Reached by the app" is checked separately from "has code": the UI reads
its ports from `UiServices`, and `apps/desktop/src/main.rs` leaves several
of them on the stand-ins of `UiServices::in_memory` (listed under 4.1).

## Summary

| Item | List | What is left |
| --- | --- | --- |
| 3.1 parent | 2 | a window on Linux (Wayland, X11) and macOS |
| 3.1a Windows window | 1 | |
| 3.1b Linux | 2 | a window opened on Wayland and X11 |
| 3.1c macOS | 2 | a window opened on Apple Silicon and Intel |
| 3.2 capability detection and fallback | 4 | the fallback plan is not applied by the pipelines |
| 3.3 file dialogs | 2 | dialogs looked at; the Linux portal and macOS panels |
| 3.3 clipboard | 2 | a real clipboard |
| 3.3 notifications | 4 | the installer's shortcut carries no app id, so Windows refuses the toasts |
| 3.3 shortcuts | 2 | a real keyboard (Shift with digits, AltGr) |
| 3.3 shortcut hints after a change | 2 | a screen reader check |
| 3.3 global shortcuts | 2 | a real registration with the system and a real keyboard |
| 3.3 DPI scaling | 2 | real displays at 125 to 200 % |
| 3.3 multi-monitor | 4 | projector windows have no caller; the display picker is being built this round |
| 3.3 accessibility | 2 | a screen reader check |
| 3.3 window lifecycle | 2 | drag, snap and edge resize by hand; Linux and macOS |
| 3.4 parent | 4 | backup and reset not reachable |
| 3.4a destination list | 1 | |
| 3.4b preferences file | 1 | |
| 3.4 migrations | 1 | |
| 3.4 backup and reset | 4 | the Settings section is not compiled; the app does not apply a pending import or reset |
| 3.4 OS credential store | 2 | a write to the real Windows store; Linux and macOS stores |
| 3.5 localization | 4 | most of Production and several Settings pages are English literals; the language choice is not saved |
| 3.5 French wording | 2 | a French speaker reads the tables |
| 3.5 keyboard navigation | 2 | a real window |
| 3.5 screen readers | 2 | Narrator, VoiceOver, Orca |
| 3.5 reduced motion | 4 | Linux and macOS not read |
| 3.5 high contrast | 4 | Linux and macOS not read |
| 11.1, 11.1a tab bar and title bar | 2 | drag and snap with a real mouse; Linux and macOS |
| 11.2 parent | 4 | see 11.2c |
| 11.2a visual direction | 1 | |
| 11.2b Dark and Light Glass | 2 | Linux and macOS rendering |
| 11.2c persistence | 1 | |
| 11.2c high contrast | 4 | see 3.5 high contrast |
| 11.2c reduce transparency | 3 | needs a change to the window backdrop code, which only the owner may allow |
| 11.2c glass on Linux and macOS | 2 | Linux and macOS |
| 11.3 parent | 2 | see 11.3b to 11.3d |
| 11.3a tokens and components | 1 | |
| 11.3b and 11.3b.1 to 11.3b.5 | 2 | a real window and a screen reader; the owner's word on two colours |
| 11.3c text field | 2 | IME, macOS and Linux keys, screen readers |
| 11.3d tokens v2 and controls | 2 | a real window |
| 11.4 parent and 11.4b to 11.4d | 2 | the running app looked at; Linux and macOS |
| 11.4a placeholders | 1 | superseded by 11.4b |
| 11.5 parent | 4 | 11.5e |
| 11.5a to 11.5d | 2 | a real window |
| 11.5e detachable windows | 4 | not started |
| 11.6 parent | 4 | the output indicators (below); replay and screenshot are in code |
| 11.6 output indicators | 4 | dropped frames and encoder load have no reading; disk space is fed |
| 11.6a | 1 | superseded by 11.6b |
| 11.6b, 11.6c | 2 | a look on screen; Linux and macOS |
| 11.7 parent | 4 | Output and Recovery pages have no controls |
| 11.7a | 1 | superseded by 11.7b |
| 11.7b to 11.7e, 11.7g | 2 | a look on screen; a real credential store write |
| 11.7 Audio, General, Advanced, Privacy pages (proposed 11.7h, 11.7i) | 2 | a look on screen; one recording after an Audio change |
| 11.7d sign-in | 4 | Connect stays disabled; the OAuth service (ADR-0189) is not on the page |
| 11.7f Updates | 2 | a real release offered and installed |
| 11.8 parent | 2 | a look on screen |
| 11.8a | 1 | superseded by 11.8b |
| 11.8b, 11.8c, 11.8e | 2 | a look on screen |
| 11.8d pointer light | 3 | it departs from the static lights of the visual direction |
| 11.9 Marketplace | 4 | waits for section 12 |
| 11.9a placeholder | 1 | |
| 11.10 parent, 11.10b, 11.10d, 11.10e | 2 | real displays, a real keyboard, a screen reader |
| 11.10a render-cost harness | 1 | |
| 11.10c layout persistence | 1 | |

## 1. Done in code

- **3.1a Windows window.** The GPUI window opens on Windows 11 (ADR-0004),
  seen by the owner. Evidence: the headless shell test
  `the_shell_draws_headless_over_in_memory_services_once_per_frame`
  (re-run) draws the same shell.
- **3.4a destination list.** Versioned, atomically written
  `destinations.json` (ADR-0014). Evidence: the storage tests (re-run, 254
  in `openrecord-storage`), CI on Ubuntu, macOS and Windows as TASK.md
  says.
- **3.4b preferences file.** TASK.md and 11.7f still say "format 6": the
  file is at version 15 at `3ffb66e` and 16 since `d388854`
  (`crates/storage/src/preferences.rs`, `VERSION`), each version adding
  one optional part. Evidence:
  `preferences::tests::a_corrupt_file_is_set_aside_and_nothing_is_saved`,
  `preferences::tests::a_newer_file_is_refused_and_left_untouched`
  (re-run).
- **3.4 migrations.** Every older preferences version reads and is
  rewritten as the current one; `workspace.json` version 1 still reads.
  Evidence: `preferences::tests::a_version_1_file_reads_with_opaque_canvases_and_is_rewritten_as_version_15`,
  `a_version_2_file_reads_with_the_default_folder_and_keeps_its_appearance`
  and one test per version up to
  `a_version_14_file_reads_with_nothing_chosen_and_keeps_the_rest`
  (re-run).
- **11.2a visual direction.** Recorded in
  `docs/design/visual-direction.md`; a document, nothing to run.
- **11.2c persistence of the appearance.** The appearance settings are
  kept in `preferences.json` (3.4b). Evidence:
  `shell::appearance_tests::a_saved_theme_is_restored_when_the_window_opens`,
  `shell::appearance_tests::a_theme_edited_in_one_window_opens_the_next`,
  `theme::tests::settings_survive_the_preferences_round_trip` (re-run).
- **11.3a tokens and components.** Superseded in its details by 11.3d;
  the glass shell was seen on Windows in the first UI entry of
  `docs/progress.md` (2026-12-12).
- **11.4a, 11.6a, 11.7a, 11.8a.** Placeholders that later sub-items
  replaced (11.4b, 11.6b, 11.7b, 11.8b). Nothing of them is left in the
  code to check.
- **11.9a Marketplace placeholder.** `crates/ui/src/views/marketplace.rs`
  shows the categories and "Nothing can be browsed or installed yet."; no
  control downloads or installs. Evidence: the tab is drawn at every
  display and scale by
  `shell::display_tests::every_tab_and_settings_page_fits_four_displays_at_four_scales`
  and `shell::ui_scale_tests::every_tab_and_settings_page_fits_at_each_interface_scale`
  (re-run). Its strings are on the catalog since round 5:
  `marketplace::tests::the_categories_are_named_in_the_language_of_the_interface`.
- **11.10a render-cost harness.** ADR-0040, the `render-probe` feature
  and `crates/ui/tests/headless_smoke.rs` (re-run). Figures are in
  `docs/benchmarks.md` and were not measured again here.
- **11.10c layout persistence.** Storage tests of `workspace.json` and
  headless window tests:
  `production::workspace::window_tests::a_splitter_drag_resizes_its_rail_and_is_saved_once_after_it`,
  `production::workspace::state::tests::a_saved_layout_is_restored_exactly_without_preview_only`,
  `shell::display_tests::a_layout_saved_on_a_large_display_opens_whole_on_every_smaller_one_and_is_kept`,
  and `crates/ui/tests/production_gates.rs` (all re-run).

## 2. Done in code, waiting for a look or a platform

### Section 3

- **3.1 parent, 3.1b Linux, 3.1c macOS.** `ci.yml` builds, lints and
  tests on `ubuntu-latest`, `windows-latest` and `macos-latest` (present).
  Left: a window opened on Wayland, X11, Apple Silicon and Intel.
- **3.3 native file dialogs.** GPUI's path prompts are used by the
  recordings folder (Settings > Recording), scene collection import and
  export, effect preset files, slideshow images and the source's file
  fields. Evidence:
  `production::scenes::collections_tests::import_adds_a_file_as_a_new_collection_and_export_writes_the_open_one`
  (simulated prompt responses),
  `production::scenes::slideshow_settings::tests::chosen_paths_become_files_or_a_folder`
  (re-run). Left: the real dialogs looked at; the XDG portal on Linux and
  the macOS panels.
- **3.3 clipboard.** The text field copies, cuts and pastes and never puts
  a secret there; the patchbay copies and pastes nodes. Evidence:
  `components::text_input::buffer::tests::secrets_never_reach_the_clipboard_text_services_or_debug`,
  `settings::destinations::tests::an_overlong_paste_is_reported_instead_of_saved_cut_short`,
  `production::mixer::patchbay::tests::copy_paste_and_duplicate_add_new_nodes`
  (re-run). Left: the system clipboard on each platform.
- **3.3 shortcuts.** The Production tab's shortcuts can be changed on the
  Hotkeys page and are kept (ADR-0160, `f857eec`). Evidence:
  `settings::hotkeys::editor_tests::change_records_the_next_keys_saves_them_and_binds_them`,
  `settings::hotkeys::editor_tests::taken_keys_are_refused_with_the_name_of_the_action_that_holds_them`,
  `settings::hotkeys::editor_tests::reset_gives_one_default_back_and_reset_all_every_one`,
  `preferences::tests::a_version_12_file_reads_with_no_shortcut_changed_and_keeps_the_rest`
  (re-run). Left: a real keyboard for Shift with digits and for AltGr
  layouts (ADR-0160, Consequences).
- **3.3 shortcut hints after a change.** The status line's hints,
  Record's description and the `aria-keyshortcuts` of the transport bar,
  the mixer, the studio bar, the drawers and the layout buttons name the
  keys bound now, and the cached views redraw when a change is bound
  (ADR-0248, round 5). Evidence:
  `production::hotkeys::shown_tests::every_control_names_the_keys_bound_now_not_the_defaults`,
  `production::hotkeys::shown_tests::the_record_description_and_the_hover_hints_name_the_keys_bound_now`.
  The Instant Delay menu's Return to live and Emergency protection
  name their keys bound now as well (`107bebb3`, evidence:
  `production::delay_control::tests::return_to_live_and_emergency_name_the_keys_bound_now`).
  Left: a screen reader.
- **3.3 DPI scaling.** The system's scale applies through GPUI, and an
  interface scale of the app's own (80 to 150 %) sits on top (ADR-0161,
  `1619f8e`). Evidence: `shell::ui_scale_tests::every_tab_and_settings_page_fits_at_each_interface_scale`,
  `shell::ui_scale_tests::a_new_scale_redraws_the_open_window_at_once`,
  `shell::display_settings::tests::a_scale_above_100_percent_is_lowered_to_leave_the_smallest_room`,
  `shell::display_tests::every_tab_and_settings_page_fits_four_displays_at_four_scales`
  (re-run). Left: real displays; GPUI's stand-in text system makes labels
  a few pixels shorter than on screen.
- **3.3 accessibility.** Controls carry roles, names, states and
  `aria-keyshortcuts`; an audit fails when a Production control has no
  name. Evidence:
  `production::scenes::accessible_names_tests::every_button_and_switch_in_production_has_a_name`,
  `title_bar::tests::the_window_buttons_are_named_for_screen_readers`
  (re-run). Left: whether GPUI 0.3.0 hands these to UI Automation was not
  checked; no screen reader was used.
- **3.3 window lifecycle.** Own title bar with the system's hit-test codes,
  the window settles after maximise and restore (ADR-0032), and an
  appearance edit still waiting for its delayed save is saved when the
  window closes or the app quits (3.4b). Seen on Windows as 11.1a and
  3.4b say. Evidence for the save at quit:
  `shell::appearance_tests::an_edit_still_waiting_for_its_save_is_saved_when_the_app_quits`
  (added by this audit; the close path has no headless test). Left:
  dragging, snapping and edge resize by hand; Linux and macOS.
- **3.4 OS credential store.** `OsCredentialStore` (ADR-0014) is the store
  the app uses (`main.rs`, `with_persistent_destinations`). Evidence:
  `credentials::tests::an_unavailable_store_fails_cleanly_and_is_retried`,
  `credentials::tests::kinds_destinations_and_profiles_never_collide`
  (re-run). Left: a write to the real Windows store; the Linux and macOS
  stores.
- **3.5 French wording.** English and French tables with completeness and
  French spacing tests (ADR-0118, ADR-0158). Evidence:
  `settings::language_tests::every_settings_page_draws_in_french`,
  `settings::language_tests::a_french_system_opens_the_page_in_french`
  (re-run). Left: a French speaker reads `locale/french*.rs`; French
  widths on screen.
- **3.5 keyboard navigation.** Evidence:
  `shell::keyboard_tests::tab_reaches_the_tab_bar_from_production_and_shift_tab_walks_back`,
  `shell::keyboard_tests::the_tab_bar_opens_settings_whose_stops_tab_walks_both_ways`,
  `shell::display_tests::the_keyboard_opens_settings_and_walks_the_whole_rail_in_the_smallest_window`,
  `production::keyboard_flow_tests::record_pause_and_go_live_start_and_stop_from_the_keyboard_alone`,
  `production::keyboard_flow_tests::tab_walks_the_mixer_strip_by_strip_and_shift_tab_walks_back`,
  `settings::destinations::keyboard_tests::a_destination_is_added_from_the_keyboard_alone_at_the_smallest_and_a_large_window`,
  the three `production::scenes::keyboard_tests` (re-run). Left: a real
  window; whether Tab should reach a strip's trim before its clip (owner,
  `docs/progress.md` round 2).
- **3.5 screen readers.** Same code as 3.3 accessibility. Left: Narrator
  on Windows; VoiceOver and Orca.

### Section 11

- **11.1 and 11.1a tab bar and title bar.** Evidence: the tab bar's keys
  (`shell::keyboard_tests`, re-run), the window buttons' names (above).
  Left as TASK.md says: dragging and snapping with a real mouse; Linux
  and macOS compile only.
- **11.2b Dark and Light Glass.** Verified on Windows over a test
  backdrop (`docs/design/screenshots/`). Left: Linux and macOS rendering.
- **11.2c glass on Linux and macOS.** Left: both platforms.
- **11.3 parent, 11.3b and 11.3b.1 to 11.3b.5.** Two of the "left:"
  clauses of 11.3b are closed in code:
  - Faint text at the minimum panel density: panels now thicken below
    about 35 % window opacity and faint text moves toward the muted
    colour (`e4255ff`). Evidence:
    `theme::tests::faint_text_moves_to_the_muted_colour_as_the_panels_thin`,
    `tokens::contrast::every_panel_colour_meets_wcag_aa_at_every_whole_opacity_and_blur`,
    `tokens::contrast::every_panel_colour_meets_wcag_aa_over_busy_backdrops`
    (re-run). Text on the bare window (title bar, page headers) is
    checked by `tokens::contrast::every_text_and_control_colour_meets_wcag_aa_on_its_surfaces`
    (re-run) only opaque and at the default opacity and blur; the two
    sweeps above leave the bare window out, as at 0 % opacity nothing
    lies between that text and the desktop. 11.3b.5's "text drawn on the
    bare window is not swept" still holds.
  - Replay and Screenshot keep a tooltip once usable (`5be694e`).
    Evidence:
    `production::transport::tests::an_icon_only_output_that_can_be_used_is_named_by_its_tooltip`
    (re-run).
  - Tooltip and focus ring: `components::tooltip::tests::keyboard_focus_shows_it_and_escape_hides_it`,
    `components::tooltip::tests::the_pointer_shows_it_after_the_delay_and_escape_hides_it`,
    `theme::tests::focus_ring_stands_out_on_panels_and_wells` (re-run);
    icons: `assets::tests::icons_are_drawn_on_a_16_unit_grid` (re-run).
  - Left: a real window and a screen reader; the owner's word on the
    darker faint text and the slate off-knob of Light Glass (round 1);
    the lit outlines (round 2).
- **11.3c text field.** Left as TASK.md says: IME, macOS and Linux keys,
  screen readers.
- **11.3d tokens v2 and controls.** Left: a real window.
- **11.4 parent and 11.4b to 11.4d.** Evidence: the five
  `production::anatomy_tests` (re-run), among them
  `the_preview_is_the_largest_part_and_keeps_most_of_the_width` and
  `production_shows_no_recording_configuration_and_no_ingest_address`.
  Left: the running app looked at; Linux and macOS.
- **11.5a to 11.5d splits, folding, saved layouts, preview only.**
  Evidence: `production::workspace::window_tests::the_splitters_resize_by_keyboard`,
  `production::workspace::window_tests::a_saved_layout_is_renamed_by_keyboard_and_a_taken_name_is_refused`,
  `production::workspace::window_tests::a_saved_layout_is_deleted_by_keyboard_after_the_row_asks`,
  `production::workspace::window_tests::the_layout_menu_saves_and_resets_by_keyboard`,
  `production::workspace::window_tests::preview_only_gives_the_stage_the_tab_and_escape_brings_the_layout_back`
  (re-run). Left: a real window.
- **11.6b, 11.6c transport.** The parent's "left: the replay
  buffer and screenshot saving (section 8)" is out of date: Replay saves
  the buffer and Screenshot saves the program preview (ADR-0148,
  `8132326`), and `main.rs` hands the Production tab the real media
  services (`services.media = media::services(...)`) and the replay
  buffer its settings (ADR-0149). Evidence:
  `production::capture_tests::enter_on_replay_saves_once_and_says_where_it_went`,
  `production::capture_tests::a_failed_replay_says_why`,
  `production::capture_tests::a_failed_screenshot_says_why_and_offers_nothing`,
  `production::transport_tests::a_tooltip_in_the_bar_opens_above_its_control`,
  `crates/ui/tests/transport_fit.rs` (re-run). Left: a look on screen; a
  replay saved on real hardware; Linux and macOS. The 11.6 parent is in
  list 4 because of its output indicators.
- **11.7b to 11.7e, 11.7g.** Evidence:
  `settings::rail::tests::arrow_keys_move_through_the_rail_and_stop_at_its_ends`,
  75 `settings::destinations` tests,
  `settings::accounts::tests::the_real_catalog_lists_sign_in_platforms_only`,
  `settings::hotkeys::tests::the_page_lists_the_preview_only_and_record_shortcuts`
  (re-run). 11.7g's "custom shortcuts not done" is out of date (see 3.3
  shortcuts). Left: a look on screen; a write to the real credential
  store; IME in the destination form.
- **Settings > Audio, General, Advanced and Privacy (proposed 11.7h and
  11.7i).** Evidence: the 15 `settings::audio_settings::tests`, among them
  `every_control_of_the_page_edits_the_routing_from_the_keyboard` and
  `nothing_changes_while_a_recording_or_a_stream_runs`; the 9
  `settings::info_pages::tests` (re-run). Left: a look on screen; one
  recording after an Audio change. The Audio page's device section and
  the Advanced page's System section are not reached by the app (4.1).
- **Settings > Video and Recording.** Editable canvases (`784def3`) and
  recording choices (format, replay buffer, conversion, file splitting,
  folder, file names, disk levels, canvases and tracks). Evidence:
  `settings::video_tests::a_change_is_shown_at_once_saved_after_the_save_in_flight_and_put_back_if_it_fails`,
  47 `settings::recording` tests, among them
  `settings::recording::output_tests::typed_replay_values_give_the_preferences_to_save`
  (re-run). Left: a look on screen.
- **11.7f Updates.** Evidence: the five `update::window_tests`, among them
  `nothing_downloads_or_starts_while_a_recording_runs`, and
  `settings::updates_tests::check_now_asks_once_and_the_switch_saves_the_check_at_startup`
  (re-run). Left as TASK.md says: no update has been offered or installed
  for real (the check never runs in a debug build or at version 0.0.0).
  Its "format 6" is now format 17 (see 3.4b).
- **11.8 parent, 11.8b, 11.8c, 11.8e.** Two of the parent's "left:"
  clauses are closed in code:
  - Preview quality is saved: it moved into the display settings of
    `preferences.json` (ADR-0161, version 11 and later). Evidence:
    `settings::appearance::tests::the_scale_and_preview_rows_change_and_save_the_display_settings_from_the_keyboard`,
    `shell::display_settings::tests::saved_settings_are_put_in_force_at_start`,
    `preferences::tests::a_version_11_file_reads_with_the_default_display_and_keeps_the_rest`
    (re-run).
  - The interface scale of the app's own exists (80 to 150 %, see 3.3
    DPI scaling); ADR-0095's question is answered by ADR-0161, which the
    owner has still to accept like every proposed ADR.
  - 11.8b and 11.8e say GPUI reads no system reduced-motion setting: the
    platform crate now reads it on Windows (`SystemAnimations`,
    `0ab793a`) and the Motion row offers System, Full and Reduced. The
    app passes that adapter since `7aaa63f` (see 4.1).
  - Left: a look on screen.
- **11.10 parent, 11.10b, 11.10d, 11.10e.** Evidence:
  `shell::display_tests::every_tab_and_settings_page_fits_four_displays_at_four_scales`,
  `shell::display_tests::the_platform_filter_wraps_inside_the_picker_in_the_smallest_window`,
  the keyboard tests above (re-run). Left: real displays at 720p to 4K,
  a real keyboard, a screen reader; Add destination at 960 x 600 at 100
  and 150 % looked at.

## 3. Waiting for an owner decision

- **11.2c reduce transparency.** Following the system's "Transparency
  effects" (Windows) or "Reduce transparency" (macOS) changes the window
  backdrop (ADR-0157, Not done). The backdrop code (`theme.rs`
  `background_appearance` and `mica_appearance`, the backdrop sync in
  `shell.rs`, `backdrop.rs`) is closed to the design lanes; the owner
  decides who may change it and whether the opaque fallback or a thicker
  tint answers the setting.
- **11.8d pointer light.** In code and tested
  (`components::pointer_sheen::tests::the_light_is_strongest_on_the_edge_and_gone_far_away_or_at_the_centre`,
  `crates/ui/tests/pointer_light.rs`, re-run), off by default. It departs
  from the static lights of `docs/design/visual-direction.md`; TASK.md
  leaves it "until the owner decides".

## 4. Still lacking code

### 4.1 Written, not reached by the app

The table below was first written on `55105e8`, when
`apps/desktop/src/main.rs` (owned by the app-wiring lane) left these
`UiServices` fields on the stand-ins of `UiServices::in_memory`
(`crates/ui/src/services.rs`). Checked again with `git grep` on
`8e9f1ce` (round 5), most of them are now wired:

| Field | What the app runs now | Since | Item |
| --- | --- | --- | --- |
| `system_contrast` | `openrecord_platform::SystemHighContrast` | `e4d68c8` | 3.5, 11.2c |
| `system_motion` | `openrecord_platform::SystemAnimations` | `7aaa63f` | 3.5, 11.8e |
| `capabilities` | `CapabilityService` over the platform, capture and NVENC probes | `cc98d7b` | 3.2 |
| `output_meters` | `SpaceWatchedRecorder`: disk space only | `3974fd6` | 11.6 |
| `audio_devices` | still `NoAudioDeviceSettings`: no adapter implements `AudioDeviceSettings` | | Settings > Audio (6.10b) |

Of the fields for sections 4 and 5, `video_devices` (`b5c0067`),
`display_pictures` (`c13cf24`) and `content_protection` (`750580b`) are
wired; `source_reconnects` is still on its stand-in.

The desktop crate's own tests check the wiring:
`main_tests::the_palette_follows_the_high_contrast_setting_of_the_system`,
`main_tests::the_motion_follows_the_animation_setting_of_the_system`,
`main_tests::the_advanced_page_reports_the_capabilities_of_this_computer`,
`main_tests::the_record_control_hands_its_free_space_to_the_transport_bar`
(present, not run again here: they live in the app-wiring lane's crate).

What is left in the running app: Settings > Audio's device section says
there are no devices to show, and the transport bar's dropped frames and
encoder load stay unmeasured. The UI side of each is tested with fakes:
the 10 `settings::audio_devices::tests`, among them
`settings::audio_devices::tests::a_device_that_goes_and_comes_back_is_seen_while_the_page_is_shown`,
and `production::indicators::tests` (present).

- **3.3 global shortcuts.** Record and the studio commands have an "In
  background" switch on the Hotkeys page; a shortcut switched on is
  registered through the `GlobalHotkeys` port on its current keys, and
  keys another program holds, or that cannot work there, are said in
  words (ADR-0248, round 5). `openrecord_platform::SystemGlobalHotkeys`
  registers them with `RegisterHotKey` on a thread of its own, with no
  window, and the preferences file keeps the switches (format 21).
  Evidence: the tests of `production/hotkeys/background_tests.rs` and
  `settings/hotkeys/editor_tests.rs` with the in-memory stand-in, the
  pure tests of `crates/platform/src/hotkeys.rs` and
  `preferences::tests::a_version_20_file_reads_with_no_background_shortcut_and_keeps_them_once_on`.
  The app installs the adapter (`99ab0487`, `apps/desktop/src/notices.rs`
  from `with_system_ports`); it registers nothing until a shortcut is
  switched on, so a start with no switch saved asks the system for
  nothing (`production::hotkeys::background_tests::with_no_switch_on_the_start_asks_the_system_for_nothing`,
  `notices::tests::the_start_opens_no_notifier_and_registers_no_hotkey`).
  Settings search finds the "In background" switch (`a51ba239`).
  Left: the live registration test is ignored and was not run, and no
  real keyboard was used; macOS and Linux register nothing. The seven
  Instant Delay shortcuts have the switch too
  (`production::hotkeys::background_delay_tests`); a refusal pressed in
  the background is shown only in the quick control's menu, with no
  system notification.

### 4.2 Not written, or not compiled

- **3.2 capability detection and fallback.** Beyond the wiring above,
  `capabilities::plan` chooses a capture, render, encoder and surface
  path, but no pipeline reads the plan; a missing GPU or encoder is met
  by each pipeline's own error, not by the planned fallback.
- **3.3 notifications.** The window's notification centre takes what
  other threads post through the inbox the composition root hands it:
  the low-space stop (`23df7d98`) and the end of an automatic remux that
  wrote its copy (`99ab0487`). `openrecord_platform::SystemToasts`
  (ADR-0247) is the system notifier on Windows, opened only the first
  time the window tells the system of an event while it is behind, on a
  thread of its own (`notices::LazyNotifier`), so the start asks Windows
  nothing. Evidence:
  `notices::tests::the_first_notice_opens_the_notifier_once_on_a_thread_and_what_waited_follows`,
  `notices::tests::a_notifier_the_system_refuses_leaves_the_notifications_in_the_window`,
  `notices::tests::a_remux_that_wrote_its_copy_posts_its_event_to_the_window`,
  `recording::auto_remux::tests::the_hook_hears_of_each_copy_written_and_of_nothing_else`.
  Settings search finds the switch (`a51ba239`). Left: the installer's
  Start menu shortcut carries no `AppUserModelID` and the process does
  not adopt it (`tools/release/windows/openrecord.iss` and
  `openrecord_platform::toast::adopt_app_user_model_id()`, both for the
  owner, ADR-0247 section 3), so Windows refuses the toasts and
  notifications stay in the window; on Windows the General page offers
  the switch even then, since the notifier is only asked once needed; no
  toast was shown; macOS and Linux have no adapter.
- **3.3 multi-monitor.** Projector windows on another display are built
  and tested (`projector::tests::a_projector_opens_a_fullscreen_window_and_draws_its_feed_at_the_picture_size`,
  re-run; ADR-0166, `8240e67`), but nothing in Production opens one and
  the app installs no `ProjectorHost`. A display picker for display
  sources is being added by another lane this round (untracked files in
  `scenes/display_picker/`), not in `3ffb66e`.
- **3.4 backup and reset.** The storage side (`4e14876`, 17
  `settings_archive` tests, re-run) and the port are done, and the
  Settings section is written (`crates/ui/src/views/settings/backup.rs`
  and `backup_tests.rs`, `3b37949`). But `settings/mod.rs` has no
  `mod backup`, so neither the section nor its tests are compiled (no
  `backup` test is in the crate's test list), and `UiServices` has no
  `settings_archive` field. The commit said "the services field and the
  page hook land next"; they did not. The app also never calls
  `openrecord_storage::apply_pending` before the settings are read, so a
  scheduled import or reset would never apply. Needed:
  - In `crates/ui/src/services.rs`: a field
    `pub settings_archive: Arc<dyn SettingsArchive>`, set to
    `Arc::new(UnavailableSettingsArchive)` in `UiServices::in_memory`.
  - In `crates/ui/src/views/settings/mod.rs`: `mod backup;`, a
    `backup: backup::BackupSection` field on `SettingsView` (default
    state), and the Advanced page drawing `self.backup_panel(...)`.
  - In `apps/desktop/src/main.rs`: `apply_pending` on the settings folder
    before any store opens, then the storage crate's archive over that
    folder in `services.settings_archive`.
  - ADR-0159's evidence line `cargo test -p openrecord-ui backup` runs no
    test until then.
- **3.5 localization coverage.** Since ADR-0207 (`dd5a4cf`) the check
  covers every file of `crates/ui/src` by default, and `NOT_COVERED` in
  `locale/coverage_tests.rs` names the files still in English; it only
  shrinks. Moved onto the catalog since the audit: the recovery notice
  and report, the resource indicators, the library, the mixer and
  patchbay, most of the scenes rail, and in round 5 the title bar
  (window buttons and badges), the Marketplace tab, the System section
  of Settings > Advanced, the Appearance page with the preview quality
  names and the display settings' errors, the Canvases and tracks
  section of Settings > Recording, the Devices panel of Settings >
  Audio, the shared menu's disabled entries, the text field's Show
  and Hide button, and the window's tab names. Settings search now
  names every section by a catalog key. Evidence:
  `title_bar::tests::the_window_buttons_are_named_in_the_language_of_the_interface`,
  `marketplace::tests::the_categories_are_named_in_the_language_of_the_interface`,
  `settings::system_report::tests::the_report_is_said_in_french`,
  `settings::appearance::tests::the_page_names_its_controls_in_the_language_of_the_interface`,
  `shell::display_settings::tests::a_store_that_keeps_no_display_settings_is_reported_on_save`,
  `settings::recording::selection_tests::the_section_names_its_controls_in_the_language_of_the_interface`,
  `settings::audio_devices::tests::the_panel_is_said_in_french`,
  `components::menu::tests::a_disabled_entry_says_why_in_the_language_of_the_interface`,
  `components::text_input::tests::the_reveal_button_is_named_in_the_language_of_the_interface`,
  `accessibility_tests::the_tabs_are_named_in_the_language_of_the_interface`.
  Still English (the list in `NOT_COVERED`): parts of Production
  (actions, transport bar, studio, stage, workspace menu, drawers,
  readout, inspector, effect editors, display picker, source settings
  and tree), the Destinations, Hotkeys and backup parts of Settings,
  the projector and the notification centre; the startup notice of
  `app.rs` (window code this lane leaves alone).
  Causes that ports give in their own `Display` (the operating system's
  name, a device or buffer error, a canvas or track problem) stay
  English inside the translated sentences. Evidence of the check
  itself:
  `locale::coverage_tests::no_visible_string_of_a_covered_view_bypasses_the_catalog`
  (re-run).
- **3.5 language choice not saved.** The choice in Settings > General
  holds for the session only. ADR-0118 proposes a `language` field in
  `preferences.json`; the display settings of ADR-0161 show the additive
  pattern (a trait method with a default, one format version more).
- **3.5 reduced motion and high contrast on Linux and macOS.** The
  platform adapters read Windows only.
- **11.5e detachable windows.** Panels that leave the main window and
  stay open: not started; no ADR. The projector host (ADR-0166) is the
  nearest code.
- **11.6 output indicators.** Dropped frames, disk space and encoder load
  beside the resource readout are drawn and tested
  (`production::indicators::tests::every_tooltip_of_the_readout_fits_the_window_at_its_widest`,
  re-run; ADR-0162, `b18c9d3`). The app feeds the disk space alone
  (4.1); no adapter reads the dropped frames, and no encoder load
  reading exists.
- **11.7 parent: Output and Recovery pages.** They show what their ports
  report, with no control: there is no port that saves the encoder,
  bitrate and keyframe settings, or the disk reserve
  (`settings/status_pages.rs`, module comment). Per-destination stream
  profiles are edited on the Destinations page (ADR-0178, `0806fc0`).
- **11.7d sign-in.** Connect stays disabled with its reason. The OAuth
  sign-in service and its ports exist (ADR-0189, `0aba336`); the Accounts
  page does not use them. The sign-in work itself belongs to 9.3.
- **11.9 Marketplace.** Browsing, search, installed plugins, permissions,
  updates and uninstall wait for section 12 (only the manifest, 12.1a,
  is written).

## Found while auditing

- At `3ffb66e`, `cargo clippy -p openrecord-ui --all-targets -- -D
  warnings` fails on `components/text_input.rs`: `TextInput::set_text`
  (added by `e22d9f3`) is never used in a non-test build. It is another
  lane's work in progress; the caller is presumably on its way.
- `docs/progress.md` (round 4) lists the source inspector as "not
  compiled"; at `3ffb66e` `production/mod.rs` still has no
  `mod inspector`, and another lane's uncommitted change adds it.

## Closed by this audit

- **3.5 and 11.2c, high contrast said on the Appearance page** (`d5fc07f`).
  ADR-0157 listed "the Appearance page does not say yet that the system's
  high contrast is in force". The Glass section now says that high
  contrast is on and that the glass settings apply again once it is
  turned off. Test:
  `settings::appearance::tests::the_glass_section_says_when_the_system_high_contrast_is_on`
  (it fails with the note removed). In the app this shows once
  `system_contrast` is wired (4.1). ADR-0157's "Not done" bullet on the
  Appearance page is now out of date; the ADR is left as it was.
- **3.3 and 3.4b, the save at quit had no test** (`4b3d5f6`). Test:
  `shell::appearance_tests::an_edit_still_waiting_for_its_save_is_saved_when_the_app_quits`:
  an edit made halfway through the save delay is not in the store before
  the quit and is after it.

## Re-run for this audit

On a copy of `3ffb66e` (`git archive`), Windows 11, debug build:

- `cargo test -p openrecord-ui`: 1072 unit tests passed, 0 failed; the
  four integration files (`headless_smoke`, `pointer_light`,
  `production_gates`, `transport_fit`) 1 passed each; 1 doc test ignored.
- `cargo test -p openrecord-storage`: 254 passed, 0 failed (3 doc tests
  ignored).
- `cargo test -p openrecord-platform`: 96 passed, 0 failed, plus 1 in
  each of two integration files.
- With `d5fc07f`'s `appearance.rs` on that copy: `cargo test -p
  openrecord-ui appearance` 10 passed; `cargo clippy -p openrecord-ui
  --all-targets -- -D warnings -A dead_code` clean (the `dead_code`
  allowance only for the `set_text` warning above).

Again on a copy of `502e79e` (which holds `d5fc07f`) with `4b3d5f6`'s
test file: `cargo test -p openrecord-ui` 1081 unit tests passed, 0
failed, the four integration files 1 passed each; `cargo clippy -p
openrecord-ui --all-targets -- -D warnings` still fails only on
`set_text`, and is clean with `-A dead_code`.
