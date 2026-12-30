//! Streaming platform catalog (TASK.md section 9: destination registry and
//! provider capability matrix).
//!
//! A [`PlatformInfo`] describes what Open Record knows about one streaming
//! platform: how to reach its ingest, how the user authenticates, and the
//! limits the platform documents. Every entry must cite the official page
//! its data comes from ([`PlatformInfo::docs_url`]); nothing here may be
//! guessed. The catalog is data only: credentials and the user's own
//! destinations live elsewhere.
//!
//! # Conventions
//!
//! - **Ingest.** An [`IngestEndpoint`] with a URL is a fixed server printed
//!   on an official page, stream key removed (a `{stream_key}` template is
//!   cut off, the rest is kept as printed). An endpoint with an empty URL
//!   means the protocol and its URL scheme are documented but the platform
//!   issues the server per account, stream, event or channel: the user
//!   pastes it, and `restrictions` says where it comes from. A platform
//!   with no endpoint at all documents no URL scheme on the pages read
//!   (some say "RTMP" without telling plain RTMP from RTMPS); the user
//!   pastes the server URL and its scheme decides the protocol.
//! - **Authentication.** [`AuthMethod::OAuthOrStreamKey`] only when an
//!   official page documents both a stream key to paste and an API that
//!   needs an OAuth or user access token.
//! - **Brand colour.** [`PlatformInfo::brand_rgb`] comes only from a hex
//!   value printed on the platform's official brand page; every other entry
//!   uses [`UNBRANDED_RGB`].
//! - **Limits.** [`PlatformInfo::limits`] is `Some` only when the width,
//!   height, frame rate and bitrate are all documented. The bitrate is the
//!   highest documented H.264 figure at the highest documented resolution.
//!   The frame is kept as the page prints it, so a portrait-first platform
//!   has a width smaller than its height (Instagram: 720x1280). A height
//!   written as "1080p" or "720p" is read as a 16:9 landscape frame
//!   (1920x1080, 1280x720). Partial figures go into `restrictions`.
//! - **Orientation.** [`Orientation::Portrait`] or [`Orientation::Both`]
//!   only when vertical ingest is documented; otherwise
//!   [`Orientation::Landscape`], and `restrictions` says vertical video is
//!   not documented unless a page requires a landscape frame.
//! - **Audio tracks.** [`PlatformInfo::rtmp_audio_tracks`] is 1 for
//!   every entry but Twitch, whose second track is the VOD track (a mix
//!   kept out of the past broadcasts) that OBS sends as its "Twitch VOD
//!   Track". This value does not come from a page listed below: it was
//!   set from what OBS and FFmpeg send, and the owner checks it against
//!   Twitch's own documentation (ADR-0181).
//! - **Order.** Platforms named by TASK.md section 9 first, then the other
//!   social and video platforms, regional platforms, professional services,
//!   self-hosted servers, and the custom endpoint last.
//!
//! # Sources
//!
//! Every page below was read on 2026-12-12. Only what these pages print is
//! in the catalog.
//!
//! - Twitch: <https://dev.twitch.tv/docs/video-broadcast/> (stream key,
//!   RTMP), <https://ingest.twitch.tv/ingests> ("Default" RTMP and RTMPS
//!   templates, 14 ingests), <https://dev.twitch.tv/docs/api/reference/streams>
//!   (Get Stream Key needs a user access token),
//!   <https://help.twitch.tv/articles/en_US/Knowledge/broadcasting-guidelines>
//!   (1080p60 at 6000 kbps), and
//!   <https://help.twitch.tv/articles/en_US/Knowledge/dual-format-vertical-video>
//!   (vertical only as a second stream beside the horizontal one, through
//!   Enhanced Broadcasting, so the entry stays landscape).
//!   <https://brand.twitch.com/> prints no colour value.
//! - YouTube: <https://support.google.com/youtube/answer/2853702> (RTMP and
//!   RTMPS, 3840x2160 up to 60 fps, 50 Mbps H.264 at 2160p60),
//!   <https://support.google.com/youtube/answer/2907883> (server URL and
//!   stream key, up to 24 hours for first enablement),
//!   <https://support.google.com/youtube/answer/10364924> (RTMPS URL from
//!   Live Control Room),
//!   <https://developers.google.com/youtube/v3/live/guides/rtmps-ingestion>
//!   and <https://developers.google.com/youtube/v3/live/docs/liveStreams>
//!   (no fixed host printed), and
//!   <https://developers.google.com/youtube/v3/live/docs/liveStreams/insert>
//!   (OAuth scopes). <https://brand.youtube/> prints no colour value.
//! - TikTok: <https://www.tiktok.com/live/creator-networks/en/blog/how-to-go-live-on-tiktok>
//!   (server URL and stream key from TikTok, age 18 or majority,
//!   region-dependent followers). The TikTok support pages did not render.
//! - Instagram: <https://about.instagram.com/blog/tips-and-tricks/instagram-live-producer>
//!   ("Custom RTMP" with no URL scheme printed, a key refreshed for every
//!   broadcast, 720x1280, up to 60 fps, 2250-6000 kbps, 9:16 recommended
//!   but not required).
//!   <https://help.instagram.com/292478487812558> did not render.
//! - Kick: <https://help.kick.com/en/articles/7066931-how-to-stream-on-kick-com>
//!   (per-channel server and key, 1920x1080, 60 fps, 8000 kbps, H.264).
//!   The page prints the server URL only in its LiveU example, an
//!   `rtmps://` URL on port 443; that example is the only source of the
//!   RTMPS scheme.
//! - Facebook: <https://developers.facebook.com/documentation/live-video-api/guides/streaming>
//!   (RTMP and RTMPS URLs per live video, user access token),
//!   <https://developers.facebook.com/documentation/live-video-api/getting-started>
//!   (stream key component for streaming software) and
//!   <https://developers.facebook.com/documentation/live-video-api/best-practices>
//!   (8 hours at most). The pages print two different hosts, so no fixed
//!   server is listed. <https://www.facebook.com/help/587160588142067> did
//!   not render.
//! - X: <https://docs.x.com/livestream-api/sources/overview> (persistent
//!   RTMPS source, stream key, OAuth 2.0) and
//!   <https://docs.x.com/livestream-api/sources/create-source>.
//!   help.x.com answered 403.
//! - LinkedIn: <https://www.linkedin.com/help/linkedin/answer/a564446>
//!   (RTMP and RTMPS, key per event) and
//!   <https://www.linkedin.com/help/linkedin/answer/a567498> (1080p
//!   maximum, 30 fps, 6 Mbps maximum).
//! - Steam: <https://partner.steamgames.com/doc/store/broadcast/setting_up>
//!   (Broadcast Live permission or Store Broadcast Beta membership, RTMP
//!   upload server per token with no URL scheme printed, 16:9, 30 or 60
//!   fps, 7000 kbps CBR, no resolution).
//!   <https://partner.steamgames.com/doc/marketing/branding> prints no
//!   colour value.
//! - Vimeo: <https://help.vimeo.com/hc/en-us/articles/35052933757073-About-streaming-protocols-supported-by-Vimeo>,
//!   <https://help.vimeo.com/hc/en-us/articles/35016852545297> (plans,
//!   stream URL and ID per event) and <https://vimeo.com/press/media-kit>
//!   ("Vimeo Blue", #17D5FF).
//! - Dailymotion: <https://developers.dailymotion.com/docs/create-and-schedule-a-live-event>
//!   (RTMP and SRT URLs per livestream, access token scopes, live enabled
//!   on request). The FAQ answered 403.
//! - Mixcloud: <https://www.mixcloud.com/blog/2020/05/28/how-to-get-set-up-on-mixcloud-live/>
//!   (Mixcloud's own blog: server URL, stream key, Mixcloud Pro).
//!   help.mixcloud.com answered 403.
//! - Telegram: <https://core.telegram.org/api/group-calls>
//!   (phone.getGroupCallStreamRtmpUrl returns "the RTMP server URL and
//!   stream key" per chat; no URL scheme printed).
//! - Huya: <https://help.huya.com/355> (remote streaming; the user's push
//!   address, obtained when going live, is split into an `rtmp://` server
//!   and a key, so no fixed server is listed).
//! - Douyu: <https://www.douyu.com/cms/detail/10020.shtml> (any RTMP tool,
//!   fixed stream code; no server URL or scheme printed).
//! - Weibo: <https://open.weibo.com/wiki/Live/PC> (verified media and
//!   government accounts, 1280x720, 60 fps, 2500 kbps maximum).
//! - niconico: <https://blog.nicovideo.jp/niconews/235926.html> and
//!   <https://blog.nicovideo.jp/niconews/128534.html> (broadcast URL and
//!   stream key, fixed per broadcaster; no protocol named).
//! - Odnoklassniki: <https://insideok.ru/blog/kak-provodit-transljacii-v-ok-s-pomoshhju-obs-studio/>
//!   (OK's own blog: stream URL and key; resolutions up to 4K without a
//!   4K bitrate; no protocol named).
//! - Restream: <https://developers.restream.io/public-api/servers>
//!   ("Autodetect" `rtmp://live.restream.io/live`),
//!   <https://support.restream.io/en/articles/9943983-how-to-stream-to-restream-using-srt>
//!   (`srt://live.restream.io:2010`, select paid plans, a stream ID and a
//!   passphrase generated by Restream) and
//!   <https://developers.restream.io/private-api/stream-key> (OAuth
//!   scope `stream.read`).
//! - Amazon IVS: <https://docs.aws.amazon.com/ivs/latest/LowLatencyUserGuide/streaming-config.html>
//!   (RTMPS, RTMP and SRT per channel, 1080p60 at 8.5 Mbps, portrait by
//!   swapping the dimensions).
//! - Amazon IVS Real-Time: <https://docs.aws.amazon.com/ivs/latest/RealTimeUserGuide/obs-whip-support.html>
//!   (WHIP server `https://global.whip.live-video.net`, participant token,
//!   720p at 8.5 Mbps).
//! - Cloudflare Stream: <https://developers.cloudflare.com/stream/stream-live/start-stream-live/>
//!   (`rtmps://live.cloudflare.com:443/live/`, SRT per live input,
//!   2-14 Mbps). <https://www.cloudflare.com/trademark/> prints no colour
//!   value.
//! - Owncast: <https://owncast.online/docs/broadcasting/obs/> (the user's
//!   own server, stream keys defined in its admin).
//!
//! Brand pages that print no colour value were also read for Facebook,
//! Instagram and Mixcloud; the X brand toolkit answered 403.
//!
//! # Not in the catalog
//!
//! Candidates dropped because no official page could be read on
//! 2026-12-12:
//!
//! - Trovo: support.trovo.live and developer.trovo.live did not resolve.
//! - DLive: help.dlive.tv failed the TLS handshake.
//! - Rumble: the official Rumble Studio OBS guide covers RTMP input into
//!   Studio, not ingest to Rumble; no official ingest page was found.
//! - Bilibili and Kuaishou: the official pages found render no content.
//! - SOOP: the official OpenAPI page answered 404.
//! - Picarto and Nimo TV: no official ingest page was found.
//! - VK Video Live and CHZZK: vk.com, vkvideo.ru and chzzk.naver.com refuse
//!   the documentation fetcher.

