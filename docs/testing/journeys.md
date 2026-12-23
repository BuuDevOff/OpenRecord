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
| A channel whose canvas is turned off | It fails alone. What to do names the server, the key and the canvas. Turned on again, Retry says that the channel joins at the next Go Live. | `a_channel_whose_canvas_is_off_is_never_retried_onto_the_program`, `every_failure_says_what_to_do_in_each_language`, `a_retry_the_stream_refuses_says_why_until_the_next_press` | |
| A channel switched off or removed while the stream starts | It is stopped as soon as the stream runs; the others go on. | `a_channel_switched_off_or_removed_while_the_stream_starts_leaves_the_air`, `a_channel_switched_off_while_the_stream_starts_is_stopped_too` | |
| Switches while a relay is on | The stream is one connection to the relay. A switch is saved, and the app says to turn the channel on or off at the relay. | `a_relayed_stream_shows_none_of_the_canvases_before_it` | A real relay |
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

## Chat and alerts

A streamer who works with their chat, followed in the code on 2026-12-23.
The tests run on loopback servers and fakes. No row was seen with a real
account, on a real platform or in a window on a desktop.

| Step | What the app does | Test | Not verified |
| --- | --- | --- | --- |
| Open the chat | Nothing is joined at launch. The first opening joins the chat of each Twitch, YouTube and Kick channel that is on; opening again joins the new ones only, and leaves those turned off. | `startup_contacts_no_chat_server_and_opening_the_chat_does`, `nothing_is_joined_until_the_chat_is_opened`, `a_destination_turned_off_has_its_chat_left_at_the_next_opening` | |
| Without a linked account | Twitch is read anonymously and marked read only. YouTube and Kick ask for a sign-in in Settings > Accounts. | `reads_messages_and_moderation_anonymously_over_tls`, `a_youtube_chat_needs_an_account_and_is_read_only_with_the_reading_scope`, `a_platform_whose_chat_needs_an_account_is_there_once_its_sign_in_is_set_up` | A default install has no sign-in set up for any platform |
| With one | Twitch and YouTube are read and written to; YouTube waits for the live stream, and the panel says so. Kick is written to, not read: the panel says that too. | `a_linked_account_writes_and_sees_its_own_message`, `a_youtube_chat_waits_for_the_stream_and_renews_a_refused_token`, `a_message_is_written_to_a_kick_chat_and_shown` | How long YouTube's daily quota lasts: a long stream may use it up, and the panel then says why the chat stopped |
| A channel name with a mistake | The chat is listed with the reason and where to correct it. | `a_channel_name_the_provider_refuses_is_said_until_it_is_corrected` | |
| Several chats | One list, in the order of arrival, with the platform and the badges on each message. Filters by platform, user, words and links. | `two_providers_merge_into_one_history_and_their_deletions_apply`, `messages_of_every_platform_are_listed_with_a_removed_one_said_removed`, `the_user_and_link_filters_apply_to_the_view` | |
| Emotes and avatars | Their names until the user turns the pictures on. No picture is asked for before that. | `no_picture_is_read_until_the_user_turns_pictures_on`, `pictures_are_read_and_drawn_only_once_turned_on` | The platforms' picture servers |
| Very long messages | They wrap inside the panel. In the widgets a message takes five rows at most, then an ellipsis; a long link is broken. | `a_very_long_message_stays_inside_the_panel`, `a_long_message_goes_on_under_its_author_and_pushes_older_ones_up`, `a_word_wider_than_a_row_is_broken_and_nothing_is_lost`, `a_hostile_message_stays_text` | The rows as drawn, by eye |
| Very fast messages | The list and the history are bounded: the oldest leave. | `messages_arriving_while_open_are_listed_and_the_list_is_bounded`, `the_history_is_bounded` | The frame rate with a chat of thousands a minute |
| Read back meanwhile | The rows being read stay where they are. A button says how many messages came and goes to the newest. | `what_is_read_back_stays_while_a_fast_chat_goes_on`, `new_messages_scroll_to_the_bottom_unless_the_list_was_scrolled_up` | |
| Write to one chat or to several | No channel is chosen at first. A message goes to those chosen, within the length and the pace the platform allows. | `new_targets_start_unselected`, `a_message_goes_to_the_chosen_channel_under_its_rate_limit`, `sending_goes_to_the_joined_chat_of_each_selected_target` | The real limits of each platform |
| One of them refuses | Its line says why, and that the others took the message. One refused after it left replaces "Sent". | `sending_reports_each_target_that_cannot_take_the_message`, `a_refused_message_and_a_lost_sign_in_are_said` | |
| Moderation | Open Record has no button to delete, time out or ban: that is done on the platform. What is removed there leaves the panel, the chat widget and the alerts, those waiting too; in the panel and the chat widget, only that channel's messages go. A whole chat cleared takes the alerts of the platform's other channels too. | `what_a_moderator_removes_leaves_the_alerts_and_the_platforms_other_chats`, `a_banned_viewers_alerts_end_and_wait_no_more`, `the_apps_chat_takes_back_an_alert_and_knows_a_lost_sign_in` | With an Instant Delay or a recording, what was already drawn stays in the picture |
| What must not be shown | The stream keys, and words shaped like a token, are masked in the alerts. Logs and errors hold sizes, never a message, a name or a token. | `known_secrets_never_reach_a_card`, `the_stream_keys_the_alerts_hide_are_read_when_the_chats_are_joined`, `debug_output_shows_no_content` | The chat widget does not mask: a key typed in the chat would be shown and sent |
| The chat in its own window | It leaves with a click and comes back with its messages. Opened again with the app, it joins nothing until asked. | `every_panel_leaves_on_a_click_and_comes_back_when_its_window_closes`, `a_pinned_chat_keeps_its_messages_through_its_window_and_comes_back_pinned`, `a_chat_window_opened_with_the_app_joins_nothing_until_asked` | A real second window |
| A chat that drops | It connects again by itself, waiting longer each time, and the panel says why. No message is shown twice. YouTube goes on from the page it was at. | `reconnects_after_the_connection_drops`, `a_message_given_again_is_shown_once_and_stays_removed`, `a_youtube_chat_read_again_after_a_failure_shows_each_message_once` | Twitch gives nothing back: what was written while the connection was down is missing |
| A chat that gives up | Its line says why, and **Try again** joins it again without closing the panel. | `a_chat_that_gave_up_says_why_and_is_joined_at_the_next_opening` | |
| A sign-in that expires | It is renewed once. If that fails, Twitch is read without the account, its channel can no longer be written to, and the panel says to sign in again. | `a_refused_token_is_renewed_once_and_then_the_chat_is_read_anonymously`, `a_sign_in_that_works_again_after_a_reconnection_is_said`, `a_chat_whose_sign_in_stopped_working_takes_no_message_until_joined_anew` | A real token that expires |
| The chat widget and the alert widget in a scene | Their menus change each setting as one undo step, and say that the widget stays empty until the chat is opened. Previews, recording, stream and virtual camera draw the same. | `each_chat_widget_entry_changes_one_setting_as_one_undo_step`, `each_alert_widget_entry_changes_one_setting_as_one_undo_step`, `every_canvas_of_the_app_holds_the_chat_and_the_alerts_of_the_views` | |
| Test alerts | On the widget tested only. The menu says that a recording or a stream shows them. | `a_test_alert_reaches_the_widget_tested_only`, `a_test_alert_on_a_removed_widget_says_so` | |
| Alerts of subscriptions, gifts, raids and cheers | From Twitch. YouTube tells memberships, gifted ones, Super Chats and Super Stickers. | `subscriptions_raids_and_cheers_are_alerts`, `a_youtube_chat_is_read_page_after_page_with_its_alerts`, `the_first_alerts_of_a_stream_waited_for_are_told` | What the platforms really send: written from their documentation |
| Alerts of follows, of tips and of Kick | None. Twitch tells follows through another connection, not made yet. Kick tells its events to a public server only, which a desktop app is not. Tips of other services are not read. The widget's menu says so for follows and Kick. | `a_new_alert_widget_shows_its_settings_kinds_and_tests` | |
| A burst of a hundred | One alert at a time, at the pace set. Follows waiting become one alert and a viewer's gifts add up. Fifty wait at most; the next ones are not shown. | `a_burst_of_follows_becomes_one_alert`, `one_viewers_gifts_add_up`, `a_full_queue_drops_new_alerts_but_makes_room_from_tests` | Nothing in the window says that alerts were left out |
| An alert during a scene without the widget | It is not kept for later: only a widget being drawn takes one. | `only_a_widget_being_drawn_takes_a_platforms_alert`, `a_widget_comes_back_with_no_alert_from_before` | |
| Background notices | None for the chat or an alert: system notices are about recordings, streams, storage, recovery, replays and sound. | None | |
| Instant Delay | The widgets are drawn in the picture, so they are delayed with it. The panel and the viewers' chat are live: viewers write about what they see, which is older than what the streamer sees. Nothing in the chat panel says so. | None: read in the code | |
| Stop, then the next stream | The chats do not follow the stream: they stay joined and go on. YouTube says it is waiting for the live stream, then joins the next one and tells its first alerts. | `a_youtube_chat_waits_for_the_stream_and_renews_a_refused_token`, `the_first_alerts_of_a_stream_waited_for_are_told` | Two real streams in a row |

