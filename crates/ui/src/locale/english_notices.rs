//! The English table of system notifications (ADR-0247): what the system
//! shows of a background event while the window is not in front, and the
//! switch of the General page that turns them off.

use super::Key;

/// The keys of system notifications with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The notification centre (ADR-0206).
    (Key::NoticeCentre, "Notifications"),
    (Key::NoticeCentreOneNew, "Notifications, 1 new"),
    (Key::NoticeCentreManyNew, "Notifications, {count} new"),
    (
        Key::NoticeCentreOpens,
        "Opens the notifications of background events. {keys}.",
    ),
    (Key::NoticeHide, "Hide"),
    (Key::NoticeDismiss, "Dismiss"),
    (Key::NoticeCopyDetails, "Copy details"),
    (Key::NoticeCopied, "Copied"),
    (Key::NoticeClearAll, "Clear all"),
    (Key::NoticeCentreClose, "Close notifications"),
    (
        Key::NoticeCentreEmpty,
        "Nothing new. What happens in the background shows here.",
    ),
    // What the system shows. Fixed text: no file, folder, channel or
    // window is named, as it can show on the lock screen.
    (Key::SystemNoticeReplaySaved, "Replay saved"),
    (
        Key::SystemNoticeReplaySavedBody,
        "It is in the recordings folder.",
    ),
    (Key::SystemNoticeReplayFailed, "Replay not saved"),
    (
        Key::SystemNoticeReplayFailedBody,
        "Open Record says why in its window.",
    ),
    (Key::SystemNoticeRemuxDone, "Recording converted"),
    (
        Key::SystemNoticeRemuxDoneBody,
        "The converted copy is in the recordings library.",
    ),
    (Key::SystemNoticeRemuxFailed, "Recording not converted"),
    (
        Key::SystemNoticeRemuxFailedBody,
        "The recording is kept as it was. Convert it in the Library to see why.",
    ),
    (Key::SystemNoticeTitleNotSet, "Stream title not set"),
    (
        Key::SystemNoticeTitleNotSetBody,
        "The stream goes on. Connect the account again in Settings > Accounts, or set the \
         title on the platform.",
    ),
    (
        Key::SystemNoticeTitleNoBroadcastBody,
        "The stream goes on. The account has no single broadcast open: set the title on the \
         platform.",
    ),
    (
        Key::NotifyBroadcastNotOpened,
        "No broadcast opened: {channel} ({platform})",
    ),
    (
        Key::NotifyBroadcastNotOpenedOn,
        "No broadcast opened on {platform}",
    ),
    (Key::SystemNoticeBroadcastNotOpened, "No broadcast opened"),
    (
        Key::SystemNoticeBroadcastNotOpenedBody,
        "The stream is sent, but viewers may not see it yet: open a broadcast on the platform.",
    ),
    (
        Key::SystemNoticeTitleRefusedBody,
        "The stream goes on. The platform refused the title or the category: check them in \
         Settings.",
    ),
    (
        Key::SystemNoticeTitleUnreachableBody,
        "The stream goes on. The platform did not answer: set the title on the platform.",
    ),
    (Key::SystemNoticeChannelDropped, "A live channel dropped"),
    (
        Key::SystemNoticeChannelDroppedBody,
        "Open Record is reconnecting it or stopped it. Its notification says why.",
    ),
    (
        Key::SystemNoticeLowSpace,
        "Recording stopped: the disk is nearly full",
    ),
    (
        Key::SystemNoticeLowSpaceBody,
        "Free some disk space before you record again.",
    ),
    (
        Key::SystemNoticeRecordingEnded,
        "The recording stopped on its own",
    ),
    (
        Key::SystemNoticeRecordingWriteBody,
        "Its file could not be written. Check the recordings folder and its disk, then record \
         again.",
    ),
    (
        Key::SystemNoticeRecordingStalledBody,
        "Its disk stopped taking data. The stream goes on. Record to a faster disk.",
    ),
    (
        Key::SystemNoticeRecordingPipelineBody,
        "The capture or the encoder stopped. What was recorded is kept. Press Record to go on.",
    ),
    (Key::SystemNoticeSettingsAside, "Your settings could not be read"),
    (
        Key::SystemNoticeSettingsAsideBody,
        "The defaults apply. Choose your recordings folder again in Settings. The old file is kept aside.",
    ),
    (Key::SystemNoticeChannelsAside, "Your channels could not be read"),
    (
        Key::SystemNoticeChannelsAsideBody,
        "The list is empty. Add your channels again in Settings, Destinations. The old file is kept aside.",
    ),
    (Key::SystemNoticeInputMissing, "A sound device is missing"),
    (
        Key::SystemNoticeInputMissingBody,
        "Recording or streaming goes on without it. Plug it back in, or look in Settings, Audio.",
    ),
    (Key::SystemNoticeInputBack, "A sound device is back"),
    (
        Key::SystemNoticeInputBackBody,
        "It is recorded or streamed again. What it missed stays silent.",
    ),
    (Key::SystemNoticeNoSound, "Recording or streaming without sound"),
    (
        Key::SystemNoticeNoSoundBody,
        "The picture goes on alone. Stop, look in Settings, Audio, then start again.",
    ),
    (Key::SystemNoticeNothingHeard, "Nothing is heard yet"),
    (
        Key::SystemNoticeNothingHeardBody,
        "The recording or stream is silent so far. If you expect sound, look in Settings, Audio.",
    ),
    (Key::NotifyInputMissing, "No sound from {input}"),
    (Key::NotifyInputBack, "Sound back from {input}"),
    (Key::SystemNoticeAudioAside, "Your audio settings could not be read"),
    (
        Key::SystemNoticeAudioAsideBody,
        "The default tracks and inputs apply. Set yours again in Settings, Audio. The old file is kept aside.",
    ),
    // What became of the settings at a start.
    (
        Key::SettingsNewsNewer,
        "Your settings are from a newer version",
    ),
    (
        Key::SettingsNewsNewerBody,
        "What you change now is lost when you quit. Update Open Record to get your settings back.",
    ),
    (
        Key::SettingsNewsNotOpened,
        "Your settings could not be opened",
    ),
    (
        Key::SettingsNewsNotOpenedBody,
        "What you change now is lost when you quit. Quit, wait a moment, then start Open Record again.",
    ),
    (
        Key::SettingsNewsScenes,
        "Your scenes could not be opened",
    ),
    (
        Key::SettingsNewsScenesBody,
        "They are kept, listed in the collections menu. If a newer Open Record saved them, update to get them back.",
    ),
    (
        Key::SettingsNewsImported,
        "Settings imported",
    ),
    (
        Key::SettingsNewsImportedBody,
        "Check the folders, the devices and the stream keys. The files they replaced are kept.",
    ),
    (
        Key::SettingsNewsReset,
        "Settings reset",
    ),
    (
        Key::SettingsNewsResetBody,
        "The defaults apply again. The files they replaced are kept.",
    ),
    (
        Key::SettingsNewsKeysLeftBody,
        "Some stream keys could not be deleted. Delete them in the system's credential store.",
    ),
    (
        Key::SettingsNewsUnchanged,
        "Your settings did not change",
    ),
    (
        Key::SettingsNewsUnreadableBody,
        "The import or reset that waited is damaged. Do it again in Settings, Advanced.",
    ),
    (
        Key::SettingsNewsPreparedNewerBody,
        "A newer version prepared the import or reset that waits. Update Open Record to apply it.",
    ),
    (
        Key::SettingsNewsWaitsBody,
        "The import or reset could not be applied. Open Record tries again at the next start.",
    ),
    // The Hotkeys page, for the keys of the notifications (ADR-0314).
    (
        Key::HotkeyOpensNotifications,
        "{keys} opens and closes the notifications. Choose other keys.",
    ),
    (Key::SystemNoticeDelayClip, "Unseen content saved"),
    (
        Key::SystemNoticeDelayClipBody,
        "What the viewers of the delayed stream did not see is in the recordings folder.",
    ),
    (Key::SystemNoticeDelayClipFailed, "Unseen content not saved"),
    (
        Key::SystemNoticeDelayClipFailedBody,
        "It could not be written. Check the recordings folder and the free disk space.",
    ),
    (
        Key::SystemNoticeClipsNear,
        "Clips are near their limit",
    ),
    (
        Key::SystemNoticeClipsNearBody,
        concat!("The next clips move the oldest to the ", openrecord_application::recycle_bin_name!(), ". Favorites stay. The limit is in Settings."),
    ),
    (
        Key::SystemNoticeClipsRemoved,
        "Oldest clips moved",
    ),
    (
        Key::SystemNoticeClipsRemovedBody,
        concat!("Clips took more than their limit. The oldest are in the ", openrecord_application::recycle_bin_name!(), "."),
    ),
    (
        Key::SystemNoticeClipsNotRemoved,
        "Clips are over their limit",
    ),
    (
        Key::SystemNoticeClipsNotRemovedBody,
        concat!("None could be moved to the ", openrecord_application::recycle_bin_name!(), ". Delete some in the Library, or change the limit."),
    ),
    // The window names the channel (ADR-0348).
    (
        Key::NotifyTitleNotSet,
        "Title not set: {channel} ({platform})",
    ),
    (Key::NotifyTitleNotSetOn, "Title not set on {platform}"),
    // The General page.
    (Key::GeneralNotifications, "Notifications"),
    (Key::GeneralSystemNotices, "Show system notifications"),
    (
        Key::GeneralSystemNoticesName,
        "Show system notifications while Open Record is not in front",
    ),
    (
        Key::GeneralSystemNoticesHelp,
        "A saved replay, a dropped channel, a missing device or a recording that stopped, while Open Record is in the background.",
    ),
    (
        Key::GeneralSystemNoticesUnavailable,
        "This copy cannot show system notifications: it was not installed with Open Record's \
         setup, or notifications are off in the system's settings. They show in the window \
         only.",
    ),
    (
        Key::GeneralSystemNoticesNotSaved,
        "Could not save the notification setting: {reason}",
    ),
    (
        Key::GeneralSystemNoticesRefused,
        "Notifications from Open Record are off in the system's settings: they show in the \
         window only.",
    ),
    (Key::GeneralSystemNoticesOpen, "Open system settings"),
];
