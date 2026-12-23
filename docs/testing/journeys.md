# Journeys

What a user does from end to end, step by step: what the app does, the
test that shows it, and what nobody has verified. Tests are named by
function; `git grep` finds them.

## Recording: from the first launch to a finished file

A new user on Windows, from the first launch to a file in the library, and
the launch after a crash. Read at the code on 2026-12-23: no window was
opened, and no real display, camera, microphone or hardware encoder was
used. The tests of other features named here were found in the code, not
all run again for this table.

### Before Record

| Step | What the app does | Test | Not verified |
| --- | --- | --- | --- |
| First launch, no settings files | Starts on Production with an empty scene collection, already saved. The Scenes rail says to add a scene, then sources. No hotkey or notifier is opened. | `without_any_collection_an_empty_one_is_made_and_saved`, `a_missing_file_means_nothing_is_saved_and_opening_creates_nothing`, `the_start_opens_no_notifier_and_registers_no_hotkey` | The first window as drawn |
| Launch after an older version | Preferences of an earlier format are read, and written in the new one at the first change. An old `scenes.json` opens as a collection. | `a_version_1_file_reads_with_opaque_canvases_and_is_rewritten_as_version_15`, `the_scenes_of_an_older_scenes_json_open_as_a_collection_of_the_library` | Settings files made by a real older build |
| Launch with a damaged file of the settings, the channels or the audio | Moves the file aside, starts that part with the defaults, and says so in the window with what to set again. | `a_settings_file_that_cannot_be_read_is_told_and_kept`, `a_first_launch_tells_nothing` | The notification in a real window |
| Choose a display | Lists the displays and marks the one in use. | `a_display_source_lists_the_displays_and_marks_the_one_in_use` | |
| Choose a window | Offers the full screen game first, then the windows, and says when the chosen window has closed. | `a_window_source_offers_the_full_screen_game_before_the_windows`, `a_window_source_lists_the_windows_and_says_when_its_window_closed` | |
| Choose a camera | Shares one session between the views. An unplugged camera is waited for. | `a_camera_source_reaches_the_sessions_the_previews_are_given`, `an_unplugged_camera_is_waited_for_and_shown_again` | A real camera |
| Choose a microphone | Added from the audio page, with its delay. | `a_microphone_and_an_application_are_added_delayed_and_removed_from_the_page` | A real microphone |
| Record with nothing in the scene | Records the primary display. | `an_empty_scene_keeps_the_display_and_an_undrawn_one_records_black_and_says_so` (run by hand, NVENC) | On this commit: the test was not run |
| Add the first source while that recording runs | The recording goes on showing the display, and Record says to stop and record again. | `a_recording_of_the_display_says_when_the_scene_gets_its_first_source`, `a_source_still_in_the_preview_is_not_told`, `a_recording_that_shows_no_display_is_not_told` | |

### Recording