## Instant Delay: a player who hides their game from people who watch to cheat

From the first look at the feature to the launch after a crash, on two
channels: a custom server and a public platform. Read at the code on
2026-12-23. The channels were fakes or servers on the same computer: no
real platform, graphics card encoder, camera or microphone was used and no
window was opened. "Early" means captured after the delay was turned on
and younger than it.

### Before the match

| Step | What the app does | Test | Not verified |
| --- | --- | --- | --- |
| Find it | A control beside Go Live says "Delay off". Its menu lists the delays, Return to live and Emergency protection. The rest is on the Instant Delay page of Settings. | `the_control_says_the_delay_in_words_beside_go_live`, `a_click_opens_the_presets_and_one_is_applied`, `a_screen_reader_reads_the_control_and_every_entry_of_its_menu`, `the_bar_fits_the_control_from_960_px_and_leaves_it_out_below` | That a new user understands it. Below 960 px the bar has no control: the page and the shortcuts remain |
| Choose a length | In seconds or in minutes. A wrong entry says why and saves nothing. The control then says "Ready", never "Protected". | `typing_in_one_field_fills_the_other_and_enter_saves`, `an_entry_that_is_not_a_delay_says_why_and_saves_nothing`, `a_set_delay_is_saved_armed_for_the_next_stream_and_read_as_ready_never_protected` | |
| Choose a profile | Each profile shows what viewers will see. The competitive one lets no source be kept live. | `each_profile_shows_what_it_plays_and_nothing_is_saved_by_looking`, `the_competitive_profile_offers_no_source_to_keep_live` | |
| Protect every public platform | Competitive Protection raises each public channel to its minimum. A custom server is left out unless the user includes it. A public channel the user leaves below the minimum is warned about. | `catalog_platforms_are_public_and_the_custom_server_exempt`, `competitive_protection_delays_the_public_channel_and_leaves_the_custom_server_live`, `the_users_word_on_a_destination_goes_before_its_platforms`, `a_public_channel_allowed_below_the_minimum_is_warned_about_in_words` | A custom server that relays to a public platform: the app cannot know, the user must include it |
| Two canvases | With a delay set before Go Live, every channel streams the program's canvas, and the page says which are moved. When one channel already streams another canvas, a delay asked in the middle is refused in words, and so is the emergency. | `with_a_delay_set_every_destination_streams_the_delayed_program`, `a_channel_of_another_canvas_than_the_program_s_is_moved_by_a_delay`, `one_channel_beside_the_program_keeps_the_whole_stream_from_a_delay` | |

### Live