use std::fmt;

use crate::stream::Protocol;

/// Stable identifier of a platform in the catalog, such as `"twitch"`.
/// Lower-case ASCII, digits and `-` only; never shown to the user.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PlatformId(String);

impl PlatformId {
    /// The identifier `id`.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The identifier as a string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The identifier of the user-defined endpoint platform.
    #[must_use]
    pub fn custom() -> Self {
        Self::new(CUSTOM_ID)
    }
}

impl fmt::Display for PlatformId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Identifier of the user-defined endpoint entry.
pub const CUSTOM_ID: &str = "custom";

/// Identifier of [`PLUGIN`].
pub const PLUGIN_ID: &str = "plugin";

/// Neutral grey used as [`PlatformInfo::brand_rgb`] when no official brand
/// page states the platform's colour.
pub const UNBRANDED_RGB: u32 = 0x0064_6A73;

/// How the user proves to a platform that they may stream to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuthMethod {
    /// A stream key copied from the platform's dashboard.
    StreamKey,
    /// An OAuth sign-in; the platform hands out ingest details through its
    /// API.
    OAuth,
    /// Either of the above.
    OAuthOrStreamKey,
}

/// Broad family of a platform, used to group the catalog in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlatformCategory {
    /// Live streaming centred on games.
    Gaming,
    /// Social networks with a live feature.
    Social,
    /// General video platforms with live streaming.
    Video,
    /// Regional platforms (for example China, Korea, Russia).
    Regional,
    /// Business, events and professional broadcasting.
    Professional,
    /// Services the user hosts or configures themselves.
    SelfHosted,
}

