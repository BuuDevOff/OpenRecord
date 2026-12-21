//! What the routing service tells a recording about its tracks' layouts
//! (TASK.md 6.1f, ADR-0081, ADR-0138): a layout set as one undoable edit,
//! and the recorded tracks the audio encoders cannot take.
//!
//! These are methods of [`AudioRoutingService`] that only use its public
//! edit path; they live with the recording's audio because what they
//! answer is whether a recording of the routing can start.

use openrecord_domain::audio_routing::{encoding_issues, RoutingIssue};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::ChannelLayout;

use crate::services::audio_routing::{AudioRoutingError, AudioRoutingService, EditOutcome};

impl AudioRoutingService {
    /// Recorded tracks of the applied routing that the audio encoders
    /// cannot take ([`encoding_issues`], ADR-0081): a layout the track's
    /// codec does not accept (7.1 in AAC-LC) or a bitrate it does not
    /// accept for the track's layout. The routing still runs (its tracks
    /// are mixed, metered and monitored); a recording of it is refused
    /// before any tap or encoder opens
    /// ([`AudioRecordingPlan::validate`](super::AudioRecordingPlan::validate)).
    /// Empty when a recording can start as far as the audio encoders are
    /// concerned.
    #[must_use]
    pub fn recording_issues(&self) -> Vec<RoutingIssue> {
        encoding_issues(&self.document())
    }

    /// Give `track` the channel layout `layout` as one undoable edit
    /// ([`RoutingDocument::set_track_layout_command`]): connections whose
    /// channel map no longer fits fall back to the default conversion,
    /// and a recorded track whose bitrate does not suit the new layout
    /// gets the codec's default bitrate for it. A layout the codec cannot
    /// encode is still set; [`recording_issues`](Self::recording_issues)
    /// then reports it. The track's current layout changes nothing and
    /// adds no undo step.
    ///
    /// A recording that is running keeps the layout each track had when
    /// it started (ADR-0138); the next recording takes the new one.
    ///
    /// # Errors
    ///
    /// [`AudioRoutingError::Command`] when the draft has no such track;
    /// the errors of [`edit_with`](Self::edit_with) otherwise.
    ///
    /// [`RoutingDocument::set_track_layout_command`]: openrecord_domain::audio_routing::RoutingDocument::set_track_layout_command
    pub fn set_track_layout(
        &self,
        track: AudioTrackId,
        layout: ChannelLayout,
    ) -> Result<EditOutcome, AudioRoutingError> {
        let mut refused = None;
        let outcome = self.edit_with(|draft| {
            if draft
                .track(track)
                .is_some_and(|current| current.layout == layout)
            {
                return None;
            }
            match draft.set_track_layout_command(track, layout) {
                Ok(command) => Some(command),
                Err(error) => {
                    refused = Some(error);
                    None
                }
            }
        })?;
        match refused {
            Some(error) => Err(error.into()),
            None => Ok(outcome),
        }
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::{CommandError, NodeRef, RoutingIssue};
    use openrecord_domain::ids::AudioTrackId;
    use openrecord_media_core::ChannelLayout;

    use crate::ports::encoding::BackendId;
    use crate::services::audio_routing::tests::rig;
    use crate::services::audio_routing::{AudioRoutingError, EditOutcome};
    use crate::services::recording_audio::AudioRecordingPlan;

    fn recorded(
        service: &crate::services::audio_routing::AudioRoutingService,
        track: AudioTrackId,
    ) -> u32 {
        service
            .document()
            .routes
            .recording
            .iter()
            .find(|entry| entry.track == track)
            .map(|entry| entry.encoding.bitrate_kbps)
            .unwrap()
    }

    fn plan(service: &crate::services::audio_routing::AudioRoutingService) -> AudioRecordingPlan {
        let routing = openrecord_domain::audio_routing::validate(&service.document()).unwrap();
        AudioRecordingPlan::from_routing(&routing, BackendId::new("windows.mf.aac")).unwrap()
    }

    #[test]
    fn a_layout_is_one_undoable_edit_that_reaches_the_engine_and_the_next_recording() {
        let rig = rig();
        let service = &rig.service;
        let track = service.document().tracks[2].id;
        let before = service.document();
        let plans = rig.engine.count();
        let saves = rig.repository.saves();
        assert_eq!(recorded(service, track), 160);

        assert_eq!(
            service
                .set_track_layout(track, ChannelLayout::FivePointOne)
                .unwrap(),
            EditOutcome::Applied
        );
        assert_eq!(rig.engine.count(), plans + 1, "the engine got the plan");
        assert_eq!(rig.repository.saves(), saves + 1, "the routing was stored");
        assert_eq!(
            service.document().track(track).unwrap().layout,
            ChannelLayout::FivePointOne
        );
        // The bitrate followed the layout in the same step.
        assert_eq!(recorded(service, track), 768);
        assert_eq!(service.recording_issues(), Vec::<RoutingIssue>::new());
        let next = plan(service);
        next.validate().unwrap();
        let planned = &next.tracks[2];
        assert_eq!(
            (planned.encoder.channels, planned.encoder.bitrate_kbps),
            (6, 768)
        );
        assert_eq!(next.container_track(2, None, 0).channels, 6);

        // The same layout again: nothing changes, no undo step.
        assert_eq!(
            service
                .set_track_layout(track, ChannelLayout::FivePointOne)
                .unwrap(),
            EditOutcome::Unchanged
        );
        // One undo brings back the layout and the bitrate together.
        service.undo().unwrap();
        assert_eq!(service.document(), before);
        assert_eq!(plan(service).tracks[2].encoder.channels, 2);
        service.redo().unwrap();
        assert_eq!(recorded(service, track), 768);
    }

    #[test]
    fn a_layout_the_encoder_refuses_runs_and_is_reported_for_recording() {
        let rig = rig();
        let service = &rig.service;
        let track = service.document().tracks[1].id;
        let name = service.document().tracks[1].name.clone();
        assert_eq!(
            service
                .set_track_layout(track, ChannelLayout::SevenPointOne)
                .unwrap(),
            EditOutcome::Applied,
            "a 7.1 track is a valid routing"
        );
        assert_eq!(service.issues(), Vec::<RoutingIssue>::new());
        let issues = service.recording_issues();
        assert_eq!(issues.len(), 1);
        assert!(matches!(
            issues[0],
            RoutingIssue::LayoutNotEncodable {
                track: t,
                layout: ChannelLayout::SevenPointOne,
                ..
            } if t == track
        ));
        // The recording is refused before anything opens, naming the
        // track.
        assert_eq!(
            plan(service).validate(),
            Err(format!("track {name} is 7.1, which AAC-LC cannot encode"))
        );
        service.undo().unwrap();
        assert_eq!(service.recording_issues(), Vec::<RoutingIssue>::new());
        plan(service).validate().unwrap();

        let unknown = AudioTrackId::from_raw(999);
        let saves = rig.repository.saves();
        assert!(matches!(
            service.set_track_layout(unknown, ChannelLayout::Mono),
            Err(AudioRoutingError::Command(CommandError::UnknownNode(
                NodeRef::Track(t)
            ))) if t == unknown
        ));
        assert_eq!(rig.repository.saves(), saves, "nothing was stored");
        assert!(service.can_redo(), "a refused edit leaves the history");
    }
}