| Step | What the app does | Test | Not verified |
| --- | --- | --- | --- |
| Go Live with a delay | Nothing captured is seen before the delay has passed. | `a_delay_set_in_the_app_holds_back_what_its_go_live_streams`, `pictures_decoded_at_the_receivers_are_never_younger_than_their_delay`, `a_delayed_go_live_sends_stored_frames_no_newer_than_the_delay_over_rtmp` | A real platform; viewers see it later still, by the platform's own latency |
| Go live without a delay, then turn it on | On the same connection. What was captured before is public already. What was captured since waits. | `a_stream_without_a_delay_is_live_at_once_and_takes_one_while_it_runs`, `a_delay_is_taken_raised_lowered_and_let_go_on_one_rtmp_connection` | What was queued for a slow connection when the delay was turned on still leaves: it was captured before |
| While the delay fills | Viewers see what was already seen again, the user's clip, the chosen scene, or the slate. With none of them, nothing is sent. The control says "Building", never "Protected". | `a_raise_while_live_fills_with_what_was_seen_and_goes_on_where_it_stopped`, `the_users_clip_fills_a_delay_being_built_from_when_it_is_ready`, `a_stream_whose_delay_builds_shows_the_slate_or_the_chosen_scene`, `the_slate_plays_while_a_delay_is_built_and_no_content_may`, `a_delay_only_asked_for_never_reads_as_protected` | |
| What a replay may show | Nothing from before the stream, nothing early, and no moment marked "Never replay". | `a_replay_never_shows_what_was_captured_before_the_stream_started`, `a_moment_marked_never_to_be_replayed_is_not_replayed_in_any_profile` | |
| Whatever is done next | On two channels, with the picture and the sound: a delay turned on, raised and lowered, both connections lost, a channel stopped and started again, an emergency, a return to live, a new delay and a finish. No picture and no sound leaves early. | `nothing_captured_since_the_delay_leaves_early_whatever_the_user_does_next`, `no_packet_newer_than_the_protection_allows_ever_leaves` | Fake encoders and connections; the tests over RTMP follow shorter paths |
| Raise it | On the same connection. If the disk has no room, it is refused in words and the delay in force goes on. | `the_delay_is_raised_lowered_and_taken_off_on_the_same_connection`, `a_delay_raised_while_live_moves_to_a_larger_ring_file_and_loses_nothing`, `a_raise_the_disk_cannot_hold_is_refused_in_words_and_the_delay_goes_on` | |
| Lower it, little by little or at once | A large drop asks first, from the keyboard too. What a skip jumps over is not shown, and can be saved. | `a_gradual_decrease_drops_the_end_of_groups_until_the_delay_is_reached`, `a_skip_to_a_shorter_delay_lands_within_one_gop_and_gives_what_it_jumped_over`, `a_large_drop_asks_first_and_keep_sends_nothing`, `a_large_drop_pressed_in_the_background_is_asked_never_confirmed` | |
| Return to live | The protection ends and the stream goes on. With one delay per channel, by the code the menu cannot set a delay again after it: that is refused in words until the emergency is used, which holds back until a delay is chosen. | `a_return_to_live_ends_the_protection_and_the_stream_goes_on`, `a_delay_for_all_is_refused_in_words_while_each_destination_has_its_own` | A delay set again after it, with one delay per channel |
| Emergency protection, from the menu or by its shortcut | Nothing captured from then on leaves, however old, until the next delay or a return to live. The control says "Emergency: held back". The shortcut works from the game, and a refusal waits in the menu. | `nothing_captured_after_the_command_leaves_until_a_delay_is_set`, `emergency_protection_holds_a_live_stream_back_until_a_delay_is_set`, `emergency_protection_and_a_raise_reach_the_delay_from_the_background`, `a_refusal_pressed_in_the_background_waits_in_the_menu_in_words` | The shortcut in a real game |
| The emergency when something is wrong | A full disk for the saved delay, a raise that failed or settings that cannot be read do not refuse it. With no room at all, it says so and does not show as on. | `a_saved_delay_the_disk_cannot_hold_does_not_refuse_the_emergency`, `a_raise_that_found_no_storage_does_not_refuse_the_emergency`, `settings_that_cannot_be_read_do_not_refuse_the_emergency`, `emergency_protection_that_cannot_store_anything_says_so_and_is_not_shown_on` | |
| A channel stopped and started again during the emergency | It stays held back. | `a_channel_started_again_during_an_emergency_is_held_back_too`, `a_channel_that_finished_during_an_emergency_is_held_back_when_started_again` | |
| A connection drops and comes back | The channel resumes at the same delay, never closer to live. | `a_delayed_go_live_never_sends_a_frame_early_across_a_reconnect_and_an_encoder_restart`, `reconnections_resume_at_a_stored_keyframe_and_never_add_up_to_a_longer_delay` | A real network failure |
| Stop a channel and start it again, or add or remove one | It gets only content the delay old. The others go on. | `a_channel_stopped_and_started_again_while_delayed_gets_only_content_the_delay_old`, `a_channel_added_after_one_was_removed_is_covered_as_its_platform_says`, `removing_a_destination_lets_go_of_its_retention` | |
| Record during the delay | The recording is not delayed, and starting or stopping it does not disturb the delay. | `a_recording_during_the_delay_is_not_delayed_and_does_not_disturb_it`, `the_recording_s_own_tracks_never_reach_a_channel` | The finished file: the test counts frames |
| Change scene, studio mode, the virtual camera | By the code, all of them act on the program before it is stored: a new scene is seen after the delay. The virtual camera shows the program live, so a call that uses it is not delayed. | | All three during a delay |
| The numbers shown | The control gives the delay in force, and the target when they differ. It says "Partly protected" while a channel is live. | `every_lane_waits_for_the_delay_then_gets_only_content_at_least_the_delay_old`, `each_destination_plays_its_own_delay_and_one_allowed_below_the_minimum_is_warned_about`, `every_state_reads_in_words_in_english`, `every_state_reads_in_words_in_french`, `a_stream_one_channel_of_which_is_live_reads_as_protected_in_part` | The delay in force of one channel is not shown, only how many are live, below the minimum or suspended |

### When something fails, and the end