/// Orientation a platform accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Orientation {
    /// 16:9 and other landscape frames.
    Landscape,
    /// 9:16 vertical frames.
    Portrait,
    /// Both.
    Both,
}

/// One documented ingest endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IngestEndpoint {
    /// Transport of the endpoint.
    pub protocol: Protocol,
    /// Server URL without the stream key. Empty when the platform gives
    /// every account its own server and the user must paste it.
    pub url: &'static str,
    /// Region or label shown next to the URL ("Global", "EU West").
    pub region: &'static str,
}

/// Limits a platform documents for its ingest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VideoLimits {
    /// Largest accepted frame width, in pixels.
    pub max_width: u32,
    /// Largest accepted frame height, in pixels.
    pub max_height: u32,
    /// Highest accepted frame rate.
    pub max_fps: u32,
    /// Highest recommended or accepted video bitrate, in kbit/s.
    pub max_video_kbps: u32,
}

/// What Open Record knows about one streaming platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlatformInfo {
    /// Stable identifier, see [`PlatformId`].
    pub id: &'static str,
    /// Display name, as the platform writes it.
    pub name: &'static str,
    /// Brand colour, 0xRRGGBB, used for the monogram shown when no logo
    /// asset is available.
    pub brand_rgb: u32,
    /// Family of the platform.
    pub category: PlatformCategory,
    /// How the user authenticates.
    pub auth: AuthMethod,
    /// Documented ingest endpoints, preferred first.
    pub ingest: &'static [IngestEndpoint],
    /// Documented limits, if the platform publishes them.
    pub limits: Option<VideoLimits>,
    /// Accepted orientation.
    pub orientation: Orientation,
    /// Eligibility rules and restrictions, in one sentence (for example
    /// "Requires 1,000 followers"). Empty if none are documented.
    pub restrictions: &'static str,
    /// Audio tracks the platform's RTMP and RTMPS ingest takes: the
    /// first in a legacy FLV tag, each later one through Enhanced RTMP
    /// multitrack audio (ADR-0181). 1 unless a second track is known to
    /// be taken; never 0.
    pub rtmp_audio_tracks: u8,
    /// Official page the ingest data and limits come from.
    pub docs_url: &'static str,
}

impl PlatformInfo {
    /// The platform's identifier.
    #[must_use]
    pub fn platform_id(&self) -> PlatformId {
        PlatformId::new(self.id)
    }

    /// Whether this is the user-defined endpoint entry.
    #[must_use]
    pub fn is_custom(&self) -> bool {
        self.id == CUSTOM_ID
    }