| Step | What the app does | Test | Not verified |
| --- | --- | --- | --- |
| The encoder, without an NVIDIA card | Takes the graphics driver's H.264 encoder once it passed a trial, then Microsoft's, then software AV1. | `the_gpus_encoder_is_taken_once_it_passed_its_trial`, `without_a_graphics_card_microsofts_encoder_runs_on_warp`, `record_and_go_live_go_on_when_the_cards_encoder_does_not_open` | AMD and Intel encoders |
| The encoder, with an NVIDIA card | Takes NVENC, and the next encoder if it does not open. | `a_start_plans_on_the_encoder_that_opens` | NVENC itself: only tests run by hand use it, and they were not run |
| Each container | MP4, Classic MP4, MOV, MKV and WebM are written and read back. One that cannot hold the picture or the sound is refused by name, before a file is created. | `each_recording_container_records_the_picture_and_reads_back`, `each_recording_container_is_written_on_the_program_and_reads_back`, `a_container_that_does_not_take_the_program_codec_is_refused_by_name`, `webm_refuses_aac_sound_by_name_before_any_file_is_created` | |
| The recordings folder cannot be used | Nothing starts. The reason is said, in French too, with a link to the settings. | `a_recording_refused_by_its_folder_says_why_in_french`, `a_start_that_failed_on_the_folder_links_to_the_recording_settings` | |
| Timer and pause | The timer stops with the pause, which is cut from the file. | `a_running_recording_shows_its_time_and_stops`, `the_timer_pauses_then_resumes_the_recording`, `a_recording_on_the_canvas_gets_its_frames_and_leaves_its_pause_out` | |
| Markers | Not in the app. | | |
| Screenshot | Saved as PNG in the recordings folder. Refused when the disk is nearly full. | `a_screenshot_lands_in_the_recordings_folder_as_png`, `a_screenshot_is_refused_when_it_would_eat_into_the_headroom` | |
| Replay buffer | Fills while a recording runs with an H.264 encoder, and is saved beside it. | `the_replay_rides_on_a_recording_and_is_saved_after_it`, `the_replay_says_when_a_recording_does_not_fill_it` | |
| The disk fills up | Says the space is low, then stops with the file finished, and notifies. | `low_space_is_said_under_record_and_a_full_disk_stops_it`, `a_full_volume_on_the_program_gives_the_reserve_back_and_the_watch_stops_it` | A real full disk |
| The folder or its drive disappears, or the encoder fails | The recording stops, keeps what was written, and a notification says why, once, even with the window minimised. | `a_recording_that_ends_on_its_own_is_told_once_with_its_reason`, `a_recording_of_both_canvases_that_ends_is_told_once`, `a_recording_whose_file_cannot_be_written_stops_on_its_own_and_says_why`, `an_unplugged_drive_keeps_every_fragment_written_before` | A real drive pulled out |
| The source window closes, or a source cannot be drawn | The recording goes on without that source, and the count of sources not drawn is said. | `a_source_that_cannot_be_drawn_is_said_and_the_canvas_keeps_its_pace`, `a_closed_source_and_a_refusal_are_not_opened_again` | A real window |
| The display is unplugged | In a scene, it is said to be gone and the recording goes on; Reconnect opens it again once it is plugged back. Recorded without a scene, the recording stops as above. | `the_watch_reports_a_detached_display_once`, `a_closed_source_and_a_refusal_are_not_opened_again`, `a_reconnect_reopens_the_asked_source_while_the_canvas_runs`, `a_recording_whose_program_ends_stops_on_its_own_and_says_why` | A real unplugged display while recording |
| Sleep and wake | The app keeps the computer from going to sleep by itself while it records. It does nothing for a sleep the user asks for: by its code, the file holds a still picture as long as the sleep. | | The sleep, the wake and the file |

### After Stop

| Step | What the app does | Test | Not verified |
| --- | --- | --- | --- |
| Stop | Closes the file, names it, and offers Show in folder. | `a_recording_starts_reports_its_time_and_stops_into_the_last_file`, `a_stopped_recording_can_be_shown_in_its_folder_until_the_next_start` | |
| In the library | Lists the file with its age, duration, size and format. | `the_library_lists_the_recordings_folder_without_writing`, `a_row_says_when_how_long_how_large_and_which_container` | |
| Open or rename it | Not in the library: Show in folder opens the file manager. | `show_in_folder_opens_the_saved_file_when_it_is_there` | |
| Move, rename or delete it in the file manager | The next launch says nothing of it. | `finished_recordings_moved_or_deleted_by_the_user_are_not_told_at_the_next_launch` | |
| Delete it in the library | Asks first, then moves it to the Recycle Bin with its journal. | `delete_asks_first_and_escape_or_keep_keeps_the_file`, `a_deleted_recording_goes_to_the_bin_with_its_journal_and_marker_only` | The real Recycle Bin |
| Quit during a recording | Closes without asking and finishes the file first. | `closing_the_window_waits_for_a_start_then_stops_the_recording`, `a_recording_still_running_at_exit_ends_with_its_tracks_before_the_engine_stops` | |
| Next launch after a crash | Scans the folder in the background and offers to repair what was cut short. What it finds is said in French too, but for the sentences on fragments left out of the middle of a file, still in English. | `found_recordings_are_listed_with_their_state`, `an_interrupted_recording_is_repaired_to_a_partial_copy`, `what_the_recovery_report_finds_is_said_in_french` | A real power cut |

## Streaming: from a stream key to a finished stream on two platforms

Read at the code on 2026-12-23, for Windows. "What the app does" is what
the code does; the tests named run on loopback servers, fakes and WARP. No
row was seen on a real platform, with a real account, or in a window on a
desktop.