| Step | What the app does | Test | Not verified |
| --- | --- | --- | --- |
| No room for the delay's file at Go Live | Go Live is refused in words, before anything connects. | `a_delay_the_disk_cannot_hold_refuses_go_live_before_anything_connects`, `a_delay_the_free_space_cannot_hold_is_refused_in_words_without_a_path` | |
| The disk fills up or slows down during the stream | Viewers see again what was seen, or the slate. The delay never gets shorter. | `a_full_disk_marks_what_it_lost_and_the_output_falls_back_then_resumes`, `slow_reads_delay_the_output_further_and_never_shorten_the_delay`, `reads_slower_than_the_stream_fall_back_and_never_shorten_the_delay`, `a_store_that_stops_answering_sends_nothing_captured_since` | A real full or slow disk |
| The disk is lost for good | Viewers see the slate until the stream ends. The control says "Degraded: no storage", but not that ending the stream is the way out. | `a_removed_disk_falls_back_for_good`, `a_failed_medium_marks_the_storage_failed_and_plays_the_slate` | A return to live does not bring the picture back either: seen once by hand, no test keeps it |
| Nothing is left to play | The channel is suspended rather than sent anything early. The menu counts such channels and says to end Live and go live again. | `a_fault_with_nothing_to_play_fails_and_only_a_stop_leaves`, `the_menu_counts_public_channels_below_the_minimum_and_suspended_ones_in_words` | |
| Play what waits, then stop | Shows the time left, plays up to the moment it was asked and nothing after, then ends. One channel can do it alone. | `finishing_a_delayed_stream_plays_out_what_waits_then_ends_on_its_own`, `a_stream_that_plays_out_says_the_time_left`, `one_channel_finishes_alone_while_the_others_stream_on`, `a_delayed_stream_that_finishes_sends_its_last_frame_and_nothing_captured_after` | |
| Emergency protection while it plays out | The stream ends at once, and what waited is not shown. | `emergency_protection_ends_at_once_a_stream_that_plays_out`, `a_command_while_the_output_finishes_stops_it_with_nothing_more_shown` | |
| Stop now and save what waits | The stream ends, and what waited is written to a file on the computer. | `what_is_left_when_the_stream_stops_is_handed_over_and_stays_readable`, `a_clip_is_written_off_the_caller_s_thread_and_the_window_is_told` | |
| End Live | It ends now, and what waited is dropped. | `end_stream_cuts_short_a_stream_that_plays_out_and_a_delay_being_built` | |
| A crash, then the next launch | What waited is lost to viewers. The temporary file left behind is deleted at the next launch, which starts no delay by itself. The file is not encrypted: until then, someone with access to the disk could read it. | `the_composition_uses_no_thread_file_or_store_at_start_up_and_clears_a_crash_ring`, `start_up_removes_rings_a_crash_left_in_every_folder_given`, `the_ring_file_stays_out_of_the_recordings_and_the_crash_reports` | A real crash |

## Building scenes

Someone who builds their scenes from an empty app. Read at the code on
2026-12-23: no window was opened and no real display, window, game, camera
or hardware GPU was used. The tests of this journey's own changes were run;
the others named here were found in the code and not all run again.

### The first scene and its sources

| Step | What the app does | Test | Not verified |
| --- | --- | --- | --- |
| Add the first scene | It gets a free name, becomes the active one and opens the field of its name. Outside studio mode the active scene is on air at once, here and at every later choice. | `scenes_get_default_names_and_names_stay_unique`, `the_scene_list_is_walked_renamed_moved_and_edited_from_the_keyboard_alone` | |
| Add a source of each kind | The Add menu lists every kind and the other scenes, and names why one cannot be nested. A kind with something to choose opens its menu by itself, a text or a network stream the field to type in; Escape leaves the source as it is. A color, a chat widget and an alert widget show something at once. | `the_add_menu_lists_every_kind_and_blocks_cycles`, `a_source_with_nothing_chosen_opens_its_menu_or_its_field_once_added`, `a_text_is_typed_as_soon_as_it_is_added`, `a_source_is_added_hidden_locked_and_moved_from_the_keyboard_alone` | How the menu that opens by itself feels |
| A window that closes and comes back | The source is lost, says so and offers Reconnect; it does not come back by itself. A window reopened is found by its program and its title. | `the_menu_of_a_lost_source_offers_reconnect_when_the_build_can`, `a_reconnect_reopens_the_asked_capture_and_leaves_the_others_open`, `a_window_reopened_under_a_new_handle_is_found_by_its_identity_and_title` | A real window closed and opened again |
| A full-screen game | Follows the program that covers a display, and shows nothing once it closes. | `the_full_screen_game_opens_as_a_window_source_with_consent`, `a_game_that_closed_leaves_nothing_on_air_until_the_next_one` | A real game |
| A web page | Its address is typed on the row, and only its site is shown; a local page is chosen in a dialog. | `an_address_is_typed_on_the_row_and_only_its_site_is_shown`, `a_local_page_is_chosen_and_an_empty_address_leaves_it` | A real overlay |
| An image | Chosen in a dialog. A file that is not an image is refused, without its name in the reason. | `image_color_and_other_sources_offer_their_own_settings`, `what_is_not_an_image_is_refused_without_naming_the_file` | |
| A text | Edited in place; a text too long keeps the field open and says why. | `the_text_is_edited_in_place_with_written_line_breaks`, `a_text_past_the_limit_keeps_the_field_open_and_escape_keeps_the_text` | |
| A slideshow, a video, a playlist | Chosen in a dialog, each choice one undo step. A video without sound says so. | `each_menu_entry_changes_one_setting_as_one_undo_step`, `the_dialog_chooses_the_file_as_one_undo_step`, `videos_are_added_from_the_dialog_as_one_undo_step`, `a_silent_video_says_so_until_it_plays_another_file` | The system's own dialogs |

### Arranging

