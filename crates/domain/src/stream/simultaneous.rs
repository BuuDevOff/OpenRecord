//! What each platform says about streaming elsewhere at the same time
//! (TASK.md section 9, ADR-0190, ADR-0341).
//!
//! Some platforms' terms forbid streaming to another service while live on
//! them, others set conditions. Open Record tells the user, in Settings
//! and before Go Live, and leaves the choice to them: it never refuses a
//! start for it. The terms bind the user, not the program, and many are
//! about what is said or shown on the stream, or about a contract Open
//! Record cannot see.
//!
//! Like the rest of the catalog ([`crate::platform`]), nothing here may be
//! guessed: [`DOCUMENTED`] holds only what an official page of the
//! platform says (its terms, its help or its own blog), with the address
//! and the date of the page and the day it was read. A platform with no
//! rule on the pages read is [`SimultaneousStreams::NotDocumented`],
//! whether it has an entry saying what was read or none. The custom server
//! is the user's own and has no terms to follow.
//!
//! Terms change: an entry is what the page said the day it was read
//! ([`TERMS_READ_ON`]).
//!
//! Catalog platforms without an entry: Amazon IVS and IVS Real-Time (the
//! AWS service terms, section 58, read the same day, say nothing of it).

use crate::platform::{self, PlatformId};

/// The day every page of [`DOCUMENTED`] was read.
pub const TERMS_READ_ON: &str = "2026-12-22";

/// What a platform says about streaming elsewhere at the same time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SimultaneousStreams {
    /// No page read says either way.
    NotDocumented,
    /// An official page allows it, or the server is the user's own.
    Allowed,
    /// An official page allows it under conditions.
    Conditions,
    /// An official page forbids it, at least without the platform's
    /// written consent.
    Forbidden,
}

/// An official page read for an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermsPage {
    /// Its address.
    pub url: &'static str,
    /// The date the page shows, as `YYYY-MM-DD`; `None` when it shows
    /// none, or only "a week ago".
    pub dated: Option<&'static str>,
}

/// What the pages read say about one platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Terms {
    /// The platform's catalog identifier.
    pub platform: &'static str,
    /// The rule.
    pub rule: SimultaneousStreams,
    /// The rule in Open Record's words, in English: the conditions, what
    /// partners get, or what the pages read do not say.
    pub detail: &'static str,
    /// The pages read, the one that states the rule first.
    pub pages: &'static [TermsPage],
}

const fn page(url: &'static str, dated: Option<&'static str>) -> TermsPage {
    TermsPage { url, dated }
}