| Step | What the app does | The test that shows it | Not verified |
| --- | --- | --- | --- |
| Add Twitch, YouTube or Kick with a key | Settings > Destinations asks for a channel name and the key, and proposes the platform's documented servers. The key goes to the credential store, never to the file. | `keys_are_required_on_catalog_platforms_when_adding`, `protocols_come_from_the_documented_endpoints`, `an_added_destination_is_saved_with_its_key_off_the_ui_thread`, `the_file_never_holds_a_stream_key_written_through_the_service` | That the documented servers still answer |
| Add a custom server (RTMP, RTMPS, SRT, WHIP) | The address is checked as it is typed: scheme, port, no key inside. SRT asks for a passphrase, WHIP needs `https`. | `each_protocol_accepts_its_own_scheme`, `srt_needs_a_port`, `whip_requires_https`, `secrets_are_kept_out_of_addresses`, `the_passphrase_never_reaches_the_model_its_errors_or_their_debug_output` | |
| Before Go Live | With no channel on, Go Live says to turn one on. It warns once when the upload is too small, and shows what the platforms say about streaming together without stopping the start. | `go_live_does_nothing_with_every_channel_off`, `the_check_sums_every_channel_and_warns_past_the_entered_upload_less_its_margin`, `no_rule_of_a_platform_stops_a_start` | A measured upload on a real line |
| Go Live, no recording | One encode is sent to every channel that is on. Each row shows its own state. | `going_live_streams_to_every_enabled_destination_until_stopped`, `one_stream_reaches_a_healthy_destination_whatever_the_others_do`, `each_channel_draws_its_stream_status_and_the_bar_sums_them_up` | |
| Go Live while recording | The stream joins the recording's encoder; stopping one keeps the other. An encoder that cannot change its rate gives the recording one of its own. A paused recording must be resumed first, and Go Live says so. | `a_stream_joining_a_recording_sends_the_files_packets_and_stopping_it_keeps_the_recording`, `a_fixed_rate_encoder_gives_the_recording_an_encoder_of_its_own`, `going_live_while_the_recording_is_paused_says_to_resume_first` | |
| Without an NVIDIA card, and with one | NVENC first, then Media Foundation H.264, then AV1 in software, which only a custom server takes. | `record_and_go_live_share_a_media_foundation_encoder`, `record_and_go_live_go_on_when_the_cards_encoder_does_not_open`, `av1_goes_only_to_a_custom_server` | NVENC and the hardware encoders of AMD and Intel: these tests use WARP and fakes |
| A WHIP channel turned on while recording | It goes live with its Opus sound, from an encoder of its own, and the recording goes on. If that encoder does not open, this channel fails alone. For that whole stream, no channel can be given a delay or the emergency action once it runs; both are refused in words. If a delay is set before Go Live, the channel still fails with "Codec not accepted" until the recording stops. | `a_whip_destination_turned_on_during_a_recording_gets_a_pipeline_with_its_sound`, `a_whip_channel_turned_on_during_a_recording_goes_live_with_its_sound`, `a_whip_destination_whose_own_encoder_does_not_open_fails_alone`, `one_channel_beside_the_program_keeps_the_whole_stream_from_a_delay` | The case with a delay set (read in the code only); the cost of the second encoder |
| A wrong key | The channel fails alone and is not tried again. Its row says so; under the row, why and what to do. The others stay live. | `a_rejected_publish_fails_without_retrying`, `an_unknown_stream_id_is_refused_for_good`, `each_channel_draws_its_stream_status_and_the_bar_sums_them_up`, `every_failure_says_what_to_do_in_each_language` | How each platform answers a wrong key: some close the connection without a word, which reads as "Connection lost" after about ten tries |
| A server that is closed | Tried again, waiting longer each time, then failed with a Retry on its row. | `one_refusing_and_one_live_destination_then_a_stop_that_drains`, `refused_connections_back_off_with_exact_jitter_then_fail`, `a_retry_connects_only_the_failed_channel_and_stops_nothing` | |
| A certificate that is refused | Failed at once, never sent in the clear, never tried again on its own. | `a_server_of_another_authority_is_rejected`, `a_certificate_that_no_longer_verifies_on_the_way_back_fails_at_once`, `a_certificate_nobody_vouches_for_is_refused_for_good` | |
| Every channel fails | The stream ends on its own after a minute and says why; a recording goes on. | `a_stream_whose_every_channel_failed_ends_and_the_recording_goes_on` | |
| The network slows down | The slow channel drops pictures and reads Congested; the others and the recording lose nothing. | `a_stalled_channel_reads_congested_while_the_others_and_the_recording_keep_every_frame`, `a_throttled_destination_never_costs_the_recording_or_the_healthy_one_a_frame` | A real slow line |
| The network drops and comes back | The channel reconnects and starts again at a keyframe. A notification says it dropped, or that it gave up and what to do. | `a_lost_rtmps_connection_comes_back_verified_and_resumes_at_a_keyframe`, `the_service_connects_again_after_the_server_hangs_up`, `drops_of_one_kind_are_said_together` | The system's own notification |
| Stop and start one channel | Its switch, in Channels or in Settings > Destinations, stops or starts it alone. | `one_destination_unpublishes_and_publishes_again_while_the_other_stays_live`, `a_channel_switched_while_live_stops_and_starts_alone`, `a_destination_switched_or_removed_in_settings_leaves_the_air_alone` | |
| Remove a channel that is live | It leaves the air once it is removed. If it cannot be stopped, the page says so. | `a_destination_switched_or_removed_in_settings_leaves_the_air_alone`, `a_removed_destination_that_stays_on_the_air_is_said_above_the_list` | |
| Add a channel during the stream | It is saved and joins at the next Go Live. The page says so when it is added, and the panel when it is switched on. | `a_channel_the_stream_was_not_started_for_joins_at_the_next_go_live`, `a_channel_the_stream_cannot_take_says_why_when_it_is_switched_on`, `a_destination_added_while_live_says_when_it_joins` | |
| Raise and lower the Instant Delay | On the same connection. A large drop asks first. Refused in words for the whole stream when one channel streams another canvas, or from an encoder of its own. | `a_delay_is_taken_raised_lowered_and_let_go_on_one_rtmp_connection`, `a_large_drop_while_live_asks_first_and_changes_nothing_meanwhile`, `a_large_drop_asks_first_and_keep_sends_nothing` | |
| The emergency action | Everything is held back until a delay is set. If it cannot store anything, it says so and does not show as on. Refused for the same streams as a delay raised while live. | `emergency_protection_holds_a_live_stream_back_until_a_delay_is_set`, `emergency_protection_that_cannot_store_anything_says_so_and_is_not_shown_on` | |
| Chat and alerts while live | Chats are joined when the chat opens. Twitch is joined with the account connected to the channel, or without one. Alerts are drawn in the scenes. | `startup_contacts_no_chat_server_and_opening_the_chat_does`, `the_enabled_twitch_destination_is_joined_read_and_left`, `subscriptions_raids_and_cheers_are_alerts` | Any chat of a real platform |
| End Live | Each channel sends what is queued and says goodbye to its server. | `a_graceful_stop_sends_what_is_queued_then_unpublishes`, `go_live_starts_the_stream_then_ends_it` | |
| End Live with a delay | It ends now, so viewers miss what they had not seen. The delay's menu can play it out first, or save it. | `end_stream_cuts_short_a_stream_that_plays_out_and_a_delay_being_built`, `finishing_a_delayed_stream_plays_out_what_waits_then_ends_on_its_own`, `only_a_delayed_stream_offers_how_the_delay_goes_down_and_how_it_stops` | |
| Quit during a stream | Closing the window asks nothing. The stream is ended, then the recording's file is finished. | `the_exit_runs_its_four_phases_in_order_past_a_stream_that_hangs` | The closing of a real window |
| The next launch | The channels and their switches are back; the keys are read when a stream starts. | `destinations_round_trip_in_order_with_the_same_profile`, `a_failed_channel_starts_again_with_its_key_read_again` | The keys kept by the Windows credential store across two launches |
| Keys and passphrases | Logs, errors and debug text name the server and nothing after it. The events of the SRT and WebRTC crates are left out of the log. | `nothing_shows_the_key_or_the_path`, `the_calls_over_srt_and_whip_log_no_key_passphrase_or_path`, `the_log_never_holds_what_the_protocol_crates_say`, `debug_output_never_shows_a_key` | |