| Step | What the app does | Test | Not verified |
| --- | --- | --- | --- |
| Move and snap | A drag, of one item or of all those selected, snaps to the canvas, the other items and the safe areas shown, with guides. One undo step; Escape puts it back. | `a_move_snaps_to_the_canvas_centre_and_draws_its_guide`, `a_move_snaps_to_another_box_but_not_to_itself`, `a_press_on_one_of_several_selected_items_drags_all_of_them_as_one_entry`, `escape_puts_back_every_item_of_a_drag` | The gestures on a real screen |
| Scale and crop | A corner keeps the shape unless Shift is held; Alt crops the edge dragged. | `a_corner_keeps_the_aspect_ratio_unless_freed`, `a_crop_takes_the_edge_under_the_handle` | |
| Rotate | The knob turns the item about its centre; Shift turns by steps. | `dragging_the_knob_turns_the_item_about_its_centre_as_one_entry`, `shift_turns_by_steps_and_escape_undoes_the_turn` | |
| Align | On the canvas for one item, with each other for several, in the transform editor. One undo step each. | `several_items_move_stretch_and_align_together_one_step_each`, `alignment_bounds_canvas_alignment_and_reset_are_presses` | |
| With the keyboard | The arrows move by one pixel, by ten with Shift; a held key is one undo step. Fit, reset, hide and lock have keys. | `arrow_keys_move_the_selected_item_by_one_pixel_and_shift_by_ten`, `a_held_arrow_key_is_one_undo_entry`, `the_item_keys_fit_reset_hide_and_lock_the_selected_item_from_the_canvas` | |
| Order, visibility, lock | From the rows, their menu and the keyboard. A locked item does not move. | `a_source_is_added_hidden_locked_and_moved_from_the_keyboard_alone`, `a_locked_item_refuses_transforms_but_undo_still_moves_it` | |
| Groups | Grouped and ungrouped in place. A group stretched unevenly cannot be ungrouped. | `ungrouping_keeps_every_item_in_place`, `an_unevenly_scaled_group_cannot_be_ungrouped` | |
| Nested scenes | A scene can be placed in another, never in itself, at most eight deep. | `nested_scenes_never_form_a_cycle`, `nesting_is_at_most_eight_levels_deep` | |

### Copying, filters, undo

| Step | What the app does | Test | Not verified |
| --- | --- | --- | --- |
| Copy an item to another scene | Copy in its menu, then Paste in the menu of a scene or under Add. The copy shows the same source, at the same place, with filters of its own. Several items or a group go together. What was copied and then removed says it is gone. The copy is forgotten when another collection opens. | `a_source_is_copied_to_another_scene_from_its_menu_and_undone`, `a_member_of_a_group_keeps_its_place_on_the_canvas_and_is_copied_once`, `a_scene_pasted_into_itself_is_refused_in_words` | |
| Copy filters | Copy filters, then Paste filters on another source: they replace its own, in order and with their switches, as one undo step. | `filters_are_copied_to_a_source_of_another_scene`, `filters_are_copied_in_order_with_their_switches_as_one_undo_step` | |
| Chroma key, colour, mask | Added, moved, switched and removed in the inspector, applied in the order listed. A mask that cannot be read leaves the source unmasked. | `adding_moving_switching_and_removing_filters_undo_one_by_one`, `chroma_key_matches_the_cpu_reference`, `image_mask_matches_the_cpu_reference_exactly`, `a_mask_image_that_cannot_be_read_leaves_the_layer_unmasked` | A real camera in front of a green screen |
| Rename | A scene and an item, in place. A scene name already taken is refused. An item keeps a name of its own. | `scenes_get_default_names_and_names_stay_unique`, `the_source_tree_is_walked_folded_renamed_and_edited_from_the_keyboard_alone` | |
| Duplicate | A duplicated item or scene shares its sources: a setting changed in one is changed in both. | `duplicating_an_item_places_the_copy_in_front_of_it`, `duplicating_a_scene_shares_its_sources_under_new_ids` | |
| Delete | Asks first. A source goes with its last item, and undo brings both back. | `the_scene_list_is_walked_renamed_moved_and_edited_from_the_keyboard_alone`, `the_source_tree_is_walked_folded_renamed_and_edited_from_the_keyboard_alone`, `a_shared_source_lives_until_its_last_item_goes`, `removing_a_scene_nested_twice_and_undoing_restores_both_places` | |
| Undo and redo | The last hundred edits, each named in the menu. Any sequence comes back exactly. The history ends when another collection opens. | `any_sequence_of_edits_undoes_and_redoes_exactly`, `the_history_keeps_the_last_hundred_entries`, `undo_and_redo_reach_a_rename_but_not_across_a_switch` | |

### Collections

| Step | What the app does | Test | Not verified |
| --- | --- | --- | --- |
| New, duplicate, rename, remove | A new one opens and asks for its name. Removing asks first and keeps the file aside. | `a_new_collection_opens_and_asks_for_its_name`, `duplicate_copies_the_open_collection_and_opens_the_copy`, `rename_takes_a_free_name_and_says_why_another_is_refused`, `remove_asks_first_then_opens_another_collection` | |
| Switch | Saves the open collection first. When that fails, nothing switches and nothing is lost. | `switching_saves_the_open_collection_and_swaps_the_other_in`, `a_failed_save_keeps_the_open_collection_and_its_history`, `edits_made_while_the_switch_saves_reach_the_collection_they_were_made_in` | |
| Export | Says the name of the file written. | `an_export_says_so_and_an_import_names_the_sources_whose_files_are_elsewhere` | |
| Import on another computer | Says how many scenes came, and names the sources whose files are not on this computer, to be chosen again in their menu. A file on a network drive given by its server is not looked for, and is not said to be missing. | `an_export_says_so_and_an_import_names_the_sources_whose_files_are_elsewhere`, `an_imported_collection_names_the_sources_whose_files_are_elsewhere`, `every_source_with_a_file_that_is_not_here_is_named_once`, `a_file_is_there_or_not_and_a_network_path_is_never_looked_for` | Displays, windows and cameras of another computer are not named: they show their status in the source list |
| Import from OBS Studio | Not in this build: a file that is not one of Open Record is refused and nothing is changed. | `refused_files_are_left_exactly_as_they_were` | A file written by a real OBS Studio |

### Studio mode, projectors, switching

