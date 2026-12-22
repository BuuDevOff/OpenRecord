//! Titles and categories of the destinations (TASK.md section 9,
//! ADR-0190).
//!
//! Each destination may keep a [`StreamMetadata`]: the title and category
//! its stream should carry. The service saves it with the destination
//! and forgets it with it. [`MetadataPublisher`] hands the metadata of the
//! enabled destinations to the [`ProviderMetadata`] port when a stream
//! starts, on the platforms of [`METADATA_APIS`] only; a failure is
//! reported per destination and never stops the stream.
//!
//! # The platforms
//!
//! [`METADATA_APIS`] lists the platforms whose official API lets a
//! streaming tool set the title and category: Twitch, YouTube and Kick.
//! Each entry names the API reference its adapter follows. These pages
//! were not read for this table (no network was used to write it): the
//! owner checks every endpoint, field and scope against them before an
//! adapter is wired to a real sign-in. Every other platform keeps its
//! title on its own site.

use std::fmt;
use std::sync::Arc;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::metadata::StreamMetadata;
use tracing::warn;

use super::{DestinationError, DestinationService};
use crate::ports::destinations::metadata::{MetadataError, ProviderMetadata};

#[cfg(test)]
mod tests;

/// What a platform's API takes as a category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetadataApi {
    /// The platform's catalog identifier.
    pub platform: &'static str,
    /// What the category field holds, for the form's hint: always a
    /// number on the platforms listed here.
    pub category_hint: &'static str,
    /// Whether the API needs the title and the category together (it
    /// replaces both at once), so neither may be left empty alone.
    pub both_needed: bool,
    /// The API reference the adapter follows; the owner checks it.
    pub reference: &'static str,
}

/// The platforms whose official API sets a stream's title and category;
/// see the module documentation.
pub const METADATA_APIS: &[MetadataApi] = &[
    MetadataApi {
        platform: "twitch",
        category_hint: "The number of a Twitch category (its game ID).",
        both_needed: false,
        reference: "https://dev.twitch.tv/docs/api/reference/#modify-channel-information",
    },
    MetadataApi {
        platform: "youtube",
        category_hint: "The number of a YouTube video category (its category ID).",
        both_needed: true,
        reference: "https://developers.google.com/youtube/v3/docs/videos/update",
    },
    MetadataApi {
        platform: "kick",
        category_hint: "The number of a Kick category (its category ID).",
        both_needed: false,
        reference: "https://docs.kick.com/apis/channels",
    },
];

/// The API entry of `platform`, or `None` when Open Record knows no
/// official API that sets its title.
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
}

impl fmt::Display for MetadataFormProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::CategoryNotANumber => "The category is the platform's number for it.",
            Self::BothNeeded => "This platform needs a title and a category together.",
        })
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
        if !category.is_empty() && !category.bytes().all(|b| b.is_ascii_digit()) {
            return Err(MetadataFormProblem::CategoryNotANumber);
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
                    metadata,
                });
            }
        }
        Ok(enabled)
    }
}

/// What setting one destination's title came to.
pub type MetadataOutcome = (DestinationId, Result<(), MetadataError>);

/// Sets the titles and categories of the enabled destinations on their
/// platforms; see the module documentation.
pub struct MetadataPublisher {
    destinations: Arc<DestinationService>,
    port: Arc<dyn ProviderMetadata>,
    /// Called once per publishing that left a title unset.
    failed: Option<Arc<dyn Fn() + Send + Sync>>,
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

    /// Call `hook` after each publishing that left a channel's title
    /// unset on a platform that has an API for it, so the user is told.
    #[must_use]
    pub fn when_failed(mut self, hook: Arc<dyn Fn() + Send + Sync>) -> Self {
        self.failed = Some(hook);
        self
    }

    /// Set the metadata of every enabled destination that has some, one
    /// after the other, and say what each came to. A platform without an
    /// API answers [`MetadataError::NoApi`] and metadata not in its API's
    /// form [`MetadataError::Invalid`], both without calling the port.
    /// Blocks on the port's network calls.
    ///
    /// # Errors
    ///
    /// A storage failure reading the destinations; nothing is sent then.
    pub fn publish_enabled(&self) -> Result<Vec<MetadataOutcome>, DestinationError> {
        let enabled = self.destinations.enabled_metadata()?;
        let outcomes: Vec<MetadataOutcome> = enabled
            .into_iter()
            .map(|entry| {
                let result = self.publish(&entry);
                if let Err(error) = &result {
                    warn!(
                        destination = entry.destination.get(),
                        platform = %entry.platform,
                        %error,
                        "the stream title could not be set"
                    );
                }
                (entry.destination, result)
            })
            .collect();
        // A platform without an API said so in the form already.
        let unset = |(_, result): &MetadataOutcome| matches!(result, Err(error) if *error != MetadataError::NoApi);
        if let Some(failed) = self.failed.as_ref().filter(|_| outcomes.iter().any(unset)) {
            failed();
        }
        Ok(outcomes)
    }

    fn publish(&self, entry: &EnabledMetadata) -> Result<(), MetadataError> {
        let api = metadata_api(&entry.platform).ok_or(MetadataError::NoApi)?;
        api.check(&entry.metadata)
            .map_err(|_| MetadataError::Invalid)?;
        self.port
            .apply(entry.destination, &entry.platform, &entry.metadata)
    }
}