/// What the pages read say, one entry per platform.
pub const DOCUMENTED: &[Terms] = &[
    Terms {
        platform: "twitch",
        rule: SimultaneousStreams::Conditions,
        detail: "Twitch's viewers must get at least the quality and the attention the others \
            get, nothing may send them to the other stream, and no tool may show the other \
            platforms' chat on the Twitch stream. An exclusivity agreement with Twitch comes \
            first.",
        pages: &[
            // Section 11.
            page("https://legal.twitch.com/en/legal/terms-of-service/", Some("2026-08-12")),
            page("https://help.twitch.tv/s/article/simulcasting-guidelines?language=en_US", None),
            // Partners and affiliates: no rule of its own.
            page("https://legal.twitch.com/en/legal/monetized-streamer-agreement/", Some("2026-08-21")),
        ],
    },
    Terms {
        platform: "youtube",
        rule: SimultaneousStreams::Allowed,
        detail: "YouTube's help explains how to send the same stream to several platforms at once.",
        pages: &[page("https://support.google.com/youtube/answer/16404722", None)],
    },
    Terms {
        platform: "kick",
        rule: SimultaneousStreams::Conditions,
        detail: "In the Kick Partner Program, turn on Kick's multistreaming toggle while you \
            also stream to a platform watched mainly on computers, such as Twitch or YouTube: \
            Kick then pays a lower rate. The Clipping Program does not allow it at all.",
        pages: &[
            page("https://help.kick.com/en/articles/11091744-multistreaming-and-the-kick-partner-program", None),
            // No clause on it.
            page("https://kick.com/terms-of-service", Some("2026-03-23")),
        ],
    },
    Terms {
        platform: "tiktok",
        rule: SimultaneousStreams::NotDocumented,
        detail: "The TikTok pages read give no rule for an ordinary LIVE. They forbid QR codes \
            and other platforms' information on screen, and TikTok Shop's policy for Thailand \
            forbids streaming elsewhere during a Shop LIVE.",
        pages: &[
            page("https://www.tiktok.com/live/studio/help/article/Before-you-go-LIVE/Community-Guidelines", None),
            page("https://seller-th.tiktok.com/university/essay?knowledge_id=8286690482456321&lang=en", Some("2026-09-22")),
            page("https://www.tiktok.com/legal/page/row/terms-of-service/en", None),
        ],
    },
    Terms {
        platform: "instagram",
        rule: SimultaneousStreams::Allowed,
        detail: "Instagram says streaming software may send to it and to other platforms.",
        pages: &[page(
            "https://about.instagram.com/blog/tips-and-tricks/instagram-live-producer",
            Some("2022-11-02"),
        )],
    },
    Terms {
        platform: "facebook",
        rule: SimultaneousStreams::NotDocumented,
        detail: "Facebook's Live rules, its help on streaming software and its developer \
            policies do not speak of it.",
        pages: &[
            page("https://www.facebook.com/policies/live", None),
            page("https://www.facebook.com/help/587160588142067", None),
            page("https://developers.facebook.com/devpolicy/", Some("2026-12-01")),
        ],
    },
    Terms {
        platform: "x",
        rule: SimultaneousStreams::Allowed,
        detail: "X's help says a multistreaming service can send one stream to X and to other \
            platforms.",
        pages: &[page("https://help.x.com/en/using-x/live-studio", None)],
    },
    Terms {
        platform: "linkedin",
        rule: SimultaneousStreams::Allowed,
        detail: "LinkedIn's help says some streaming tools send to LinkedIn and to another \
            platform at once.",
        pages: &[page("https://www.linkedin.com/help/linkedin/answer/a569473", None)],
    },
    Terms {
        platform: "steam",
        rule: SimultaneousStreams::Allowed,
        detail: "Steam says a stream does not have to be exclusive to it.",
        pages: &[page("https://partner.steamgames.com/doc/store/broadcast/faq", None)],
    },
    Terms {
        platform: "vimeo",
        rule: SimultaneousStreams::Allowed,
        detail: "Vimeo's help explains how to send an event to other platforms at once.",
        pages: &[page(
            "https://help.vimeo.com/hc/en-us/articles/12426986039825-About-simulcasting",
            Some("2026-11-03"),
        )],
    },
    Terms {
        platform: "dailymotion",
        rule: SimultaneousStreams::Allowed,
        detail: "Dailymotion's help explains how to stream to it and to other platforms at once.",
        pages: &[page(
            "https://faq.dailymotion.com/hc/en-us/articles/360011836420-Simulcasting-with-Dailymotion-and-Restream-io",
            None,
        )],
    },
    Terms {
        platform: "mixcloud",
        rule: SimultaneousStreams::NotDocumented,
        detail: "Mixcloud's blog only speaks of its own silent preview on Twitch and Facebook, \
            not of the full stream sent elsewhere.",
        pages: &[
            page("https://www.mixcloud.com/blog/2024/10/29/mixcloud-vs-twitch/", Some("2024-10-29")),
            page("https://help.mixcloud.com/hc/en-us/articles/360013505520-FAQ-Mixcloud-Live", None),
        ],
    },
    Terms {
        platform: "telegram",
        rule: SimultaneousStreams::NotDocumented,
        detail: "Telegram's terms and its page on live streams do not speak of it.",
        pages: &[
            page("https://telegram.org/tos", None),
            page("https://core.telegram.org/api/group-calls", None),
        ],
    },
    Terms {
        platform: "huya",
        rule: SimultaneousStreams::NotDocumented,
        detail: "Huya's agreement for streamers does not speak of it. Its other rules were not \
            read, and a contract with Huya or a guild may.",
        pages: &[page("https://blog.huya.com/product/116", Some("2026-11-11"))],
    },
    Terms {
        platform: "douyu",
        rule: SimultaneousStreams::Forbidden,
        detail: "Without its written consent, Douyu's streaming agreement forbids sending the \
            stream to a competing platform, such as Huya, Douyin, Kuaishou or Twitch.",
        // Article 1, clause 5; the date is the address's.
        pages: &[page(
            "https://www.douyu.com/cms/ptgz/202008/06/16150.shtml",
            Some("2020-08-06"),
        )],
    },
    Terms {
        platform: "sinaweibo",
        rule: SimultaneousStreams::NotDocumented,
        detail: "Weibo's service agreement and its live API page do not speak of it. Its \
            agreement for live streams was not found.",
        pages: &[
            page("https://weibo.com/signup/v5/protocol", None),
            page("https://open.weibo.com/wiki/Live/api", Some("2024-07-03")),
        ],
    },
    Terms {
        platform: "niconico",
        rule: SimultaneousStreams::Allowed,
        detail: "The platform's own software, N Air, sends a stream to several services at once.",
        pages: &[
            page("https://blog.nicovideo.jp/niconews/251886.html", Some("2025-06-25")),
            // No clause on it.
            page("https://site.live.nicovideo.jp/rule.html", Some("2023-04-19")),
        ],
    },
    Terms {
        platform: "odnoklassniki",
        rule: SimultaneousStreams::Allowed,
        detail: "Odnoklassniki's blog explains how to send its streams to other platforms at once.",
        pages: &[page(
            "https://insideok.ru/blog/kak-retranslirovat-strimi-iz-odnoklassnikov/",
            Some("2018-11-12"),
        )],
    },
    Terms {
        platform: "restream",
        rule: SimultaneousStreams::NotDocumented,
        detail: "Restream's terms do not speak of streaming beside it. Each platform it \
            forwards to keeps its own rule.",
        pages: &[page("https://restream.io/terms-of-service", Some("2020-11-25"))],
    },
    Terms {
        platform: "cloudflare",
        rule: SimultaneousStreams::Allowed,
        detail: "Cloudflare Stream can itself forward a stream to other platforms.",
        pages: &[page(
            "https://developers.cloudflare.com/stream/stream-live/simulcasting/",
            Some("2026-04-21"),
        )],
    },
    Terms {
        platform: "owncast",
        rule: SimultaneousStreams::Allowed,
        detail: "The server is yours, and Owncast's guide names a way to stream to several \
            places at once.",
        pages: &[page("https://owncast.online/docs/broadcasting/", None)],
    },
];

