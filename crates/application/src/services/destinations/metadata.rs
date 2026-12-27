//! Titles and categories of the destinations (TASK.md section 9,
//! ADR-0190).
//!
//! Each destination may keep a [`StreamMetadata`]: the title and category
//! its stream should carry. The service saves it with the destination
//! and forgets it with it. [`MetadataPublisher`] hands the metadata of the
//! enabled destinations to the [`ProviderMetadata`] port once a stream
//! runs, on the platforms of [`METADATA_APIS`] only; a failure is
//! reported per destination and never stops the stream.
//!
//! # The platforms
//!
//! [`METADATA_APIS`] lists the platforms whose official API sets the title
//! and category of a stream, with the sign-in the app has: Twitch, YouTube,
//! Kick and X. Each entry says what the API reference it names said the day
//! it was read ([`APIS_READ_ON`], ADR-0341): the form of a category, the
//! limits of a title, the permission the sign-in asks for and what the
//! platform checks first. [`UNUSED_METADATA_APIS`] lists those whose
//! official API sets a title in a way Open Record cannot use, with the
//! reason. Every other platform keeps its title on its own site: no page
//! read names an API for it.

use std::fmt;
use std::sync::Arc;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::metadata::{StreamMetadata, TITLE_MAX_CHARS};
use tracing::warn;

use super::{DestinationError, DestinationService, ResolvedTarget};
use crate::ports::destinations::metadata::{MetadataError, ProviderMetadata};

#[cfg(test)]
mod tests;

/// The day the pages of [`METADATA_APIS`] and [`UNUSED_METADATA_APIS`]
/// were read.
pub const APIS_READ_ON: &str = "2026-12-22";

/// How a platform's API names a category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CategoryForm {
    /// A whole number.
    Number,
    /// A word of the platform's list, such as `gaming`.
    Word,
}

/// What a platform's API takes, and what it asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetadataApi {
    /// The platform's catalog identifier.
    pub platform: &'static str,
    /// How the API names a category.
    pub category: CategoryForm,
    /// What the category field holds, for the form's hint.
    pub category_hint: &'static str,
    /// Whether the API needs the title and the category together (it
    /// replaces both at once), so neither may be left empty alone.
    pub both_needed: bool,
    /// The longest title the platform takes, in characters; Open Record's
    /// own bound where the reference states none.
    pub title_max_chars: usize,
    /// The characters the platform refuses in a title.
    pub title_refuses: &'static str,
    /// The permission (OAuth scope) the sign-in asks for.
    pub scope: &'static str,
    /// What the platform checks before an app may use it, as far as the
    /// pages read say.
    pub review: &'static str,
    /// The API reference the adapter follows.
    pub reference: &'static str,
    /// The date the reference shows, as `YYYY-MM-DD`, if any.
    pub dated: Option<&'static str>,
}

/// The platforms whose official API sets a stream's title and category;
/// see the module documentation.
pub const METADATA_APIS: &[MetadataApi] = &[
    MetadataApi {
        platform: "twitch",
        category: CategoryForm::Number,
        category_hint: "The number of a Twitch category (its game ID).",
        both_needed: false,
        title_max_chars: 140,
        title_refuses: "",
        scope: "channel:manage:broadcast",
        review: "An app registered with Twitch; the pages read name no review.",
        reference: "https://dev.twitch.tv/docs/api/reference/channels#modify-channel-information",
        dated: None,
    },
    MetadataApi {
        platform: "youtube",
        category: CategoryForm::Number,
        category_hint: "The number of a YouTube video category (its category ID).",
        both_needed: true,
        title_max_chars: 100,
        title_refuses: "<>",
        scope: "https://www.googleapis.com/auth/youtube.force-ssl",
        review: "Google verifies a public app that asks for a user's data.",
        reference: "https://developers.google.com/youtube/data/reference/rest/v3/videos/update",
        dated: Some("2026-12-03"),
    },
    MetadataApi {
        platform: "kick",
        category: CategoryForm::Number,
        category_hint: "The number of a Kick category (its category ID).",
        both_needed: false,
        title_max_chars: TITLE_MAX_CHARS,
        title_refuses: "",
        scope: "channel:write",
        review: "An app created in an account with two-factor sign-in; the pages read name no \
            review.",
        reference: "https://docs.kick.com/apis/channels",
        dated: None,
    },
    MetadataApi {
        platform: "x",
        category: CategoryForm::Word,
        category_hint: "The identifier of an X live category, such as gaming.",
        both_needed: false,
        title_max_chars: TITLE_MAX_CHARS,
        title_refuses: "",
        scope: "broadcast.read broadcast.write",
        review: "An X developer app; the account must be allowed to go live on X.",
        reference: "https://docs.x.com/livestream-api/broadcasts/update-broadcast-by-id",
        dated: Some("2026-12-11"),
    },
];