    /// Whether this stands for an installed plugin ([`PLUGIN`]).
    #[must_use]
    pub fn is_plugin(&self) -> bool {
        self.id == PLUGIN_ID
    }

    /// Whether an account can be linked to one of its destinations: to
    /// stream, or, on Kick, which streams with a key only, to write in its
    /// chat through the platform's public API (ADR-0305).
    #[must_use]
    pub fn offers_sign_in(&self) -> bool {
        self.auth != AuthMethod::StreamKey || self.id == "kick"
    }

    /// The platform's own page that gives the user a server and a key, for
    /// a platform whose API gives neither to a desktop app (ADR-0370):
    /// TikTok's LIVE Center (<https://livecenter.tiktok.com/>), and
    /// Instagram, whose Live Producer opens from the site's add button.
    #[must_use]
    pub fn key_page(&self) -> Option<&'static str> {
        match self.id {
            "tiktok" => Some("https://livecenter.tiktok.com/activity/obs_onboarding"),
            "instagram" => Some("https://www.instagram.com/"),
            _ => None,
        }
    }

    /// Whether the platform documents an ingest over `protocol`, with a
    /// fixed server or with a server issued per account.
    #[must_use]
    pub fn supports(&self, protocol: Protocol) -> bool {
        self.endpoints(protocol).next().is_some()
    }

    /// The documented endpoints for `protocol`, preferred first.
    pub fn endpoints(&self, protocol: Protocol) -> impl Iterator<Item = &IngestEndpoint> {
        self.ingest
            .iter()
            .filter(move |endpoint| endpoint.protocol == protocol)
    }

    /// The first fixed server URL documented for `protocol`, or `None`
    /// when the platform documents none (the server is then issued per
    /// account, stream or event and the user must paste it).
    #[must_use]
    pub fn default_url(&self, protocol: Protocol) -> Option<&'static str> {
        self.ingest
            .iter()
            .find(|endpoint| endpoint.protocol == protocol && !endpoint.url.is_empty())
            .map(|endpoint| endpoint.url)
    }
}

/// The user-defined endpoint: any RTMP(S), SRT or WHIP server.
pub const CUSTOM: PlatformInfo = PlatformInfo {
    id: CUSTOM_ID,
    name: "Custom server",
    brand_rgb: 0x007C_3AED,
    category: PlatformCategory::SelfHosted,
    auth: AuthMethod::StreamKey,
    ingest: &[],
    limits: None,
    orientation: Orientation::Both,
    restrictions: "",
    rtmp_audio_tracks: 1,
    docs_url: "",
};

/// An installed plugin that takes the stream (ADR-0452). No platform, so
/// not in [`PLATFORMS`], but [`find`] knows it.
pub const PLUGIN: PlatformInfo = PlatformInfo {
    id: PLUGIN_ID,
    name: "Plugin",
    ingest: &[issued(Protocol::Plugin, "Installed plugin")],
    ..CUSTOM
};

/// An endpoint over `protocol` whose server the platform issues per
/// account, stream, event or channel (see the module conventions).
const fn issued(protocol: Protocol, region: &'static str) -> IngestEndpoint {
    IngestEndpoint {
        protocol,
        url: "",
        region,
    }
}

/// A fixed server printed on an official page.
const fn fixed(protocol: Protocol, url: &'static str, region: &'static str) -> IngestEndpoint {
    IngestEndpoint {
        protocol,
        url,
        region,
    }
}