| Step | What the app does | Test | Not verified |
| --- | --- | --- | --- |
| Prepare a scene off the air | A scene picked in studio mode goes to the Preview; Transition puts it on air. Leaving studio mode shows what is on air. | `the_shortcuts_run_studio_mode_on_both_canvases_and_open_nothing`, `leaving_studio_mode_shows_the_scene_on_air_and_the_prepared_one_can_be_picked` | |
| Transitions and a stinger | Drawn alike in the preview, the recording and the stream, and kept at the next start. A stinger whose folder is gone is said, and drawn as a cut. | `a_wipe_and_a_stinger_are_drawn_alike_everywhere_and_come_back_after_a_restart`, `a_stinger_whose_folder_is_gone_is_said_and_drawn_as_a_cut` | A stinger made with a real video tool |
| Projectors | Show the Program, the Preview or one scene on a display. Unplugging it closes them with a word. | `a_projector_draws_the_program_the_preview_or_its_scene`, `a_projector_plays_the_stinger_of_its_canvas`, `a_projector_closes_with_a_word_when_its_display_is_unplugged` | A real second display |
| Switch scenes from the keyboard while recording | "Show scene 1" to "Show scene 9" are on the Hotkeys page, without keys until given. Each shows the scene at its place in the list, or prepares it in studio mode, also in the background when switched on. The recording goes on. | `a_scene_shortcut_shows_the_scene_at_its_place_while_recording`, `a_scene_shortcut_prepares_the_preview_in_studio_mode`, `a_scene_shortcut_switched_on_works_from_the_background`, `a_scene_shortcut_saved_for_the_background_is_registered_at_start` | Keys registered with Windows; a game in front |
| Quit | The last edit is saved before the app closes. | `flush_saves_only_changes_and_retries_after_a_failure` | The exit itself, which has no test |

## After a crash

What is left when a recording ends badly, and the next launch. Read at the
code on 2026-12-23, for Windows. "Run" in the last column names what was
run for this table; the other tests were found in the code. No power cut,
no pulled drive, no full disk and no window were real.

| Step | What the app does | The test that shows it | Not verified |
| --- | --- | --- | --- |
| The app is killed | The file keeps every complete fragment, with all its sound tracks, and its journal stays beside it. At most the last moments are lost. | `a_killed_recording_process_keeps_its_journaled_fragments`, `a_killed_fragmented_mp4_recording_keeps_every_audio_track_in_sync`, `a_killed_matroska_recording_keeps_every_audio_track_in_sync` | |
| The computer loses power | What the disk had confirmed is kept. The report says which last part was not confirmed, and can copy the confirmed part only. | `a_power_cut_keeps_what_was_synced`, `only_the_confirmed_part_is_copied_when_asked` | A real power cut: the test simulates one from what was synced |
| The disk fills | Free space is watched; the reserve is given back and the file finished. Without it, every fragment before the full disk is kept. | `a_disk_full_before_a_read_sees_it_finishes_in_the_reserve`, `a_later_part_on_a_full_volume_gets_the_reserve_back_and_every_part_is_whole`, `a_full_disk_mid_fragment_keeps_every_fragment_before_it` | A real full disk |
| The drive is pulled out, or the encoder fails | The recording stops, on one canvas or two, and a notification says why, once. | `an_unplugged_drive_keeps_every_fragment_written_before`, `a_recording_that_ends_on_its_own_is_told_once_with_its_reason`, `a_recording_of_both_canvases_that_ends_is_told_once` | A real drive; the encoder of a real card |
| In each container | MP4, Classic MP4 and MOV are fragmented until Stop, so they are repaired as MP4 is. MKV and WebM are repaired too. | `an_interrupted_mp4_or_mov_recording_is_repaired_and_its_copy_finishes`, `matroska_recordings_cut_anywhere_are_repaired_into_whole_files`, `every_file_of_a_crash_is_repaired_with_its_tracks_and_its_sound_in_step` (run) | Repaired H.264, HEVC and VP9 files: the repair does not read the codec, and the tests write AV1. A repaired MOV is a fragmented file named `.mov`; not opened in an editor |
| Killed while Stop finishes a Classic MP4 or MOV | Every fragment can still be recovered. | `a_finish_cut_before_its_head_keeps_every_fragment_and_completes_when_run_again` | |
| The next launch | The folder is looked at in the background. A notice counts the recordings that need attention; Review lists each file, so each canvas and each part of a split has its row. | `the_startup_scan_runs_on_its_own_thread_with_nothing_in_progress`, `found_recordings_are_listed_with_their_state`, `every_file_of_a_crash_is_repaired_with_its_tracks_and_its_sound_in_step` (run) | The report in a real window |
| The drive of the folder is not connected at that launch | Says that the folder you chose was not found and to connect its drive. Check again then finds the recording. A default folder never made is not told. | `a_recording_on_a_drive_that_is_not_connected_is_found_once_it_is`, `a_chosen_folder_that_is_not_there_says_to_connect_its_drive` (both run) | A real drive |
| The file is open in another program | If it cannot be read, says so, never that it is lost; closed there, Check again finds it. If it can be read, it is repaired. | `a_recording_another_program_holds_is_repaired_once_it_is_closed`, `a_recording_that_could_not_be_read_is_not_said_to_be_lost` (both run) | A real player or antivirus |
| Repair | Writes a checked copy beside the recording and says how long it lasts and what is missing. The original is not touched. Without room, nothing is written and the space needed is said. | `an_interrupted_recording_is_repaired_to_a_partial_copy`, `a_cut_recording_is_copied_and_the_original_is_untouched`, `without_enough_free_space_nothing_is_created` | |
| The copy | ffprobe reads as long a picture as was said, both sound tracks, and the sound in step within 0.15 s at the end. Chapters and markers are not in the app. | `every_file_of_a_crash_is_repaired_with_its_tracks_and_its_sound_in_step` (run, with ffprobe) | Its pictures as seen: this test's are synthetic; `repaired_recordings_decode_and_their_originals_are_untouched` decodes a real AV1 one |
| The repair is interrupted | The original is not touched. The next repair of that recording removes what was left. | `an_interrupted_repair_is_cleaned_up_by_the_next_one`, `a_cancelled_repair_leaves_nothing_behind` | |
| Keep as is, or Hide | Keep checks a complete recording, then removes its journal only. Hide puts the notice away until the next launch, and nothing is changed. | `a_whole_recording_can_be_kept_as_it_is` | |
| Open the folder | Not in the report: the library lists the recording as interrupted, with Show in folder. | `show_in_folder_opens_the_saved_file_when_it_is_there` | |
| Remove the original | Only after a checked copy, and a question that says when the copy is shorter. If another program has the file open, nothing is removed, the report says to close it, and the same button works afterwards. | `a_discard_removes_the_journal_then_the_recording_and_keeps_the_copy`, `an_original_another_program_holds_stays_whole_and_goes_once_it_is_closed` (run) | |
| Moved or deleted by the user meanwhile | Says that it is no longer there; the others are still repaired. A finished recording that was moved is not told. | `a_recording_gone_since_the_launch_is_said_and_the_other_is_repaired` (run), `finished_recordings_moved_or_deleted_by_the_user_are_not_told_at_the_next_launch` | |
| In the library | The recording is marked as interrupted, and its copy is listed with its length, its tracks and where it comes from. | `a_whole_repaired_copy_is_listed_with_its_duration_tracks_and_source`, `the_app_s_library_does_not_read_the_media_of_an_interrupted_recording` | |
| A conversion was cut | The recording is whole. The name the copy had taken is not shown as a broken file. | `the_name_a_conversion_took_is_not_listed_as_an_unreadable_file` | What a killed conversion left is not removed |
| The replay buffer | It is in memory, so it is lost. A replay being saved has a journal and is offered for repair like a recording. | `a_save_killed_between_two_fragments_is_never_listed_as_finished` | |
| The Instant Delay's file | Removed at the next launch, in the default and the chosen folder. | `the_composition_uses_no_thread_file_or_store_at_start_up_and_clears_a_crash_ring`, `start_up_removes_rings_a_crash_left_in_every_folder_given` | |
| Settings, channels or audio damaged | The file is moved aside and kept, the defaults apply, and the window says what to set again. There is no backup to go back to. A write that was cut leaves the old file. | `a_settings_file_that_cannot_be_read_is_told_and_kept`, `a_failure_before_the_rename_keeps_the_original` | The notification in a real window |
| Scenes damaged | Another collection opens, or an empty one. The file is kept as it is, listed as one that cannot be read, and not repaired. On this commit only the log says why. | `opening_prefers_the_current_collection_and_skips_unreadable_ones`, `unreadable_files_are_listed_without_a_name_and_never_changed` | |
| An update that failed in the middle | A download that is cut or does not match is deleted and never started. A setup that ended early is told at the next launch. | `a_failed_download_starts_nothing_and_leaves_nothing`, `an_installer_that_does_not_match_its_checksum_is_deleted_and_not_started`, `an_installer_that_ended_early_is_said_at_the_next_start` | A real setup that fails |