/// A platform whose official API sets a title, but not one Open Record can
/// use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnusedMetadataApi {
    /// The platform's catalog identifier.
    pub platform: &'static str,
    /// Why Open Record does not use it.
    pub why: &'static str,
    /// The API reference read.
    pub reference: &'static str,
    /// The date the reference shows, as `YYYY-MM-DD`, if any.
    pub dated: Option<&'static str>,
}

/// The platforms whose official API sets a title in a way Open Record
/// cannot use.
pub const UNUSED_METADATA_APIS: &[UnusedMetadataApi] = &[
    UnusedMetadataApi {
        platform: "facebook",
        why: "Meta reviews each app before it may use the Live Video API (publish_video, or \
            pages_manage_posts and pages_read_engagement for a Page), and the reference of the \
            title's update could not be read.",
        reference: "https://developers.facebook.com/documentation/live-video-api",
        dated: None,
    },
    UnusedMetadataApi {
        platform: "linkedin",
        why: "The title is given when the event is created, before any stream.",
        reference: "https://learn.microsoft.com/en-us/linkedin/consumer/integrations/live-video/live-video-scheduled-live",
        dated: Some("2022-10-13"),
    },
    UnusedMetadataApi {
        platform: "dailymotion",
        why: "The API takes a key made in the owner's Studio (live.manage), not the user's \
            sign-in.",
        reference: "https://developers.dailymotion.com/reference/update-livestream",
        dated: None,
    },
    UnusedMetadataApi {
        platform: "telegram",
        why: "phone.editGroupCallTitle needs a Telegram client signed in as the user.",
        reference: "https://core.telegram.org/method/phone.editGroupCallTitle",
        dated: None,
    },
    UnusedMetadataApi {
        platform: "sinaweibo",
        why: "Open Record has no sign-in to Weibo, and only a stream its API created has the \
            identifier the update needs.",
        reference: "https://open.weibo.com/wiki/Live/api",
        dated: Some("2024-07-03"),
    },
    UnusedMetadataApi {
        platform: "odnoklassniki",
        why: "Open Record has no sign-in to Odnoklassniki (VIDEO_CONTENT).",
        reference: "https://apiok.ru/dev/methods/rest/video/video.update",
        dated: None,
    },
    UnusedMetadataApi {
        platform: "restream",
        why: "The title is given when a Restream event is created (stream.write); no page read \
            changes it later.",
        reference: "https://developers.restream.io/events/event-create",
        dated: None,
    },
    UnusedMetadataApi {
        platform: "owncast",
        why: "It takes an access token made in the server's admin page (HAS_ADMIN_ACCESS), \
            which Open Record does not ask for.",
        reference: "https://owncast.online/docs/api/requests",
        dated: None,
    },
];

/// The entry of `platform` when its official API sets a title in a way
/// Open Record cannot use.
#[must_use]
pub fn unused_metadata_api(platform: &PlatformId) -> Option<&'static UnusedMetadataApi> {
    UNUSED_METADATA_APIS
        .iter()
        .find(|api| api.platform == platform.as_str())
}

/// The API entry of `platform`, or `None` when Open Record sets no title
/// on it.
#[must_use]
pub fn metadata_api(platform: &PlatformId) -> Option<&'static MetadataApi> {
    METADATA_APIS
        .iter()
        .find(|api| api.platform == platform.as_str())
}

/// Why metadata is not in the form a platform's API takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetadataFormProblem {
    /// The category is not a whole number.
    CategoryNotANumber,
    /// The platform needs the title and the category together.
    BothNeeded,
    /// The title is longer than the platform takes, in characters.
    TitleTooLong(usize),
    /// The title holds one of these characters, which the platform refuses.
    TitleRefuses(&'static str),
}