/// The catalog, in display order. The custom endpoint is always last. The
/// sources of every entry are listed in the module documentation.
pub static PLATFORMS: &[PlatformInfo] = &[
    PlatformInfo {
        id: "twitch",
        name: "Twitch",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Gaming,
        auth: AuthMethod::OAuthOrStreamKey,
        ingest: &[
            fixed(
                Protocol::Rtmps,
                "rtmps://ingest.global-contribute.live-video.net/app/",
                "Default",
            ),
            fixed(
                Protocol::Rtmp,
                "rtmp://ingest.global-contribute.live-video.net/app/",
                "Default",
            ),
        ],
        limits: Some(VideoLimits {
            max_width: 1920,
            max_height: 1080,
            max_fps: 60,
            max_video_kbps: 6000,
        }),
        orientation: Orientation::Landscape,
        restrictions: "Regional servers come from the Get Ingest Server API, and vertical video needs Dual Format streaming with Enhanced Broadcasting.",
        // The stream's mix, then the VOD track (ADR-0181, owner to check).
        rtmp_audio_tracks: 2,
        docs_url: "https://dev.twitch.tv/docs/video-broadcast/",
    },
    PlatformInfo {
        id: "youtube",
        name: "YouTube",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Video,
        auth: AuthMethod::OAuthOrStreamKey,
        ingest: &[
            issued(Protocol::Rtmps, "Per stream"),
            issued(Protocol::Rtmp, "Per stream"),
        ],
        limits: Some(VideoLimits {
            max_width: 3840,
            max_height: 2160,
            max_fps: 60,
            max_video_kbps: 50_000,
        }),
        orientation: Orientation::Landscape,
        restrictions: "The server URL is shown per stream in Live Control Room, first enablement can take up to 24 hours, and vertical video is not documented.",
        rtmp_audio_tracks: 1,
        docs_url: "https://support.google.com/youtube/answer/2853702",
    },
    PlatformInfo {
        id: "tiktok",
        name: "TikTok",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Social,
        auth: AuthMethod::StreamKey,
        ingest: &[],
        limits: None,
        orientation: Orientation::Landscape,
        restrictions: "Requires age 18 or the local age of majority and a region-dependent follower count; TikTok provides the server URL and stream key, and neither the protocol nor vertical video is documented.",
        rtmp_audio_tracks: 1,
        docs_url: "https://www.tiktok.com/live/creator-networks/en/blog/how-to-go-live-on-tiktok",
    },
    PlatformInfo {
        id: "instagram",
        name: "Instagram",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Social,
        auth: AuthMethod::StreamKey,
        ingest: &[],
        limits: Some(VideoLimits {
            max_width: 720,
            max_height: 1280,
            max_fps: 60,
            max_video_kbps: 6000,
        }),
        orientation: Orientation::Both,
        restrictions: "Live Producer has limited access on instagram.com, the stream key changes for every broadcast, and the page does not say whether the RTMP URL is plain or TLS.",
        rtmp_audio_tracks: 1,
        docs_url: "https://about.instagram.com/blog/tips-and-tricks/instagram-live-producer",
    },
    PlatformInfo {
        id: "kick",
        name: "Kick",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Gaming,
        auth: AuthMethod::StreamKey,
        ingest: &[issued(Protocol::Rtmps, "Per channel")],
        limits: Some(VideoLimits {
            max_width: 1920,
            max_height: 1080,
            max_fps: 60,
            max_video_kbps: 8000,
        }),
        orientation: Orientation::Landscape,
        restrictions: "The server URL and stream key are issued per channel, only H.264 with CBR is accepted, and vertical video is not documented.",
        rtmp_audio_tracks: 1,
        docs_url: "https://help.kick.com/en/articles/7066931-how-to-stream-on-kick-com",
    },
    PlatformInfo {
        id: "facebook",
        name: "Facebook",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Social,
        auth: AuthMethod::OAuthOrStreamKey,
        ingest: &[
            issued(Protocol::Rtmps, "Per live video"),
            issued(Protocol::Rtmp, "Per live video"),
        ],
        limits: None,
        orientation: Orientation::Landscape,
        restrictions: "The stream URL is issued per live video, a broadcast lasts at most 8 hours, and vertical video is not documented.",
        rtmp_audio_tracks: 1,
        docs_url: "https://developers.facebook.com/documentation/live-video-api/guides/streaming",
    },
    PlatformInfo {
        id: "x",
        name: "X",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Social,
        auth: AuthMethod::OAuthOrStreamKey,
        ingest: &[issued(Protocol::Rtmps, "Per source")],
        limits: None,
        orientation: Orientation::Landscape,
        restrictions: "The RTMPS server URL and stream key belong to a stream source created in X, and vertical video is not documented.",
        rtmp_audio_tracks: 1,
        docs_url: "https://docs.x.com/livestream-api/sources/overview",
    },
    PlatformInfo {
        id: "linkedin",
        name: "LinkedIn",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Professional,
        auth: AuthMethod::StreamKey,
        ingest: &[
            issued(Protocol::Rtmps, "Per event"),
            issued(Protocol::Rtmp, "Per event"),
        ],
        limits: Some(VideoLimits {
            max_width: 1920,
            max_height: 1080,
            max_fps: 30,
            max_video_kbps: 6000,
        }),
        orientation: Orientation::Landscape,
        restrictions: "Requires LinkedIn Live access, the stream URL and key are generated per event, and vertical video is not documented.",
        rtmp_audio_tracks: 1,
        docs_url: "https://www.linkedin.com/help/linkedin/answer/a564446",
    },
    PlatformInfo {
        id: "steam",
        name: "Steam",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Gaming,
        auth: AuthMethod::StreamKey,
        ingest: &[],
        limits: None,
        orientation: Orientation::Landscape,
        restrictions: "Requires a non-limited account that owns the game and the Broadcast Live permission or Store Broadcast Beta membership, gives an RTMP upload server with each token without saying plain or TLS, and accepts 16:9 H.264 at 30 or 60 fps up to 7000 kbps CBR.",
        rtmp_audio_tracks: 1,
        docs_url: "https://partner.steamgames.com/doc/store/broadcast/setting_up",
    },
    PlatformInfo {
        id: "vimeo",
        name: "Vimeo",
        brand_rgb: 0x0017_D5FF,
        category: PlatformCategory::Video,
        auth: AuthMethod::StreamKey,
        ingest: &[
            issued(Protocol::Rtmps, "Per event"),
            issued(Protocol::Rtmp, "Per event"),
            issued(Protocol::Srt, "Per event"),
        ],
        limits: None,
        orientation: Orientation::Landscape,
        restrictions: "Requires a Professional, Studio or Enterprise plan with Events, the stream URL is issued per event, SRT is limited to 1080p30, and vertical video is not documented.",
        rtmp_audio_tracks: 1,
        docs_url: "https://help.vimeo.com/hc/en-us/articles/35052933757073-About-streaming-protocols-supported-by-Vimeo",
    },
    PlatformInfo {
        id: "dailymotion",
        name: "Dailymotion",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Video,
        auth: AuthMethod::OAuthOrStreamKey,
        ingest: &[
            issued(Protocol::Rtmp, "Per livestream"),
            issued(Protocol::Srt, "Per livestream"),
        ],
        limits: None,
        orientation: Orientation::Landscape,
        restrictions: "Dailymotion must enable live streaming on the account, ingest URLs are issued per livestream, and vertical video is not documented.",
        rtmp_audio_tracks: 1,
        docs_url: "https://developers.dailymotion.com/docs/create-and-schedule-a-live-event",
    },
    PlatformInfo {
        id: "mixcloud",
        name: "Mixcloud",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Video,
        auth: AuthMethod::StreamKey,
        ingest: &[fixed(
            Protocol::Rtmp,
            "rtmp://rtmp.mixcloud.com/broadcast",
            "Default",
        )],
        limits: None,
        orientation: Orientation::Landscape,
        restrictions: "Requires a Mixcloud Pro subscription, and vertical video is not documented.",
        rtmp_audio_tracks: 1,
        docs_url: "https://www.mixcloud.com/blog/2020/05/28/how-to-get-set-up-on-mixcloud-live/",
    },
    PlatformInfo {
        id: "telegram",
        name: "Telegram",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Social,
        auth: AuthMethod::StreamKey,
        ingest: &[],
        limits: None,
        orientation: Orientation::Landscape,
        restrictions: "The RTMP server URL and stream key are issued per chat, and neither plain versus TLS RTMP nor vertical video is documented.",
        rtmp_audio_tracks: 1,
        docs_url: "https://core.telegram.org/api/group-calls",
    },
    PlatformInfo {
        id: "huya",
        name: "Huya",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Regional,
        auth: AuthMethod::StreamKey,
        ingest: &[issued(Protocol::Rtmp, "Push address")],
        limits: None,
        orientation: Orientation::Landscape,
        restrictions: "Remote streaming must first be enabled in the streamer settings, the push address is obtained when going live, and vertical video is not documented.",
        rtmp_audio_tracks: 1,
        docs_url: "https://help.huya.com/355",
    },
    PlatformInfo {
        id: "douyu",
        name: "Douyu",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Regional,
        auth: AuthMethod::StreamKey,
        ingest: &[],
        limits: None,
        orientation: Orientation::Landscape,
        restrictions: "Accepts any RTMP tool with a stream code fixed per streamer, but neither the server URL nor vertical video is documented.",
        rtmp_audio_tracks: 1,
        docs_url: "https://www.douyu.com/cms/detail/10020.shtml",
    },
    PlatformInfo {
        id: "sinaweibo",
        name: "Weibo",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Regional,
        auth: AuthMethod::StreamKey,
        ingest: &[],
        limits: Some(VideoLimits {
            max_width: 1280,
            max_height: 720,
            max_fps: 60,
            max_video_kbps: 2500,
        }),
        orientation: Orientation::Landscape,
        restrictions: "Open to verified media and government Blue V accounts, with both push addresses created per live stream and no protocol documented.",
        rtmp_audio_tracks: 1,
        docs_url: "https://open.weibo.com/wiki/Live/PC",
    },
    PlatformInfo {
        id: "niconico",
        name: "niconico",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Regional,
        auth: AuthMethod::StreamKey,
        ingest: &[],
        limits: None,
        orientation: Orientation::Landscape,
        restrictions: "The broadcast URL and stream key come from the broadcast settings of niconico's broadcasting tool, and neither the protocol nor vertical video is documented.",
        rtmp_audio_tracks: 1,
        docs_url: "https://blog.nicovideo.jp/niconews/235926.html",
    },
    PlatformInfo {
        id: "odnoklassniki",
        name: "Odnoklassniki",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Regional,
        auth: AuthMethod::StreamKey,
        ingest: &[],
        limits: None,
        orientation: Orientation::Landscape,
        restrictions: "The stream URL and key come from the group's video encoder settings, and neither the protocol nor vertical video is documented.",
        rtmp_audio_tracks: 1,
        docs_url: "https://insideok.ru/blog/kak-provodit-transljacii-v-ok-s-pomoshhju-obs-studio/",
    },
    PlatformInfo {
        id: "restream",
        name: "Restream",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Professional,
        auth: AuthMethod::OAuthOrStreamKey,
        ingest: &[
            fixed(Protocol::Rtmp, "rtmp://live.restream.io/live", "Autodetect"),
            fixed(Protocol::Srt, "srt://live.restream.io:2010", "Default"),
        ],
        limits: None,
        orientation: Orientation::Landscape,
        restrictions: "Regional servers come from Restream's public ingest server list, SRT needs a select paid plan and the passphrase Restream generates, and vertical video is not documented.",
        rtmp_audio_tracks: 1,
        docs_url: "https://developers.restream.io/public-api/servers",
    },
    PlatformInfo {
        id: "amazon-ivs",
        name: "Amazon IVS",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Professional,
        auth: AuthMethod::StreamKey,
        ingest: &[
            issued(Protocol::Rtmps, "Per channel"),
            issued(Protocol::Rtmp, "Per channel"),
            issued(Protocol::Srt, "Per channel"),
        ],
        limits: Some(VideoLimits {
            max_width: 1920,
            max_height: 1080,
            max_fps: 60,
            max_video_kbps: 8500,
        }),
        orientation: Orientation::Both,
        restrictions: "The ingest server and stream key are assigned per channel, and SRT needs a passphrase unless the channel allows insecure ingest.",
        rtmp_audio_tracks: 1,
        docs_url: "https://docs.aws.amazon.com/ivs/latest/LowLatencyUserGuide/streaming-config.html",
    },
    PlatformInfo {
        id: "amazon-ivs-real-time",
        name: "Amazon IVS Real-Time",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Professional,
        auth: AuthMethod::StreamKey,
        ingest: &[fixed(
            Protocol::Whip,
            "https://global.whip.live-video.net",
            "Global",
        )],
        limits: None,
        orientation: Orientation::Landscape,
        restrictions: "Publishes to a stage with a participant token as the bearer token, accepts H.264 up to 720p and 8.5 Mbps, and does not document vertical video.",
        rtmp_audio_tracks: 1,
        docs_url: "https://docs.aws.amazon.com/ivs/latest/RealTimeUserGuide/obs-whip-support.html",
    },
    PlatformInfo {
        id: "cloudflare",
        name: "Cloudflare Stream",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Professional,
        auth: AuthMethod::StreamKey,
        ingest: &[
            fixed(Protocol::Rtmps, "rtmps://live.cloudflare.com:443/live/", "Default"),
            issued(Protocol::Srt, "Per live input"),
        ],
        limits: None,
        orientation: Orientation::Landscape,
        restrictions: "The stream key is issued per live input, input must stay between 2 and 14 Mbps of H.264 with closed GOPs of 2 to 10 seconds, and vertical video is not documented.",
        rtmp_audio_tracks: 1,
        docs_url: "https://developers.cloudflare.com/stream/stream-live/start-stream-live/",
    },
    PlatformInfo {
        id: "owncast",
        name: "Owncast",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::SelfHosted,
        auth: AuthMethod::StreamKey,
        ingest: &[issued(Protocol::Rtmp, "Your server")],
        limits: None,
        orientation: Orientation::Landscape,
        restrictions: "Self-hosted: the server URL is the user's own Owncast server and the stream key is defined in its admin; vertical video is not documented.",
        rtmp_audio_tracks: 1,
        docs_url: "https://owncast.online/docs/broadcasting/obs/",
    },
    CUSTOM,
];