/// What the pages read say about `platform`, or `None` without an entry.
#[must_use]
pub fn terms(platform: &PlatformId) -> Option<&'static Terms> {
    DOCUMENTED
        .iter()
        .find(|entry| entry.platform == platform.as_str())
}

/// The rule of `platform`, as far as Open Record knows it.
#[must_use]
pub fn simultaneous_streams(platform: &PlatformId) -> SimultaneousStreams {
    // Where a plugin sends the stream is not known: it is no platform.
    if [platform::CUSTOM_ID, platform::PLUGIN_ID].contains(&platform.as_str()) {
        return SimultaneousStreams::Allowed;
    }
    terms(platform).map_or(SimultaneousStreams::NotDocumented, |entry| entry.rule)
}

/// What to tell about the platforms that go live together, each once and
/// in the user's order. Those that allow it are left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TermsNotes {
    /// The platforms that forbid streaming elsewhere at the same time.
    pub forbidden: Vec<PlatformId>,
    /// Those that allow it under conditions.
    pub conditions: Vec<PlatformId>,
    /// Those whose rule is not known.
    pub unknown: Vec<PlatformId>,
}

impl TermsNotes {
    /// Whether there is nothing to tell.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.forbidden.is_empty() && self.conditions.is_empty() && self.unknown.is_empty()
    }
}