impl fmt::Display for MetadataFormProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CategoryNotANumber => {
                f.write_str("The category is the platform's number for it.")
            }
            Self::BothNeeded => f.write_str("This platform needs a title and a category together."),
            Self::TitleTooLong(max) => {
                write!(f, "This platform takes a title of up to {max} characters.")
            }
            Self::TitleRefuses(characters) => {
                write!(f, "This platform refuses {characters} in a title.")
            }
        }
    }
}

impl MetadataApi {
    /// Whether `metadata` is in the form this API takes. Empty metadata
    /// always is: nothing is sent.
    ///
    /// # Errors
    ///
    /// The first problem found.
    pub fn check(&self, metadata: &StreamMetadata) -> Result<(), MetadataFormProblem> {
        if metadata.is_empty() {
            return Ok(());
        }
        let category = metadata.category();
        if self.category == CategoryForm::Number && !category.bytes().all(|b| b.is_ascii_digit()) {
            return Err(MetadataFormProblem::CategoryNotANumber);
        }
        if metadata.title().chars().count() > self.title_max_chars {
            return Err(MetadataFormProblem::TitleTooLong(self.title_max_chars));
        }
        if metadata
            .title()
            .contains(|c| self.title_refuses.contains(c))
        {
            return Err(MetadataFormProblem::TitleRefuses(self.title_refuses));
        }
        if self.both_needed && (category.is_empty() || metadata.title().is_empty()) {
            return Err(MetadataFormProblem::BothNeeded);
        }
        Ok(())
    }
}

/// The metadata of one enabled destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnabledMetadata {
    /// The destination.
    pub destination: DestinationId,
    /// Its platform.
    pub platform: PlatformId,
    /// Its channel, as the user named it; may be empty.
    pub channel: String,
    /// Its saved title and category, not empty.
    pub metadata: StreamMetadata,
}

impl DestinationService {
    /// The title and category saved with destination `id`; empty when
    /// none is saved.
    ///
    /// # Errors
    ///
    /// [`DestinationError::NotFound`] or a storage failure.
    pub fn metadata(&self, id: DestinationId) -> Result<StreamMetadata, DestinationError> {
        let _guard = self.lock();
        self.find(id)?;
        self.saved_metadata(id)
    }

    fn saved_metadata(&self, id: DestinationId) -> Result<StreamMetadata, DestinationError> {
        Ok(self
            .repository
            .metadata(id)
            .map_err(DestinationError::Storage)?
            .unwrap_or_default())
    }

    /// Save `metadata` with destination `id`; empty metadata forgets what
    /// was saved. It is saved whatever the platform: a platform without
    /// an API keeps it for the user's own reference.
    ///
    /// # Errors
    ///
    /// [`DestinationError::NotFound`] or a storage failure.
    pub fn set_metadata(
        &self,
        id: DestinationId,
        metadata: &StreamMetadata,
    ) -> Result<(), DestinationError> {
        let _guard = self.lock();
        self.find(id)?;
        let saved = (!metadata.is_empty()).then(|| metadata.clone());
        self.repository
            .set_metadata(id, saved)
            .map_err(DestinationError::Storage)
    }

    /// The saved metadata of every enabled destination that has some, in
    /// the user's order.
    ///
    /// # Errors
    ///
    /// A storage failure.
    pub fn enabled_metadata(&self) -> Result<Vec<EnabledMetadata>, DestinationError> {
        let _guard = self.lock();
        let mut enabled = Vec::new();
        for destination in self.list()? {
            if !destination.enabled {
                continue;
            }
            let metadata = self.saved_metadata(destination.id)?;
            if !metadata.is_empty() {
                enabled.push(EnabledMetadata {
                    destination: destination.id,
                    platform: destination.platform,
                    channel: destination.channel,
                    metadata,
                });
            }
        }
        Ok(enabled)
    }
}

/// What setting one destination's title came to.
pub type MetadataOutcome = (DestinationId, Result<(), MetadataError>);

/// A channel whose title was not set, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsetTitle {
    /// The channel, as the user named it; may be empty.
    pub channel: String,
    /// Its platform.
    pub platform: PlatformId,
    /// Why.
    pub error: MetadataError,
}

/// Told of a title that was not set.
pub type TitleFailedHook = Arc<dyn Fn(UnsetTitle) + Send + Sync>;

