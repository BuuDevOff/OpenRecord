//! The English table of the Destinations page (ADR-0294).

use super::Key;

/// The keys that are clauses joined into a sentence.
#[cfg(test)]
pub(super) const FRAGMENTS: &[Key] = &[
    Key::DestTitleTooLong,
    Key::DestCategoryTooLong,
    Key::DestTitleControl,
    Key::DestCategoryControl,
    Key::DestBitrateHelpLimit,
    Key::DestBitrateHelp,
    Key::DestProgramBitrate,
    Key::DestAtMost,
    Key::DestProgramCodec,
    Key::DestRoutedSound,
    Key::DestSoundAt,
    Key::DestWhyGone,
    Key::DestWhyPlatform,
    Key::DestWhyChannel,
    Key::DestWhyUrl,
    Key::DestWhyUrlNeeded,
    Key::DestWhyKey,
    Key::DestWhyPassphrase,
    Key::DestWhyPassphraseSrt,
    Key::DestWhyOauth,
    Key::DestWhyNoKey,
    Key::DestWhyStorage,
    Key::DestWhyNoEncoder,
    Key::DestWhyNoCodec,
    Key::DestWhyTooLarge,
    Key::DestWhyTooFast,
    Key::DestWhyVideo,
    Key::DestWhyCanvasMissing,
    Key::DestWhyCanvasOff,
    Key::DestWhyBitrateRange,
    Key::DestWhyRateRange,
    Key::DestWhyRateCanvas,
    Key::DestWhyAudioBitrate,
];

