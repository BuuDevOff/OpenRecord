//! The English table of the audio views: the routing matrix and the
//! messages the routing views share.

use super::Key;

/// The keys of the audio views that are clauses joined into a sentence
/// by the code that says them, so they start with a small letter in every
/// language (ADR-0158).
#[cfg(test)]
pub(super) const FRAGMENTS: &[Key] = &[
    Key::MatrixConnected,
    Key::MatrixConnectedMuted,
    Key::MatrixNotConnected,
    Key::MatrixThrough,
    Key::SimpleVia,
    Key::RouteNoSend,
    Key::RouteOneSend,
    Key::RouteSends,
    Key::RouteHeard,
    Key::RouteNotHeard,
];

/// The keys of the audio views with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // What the routing views say about a change.
    (
        Key::RoutingPendingOne,
        "The routing has 1 problem to fix; the engine keeps the last valid routing.",
    ),
    (
        Key::RoutingPendingMany,
        "The routing has {count} problems to fix; the engine keeps the last valid routing.",
    ),
    (
        Key::RoutingUnsaved,
        "Audio changes work now but are not saved for the next start: {error}",
    ),
    (
        Key::RoutingNotApplied,
        "The routing change was not applied: {error}",
    ),
    // The routing matrix.
    (
        Key::MatrixHint,
        "Arrow keys move, Space connects or disconnects, + and - change the gain, 0 resets \
         it, F2 renames the track, Ctrl+Z undoes.",
    ),
    (
        Key::MatrixUnavailable,
        "The routing matrix is not available",
    ),
    (Key::MatrixReading, "Reading the audio routing"),
    (
        Key::MatrixReadingDetail,
        "The matrix shows once it is read.",
    ),
    (Key::MatrixEmpty, "Nothing to route yet"),
    (
        Key::MatrixEmptyDetail,
        "Add an audio source and a track to connect them here.",
    ),
    (
        Key::MatrixName,
        "Routing matrix: audio sources by output tracks",
    ),
    (Key::MatrixCorner, "Sources \u{2192} Tracks"),
    (Key::MatrixCellName, "{source} to {track}"),
    (Key::MatrixSaid, "{source} to {track}: {state}"),
    (Key::MatrixGainReset, "Reset the crosspoint's gain to 0 dB"),
    (Key::MatrixGainRaise, "Raise the crosspoint's gain by 1 dB"),
    (Key::MatrixGainLower, "Lower the crosspoint's gain by 1 dB"),
    (Key::MatrixConnected, "connected at {gain}"),
    (Key::MatrixConnectedMuted, "connected at {gain}, muted"),
    (Key::MatrixNotConnected, "not connected"),
    (
        Key::MatrixThrough,
        "not connected; reaches it through {bus}",
    ),
    (
        Key::MatrixBadName,
        "Name the track with 1 to 64 characters and no control character.",
    ),
    (Key::MatrixTrackName, "Track name"),
    (Key::MatrixRenameField, "Name of {name}"),
    (Key::MatrixRenameTitle, "Rename {name}"),
    (Key::MatrixNotRenamed, "The track was not renamed: {error}"),
    (
        Key::MatrixHistoryFailed,
        "The routing could not undo or redo: {error}",
    ),
    // The Simple and Advanced modes on the Audio page.
    (Key::RoutingModeName, "Routing mode"),
    (Key::RoutingModeSimple, "Simple"),
    (Key::RoutingModeAdvanced, "Advanced"),
    (
        Key::RoutingModeSimpleCaption,
        "Each source with its volume, its mute and the tracks it reaches. A greyed box is a \
         track the source reaches through a bus; Advanced mode changes it. Changes apply at \
         once.",
    ),
    (
        Key::RoutingModeAdvancedCaption,
        "Which sources feed which tracks directly, and at what gain. A ring marks a source \
         that reaches a track through a bus. Changes apply at once.",
    ),
    (
        Key::RoutingModeNotSaved,
        "The mode is used until Open Record closes: it could not be saved.",
    ),
    (Key::SimpleMicrophones, "Microphones"),
    (Key::SimpleDesktopAudio, "Desktop audio"),
    (Key::SimpleApplications, "Applications"),
    (
        Key::SimpleSourceGone,
        "The source is no longer in the routing.",
    ),
    (Key::SimpleUnavailable, "The routing is not available"),
    (
        Key::SimpleReadingDetail,
        "The sources show once it is read.",
    ),
    (
        Key::SimpleEmpty,
        "No microphone, desktop audio or application",
    ),
    (
        Key::SimpleEmptyDetail,
        "Add one with Add a source, on this page.",
    ),
    (
        Key::SimpleHiddenOne,
        "{count} other source of the routing is shown in Advanced mode.",
    ),
    (
        Key::SimpleHiddenMany,
        "{count} other sources of the routing are shown in Advanced mode.",
    ),
    (Key::SimpleVolumeName, "Volume of {name}"),
    (Key::SimpleMuteName, "Mute {name}"),
    (Key::SimpleMuted, "Muted"),
    (Key::SimpleMute, "Mute"),
    (
        Key::SimpleThroughName,
        "{source} to {track}, through {bus}: change it in Advanced mode",
    ),
    (Key::SimpleVia, "via {bus}"),
    // The mixer's dock, strips, sends and colours.
    (Key::MixerTitle, "Audio mixer"),
    (Key::MixerDockRight, "Dock right"),
    (Key::MixerDockRightName, "Dock the mixer on the right"),
    (Key::MixerDockBelow, "Dock below"),
    (Key::MixerDockBelowName, "Dock the mixer under the preview"),
    (Key::MixerShowName, "Show the audio mixer"),
    (Key::MixerHideName, "Hide the audio mixer"),
    (Key::MixerShow, "Show"),
    (Key::MixerHide, "Hide"),
    (Key::MixerViewName, "Mixer view"),
    (Key::MixerTabStrips, "Strips"),
    (Key::MixerTabStripsName, "Mixer strips"),
    (Key::MixerTabPatchbay, "Patchbay"),
    (Key::MixerTabPatchbayName, "Routing patchbay"),
    (Key::MixerUnavailable, "No audio mixer"),
    (Key::MixerEmpty, "No audio sources"),
    (
        Key::MixerEmptyDetail,
        "The audio routing has no inputs, buses or tracks.",
    ),
    (
        Key::MixerNotApplied,
        "The mixer change was not applied: {error}",
    ),
    (
        Key::MixerTrimNotApplied,
        "The trim change was not applied: {error}",
    ),
    (
        Key::MixerHistoryFailed,
        "The mixer could not undo or redo: {error}",
    ),
    (Key::StripLabelName, "{name}: rename or change the colour"),
    (Key::StripFaderName, "Fader of {name}"),
    (Key::StripSoloName, "Solo {name} on the monitoring bus"),
    (Key::StripClipName, "Clipping on {name}: press to clear"),
    (Key::StripEffectsName, "Effects of {name}"),
    (Key::StripPanName, "Pan of {name}"),
    (Key::StripTrimName, "Trim of {name}"),
    (Key::PanCentreShort, "C"),
    (Key::PanLeftShort, "L{at}"),
    (Key::PanRightShort, "R{at}"),
    (Key::PanCentre, "Centre"),
    (Key::PanLeft, "{at}% left"),
    (Key::PanRight, "{at}% right"),
    (
        Key::MonitorRecorded,
        "{input} records what you monitor a second time. Choose another monitoring device in \
         Settings > Audio.",
    ),
    (
        Key::MonitorFeedback,
        "It records the device the monitor plays on: it would feed back",
    ),
    (Key::MonitorOff, "Monitor off"),
    (Key::MonitorOnly, "Monitor only (mute output)"),
    (Key::MonitorAndOutput, "Monitor and output"),
    (Key::MonitorShortOff, "Mon"),
    (Key::MonitorShortOnly, "Only"),
    (Key::MonitorShortBoth, "Mon+"),
    (Key::MonitorSpoken, "Monitoring of {name}: {mode}"),
    (
        Key::MonitorNotChanged,
        "The monitoring was not changed: {error}",
    ),
    (Key::MonitorMenuName, "Monitoring"),
    (Key::RouteNoSend, "no Aux send"),
    (Key::RouteOneSend, "sends to 1 Aux bus"),
    (Key::RouteSends, "sends to {count} Aux buses"),
    (Key::RouteHeard, "heard on the monitor"),
    (Key::RouteNotHeard, "not heard on the monitor"),
    (Key::RouteShown, "{count} aux"),
    (Key::RouteSpoken, "{name}: {sent}; {monitor}"),
    (Key::SendLevelName, "Level of the send from {from} to {aux}"),
    (Key::SendTapName, "Send {from} to {aux} before its fader"),
    (
        Key::SendTapEffectsName,
        "Send {from} to {aux} before its effects",
    ),
    (Key::SendMuteName, "Mute the send from {from} to {aux}"),
    (Key::SendPreEffects, "Pre-FX"),
    (Key::SendPre, "Pre"),
    (Key::SendPost, "Post"),
    (Key::SendGone, "{connection} is no longer a send"),
    (
        Key::SendNotApplied,
        "The send change was not applied: {error}",
    ),
    (Key::ColourSection, "Colour"),
    (Key::ColourBlue, "Blue"),
    (Key::ColourGreen, "Green"),
    (Key::ColourAmber, "Amber"),
    (Key::ColourRed, "Red"),
    (Key::ColourViolet, "Violet"),
    (Key::ColourCyan, "Cyan"),
    (Key::ColourSilver, "Silver"),
    (Key::ColourNone, "No colour"),
    (
        Key::LabelBadName,
        "Name it with 1 to 64 characters and no control character.",
    ),
    (Key::LabelFieldName, "Name"),
    (
        Key::LabelNotChanged,
        "The name or colour was not changed: {error}",
    ),
    (Key::LabelMenuName, "Name and colour"),
    (Key::LabelRename, "Rename…"),
    // The patchbay's menus, fields and link labels.
    (Key::PatchCurrent, "Current"),
    (Key::PatchAddNode, "Add a node…"),
    (Key::PatchPaste, "Paste"),
    (Key::PatchNothingCopied, "Nothing copied"),
    (Key::PatchFit, "Fit to view"),
    (Key::PatchNothingToFit, "Nothing to fit"),
    (Key::PatchUnmute, "Unmute"),
    (Key::PatchNoFader, "A processor has no fader"),
    (Key::PatchGroup, "Group"),
    (Key::PatchGroupNodes, "Group {count} nodes"),
    (Key::PatchRemove, "Remove"),
    (Key::PatchRemoveNodes, "Remove {count} nodes"),
    (Key::PatchArrange, "Arrange"),
    (Key::PatchSelectBoxes, "Select {count} boxes or more"),
    (Key::PatchAlignLeft, "Align left edges"),
    (Key::PatchAlignRight, "Align right edges"),
    (Key::PatchAlignTop, "Align top edges"),
    (Key::PatchAlignBottom, "Align bottom edges"),
    (Key::PatchAlignCentresX, "Align centres vertically"),
    (Key::PatchAlignCentresY, "Align centres horizontally"),
    (Key::PatchDistributeX, "Distribute horizontally"),
    (Key::PatchDistributeY, "Distribute vertically"),
    (Key::PatchExpand, "Expand"),
    (Key::PatchCollapse, "Collapse"),
    (Key::PatchUngroup, "Ungroup"),
    (Key::PatchMakePre, "Make pre-fader"),
    (Key::PatchMakePreMany, "Make {count} links pre-fader"),
    (Key::PatchMakePreEffects, "Make pre-effects"),
    (Key::PatchMakePreEffectsMany, "Make {count} links pre-effects"),
    (
        Key::PatchTapTaken,
        "Another link between these nodes already reads there",
    ),
    (Key::PatchDuplicate, "Duplicate"),
    (Key::PatchDuplicateLinks, "Duplicate {count} links"),
    (
        Key::PatchEveryTapRead,
        "The links between these nodes already read every point",
    ),
    (
        Key::PatchCopyPreEffects,
        "The copy reads its source before the effects. The two links add up.",
    ),
    (
        Key::PatchCopyPre,
        "The copy reads its source before the fader. The two links add up.",
    ),
    (
        Key::PatchCopyPost,
        "The copy reads its source after the fader. The two links add up.",
    ),
    (
        Key::PatchCopies,
        "Each copy reads its source at another point. It adds up with its link.",
    ),
    (Key::PatchMakePost, "Make post-fader"),
    (Key::PatchMakePostMany, "Make {count} links post-fader"),
    (Key::PatchMuteLinks, "Mute {count} links"),
    (Key::PatchUnmuteLinks, "Unmute {count} links"),
    (Key::PatchRemoveLinks, "Remove {count} links"),
    (Key::PatchResetGain, "Reset gain to 0 dB"),
    (Key::PatchAtUnity, "Already at 0 dB"),
    (Key::PatchNodeActions, "Node actions"),
    (Key::PatchGroupActions, "Group actions"),
    (Key::PatchLinkActions, "Link actions"),
    (Key::PatchActions, "Patchbay actions"),
    (Key::PatchFind, "Find a node"),
    (Key::PatchAdd, "Add a node"),
    (Key::PatchGroupName, "Group name"),
    (Key::PatchNodeName, "Node name"),
    (Key::PatchRenameGroup, "Rename the group"),
    (Key::PatchRenameNode, "Rename the node"),
    (Key::PatchNoMatch, "No match"),
    (Key::PatchOneMatch, "{count} match"),
    (Key::PatchMatches, "{count} matches"),
    (Key::PatchNothingToAdd, "Nothing to add by that name"),
    (Key::PatchPreEffectsGain, "Pre-FX {gain}"),
    (Key::PatchPreGain, "Pre {gain}"),
    (Key::PatchKeySection, "Its sound lowers"),
    (Key::PatchKeyNothing, "Nothing"),
    (
        Key::PatchKeyNoCompressor,
        "Add a compressor to a strip first",
    ),
    (Key::PatchPlaysOn, "Plays on"),
    (Key::PatchPlaysNowhere, "No device"),
    (Key::PatchPlaysDevices, "A playback device"),
    (Key::PatchSilent, "Silent"),
    // The sources of the Audio page.
    (Key::AudioSourcesTitle, "Sources"),
    (
        Key::AudioSourcesCaption,
        "What the mixer hears, and how much later each source is mixed, to line its sound up \
         with a picture that arrives late. An application is part of the desktop audio too: \
         mute one of the two to hear it once.",
    ),
    (Key::AudioSourcesAdd, "Add a source"),
    (Key::AudioSourcesLookAgain, "Look again"),
    (Key::AudioSourcesClose, "Close"),
    (Key::AudioSourcesReading, "Looking for the audio devices."),
    (
        Key::AudioSourcesNotRead,
        "The audio devices could not be listed: {reason}",
    ),
    (Key::AudioSourcesDevices, "Devices"),
    (Key::AudioSourcesApplications, "Applications"),
    (Key::AudioSourcesNoDevice, "No other device to add."),
    (
        Key::AudioSourcesNoApplication,
        "No other application plays sound now. Start its sound, then look again.",
    ),
    (
        Key::AudioSourcesRefused,
        "Applications cannot be captured on this computer: {reason}",
    ),
    (Key::AudioSourceAdd, "Add"),
    (Key::AudioSourceAddName, "Add {source}"),
    (Key::AudioSourceRemove, "Remove"),
    (Key::AudioSourceRemoveName, "Remove {source}"),
    (Key::AudioSourceMicrophone, "Microphone"),
    (Key::AudioSourceDesktop, "Desktop Audio"),
    (
        Key::AudioSourceDefaultMic,
        "The default microphone, whichever it is",
    ),
    (
        Key::AudioSourceDefaultPlayback,
        "What the default playback device plays",
    ),
    (Key::AudioSourcePlayedBy, "What {device} plays"),
    (
        Key::AudioSourceApplication,
        "The application {name}, while it plays",
    ),
    (
        Key::AudioSourceNetwork,
        "The live sound at {address}, while it is served",
    ),
    (Key::AudioSourceNetworkName, "Network"),
    (Key::AudioSourcesPlugins, "Plugins that provide sound"),
    (
        Key::AudioSourcesNoPlugin,
        "No other installed plugin provides sound. Install one in Settings > Plugins.",
    ),
    (Key::AudioSourcePluginUnread, "The sound of a plugin"),
    (Key::AudioSourcePlugin, "The sound of the plugin {name}"),
    (
        Key::AudioSourcePluginStarting,
        "The sound of the plugin {name}, which is starting",
    ),
    (
        Key::AudioSourcePluginOff,
        "Silent: the plugin {name} is not running. Turn it on in Settings > Plugins.",
    ),
    (
        Key::AudioSourcePluginStopped,
        "Silent: the plugin {name} stopped unexpectedly. Settings > Plugins says whether it starts again.",
    ),
    (
        Key::AudioSourcePluginMissing,
        "Silent: no installed plugin provides the sound of {plugin}.",
    ),
    (
        Key::AudioSourcePluginLate,
        "Pieces of its sound that came too late since Open Record started, heard as silence: {count}.",
    ),
    (Key::AudioNetworkAdd, "Add a sound from the network"),
    (Key::AudioNetworkClose, "Close the network sound"),
    (
        Key::AudioNetworkCaption,
        "Another computer, or a program on this one, can serve its live sound as WAV over HTTP, \
         as VLC and ffmpeg do. Open Record connects to it while the source is in the mixer. The \
         sound crosses the network in the clear. If it breaks up, mix the source later.",
    ),
    (Key::AudioNetworkAddress, "Address of the sound"),
    (
        Key::AudioNetworkAddressHelp,
        "Such as http://192.168.1.20:8000/live.wav.",
    ),
    (
        Key::AudioNetworkAddressWrong,
        "Enter the address of the sound, such as http://192.168.1.20:8000/live.wav.",
    ),
    (
        Key::AudioNetworkProtocol,
        "Only http:// addresses can be listened to.",
    ),
    (
        Key::AudioNetworkPassword,
        "Leave the user name and the password out: the address is saved as it is.",
    ),
    (Key::AudioNetworkAddThis, "Add this sound"),
    (Key::AudioSourceFile, "An audio file"),
    (
        Key::AudioSourceSilent,
        "Silent: this kind of source is not captured yet",
    ),
    (Key::AudioSourceUnnamed, "A device without a name"),
    (Key::AudioDelayShown, "{ms} ms later"),
    (Key::AudioDelayLess, "Mix {source} 10 ms sooner"),
    (Key::AudioDelayMore, "Mix {source} 10 ms later"),
    // The VOD track and each channel's mix on the Audio page.
    (Key::AudioChannelsTitle, "Channels and VOD"),
    (
        Key::AudioChannelsCaption,
        "What each channel sends, and the track kept for the replay. The next stream uses them.",
    ),
    (Key::AudioVodTrack, "VOD track"),
    (
        Key::AudioVodCaption,
        "Sent beside the live sound to Twitch, which keeps it for the video on demand. The \
         other platforms get the live sound only.",
    ),
    (Key::AudioVodNone, "None"),
    (
        Key::AudioChannelsNone,
        "No channel is saved yet. Add one in Settings, Destinations.",
    ),
    (
        Key::AudioChannelsNotRead,
        "The channels could not be read: {reason}",
    ),
    (Key::AudioMixStream, "Stream mix"),
    (Key::AudioMixOwn, "Its own mix"),
    (Key::AudioMixName, "Mix of {channel}"),
    (Key::AudioMixCarries, "Carries {mix}."),
    (
        Key::AudioMixCarriesOwn,
        "Carries a mix of its own: each input at its fader, then at the level set here.",
    ),
    (
        Key::AudioMixTooWide,
        "Set to {mix}, which has more than two channels: the stream mix is sent instead.",
    ),
    (Key::AudioOwnHeard, "{input} in the mix of {channel}"),
    (
        Key::AudioOwnLower,
        "Lower {input} in the mix of {channel} by 1 dB",
    ),
    (
        Key::AudioOwnRaise,
        "Raise {input} in the mix of {channel} by 1 dB",
    ),
    (Key::AudioOwnLeftOut, "Left out"),
    // The choice of the monitoring device on the Audio page.
    (Key::MonitorDeviceTitle, "Monitoring device"),
    (
        Key::MonitorDeviceCaption,
        "The Monitor bus plays here while an input is monitored; nothing plays while none is.",
    ),
    (Key::MonitorDeviceDefault, "Default playback device"),
    (Key::MonitorDeviceMissing, "{name} (not connected)"),
    (Key::MonitorDeviceUnnamed, "A device without a name"),
    (Key::MonitorDeviceReading, "Reading the playback devices…"),
    (
        Key::MonitorDeviceReadFailed,
        "The playback devices cannot be read: {error}.",
    ),
    (
        Key::MonitorDeviceNotChanged,
        "The monitoring device was not changed: {error}.",
    ),
];