/// Sets the titles and categories of the enabled destinations on their
/// platforms; see the module documentation.
pub struct MetadataPublisher {
    destinations: Arc<DestinationService>,
    port: Arc<dyn ProviderMetadata>,
    /// Called for each title left unset while the stream runs.
    failed: Option<TitleFailedHook>,
}

impl fmt::Debug for MetadataPublisher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MetadataPublisher").finish_non_exhaustive()
    }
}

impl MetadataPublisher {
    /// A publisher of the metadata `destinations` keeps, through `port`.
    #[must_use]
    pub fn new(destinations: Arc<DestinationService>, port: Arc<dyn ProviderMetadata>) -> Self {
        Self {
            destinations,
            port,
            failed: None,
        }
    }

    /// Call `hook` for each channel whose title was not set on a platform
    /// that has an API for it, so the user is told which one and why.
    #[must_use]
    pub fn when_failed(mut self, hook: TitleFailedHook) -> Self {
        self.failed = Some(hook);
        self
    }

    /// Set the metadata of every enabled destination that has some, one
    /// after the other while `on_air` says that their stream runs, and
    /// give `done` what each came to. A platform without an API answers
    /// [`MetadataError::NoApi`] and metadata not in its API's form
    /// [`MetadataError::Invalid`], both without calling the port. Blocks
    /// on the port's network calls.
    ///
    /// # Errors
    ///
    /// A storage failure reading the destinations; nothing is sent then.
    pub fn publish_enabled(
        &self,
        on_air: &dyn Fn() -> bool,
        done: impl FnMut(MetadataOutcome),
    ) -> Result<(), DestinationError> {
        self.publish_those(None, on_air, done)
    }

    /// [`Self::publish_enabled`] for the destination `only` alone, when one
    /// is given.
    ///
    /// # Errors
    ///
    /// A storage failure reading the destinations; nothing is sent then.
    pub fn publish_those(
        &self,
        only: Option<DestinationId>,
        on_air: &dyn Fn() -> bool,
        mut done: impl FnMut(MetadataOutcome),
    ) -> Result<(), DestinationError> {
        for entry in self.destinations.enabled_metadata()? {
            if only.is_some_and(|only| only != entry.destination) {
                continue;
            }
            if !on_air() {
                break;
            }
            let result = self.publish(&entry);
            done((entry.destination, result));
            let Err(error) = result else {
                continue;
            };
            warn!(
                destination = entry.destination.get(),
                platform = %entry.platform,
                %error,
                "the stream title could not be set"
            );
            // A platform without an API said so in the form already, and
            // what the user reads says that the stream goes on.
            if error == MetadataError::NoApi || !on_air() {
                continue;
            }
            if let Some(failed) = &self.failed {
                failed(UnsetTitle {
                    channel: entry.channel,
                    platform: entry.platform,
                    error,
                });
            }
        }
        Ok(())
    }

    /// Have the platforms ready to show the stream about to go to
    /// `targets` ([`ProviderMetadata::prepare`]), one after the other.
    /// A platform that is not is told like a title that was not set, and
    /// stops nothing. Blocks on the port's network calls.
    pub fn prepare(&self, targets: &[ResolvedTarget]) {
        for (id, target) in targets {
            let Ok(target) = target else { continue };
            let Some(key) = &target.stream_key else {
                continue;
            };
            let metadata = self.destinations.metadata(*id).unwrap_or_default();
            let Err(error) = self.port.prepare(*id, &target.platform, key, &metadata) else {
                continue;
            };
            warn!(destination = id.get(), platform = %target.platform, %error, "not prepared");
            if let Some(failed) = &self.failed {
                let channel = self.destinations.find(*id).map(|found| found.channel);
                failed(UnsetTitle {
                    channel: channel.unwrap_or_default(),
                    platform: target.platform.clone(),
                    error,
                });
            }
        }
    }

    fn publish(&self, entry: &EnabledMetadata) -> Result<(), MetadataError> {
        let api = metadata_api(&entry.platform).ok_or(MetadataError::NoApi)?;
        api.check(&entry.metadata)
            .map_err(|_| MetadataError::Invalid)?;
        self.port
            .apply(entry.destination, &entry.platform, &entry.metadata)
    }
}
