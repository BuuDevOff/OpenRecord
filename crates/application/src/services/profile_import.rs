//! Bringing the settings of another program's profile (ADR-0428): a dry
//! run that says what each setting is now and would be, then the change,
//! once the user agreed. Only the settings of the dry run are saved, each
//! one over what is kept at that moment, so nothing else is written back.

use std::sync::Arc;

use openrecord_domain::canvas::{
    CanvasError, CanvasMode, CanvasSet, ConfiguredCanvas, FrameRate, Size,
};
use openrecord_domain::ids::CanvasId;
use openrecord_domain::stream::delay::StreamDelay;

use crate::errors::ApplicationError;
use crate::ports::encoding::RateControlModeKind;
use crate::ports::preferences::{PreferencesStore, ReplayPreferences};
use crate::ports::profile_import::{
    FoundProfile, LeftOut, OtherProgramProfiles, ProfileReadError, ProfileSettings,
};
use crate::ports::recorder::RecordingContainer;
use crate::services::encoder_settings::output::{OutputEncoder, OutputVideoSettings};

/// A setting an import changes, as it is now and as it would be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileChange {
    /// The container of the recordings.
    Container(RecordingContainer, RecordingContainer),
    /// The bitrate of the video, in kbit/s.
    Bitrate(u32, u32),
    /// The size of the PC canvas.
    Size(Size, Size),
    /// The frame rate of the PC canvas.
    FrameRate(FrameRate, FrameRate),
    /// The length of a clip, in seconds.
    ClipLength(u32, u32),
    /// The delay of the streams, in seconds.
    Delay(u32, u32),
}

/// What importing a profile would do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfilePlan {
    /// The settings it changes. Empty when every setting that can be
    /// brought is here already.
    pub changes: Vec<ProfileChange>,
    /// What the profile holds and is not brought.
    pub left_out: Vec<LeftOut>,
}

/// An import that ended early: the settings before the failure are saved.
#[derive(Debug)]
pub struct ProfileNotApplied {
    /// How many changes were saved.
    pub saved: usize,
    /// Why the next one was not.
    pub error: ApplicationError,
}

/// Brings the settings of another program's profiles.
pub struct ProfileImport {
    profiles: Arc<dyn OtherProgramProfiles>,
    preferences: Arc<dyn PreferencesStore>,
}

impl std::fmt::Debug for ProfileImport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProfileImport").finish_non_exhaustive()
    }
}

/// The canvas the pictures of the other program belong to: the first PC
/// one in use.
fn pc_canvas(set: &CanvasSet) -> Option<&ConfiguredCanvas> {
    set.enabled()
        .find(|canvas| canvas.settings().mode == CanvasMode::Pc)
}

/// `settings` with a bitrate of `kbps`, or `None` when `encoder` does not
/// take it or the rate control in use has no bitrate.
fn with_bitrate(
    settings: OutputVideoSettings,
    kbps: u32,
    encoder: &OutputEncoder,
) -> Option<OutputVideoSettings> {
    let has_one = matches!(
        settings.rate_control,
        RateControlModeKind::Cbr | RateControlModeKind::Vbr
    );
    let next = OutputVideoSettings {
        bitrate_kbps: kbps,
        peak_kbps: settings.peak_kbps.max(kbps),
        ..settings
    };
    let fitted = next.fit(&encoder.controls, encoder.frame_rate);
    (has_one && fitted.bitrate_kbps == kbps).then_some(fitted)
}

impl ProfileImport {
    /// Reads `profiles` and saves into `preferences`.
    #[must_use]
    pub fn new(
        profiles: Arc<dyn OtherProgramProfiles>,
        preferences: Arc<dyn PreferencesStore>,
    ) -> Self {
        Self {
            profiles,
            preferences,
        }
    }

    /// The profiles found on this computer.
    #[must_use]
    pub fn found(&self) -> Vec<FoundProfile> {
        self.profiles.found()
    }

    /// What importing `profile` would change, `encoder` being the one in
    /// use, when it is known. Saves nothing.
    ///
    /// # Errors
    ///
    /// Why the profile could not be read.
    pub fn plan(
        &self,
        profile: &FoundProfile,
        encoder: Option<&OutputEncoder>,
    ) -> Result<ProfilePlan, ProfileReadError> {
        let read = self.profiles.read(profile)?;
        Ok(self.compare(&read, encoder))
    }