/// What the rules of `platforms`, one per destination that goes live, say
/// about going live together. Nothing for fewer than two platforms:
/// nobody streams elsewhere then.
#[must_use]
pub fn notes(platforms: &[PlatformId]) -> TermsNotes {
    let mut notes = TermsNotes::default();
    if platforms
        .iter()
        .all(|platform| Some(platform) == platforms.first())
    {
        return notes;
    }
    for platform in platforms {
        let told = match simultaneous_streams(platform) {
            SimultaneousStreams::Allowed => continue,
            SimultaneousStreams::Forbidden => &mut notes.forbidden,
            SimultaneousStreams::Conditions => &mut notes.conditions,
            SimultaneousStreams::NotDocumented => &mut notes.unknown,
        };
        if !told.contains(platform) {
            told.push(platform.clone());
        }
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::PLATFORMS;

    fn ids(names: &[&str]) -> Vec<PlatformId> {
        names.iter().map(|name| PlatformId::new(*name)).collect()
    }

    fn is_day(text: &str) -> bool {
        let digits = |range: std::ops::Range<usize>| {
            text.get(range)
                .is_some_and(|part| part.bytes().all(|b| b.is_ascii_digit()))
        };
        text.len() == 10
            && digits(0..4)
            && digits(5..7)
            && digits(8..10)
            && text.as_bytes()[4] == b'-'
            && text.as_bytes()[7] == b'-'
    }

    #[test]
    fn every_entry_is_a_catalog_platform_with_the_page_it_was_read_on() {
        assert!(is_day(TERMS_READ_ON));
        for (index, entry) in DOCUMENTED.iter().enumerate() {
            let name = entry.platform;
            let info = platform::find(&PlatformId::new(name)).expect(name);
            assert!(!info.is_custom());
            assert!(
                DOCUMENTED[..index]
                    .iter()
                    .all(|other| other.platform != name),
                "{name} twice"
            );
            assert!(entry.detail.ends_with('.'), "{name}");
            assert!(!entry.pages.is_empty(), "{name} needs its source");
            for page in entry.pages {
                assert!(page.url.starts_with("https://"), "{name}");
                assert!(
                    page.dated
                        .is_none_or(|day| is_day(day) && day <= TERMS_READ_ON),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn a_platform_without_an_entry_is_not_guessed_and_the_custom_server_is_free() {
        for info in PLATFORMS {
            let id = info.platform_id();
            if info.is_custom() {
                assert_eq!(simultaneous_streams(&id), SimultaneousStreams::Allowed);
            } else if terms(&id).is_none() {
                assert_eq!(
                    simultaneous_streams(&id),
                    SimultaneousStreams::NotDocumented
                );
            }
        }
        assert_eq!(
            simultaneous_streams(&PlatformId::new("gone-platform")),
            SimultaneousStreams::NotDocumented
        );
        assert_eq!(terms(&PlatformId::custom()), None);
        assert!(notes(&ids(&["youtube", "plugin"])).is_empty());
    }

    #[test]
    fn the_notes_group_the_platforms_once_in_order_and_leave_out_the_free_ones() {
        assert_eq!(
            notes(&ids(&[
                "tiktok", "twitch", "youtube", "douyu", "kick", "twitch", "custom", "facebook",
            ])),
            TermsNotes {
                forbidden: ids(&["douyu"]),
                conditions: ids(&["twitch", "kick"]),
                unknown: ids(&["tiktok", "facebook"]),
            }
        );
        assert!(notes(&ids(&["youtube", "custom"])).is_empty());
    }

    #[test]
    fn one_platform_alone_streams_nowhere_else() {
        assert!(notes(&[]).is_empty());
        assert!(notes(&ids(&["douyu"])).is_empty());
        assert!(notes(&ids(&["twitch", "twitch"])).is_empty());
        assert!(!notes(&ids(&["twitch", "custom"])).is_empty());
    }
}