/// The catalog entry for `id`, or [`PLUGIN`], if any.
#[must_use]
pub fn find(id: &PlatformId) -> Option<&'static PlatformInfo> {
    PLATFORMS
        .iter()
        .chain(std::iter::once(&PLUGIN))
        .find(|platform| platform.id == id.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_unique_and_well_formed() {
        let mut seen = std::collections::HashSet::new();
        for platform in PLATFORMS {
            assert!(seen.insert(platform.id), "duplicate id {}", platform.id);
            assert!(
                platform
                    .id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "malformed id {}",
                platform.id
            );
            assert_ne!(platform.name, "");
        }
    }

    #[test]
    fn the_custom_endpoint_is_last_and_findable() {
        assert_eq!(PLATFORMS.last().map(|p| p.id), Some(CUSTOM_ID));
        assert_eq!(
            find(&PlatformId::custom()).map(|p| p.name),
            Some("Custom server")
        );
        assert!(find(&PlatformId::new("no-such-platform")).is_none());
    }

    #[test]
    fn a_plugin_is_known_without_being_a_platform_of_the_catalog() {
        let plugin = find(&PlatformId::new(PLUGIN_ID)).unwrap();
        assert!(plugin.is_plugin() && !plugin.is_custom() && !plugin.offers_sign_in());
        assert!(PLATFORMS.iter().all(|platform| !platform.is_plugin()));
        for protocol in Protocol::ALL {
            assert_eq!(plugin.supports(protocol), protocol == Protocol::Plugin);
        }
    }

    #[test]
    fn endpoint_helpers_tell_fixed_servers_from_per_account_ones() {
        const SAMPLE: PlatformInfo = PlatformInfo {
            id: "sample",
            name: "Sample",
            brand_rgb: UNBRANDED_RGB,
            category: PlatformCategory::Video,
            auth: AuthMethod::StreamKey,
            ingest: &[
                IngestEndpoint {
                    protocol: Protocol::Rtmps,
                    url: "",
                    region: "Per account",
                },
                IngestEndpoint {
                    protocol: Protocol::Rtmps,
                    url: "rtmps://ingest.example.test/live",
                    region: "Global",
                },
                IngestEndpoint {
                    protocol: Protocol::Srt,
                    url: "",
                    region: "Per stream",
                },
            ],
            limits: None,
            orientation: Orientation::Landscape,
            restrictions: "",
            rtmp_audio_tracks: 1,
            docs_url: "https://example.test/docs",
        };
        assert!(SAMPLE.supports(Protocol::Rtmps));
        assert!(SAMPLE.supports(Protocol::Srt));
        assert!(!SAMPLE.supports(Protocol::Rtmp));
        assert!(!SAMPLE.supports(Protocol::Whip));
        assert_eq!(SAMPLE.endpoints(Protocol::Rtmps).count(), 2);
        assert_eq!(
            SAMPLE.default_url(Protocol::Rtmps),
            Some("rtmps://ingest.example.test/live")
        );
        assert_eq!(SAMPLE.default_url(Protocol::Srt), None);
        assert_eq!(SAMPLE.default_url(Protocol::Rtmp), None);
        assert!(!SAMPLE.is_custom());
        assert!(CUSTOM.is_custom());
    }

    #[test]
    fn every_listed_platform_cites_its_source() {
        for platform in PLATFORMS.iter().filter(|p| p.id != CUSTOM_ID) {
            assert!(
                platform.docs_url.starts_with("https://"),
                "{} has no official source",
                platform.id
            );
            assert!(
                !platform.docs_url.contains(char::is_whitespace),
                "{} has a malformed source URL",
                platform.id
            );
        }
    }

    #[test]
    fn the_catalog_covers_the_platforms_task_9_names_and_stays_small() {
        for id in [
            "twitch",
            "youtube",
            "tiktok",
            "instagram",
            "kick",
            CUSTOM_ID,
        ] {
            assert!(find(&PlatformId::new(id)).is_some(), "{id} is missing");
        }
        assert!(PLATFORMS.len() <= 31, "{} entries", PLATFORMS.len());
        assert_eq!(PLATFORMS.iter().filter(|p| p.is_custom()).count(), 1);
    }

    #[test]
    fn fixed_ingest_urls_match_their_protocol_and_carry_no_key() {
        for platform in PLATFORMS {
            for endpoint in platform.ingest.iter().filter(|e| !e.url.is_empty()) {
                let prefix = format!("{}://", endpoint.protocol.scheme());
                let url = endpoint.url;
                assert!(
                    url.starts_with(&prefix),
                    "{}: {url} is not a {prefix} URL",
                    platform.id
                );
                assert!(
                    url.len() > prefix.len(),
                    "{}: {url} has no host",
                    platform.id
                );
                assert!(
                    !url.contains(char::is_whitespace),
                    "{}: {url} has whitespace",
                    platform.id
                );
                assert!(
                    !url.contains("stream_key") && !url.contains('{') && !url.contains('}'),
                    "{}: {url} still holds a key template",
                    platform.id
                );
                assert!(!url.contains('@'), "{}: {url} has userinfo", platform.id);
            }
            for endpoint in platform.ingest {
                assert_ne!(
                    endpoint.region, "",
                    "{} has an unlabelled endpoint",
                    platform.id
                );
            }
        }
    }

    #[test]
    fn issued_or_undocumented_servers_are_explained() {
        for platform in PLATFORMS.iter().filter(|p| !p.is_custom()) {
            let issued = platform.ingest.iter().any(|e| e.url.is_empty());
            if platform.ingest.is_empty() || issued {
                assert_ne!(
                    platform.restrictions, "",
                    "{} must say where its server comes from",
                    platform.id
                );
            }
            assert!(
                !platform.restrictions.contains('\n'),
                "{}: restrictions must be one line",
                platform.id
            );
        }
    }

    #[test]
    fn documented_limits_are_plausible() {
        for platform in PLATFORMS {
            if let Some(limits) = platform.limits {
                let VideoLimits {
                    max_width,
                    max_height,
                    max_fps,
                    max_video_kbps,
                } = limits;
                assert!(max_width > 0 && max_width <= 7680, "{}", platform.id);
                assert!(max_height > 0 && max_height <= 4320, "{}", platform.id);
                assert!(max_fps > 0 && max_fps <= 240, "{}", platform.id);
                assert!(
                    max_video_kbps > 0 && max_video_kbps <= 200_000,
                    "{}",
                    platform.id
                );
            }
        }
    }

    #[test]
    fn brand_colours_are_rgb() {
        for platform in PLATFORMS {
            assert!(platform.brand_rgb <= 0x00FF_FFFF, "{}", platform.id);
        }
        const { assert!(UNBRANDED_RGB <= 0x00FF_FFFF) };
    }

    #[test]
    fn default_urls_follow_the_catalog() {
        let twitch = find(&PlatformId::new("twitch")).unwrap();
        assert_eq!(
            twitch.default_url(Protocol::Rtmps),
            Some("rtmps://ingest.global-contribute.live-video.net/app/")
        );
        let youtube = find(&PlatformId::new("youtube")).unwrap();
        assert!(youtube.supports(Protocol::Rtmps));
        assert_eq!(youtube.default_url(Protocol::Rtmps), None);
        let ivs = find(&PlatformId::new("amazon-ivs-real-time")).unwrap();
        assert_eq!(
            ivs.default_url(Protocol::Whip),
            Some("https://global.whip.live-video.net")
        );
        let tiktok = find(&PlatformId::new("tiktok")).unwrap();
        assert!(Protocol::ALL.iter().all(|&p| !tiktok.supports(p)));
    }

    #[test]
    fn only_twitch_takes_a_second_rtmp_audio_track() {
        for platform in PLATFORMS {
            let expected = if platform.id == "twitch" { 2 } else { 1 };
            assert_eq!(platform.rtmp_audio_tracks, expected, "{}", platform.id);
        }
        assert_eq!(CUSTOM.rtmp_audio_tracks, 1);
    }
}