/// The keys of the Destinations page with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The list.
    (Key::DestNoServer, "No server set"),
    (Key::DestAutomaticServer, "Automatic ({url})"),
    (Key::DestAdd, "Add a destination"),
    (
        Key::DestUnreadable,
        "Could not read your destinations: {error}.",
    ),
    (Key::DestYours, "Your destinations"),
    (
        Key::DestNone,
        "No destinations yet. Add one for each platform or server you stream to; it appears \
         here and as a channel in Production.",
    ),
    (Key::DestCount, "{count} configured · {enabled} enabled"),
    (Key::DestEdit, "Edit"),
    (Key::DestEditName, "Edit {channel}"),
    (Key::DestRemove, "Remove"),
    (Key::DestRemoveName, "Remove {channel}"),
    (Key::DestKeep, "Keep"),
    (
        Key::DestRemoveQuestion,
        "Remove {channel} from {platform}? Any saved key is deleted too.",
    ),
    (Key::DestUnknownPlatform, "Unknown platform"),
    // Where destinations are kept, and changes that failed.
    (
        Key::DestMemoryNote,
        "Destinations and stream keys are lost when Open Record closes.",
    ),
    (
        Key::DestSavedNote,
        "Destinations are saved in your settings folder, stream keys in the system credential \
         store.",
    ),
    (
        Key::DestSaveGone,
        "Could not save this destination: it was removed meanwhile.",
    ),
    (
        Key::DestNotSaved,
        "Could not save this destination: {error}.",
    ),
    (Key::DestNoStorage, "Destination storage is not available."),
    (
        Key::DestNotChanged,
        "Could not change this destination: {error}.",
    ),
    (
        Key::DestNotRemoved,
        "Could not remove this destination: {error}.",
    ),
    // What the fields say while they are empty, and their names.
    (Key::DestPasteKey, "Paste the stream key"),
    (Key::DestPasteStreamId, "Paste the stream ID or key"),
    (Key::DestPasteToken, "Paste the bearer token"),
    (Key::DestSearch, "Search platforms"),
    (Key::DestChannelPlaceholder, "Name shown in Production"),
    (Key::DestChannel, "Channel"),
    (Key::DestAddress, "Server address"),
    (Key::DestPastePassphrase, "Paste the passphrase"),
    (Key::DestSrtPassphrase, "SRT passphrase"),
    // The platform picker.
    (Key::DestCancel, "Cancel"),
    (
        Key::DestDimmed,
        "Dimmed platforms take a sign-in, not a stream key, so they cannot be added yet.",
    ),
    (Key::DestPlatforms, "Platforms"),
    (Key::DestPick, "Pick your platform."),
    (
        Key::DestSignInOnly,
        "Takes a sign-in, not a stream key, so it cannot be added yet.",
    ),
    (Key::DestAllCategories, "All {count}"),
    (Key::DestCategories, "Platform category"),
    (
        Key::DestNoPlatforms,
        "No platforms listed yet. Use a custom server.",
    ),
    (
        Key::DestNoMatch,
        "No platform matches “{query}”. Try a custom server.",
    ),
    (
        Key::DestMatches,
        "{matched} of {total} platforms match “{query}”.",
    ),
    // The form.
    (Key::DestKeyKept, "Leave empty to keep the saved key."),
    (Key::DestNoKeySaved, "No key saved. Optional."),
    (Key::DestOptional, "Optional."),
    (
        Key::DestKeyHelp,
        "From your {platform} dashboard. Never copied to the clipboard.",
    ),
    (
        Key::DestPassphraseRemoved,
        "The saved passphrase is deleted when you save. Type one to replace it instead.",
    ),
    (
        Key::DestPassphraseKept,
        "Leave empty to keep the saved passphrase.",
    ),
    (
        Key::DestPassphraseHelp,
        "Only if the server encrypts. {min} to {max} characters.",
    ),
    (
        Key::DestSignInNote,
        "{platform} takes a sign-in, not a stream key, so it cannot be added here yet.",
    ),
    (Key::DestPassphrase, "Passphrase"),
    (
        Key::DestUrlHelp,
        "From your {platform} dashboard, without the stream key.",
    ),
    (Key::DestUrlHelpCustom, "Without the stream key."),
    (Key::DestAutomaticRegion, "Automatic: {region}"),
    (Key::DestCustomAddress, "Custom address"),
    (Key::DestTypedBelow, "Typed below"),
    (Key::DestEditTitle, "Edit destination"),
    (Key::DestAddSummary, "Set the channel, server and key."),
    (Key::DestEditSummary, "Change the channel, server or key."),
    (Key::DestBack, "Back to platforms"),
    (Key::DestNew, "New destination"),
    (Key::DestForm, "Destination"),
    (Key::DestChannelHelp, "The name shown in Production."),
    (Key::DestProtocol, "Protocol"),
    (Key::DestServer, "Server"),
    (Key::DestGuide, "Open the platform guide"),
    (Key::DestGuideOpens, "Opens {url} in your browser"),
    (Key::DestKeepPassphrase, "Keep passphrase"),
    (Key::DestRemovePassphrase, "Remove passphrase"),
    (Key::DestSaving, "Saving…"),
    (Key::DestSave, "Save changes"),
    (Key::DestAnyServer, "Any RTMP, RTMPS, SRT or WHIP server"),
    (Key::DestPluginName, "Plugin"),
    (Key::DestPluginDetail, "An installed plugin"),
    (Key::DestPluginChoice, "Which plugin"),
    (
        Key::DestPluginHelp,
        "It gets the picture and the sound of your stream, and no stream key. It must be on in Settings > Plugins. It gets nothing while the stream goes through your relay.",
    ),
    (Key::DestPluginNone, "Choose a plugin."),
    (
        Key::DestPluginNoneInstalled,
        "No installed plugin may receive your stream. The Marketplace lists plugins to install.",
    ),
    (Key::DestPluginMissing, "Not installed, or not allowed to receive your stream"),
    (
        Key::DestPluginTaken,
        "{channel} already uses this plugin, which takes one stream at a time.",
    ),
    (Key::DestRegionAccount, "Per account"),
    (Key::DestRegionGlobal, "Global"),
    (Key::DestRegionStream, "Per stream"),
    // What is wrong with a field.
    (
        Key::DestSecretInUrl,
        "Put secrets in the key field, not here.",
    ),
    (
        Key::DestSrtSecretInUrl,
        "Put the passphrase in its field and the stream ID in the key field, not here.",
    ),
    (Key::DestKeyStream, "Stream key"),
    (Key::DestKeyStreamId, "Stream ID or key"),
    (Key::DestKeyToken, "Bearer token"),
    (
        Key::DestKeyCleared,
        "The key was not saved and was cleared. Paste it again.",
    ),
    (
        Key::DestPassphraseCleared,
        "The passphrase was not saved and was cleared. Paste it again.",
    ),
    (Key::DestChannelEmpty, "Enter a channel name."),
    (Key::DestChannelTooLong, "Use at most {max} characters."),
    (Key::DestControlCharacters, "Remove control characters."),
    (Key::DestTaken, "Already set up for {platform}."),
    (Key::DestUrlEmpty, "Enter a server address, like {example}."),
    (Key::DestTooLong, "Too long: use at most {max} characters."),
    (Key::DestSpaces, "Remove the spaces."),
    (
        Key::DestAscii,
        "Use ASCII only. Write international names in punycode (xn--).",
    ),
    (Key::DestScheme, "Start the address with {scheme}://."),
    (Key::DestWhipHttps, "WHIP needs https://."),
    (
        Key::DestSchemeOther,
        "Starts with {written}://. Choose {protocol} or use {scheme}://.",
    ),
    (
        Key::DestSchemeWrong,
        "{protocol} addresses start with {scheme}://.",
    ),
    (
        Key::DestIpv6Open,
        "Close the IPv6 address with ], like [2001:db8::1].",
    ),
    (Key::DestIpv6, "Write the IPv6 address like [2001:db8::1]."),
    (Key::DestPort, "Use a port between 1 and 65535."),
    (
        Key::DestHostMissing,
        "Add the server name after {scheme}://.",
    ),
    (
        Key::DestHost,
        "Use only letters, digits, dots, hyphens and underscores in the server name.",
    ),
    (Key::DestSrtPort, "SRT needs a port, like {example}."),
    (
        Key::DestPathMissing,
        "Add the path after the server name, like {example}.",
    ),
    (
        Key::DestPassphraseEmpty,
        "Enter a passphrase, or leave the field empty.",
    ),
    (Key::DestPassphraseLength, "Use {min} to {max} characters."),
    (Key::DestKeyMissing, "Paste your stream key."),
    (Key::DestStreamIdMissing, "Paste your stream ID or key."),
    (Key::DestTokenMissing, "Paste your bearer token."),
    (Key::DestKeySpaces, "Remove the spaces. Paste only the key."),
    (
        Key::DestStreamIdSpaces,
        "Remove the spaces. Paste only the ID or key.",
    ),
    (
        Key::DestTokenSpaces,
        "Remove the spaces. Paste only the token.",
    ),
    // The Title section.
    (Key::DestTitlePlaceholder, "The platform's title"),
    (Key::DestStreamTitle, "Stream title"),
    (Key::DestCategoryPlaceholder, "The platform's identifier"),
    (Key::DestCategory, "Category"),
    (
        Key::DestCustomNoTitle,
        "A custom server has no title to set.",
    ),
    (
        Key::DestTitleApi,
        "Set on {platform} when you go live, once {platform} is connected in Settings > \
         Accounts. Left empty, {platform} keeps its own.",
    ),
    (
        Key::DestTitleNoApi,
        "Open Record found no official API that sets {platform}'s title: set it on {platform}.",
    ),
    (
        Key::DestTitleApiUnused,
        "Open Record cannot use {platform}'s official API for titles: set it on {platform}.",
    ),
    (
        Key::DestTermsAllowed,
        "Streaming elsewhere at the same time: {platform} allows it.",
    ),
    (
        Key::DestTermsConditions,
        "Streaming elsewhere at the same time: {platform} allows it under conditions.",
    ),
    (
        Key::DestTermsForbidden,
        "Streaming elsewhere at the same time: {platform} forbids it.",
    ),
    (
        Key::DestTermsUnknown,
        "Streaming elsewhere at the same time: Open Record found no rule of {platform}. Check \
         its terms.",
    ),
    (
        Key::DestTermsSource,
        "Read on {date}, and terms change: {source}",
    ),
    (
        Key::DestTermsTwitch,
        "Twitch's viewers must get at least the quality and the attention the others get, \
         nothing may send them to the other stream, and no tool may show the other platforms' \
         chat on the Twitch stream. An exclusivity agreement with Twitch comes first.",
    ),
    (
        Key::DestTermsYoutube,
        "YouTube's help explains how to send the same stream to several platforms at once.",
    ),
    (
        Key::DestTermsKick,
        "In the Kick Partner Program, turn on Kick's multistreaming toggle while you also \
         stream to a platform watched mainly on computers, such as Twitch or YouTube: Kick \
         then pays a lower rate. The Clipping Program does not allow it at all.",
    ),
    (
        Key::DestTermsTiktok,
        "The TikTok pages read give no rule for an ordinary LIVE. They forbid QR codes and \
         other platforms' information on screen, and TikTok Shop's policy for Thailand forbids \
         streaming elsewhere during a Shop LIVE.",
    ),
    (
        Key::DestTermsInstagram,
        "Instagram says streaming software may send to it and to other platforms.",
    ),
    (
        Key::DestTermsFacebook,
        "Facebook's Live rules, its help on streaming software and its developer policies do \
         not speak of it.",
    ),
    (
        Key::DestTermsX,
        "X's help says a multistreaming service can send one stream to X and to other platforms.",
    ),
    (
        Key::DestTermsLinkedin,
        "LinkedIn's help says some streaming tools send to LinkedIn and to another platform at \
         once.",
    ),
    (
        Key::DestTermsSteam,
        "Steam says a stream does not have to be exclusive to it.",
    ),
    (
        Key::DestTermsVimeo,
        "Vimeo's help explains how to send an event to other platforms at once.",
    ),
    (
        Key::DestTermsDailymotion,
        "Dailymotion's help explains how to stream to it and to other platforms at once.",
    ),
    (
        Key::DestTermsMixcloud,
        "Mixcloud's blog only speaks of its own silent preview on Twitch and Facebook, not of \
         the full stream sent elsewhere.",
    ),
    (
        Key::DestTermsTelegram,
        "Telegram's terms and its page on live streams do not speak of it.",
    ),
    (
        Key::DestTermsHuya,
        "Huya's agreement for streamers does not speak of it. Its other rules were not read, \
         and a contract with Huya or a guild may.",
    ),
    (
        Key::DestTermsDouyu,
        "Without its written consent, Douyu's streaming agreement forbids sending the stream \
         to a competing platform, such as Huya, Douyin, Kuaishou or Twitch.",
    ),
    (
        Key::DestTermsWeibo,
        "Weibo's service agreement and its live API page do not speak of it. Its agreement for \
         live streams was not found.",
    ),
    (
        Key::DestTermsNiconico,
        "The platform's own software, N Air, sends a stream to several services at once.",
    ),
    (
        Key::DestTermsOk,
        "Odnoklassniki's blog explains how to send its streams to other platforms at once.",
    ),
    (
        Key::DestTermsRestream,
        "Restream's terms do not speak of streaming beside it. Each platform it forwards to \
         keeps its own rule.",
    ),
    (
        Key::DestTermsCloudflare,
        "Cloudflare Stream can itself forward a stream to other platforms.",
    ),
    (
        Key::DestTermsOwncast,
        "The server is yours, and Owncast's guide names a way to stream to several places at once.",
    ),
    (Key::DestTitle, "Title"),
    (Key::DestTitleHelp, "Up to {max} characters, one line."),
    (
        Key::DestCategoryTwitch,
        "The number of a Twitch category (its game ID).",
    ),
    (
        Key::DestCategoryYoutube,
        "The number of a YouTube video category (its category ID).",
    ),
    (
        Key::DestCategoryKick,
        "The number of a Kick category (its category ID).",
    ),
    (
        Key::DestCategoryX,
        "The identifier of an X live category, such as gaming.",
    ),
    (
        Key::DestCategoryNotANumber,
        "The category is the platform's number for it.",
    ),
    (
        Key::DestTitleBothNeeded,
        "This platform needs a title and a category together.",
    ),
    (
        Key::DestTitlePlatformMax,
        "This platform takes a title of up to {max} characters.",
    ),
    (
        Key::DestTitleRefuses,
        "This platform refuses {characters} in a title.",
    ),
    (
        Key::DestTitleTooLong,
        "the title is longer than {max} characters",
    ),
    (
        Key::DestCategoryTooLong,
        "the category is longer than {max} characters",
    ),
    (
        Key::DestTitleControl,
        "the title must be one line without control characters",
    ),
    (
        Key::DestCategoryControl,
        "the category is an identifier, without spaces or control characters",
    ),
    // The Stream section.
    (Key::DestAutomatic, "Automatic"),
    (Key::DestCanvasNumber, "Canvas {number}"),
    (Key::DestAutomaticCanvas, "Automatic: {canvas}"),
    (Key::DestCanvasOff, "{canvas} (off)"),
    (Key::DestCanvasGone, "Removed canvas"),
    (
        Key::DestBitrateHelpLimit,
        "kbit/s. Empty uses {platform}'s documented maximum, {max} kbit/s, or less: \
         destinations on one canvas share its encoder, at the lowest bitrate they all take. A \
         choice made here can cost this computer one more encoder.",
    ),
    (
        Key::DestBitrateHelp,
        "kbit/s. Empty lets Open Record choose: destinations on one canvas share its encoder, \
         at the lowest bitrate they all take. A choice made here can cost this computer one \
         more encoder.",
    ),
    (
        Key::DestBitrateWhole,
        "Type the bitrate in whole kbit/s, or leave it empty.",
    ),
    (Key::DestBitrateTooLarge, "The bitrate is too large."),
    (Key::DestProgramBitrate, "the program's bitrate"),
    (Key::DestAtMost, "at most {kbps} kbit/s"),
    (Key::DestProgramCodec, "the program's codec"),
    (
        Key::DestStreamsDisplay,
        "Streams the primary display, {video} in {codec}: the software encoder of this \
         computer does not draw the canvases.",
    ),
    (
        Key::DestStreamsCanvas,
        "Streams {canvas} at {width}x{height}, {fps} fps, {video} in {codec}, {audio}.",
    ),
    (
        Key::DestStreamsSmaller,
        "Streams {canvas} made smaller by the software encoder of this computer (640x360 for a \
         1920x1080 canvas, 30 fps at most), {video} in {codec}, {audio}.",
    ),
    (Key::DestRoutedSound, "the routed sound"),
    (Key::DestSoundAt, "sound at {kbps} kbit/s in {channels}"),
    (Key::DestFrameRate, "Frame rate"),
    (Key::DestAudioBitrate, "Audio bitrate (kbit/s)"),
    (Key::DestAudioChannels, "Audio channels"),
    (
        Key::DestLowerRate,
        "{platform} takes at most {max} frames per second, so {max} are streamed.",
    ),
    (Key::DestCanvas, "Canvas"),
    (Key::DestVideoCodec, "Video codec"),
    (Key::DestStream, "Stream"),
    (Key::DestVideoBitrate, "Video bitrate"),
    (
        Key::DestLandscapeOnly,
        "{platform} documents landscape video only.",
    ),
    (
        Key::DestLargerThanDocumented,
        "{platform} documents up to {limit}; this canvas is {size}.",
    ),
    // Why the service refuses a destination.
    (Key::DestWhyGone, "the destination no longer exists"),
    (Key::DestWhyPlatform, "the platform is not in the catalog"),
    (Key::DestWhyChannel, "the channel name is not allowed"),
    (
        Key::DestWhyProtocol,
        "{platform} does not document ingest over {protocol}",
    ),
    (Key::DestWhyUrl, "the server address is not valid"),
    (
        Key::DestWhyUrlNeeded,
        "this platform issues the server URL per account, stream or event: paste it from the \
         platform",
    ),
    (Key::DestWhyKey, "the stream key is not valid"),
    (Key::DestWhyPassphrase, "the SRT passphrase is not valid"),
    (
        Key::DestWhyPassphraseSrt,
        "only an SRT destination takes a passphrase",
    ),
    (
        Key::DestWhyOauth,
        "this platform needs an account sign-in, which is not available yet",
    ),
    (
        Key::DestWhyNoKey,
        "no stream key is stored for this destination",
    ),
    (Key::DestWhyStorage, "storage failed: {error}"),
    (
        Key::DestWhyNoEncoder,
        "no encoder on this computer makes streaming video",
    ),
    (
        Key::DestWhyNoCodec,
        "no encoder on this computer makes {codec}; pick another codec",
    ),
    (
        Key::DestWhyTooLarge,
        "no {codec} encoder on this computer takes {size}; pick a smaller canvas",
    ),
    (
        Key::DestWhyTooFast,
        "no {codec} encoder on this computer takes {fps} frames per second at this size; pick \
         a lower rate",
    ),
    (Key::DestWhyVideo, "video"),
    (
        Key::DestWhyCanvasMissing,
        "the chosen canvas no longer exists; pick another one",
    ),
    (
        Key::DestWhyCanvasOff,
        "the canvas {name} is turned off; turn it on in Settings > Video or pick another one",
    ),
    (
        Key::DestWhyCodec,
        "{platform} takes H.264 only; {codec} goes to a custom server only",
    ),
    (
        Key::DestWhyBitrateRange,
        "the video bitrate must be from {min} to {max} kbit/s",
    ),
    (
        Key::DestWhyBitratePlatform,
        "{platform} takes at most {max} kbit/s of video",
    ),
    (
        Key::DestWhyRateRange,
        "the frame rate must be from 1 to {max} frames per second",
    ),
    (
        Key::DestWhyRatePlatform,
        "{platform} takes at most {max} frames per second",
    ),
    (
        Key::DestWhyRateCanvas,
        "the canvas {name} draws {fps} frames per second; pick that rate or a lower one",
    ),
    (
        Key::DestWhyAudioBitrate,
        "the audio bitrate must be one of 64, 96, 128, 160, 192, 256 or 320 kbit/s",
    ),
];
