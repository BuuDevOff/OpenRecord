//! The English table of the chat panel and the chat widget (ADR-0232).

use super::Key;

/// The keys of the chat panel and the chat widget with their English
/// text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The panel's title: every provider, or exactly one.
    (Key::ChatTitleGlobal, "Chat Global"),
    (Key::ChatTitleProvider, "{provider} Chat"),
    // The header's buttons.
    (Key::ChatHide, "Hide the chat"),
    (Key::ChatPin, "Pin the chat"),
    (Key::ChatUnpin, "Unpin the chat"),
    (
        Key::ChatPinned,
        "Pinned: the chat stays open when another panel opens.",
    ),
    // What the list says when it has nothing to show.
    (Key::ChatNotConnected, "No chat is connected"),
    (
        Key::ChatNotConnectedBody,
        "Turn on a Twitch, YouTube or Kick destination in Settings, then open the chat again.",
    ),
    (Key::ChatNoMessages, "No messages yet"),
    (
        Key::ChatNoMessagesBody,
        "New messages appear at the bottom.",
    ),
    (Key::ChatNoMatch, "No message matches the filters."),
    (Key::ChatRemoved, "Message removed."),
    (Key::ChatShowingLast, "Showing the last {count} messages."),
    (Key::ChatNewMessages, "New messages: {count}"),
    (
        Key::ChatChannelsJoined,
        "{joined} of {total} chats connected.",
    ),
    (
        Key::ChatFailed,
        "{channel}: {reason} Press Try again.",
    ),
    (
        Key::ChatBadChannel,
        "{channel}: this channel name is not valid for this platform. Correct it in Settings > Destinations, then press Try again.",
    ),
    (
        Key::ChatSignedOut,
        "{channel}: the sign-in of this account no longer works, so this chat can be read but not written to. Sign in again in Settings > Accounts, then press Try again.",
    ),
    (Key::ChatTryAgain, "Try again"),
    (
        Key::ChatReconnecting,
        "{channel}: not connected, Open Record keeps trying. {reason}",
    ),
    (
        Key::ChatSignInToUse,
        "{channel}: sign in under Settings > Accounts to use this chat, then press Try again.",
    ),
    (
        Key::ChatNotSent,
        "{channel}: your last message was not sent. {reason}",
    ),
    (
        Key::ChatWriteOnly,
        "{channel}: Open Record can write in this chat, but the platform does not let it read it.",
    ),
    (
        Key::ChatNotLive,
        "{channel}: this chat opens with the live stream.",
    ),
    // An author's badges.
    (Key::ChatBadgeBroadcaster, "Broadcaster"),
    (Key::ChatBadgeModerator, "Moderator"),
    (Key::ChatBadgeVip, "VIP"),
    (Key::ChatBadgeSubscriber, "Subscriber"),
    (Key::ChatBadgeVerified, "Verified"),
    // The filters.
    (Key::ChatAllPlatforms, "All platforms"),
    (Key::ChatSearch, "Search messages"),
    (Key::ChatUser, "Filter by user"),
    (Key::ChatLinksAny, "All messages"),
    (Key::ChatLinksOnly, "With links"),
    (Key::ChatLinksNone, "Without links"),
    // The pictures' switches (ADR-0280).
    (Key::ChatEmotePictures, "Emote pictures"),
    (Key::ChatAvatars, "Avatars"),
    (
        Key::ChatPicturesNote,
        "Turned on, pictures are loaded from the platform’s servers.",
    ),
    // Writing.
    // Search, options and the emoji picker (ADR-0444).
    (Key::ChatAll, "All"),
    (Key::ChatSearchOpen, "Search and filter"),
    (Key::ChatSearchActive, "Search and filter: a filter is on"),
    (Key::ChatOptions, "Pictures"),
    (Key::ChatLinks, "Links"),
    (Key::ChatClearFilters, "Clear the filters"),
    (Key::ChatOpenDestinations, "Open Destinations"),
    (Key::ChatCount, "{count} / {max}"),
    (Key::ChatEmoji, "Emoji"),
    (Key::ChatEmojiSearch, "Search emoji"),
    (Key::ChatEmojiNone, "No emoji found."),
    (Key::ChatEmojiFound, "Results"),
    (Key::ChatEmojiRecent, "Recent"),
    (Key::ChatEmojiEmotes, "Emotes seen in this chat"),
    (Key::ChatEmojiSmileys, "Smileys"),
    (Key::ChatEmojiGestures, "Gestures and hearts"),
    (Key::ChatEmojiGaming, "Games and parties"),
    (Key::ChatEmojiNature, "Animals and nature"),
    (Key::ChatEmojiFood, "Food and drinks"),
    (Key::ChatEmojiObjects, "Objects and travel"),
    (Key::ChatEmojiSymbols, "Symbols"),
    (Key::ChatSendTo, "Send to:"),
    (
        Key::ChatNoTargets,
        "Add a destination in Settings to write in its chat.",
    ),
    (Key::ChatReadOnly, "Read only"),
    (Key::ChatMessage, "Write a message"),
    (Key::ChatSend, "Send"),
    (Key::ChatSent, "Sent to every chosen channel."),
    (Key::ChatSentToOthers, "Sent to the other chosen channels."),
    (Key::ChatWriteFirst, "Write a message first."),
    (
        Key::ChatTooLong,
        "The message is longer than {max} characters.",
    ),
    (Key::ChatChooseTarget, "Choose a channel to send to."),
    (Key::ChatOutcome, "{channel}: {reason}"),
    // Why one channel did not take a message.
    (Key::ChatReasonNotJoined, "This chat is not connected."),
    (
        Key::ChatReasonReadOnly,
        "This chat can be read but not written to.",
    ),
    (
        Key::ChatReasonNotSignedIn,
        "Sign in to this platform to write in its chat.",
    ),
    (
        Key::ChatReasonTooLong,
        "This platform takes at most {max} characters.",
    ),
    (
        Key::ChatReasonRateLimited,
        "Too many messages: wait {seconds} s.",
    ),
    (
        Key::ChatReasonNetwork,
        "The chat server could not be reached.",
    ),
    (
        Key::ChatReasonTls,
        "The secure connection to the chat server could not be set up.",
    ),
    (
        Key::ChatReasonCertificate,
        "The chat server’s certificate is not trusted.",
    ),
    (
        Key::ChatReasonRefused,
        "The chat server refused the connection.",
    ),
    (
        Key::ChatReasonProtocol,
        "The chat server answered in an unexpected way.",
    ),
    (Key::ChatReasonClosed, "The chat connection is closed."),
    (
        Key::ChatReasonInvalidChannel,
        "This channel name is not valid for this platform.",
    ),
    (
        Key::ChatReasonQuotaUsed,
        "The platform’s daily limit for this chat is used up.",
    ),
    (Key::ChatReasonMessageRefused, "The platform refused it."),
    // A message's time and what a screen reader says of it.
    (Key::ChatTimeUtc, "{time} UTC"),
    (
        Key::ChatMessageLabel,
        "{author} on {platform} at {time}: {text}",
    ),
    // The chat widget source.
    (Key::SourceKindChatWidget, "Chat widget"),
];
