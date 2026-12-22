//! The English table of the platforms' restrictions in the destination form (ADR-0294).

use super::Key;

/// The keys of the platforms' restrictions in the destination form with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // What each platform asks for, by its catalog identifier.
    (
        Key::PlatformTwitch,
        "Regional servers come from the Get Ingest Server API, and vertical video needs Dual \
         Format streaming with Enhanced Broadcasting.",
    ),
    (
        Key::PlatformYoutube,
        "The server URL is shown per stream in Live Control Room, first enablement can take up \
         to 24 hours, and vertical video is not documented.",
    ),
    (
        Key::PlatformTiktok,
        "Requires age 18 or the local age of majority and a region-dependent follower count; \
         TikTok provides the server URL and stream key, and neither the protocol nor vertical \
         video is documented.",
    ),
    (
        Key::PlatformInstagram,
        "Live Producer has limited access on instagram.com, the stream key changes for every \
         broadcast, and the page does not say whether the RTMP URL is plain or TLS.",
    ),
    (
        Key::PlatformKick,
        "The server URL and stream key are issued per channel, only H.264 with CBR is \
         accepted, and vertical video is not documented.",
    ),
    (
        Key::PlatformFacebook,
        "The stream URL is issued per live video, a broadcast lasts at most 8 hours, and \
         vertical video is not documented.",
    ),
    (
        Key::PlatformX,
        "The RTMPS server URL and stream key belong to a stream source created in X, and \
         vertical video is not documented.",
    ),
    (
        Key::PlatformLinkedin,
        "Requires LinkedIn Live access, the stream URL and key are generated per event, and \
         vertical video is not documented.",
    ),
    (
        Key::PlatformSteam,
        "Requires a non-limited account that owns the game and the Broadcast Live permission \
         or Store Broadcast Beta membership, gives an RTMP upload server with each token \
         without saying plain or TLS, and accepts 16:9 H.264 at 30 or 60 fps up to 7000 kbps \
         CBR.",
    ),
    (
        Key::PlatformVimeo,
        "Requires a Professional, Studio or Enterprise plan with Events, the stream URL is \
         issued per event, SRT is limited to 1080p30, and vertical video is not documented.",
    ),
    (
        Key::PlatformDailymotion,
        "Dailymotion must enable live streaming on the account, ingest URLs are issued per \
         livestream, and vertical video is not documented.",
    ),
    (
        Key::PlatformMixcloud,
        "Requires a Mixcloud Pro subscription, and vertical video is not documented.",
    ),
    (
        Key::PlatformTelegram,
        "The RTMP server URL and stream key are issued per chat, and neither plain versus TLS \
         RTMP nor vertical video is documented.",
    ),
    (
        Key::PlatformHuya,
        "Remote streaming must first be enabled in the streamer settings, the push address is \
         obtained when going live, and vertical video is not documented.",
    ),
    (
        Key::PlatformDouyu,
        "Accepts any RTMP tool with a stream code fixed per streamer, but neither the server \
         URL nor vertical video is documented.",
    ),
    (
        Key::PlatformSinaweibo,
        "Open to verified media and government Blue V accounts, with both push addresses \
         created per live stream and no protocol documented.",
    ),
    (
        Key::PlatformNiconico,
        "The broadcast URL and stream key come from the broadcast settings of niconico's \
         broadcasting tool, and neither the protocol nor vertical video is documented.",
    ),
    (
        Key::PlatformOdnoklassniki,
        "The stream URL and key come from the group's video encoder settings, and neither the \
         protocol nor vertical video is documented.",
    ),
    (
        Key::PlatformRestream,
        "Regional servers come from Restream's public ingest server list, SRT needs a select \
         paid plan and the passphrase Restream generates, and vertical video is not documented.",
    ),
    (
        Key::PlatformAmazonIvs,
        "The ingest server and stream key are assigned per channel, and SRT needs a passphrase \
         unless the channel allows insecure ingest.",
    ),
    (
        Key::PlatformAmazonIvsRealTime,
        "Publishes to a stage with a participant token as the bearer token, accepts H.264 up \
         to 720p and 8.5 Mbps, and does not document vertical video.",
    ),
    (
        Key::PlatformCloudflare,
        "The stream key is issued per live input, input must stay between 2 and 14 Mbps of \
         H.264 with closed GOPs of 2 to 10 seconds, and vertical video is not documented.",
    ),
    (
        Key::PlatformOwncast,
        "Self-hosted: the server URL is the user's own Owncast server and the stream key is \
         defined in its admin; vertical video is not documented.",
    ),
];