    /// The settings of `read` beside those kept here. One that cannot be
    /// read here counts as its default, which is what the app then uses.
    fn compare(&self, read: &ProfileSettings, encoder: Option<&OutputEncoder>) -> ProfilePlan {
        let kept = &self.preferences;
        let mut changes = Vec::new();
        let mut left_out = read.left_out.clone();
        if let Some(after) = read.container {
            let before = kept.recording_container().ok().flatten();
            changes.push(ProfileChange::Container(before.unwrap_or_default(), after));
        }
        if let Some(kbps) = read.bitrate_kbps {
            let bitrates = encoder.and_then(|encoder| {
                let saved = kept.output_video().ok().flatten();
                let before = encoder.settings_or_default(saved);
                with_bitrate(before, kbps, encoder)
                    .map(|after| (before.bitrate_kbps, after.bitrate_kbps))
            });
            match bitrates {
                Some((before, after)) => changes.push(ProfileChange::Bitrate(before, after)),
                None => left_out.push(LeftOut::Bitrate),
            }
        }
        let mut set = kept.canvas_set().ok().flatten().unwrap_or_default();
        let canvas = pc_canvas(&set).map(|canvas| (canvas.id(), canvas.settings()));
        if let Some(size) = read.size {
            match canvas {
                Some((id, now)) if set.set_size(id, size).is_ok() => {
                    changes.push(ProfileChange::Size(now.size, size));
                }
                _ => left_out.push(LeftOut::Size),
            }
        }
        if let Some(rate) = read.frame_rate {
            match canvas {
                Some((id, now)) if set.set_frame_rate(id, rate).is_ok() => {
                    changes.push(ProfileChange::FrameRate(now.frame_rate, rate));
                }
                _ => left_out.push(LeftOut::FrameRate),
            }
        }
        if let Some(seconds) = read.clip_seconds {
            let before = kept.replay_preferences().ok().flatten().unwrap_or_default();
            if before.with_length(seconds).is_valid() {
                changes.push(ProfileChange::ClipLength(before.seconds, seconds));
            } else {
                left_out.push(LeftOut::ClipLength);
            }
        }
        if let Some(seconds) = read.delay_seconds {
            let before = kept.delay_preferences().ok().flatten().unwrap_or_default();
            if StreamDelay::from_seconds(seconds).is_ok() {
                changes.push(ProfileChange::Delay(before.target.seconds(), seconds));
            } else {
                left_out.push(LeftOut::Delay);
            }
        }
        changes.retain(|change| match change {
            ProfileChange::Container(before, after) => before != after,
            ProfileChange::Size(before, after) => before != after,
            ProfileChange::FrameRate(before, after) => before != after,
            ProfileChange::Bitrate(before, after)
            | ProfileChange::ClipLength(before, after)
            | ProfileChange::Delay(before, after) => before != after,
        });
        left_out.sort_unstable();
        left_out.dedup();
        ProfilePlan { changes, left_out }
    }

    /// Save the changes of `plan`, in order.
    ///
    /// # Errors
    ///
    /// The first one that could not be saved, and how many were before it.
    pub fn apply(
        &self,
        plan: &ProfilePlan,
        encoder: Option<&OutputEncoder>,
    ) -> Result<(), ProfileNotApplied> {
        for (saved, change) in plan.changes.iter().enumerate() {
            self.save(*change, encoder)
                .map_err(|error| ProfileNotApplied { saved, error })?;
        }
        Ok(())
    }

    /// Save one change over what is kept now. A record that cannot be read
    /// is left alone: writing it back would lose the rest of it.
    fn save(
        &self,
        change: ProfileChange,
        encoder: Option<&OutputEncoder>,
    ) -> Result<(), ApplicationError> {
        let kept = &self.preferences;
        match change {
            ProfileChange::Container(_, after) => kept.save_recording_container(
                (after != RecordingContainer::default()).then_some(after),
            ),
            ProfileChange::Bitrate(_, after) => {
                let gone = || ApplicationError::Adapter("the encoder changed".to_owned());
                let encoder = encoder.ok_or_else(gone)?;
                let now = encoder.settings_or_default(kept.output_video()?);
                let next = with_bitrate(now, after, encoder).ok_or_else(gone)?;
                kept.save_output_video(next)
            }
            ProfileChange::Size(_, after) => self.edit_canvas(|set, id| set.set_size(id, after)),
            ProfileChange::FrameRate(_, after) => {
                self.edit_canvas(|set, id| set.set_frame_rate(id, after))
            }
            ProfileChange::ClipLength(_, after) => {
                let next = kept
                    .replay_preferences()?
                    .unwrap_or_default()
                    .with_length(after);
                kept.save_replay_preferences((next != ReplayPreferences::DEFAULT).then_some(next))
            }
            ProfileChange::Delay(_, after) => {
                let mut next = kept.delay_preferences()?.unwrap_or_default();
                next.target = StreamDelay::from_seconds(after)
                    .map_err(|error| ApplicationError::Adapter(error.to_string()))?;
                kept.save_delay_preferences(&next)
            }
        }
    }

    /// Make `edit` to the PC canvas kept now.
    fn edit_canvas(
        &self,
        edit: impl FnOnce(&mut CanvasSet, CanvasId) -> Result<(), CanvasError>,
    ) -> Result<(), ApplicationError> {
        let refused = |why: String| ApplicationError::Adapter(why);
        let mut set = self.preferences.canvas_set()?.unwrap_or_default();
        let id = pc_canvas(&set)
            .map(ConfiguredCanvas::id)
            .ok_or_else(|| refused("no PC canvas is in use".to_owned()))?;
        edit(&mut set, id).map_err(|error| refused(error.to_string()))?;
        // The standard set is kept as no choice.
        self.preferences
            .save_canvas_set((set != CanvasSet::standard()).then_some(&set))
    }
}

#[cfg(test)]
#[path = "profile_import_tests.rs"]
mod tests;