## Plugins

First a user of plugins, then an author. Read at the code on 2026-12-23,
with no window opened, no public registry and no download: the packages,
the keys and the registry lists of the tests are made by the tests. The
plugins of the tests are the four templates, two components written by hand
and a program that misbehaves on request. No plugin made by anybody else was
ever installed.

### Finding, understanding, installing

| Step | What the app does | Test | Not verified |
| --- | --- | --- | --- |
| Find the page | Settings > Plugins; the Marketplace tab leads to it, from the keyboard too. | `the_marketplace_leads_to_the_plugins_page_from_the_keyboard`, `the_page_lists_each_installed_plugin` | The page as drawn |
| Nobody is trusted yet | Said before a file is picked, with the name of the file that lists the publishers, `plugin-trust.json`. It is written by hand: the app has no editor for it. | `a_user_who_trusts_no_publisher_is_told_before_picking`, `without_a_trusted_publisher_every_package_is_refused` | |
| A mistake in that file | Trusts nobody and says that the file cannot be read. | `a_trust_file_with_a_mistake_is_told_and_trusts_nobody`, `a_trust_file_that_cannot_be_read_is_said_as_such` | |
| Install from a file | An `.orplugin` file, or `openrecord-plugin.json` in a folder. Every file is checked and the plugin shown before anything is written. It is installed turned off. | `the_interface_installs_updates_and_goes_back_from_one_file`, `a_plugin_is_installed_only_after_it_is_shown_and_allowed`, `inspecting_a_package_writes_nothing_and_names_its_signer` | The system's file dialog |
| Unsigned, signed by a stranger, changed, for another system, withdrawn | Refused, each with its reason, in English and French. | `each_refused_package_is_said_with_its_reason_and_never_asked_about`, `each_refusal_has_its_own_reason_and_changes_nothing`, `every_refusal_has_its_reason` | |
| The file changes between the question and the answer | Not installed. | `a_file_changed_between_the_question_and_the_install_is_not_installed`, `a_package_that_is_no_longer_the_one_shown_is_not_installed` | |
| Install from the registry | The Marketplace reads the list of the registry the trust file names when the user presses Refresh, never before, and refuses a list that is old, expired or not signed by its key. The package goes through the same checks and the same question. | `the_marketplace_browses_the_registry_the_trust_file_names_and_nothing_connects`, `the_registry_is_browsed_downloaded_and_installed_through_its_port`, `an_old_expired_or_foreign_index_is_refused` | A registry over the Internet: there is none |
| What it may do | One line for each permission, the riskiest first. One that needs trust, and any program, needs a box ticked; the prompt says that a program is not in a sandbox. | `elevated_lines_come_first_and_keep_the_manifest_order`, `a_media_plugin_always_needs_the_check_box_and_the_warning`, `the_prompts_warning_and_box_are_in_the_catalog` | |
| Refuse one permission | Not possible: a plugin gets all it asks for or is not installed (ADR-0064). Closing the question installs nothing and turns nothing on. | `cancelling_the_dialog_or_the_question_installs_nothing`, `closing_the_prompt_turns_nothing_on`, `install_needs_every_grant_and_never_enables` | |
| It does what was not allowed | The call is refused and the plugin goes on. A component that imports more than its manifest asks for is not installed. On Windows a program writes in its own folder only, but can read what the user can and use the network. | `calls_without_their_capability_are_refused_and_the_plugin_keeps_running`, `a_package_whose_component_asks_for_more_than_its_manifest_is_refused`, `a_plugin_writes_in_its_own_folder_only_and_holds_no_privilege` | Linux and macOS, where a program has the user's rights |

### Using one

