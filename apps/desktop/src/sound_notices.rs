//! What the window says of sound missing from a recording or a stream: an
//! input whose device was unplugged, or was never there, and a recording
//! or a stream started without any sound, or in which nothing is heard.
//! Without it the user learns of a silent track when they play the file.
//!
//! The routing conditions' watch steps what is made here while something
//! runs ([`SoundWatch`]); nothing is read before.

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::recorder::Recorder;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::single_track_document;
use openrecord_ui::{BackgroundEvent, InputNews, NotificationInbox};

use crate::recording::sound_watch::{SoundNews, SoundWatch};
use crate::sound::{AppAudio, NoSound};

/// Whether the stream that runs on the program was started without sound.
pub type SilentStream = Box<dyn Fn() -> bool + Send>;

/// Post to `inbox` what is missing from the sound of `audio`: the inputs
/// of `routing` (the default routing without one, as the engine runs it),
/// and all of it when the engine did not start or `silent` says the
/// stream has none. And that nothing is heard since the recording of
/// `main`, or the stream, started.
#[must_use]
pub fn sound_watch(
    audio: &Arc<AppAudio>,
    routing: Option<Arc<AudioRoutingService>>,
    silent: SilentStream,
    main: Arc<dyn Recorder>,
    inbox: Arc<NotificationInbox>,
) -> SoundWatch {
    let audio = Arc::clone(audio);
    let meters = audio.meter_levels();
    SoundWatch::new(
        Box::new(move || {
            routing
                .as_ref()
                .map_or_else(single_track_document, |routing| routing.document())
        }),
        Box::new(move |live| {
            // Never waits. An engine still starting is not missing yet: a
            // recording that did not wait for it says so in its status.
            let engine = audio.engine(Duration::ZERO).err();
            engine.is_some_and(|reason| reason != NoSound::Starting) || (live && silent())
        }),
        Box::new(move |levels| meters.levels(levels)),
        Box::new(move || main.status()),
        Box::new(move |news| match news {
            SoundNews::Missing(input) => inbox.post_input_news(InputNews { input, back: false }),
            SoundNews::Back(input) => inbox.post_input_news(InputNews { input, back: true }),
            SoundNews::Silent => inbox.post_event(BackgroundEvent::NoSound),
            SoundNews::Quiet => inbox.post_event(BackgroundEvent::NothingHeard),
        }),
    )
}

#[cfg(test)]
#[path = "sound_notices_tests.rs"]
mod tests;