| Step | What the app does | Test | Not verified |
| --- | --- | --- | --- |
| Its picture in a scene | A Plugin source lists the installed plugins that provide a picture. It is asked for one at each frame and never waited for: the picture before stays. | `the_rail_lists_the_installed_plugins_and_shows_the_one_chosen`, `a_source_plugin_shows_its_pictures_while_it_is_on`, `a_plugin_is_asked_at_each_frame_and_its_picture_is_shown` | Hours of it in a real recording |
| Its sound | Added in Settings > Audio like any input, then mixed with the others. A block that is not there in time is silence, counted on the row. | `a_plugin_that_makes_sound_is_heard_in_the_mix_while_it_runs`, `a_plugin_is_added_from_the_page_which_says_how_it_goes`, `a_late_plugin_is_silence_that_is_counted` | Heard on real speakers |
| Its panel, its settings | Not in the app: a plugin has no panel and no settings page. It can show a notification, and keeps small values of its own. | `a_plugin_runs_only_once_turned_on_and_its_calls_reach_the_app` | |
| It processes the sound, or takes the stream | Not in the app: the mixer and Go Live offer no plugin, as Settings > Plugins says. | `the_audio_effect_example_halves_the_level`, `the_destination_example_receives_the_stream_it_is_handed` (the host alone) | |
| It is slow | Its sound has holes and its picture stays behind; nothing else waits. Without an answer for 2 seconds it is stopped. | `a_plugin_that_is_a_little_too_slow_is_heard_with_holes`, `a_plugin_as_fast_as_its_sound_gets_over_a_hiccup`, `a_plugin_that_answers_heartbeats_but_never_draws_is_unresponsive`, `code_that_never_returns_is_stopped_over_its_call_budget` | |
| It uses too much memory | Stopped at the limit of its manifest. | `a_running_plugin_over_its_memory_limit_is_stopped_as_a_crash_with_that_reason`, `a_component_past_its_memory_limit_is_stopped` | On Linux and macOS a program has no such limit |
| It floods Open Record | Stopped past 200 messages in a second; notifications past 10 in a minute are refused. | `a_plugin_flooding_the_host_goes_beyond_its_message_rate`, `a_flood_of_notifications_is_refused_beyond_the_minutes_quota` | |
| It crashes at its start | Turned off when it cannot start at launch, and the user is told why. | `a_plugin_that_cannot_start_at_launch_is_turned_off_and_told`, `a_plugin_turned_on_before_is_started_at_launch_and_a_failure_is_told` | |
| It crashes later | Its source goes empty, its input silent, and the window says so. It starts again after 1, 5 and 30 seconds; the fourth fault within 10 minutes turns it off. | `faults_restart_after_1_5_and_30_seconds_then_disable`, `a_plugin_that_keeps_stopping_is_turned_off_and_stays_off`, `a_plugin_that_stops_is_a_device_that_went`, `each_event_names_the_plugin_in_each_language` | A crash in the middle of a recording, in one test with the recorder: the scene and the mix that a recording takes are tested, not the file |

### Turning off, updating, removing, other computers

| Step | What the app does | Test | Not verified |
| --- | --- | --- | --- |
| Turn it off | Without a question. It is asked to stop, then killed after half a second. | `a_running_plugin_is_turned_off_without_a_prompt` | |
| Update to a version that asks for more | The new permissions are marked and asked again. | `a_running_plugin_is_updated_from_its_row_with_its_new_permissions_marked`, `an_update_that_adds_a_capability_needs_consent_for_it` | |
| Updates and withdrawals | Told from the last list read, when the user reads it. A withdrawn version that is on is turned off. | `the_interface_is_told_of_an_update_and_a_withdrawal_by_the_last_list_read`, `a_refresh_that_revokes_disables_the_plugin_and_an_old_index_is_refused` | |
| Go back | Asks first. The plugin stays off when the older version needs permissions that were not given. | `going_back_asks_first_and_says_when_the_plugin_stays_off`, `a_rollback_to_a_version_the_grants_do_not_cover_disables_the_plugin` | |
| Remove it | Asks first, stops it if it runs, and keeps the data it saved unless told. | `uninstalling_asks_first_and_keeps_the_data_unless_told`, `a_running_plugin_is_stopped_first_and_the_version_in_its_place_runs` | |
| A scene that uses one that was removed | The source and its place are kept. Its menu says that the chosen plugin is not installed. | `the_menu_marks_the_plugin_shown_and_says_what_is_missing`, `plugin_sources_round_trip_and_are_spelled_as_documented` | |
| A sound that uses one that was removed | The input is kept, silent, and its row says that no installed plugin provides it. | `an_input_says_where_its_plugin_stands_in_both_languages` | |
| Safe mode | Starts no plugin; those turned on start again at the next normal launch. | `safe_mode_starts_no_plugin_and_keeps_them_turned_on`, `a_safe_run_starts_no_plugin_and_a_normal_one_does` | |
| No settings folder, or a damaged list of plugins | The page says that plugins cannot be used. The damaged list is left as it is. | `without_a_config_directory_there_is_no_plugin_catalog`, `a_damaged_plugin_list_is_left_as_it_is_and_opens_no_catalog`, `a_plugins_folder_that_did_not_open_is_not_said_to_hold_no_plugin` | |

### Writing one

| Step | What happens | Test | Not verified |
| --- | --- | --- | --- |
| Start from a template, a program | Each template is packaged with the tool, signed, installed and run. | `the_source_example_draws_the_picture_of_the_time_asked_for`, `the_widget_example_shows_its_count_of_heartbeats`, `the_packaging_tool_makes_a_key_and_a_package_the_host_accepts` | A template copied out of the repository, which fetches the SDK from the Internet |
| Write a component | The published interface and the app agree on the examples. | `the_example_component_runs_and_remembers_across_launches`, `a_component_the_app_accepts_runs_in_a_host_made_from_the_published_interface` | A component made by a compiler: the examples are written by hand |
| Keep the key safe | Each template ignores the seed file in Git, and the tool never writes over one. | `every_template_keeps_the_signing_key_out_of_git` | |
| A mistake in the manifest | Refused by the tool before it writes anything, with the place of the field, never its content. | `every_field_has_its_type`, `every_required_field_is_required`, `fields_are_named_by_their_place`, `what_open_record_would_refuse_is_not_packaged` | |
| A component that is not one, or asks for too much | Refused by the tool. | `a_component_outside_its_permissions_or_the_world_is_refused`, `a_component_is_packaged_once_for_every_system` | |
| See what the plugin logs | Not in the app: there is no developer mode, and log lines are dropped. | | |
