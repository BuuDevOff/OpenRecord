//! The Output, Video, Audio and Recovery pages: what the ports report
//! about this computer and this build, with no control yet (TASK.md 11.7).
//!
//! Each page is a plain model built from a port's status, tested without
//! a window: the recorder's setup sentence (what is captured, at what
//! size and rate, by which encoder), Go Live's status, the applied audio
//! routing and the recovery report's status. The recorder, Go Live and
//! recovery statuses are cheap reads that never touch the disk; the audio
//! routing is read on the background executor each time the Audio page is
//! selected, as the mixer reads it.

use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, Div, SharedString};
use openrecord_application::ports::emergency_reserve::DEFAULT_RESERVE_BYTES;
use openrecord_application::ports::live::LiveStatus;
use openrecord_application::ports::recorder::RecorderStatus;
use openrecord_application::ports::startup_recovery::RecoveryStatus;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::routes::{AudioCodecChoice, MixRef};
use openrecord_domain::audio_routing::RoutingDocument;

use super::page::{column, page_header};
use super::{SettingsCategory, SettingsView};
use crate::components::{glass_panel, section_header};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, spacing};

/// Said when the composition root handed the views no services.
const NOT_WIRED: &str = "Open Record was started without its services, so nothing can be read.";

/// What one of these pages says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StatusPage {
    /// What is true now, one sentence each.
    pub now: Vec<String>,
    /// What the category will hold.
    pub later: &'static [&'static str],
}

/// The setup line of the recorder, shared by the Output and Video pages:
/// what is captured, at what size and rate, by which encoder.
fn setup_line(recorder: &RecorderStatus) -> String {
    match recorder {
        RecorderStatus::Unavailable { reason } => reason.clone(),
        RecorderStatus::Ready { setup, .. } => format!("Chosen for this computer: {setup}"),
        RecorderStatus::Starting
        | RecorderStatus::Recording { .. }
        | RecorderStatus::Stopping { .. } => {
            "A recording is running; its setup shows here once it ends.".to_owned()
        }
    }
}

/// The Output page: the encoder the recorder chose and whether Go Live
/// shares it (ADR-0072).
pub(super) fn output_page(recorder: &RecorderStatus, live: &LiveStatus) -> StatusPage {
    let mut now = vec![setup_line(recorder)];
    match live {
        LiveStatus::Unavailable { reason } => {
            if !matches!(recorder, RecorderStatus::Unavailable { reason: r } if r == reason) {
                now.push(reason.clone());
            }
        }
        LiveStatus::Ready { .. }
        | LiveStatus::Starting
        | LiveStatus::Live { .. }
        | LiveStatus::Stopping => {
            now.push("Go Live and Record share one capture and one video encoder.".to_owned());
        }
    }
    now.push("The encoder, bitrate and keyframe interval cannot be changed yet.".to_owned());
    StatusPage {
        now,
        later: &["Encoders, rate control, bitrate and keyframes."],
    }
}

/// The Video page: the canvas the recorder chose.
pub(super) fn video_page(recorder: &RecorderStatus) -> StatusPage {
    StatusPage {
        now: vec![
            setup_line(recorder),
            "Resolution and frame rate cannot be changed yet.".to_owned(),
        ],
        later: &["Canvases, resolutions, frame rates and colour."],
    }
}

/// The audio routing as the Audio page knows it.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum AudioRouting<'a> {
    /// The routing did not load, for this reason.
    Unavailable(String),
    /// Not read yet.
    Reading,
    /// The applied routing.
    Read(&'a RoutingDocument),
}

/// `names` joined with commas, ending with a full stop.
fn listed(names: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    let names: Vec<String> = names
        .into_iter()
        .map(|name| name.as_ref().to_owned())
        .collect();
    format!("{}.", names.join(", "))
}

/// What the routing `document` records, streams and captures.
fn routing_facts(document: &RoutingDocument) -> Vec<String> {
    let mut now = Vec::new();
    if document.inputs.is_empty() {
        now.push("No audio input yet.".to_owned());
    } else {
        now.push(format!(
            "Inputs: {}",
            listed(document.inputs.iter().map(|input| &input.name))
        ));
        let silent: Vec<&str> = document
            .inputs
            .iter()
            .filter(|input| !input.kind.is_device())
            .map(|input| input.name.as_str())
            .collect();
        if !silent.is_empty() {
            now.push(format!(
                "Silent until their kind of capture is built: {}",
                listed(silent)
            ));
        }
    }
    let recorded: Vec<&str> = document
        .routes
        .recording
        .iter()
        .filter_map(|recorded| document.track(recorded.track))
        .map(|track| track.name.as_str())
        .collect();
    if recorded.is_empty() {
        now.push("No track is recorded.".to_owned());
    } else {
        now.push(format!("Recorded tracks: {}", listed(recorded)));
        let encodings = &document.routes.recording;
        let all_aac = encodings
            .iter()
            .all(|recorded| recorded.encoding.codec == AudioCodecChoice::AacLc);
        let mut rates: Vec<u32> = encodings
            .iter()
            .map(|recorded| recorded.encoding.bitrate_kbps)
            .collect();
        rates.sort_unstable();
        rates.dedup();
        // Another codec is not named here until this page learns its name.
        if !all_aac {
            rates.clear();
        }
        match rates.as_slice() {
            [rate] => now.push(format!("Each recorded track is AAC at {rate} kbit/s.")),
            [low, .., high] => now.push(format!(
                "Recorded tracks are AAC at {low} to {high} kbit/s."
            )),
            [] => {}
        }
    }
    let streamed = match document.routes.streaming {
        Some(MixRef::Bus(id)) => document.bus(id).map(|bus| format!("the {} bus", bus.name)),
        Some(MixRef::Track(id)) => document
            .track(id)
            .map(|track| format!("the {} track", track.name)),
        None => None,
    };
    now.push(match streamed {
        Some(mix) => format!("Streams carry {mix}."),
        None => "No mix is set for streams.".to_owned(),
    });
    match document.routes.destination_mixes.len() {
        0 => {}
        1 => now.push("One channel has a mix of its own.".to_owned()),
        count => now.push(format!("{count} channels have a mix of their own.")),
    }
    now.push(
        "Faders, mute, solo, pan and effects are in the mixer of the Production tab.".to_owned(),
    );
    now
}

/// The Audio page.
pub(super) fn audio_page(routing: &AudioRouting<'_>) -> StatusPage {
    let now = match routing {
        AudioRouting::Unavailable(reason) => vec![reason.clone()],
        AudioRouting::Reading => vec!["Reading the audio routing.".to_owned()],
        AudioRouting::Read(document) => routing_facts(document),
    };
    StatusPage {
        now,
        later: &["Devices, tracks, routing and monitoring."],
    }
}

/// The Recovery page: what the last look for unfinished recordings
/// found (ADR-0025), and how recordings are kept safe.
pub(super) fn recovery_page(status: &RecoveryStatus) -> StatusPage {
    let found = match status {
        RecoveryStatus::Unavailable { reason } => reason.clone(),
        RecoveryStatus::NotScanned => {
            "Open Record has not looked for unfinished recordings yet.".to_owned()
        }
        RecoveryStatus::Scanning => "Looking for unfinished recordings.".to_owned(),
        RecoveryStatus::ScanFailed { reason } => {
            format!("The last look for unfinished recordings failed: {reason}.")
        }
        RecoveryStatus::Scanned(list) => match list.recordings.len() {
            0 => "No recording needs attention.".to_owned(),
            1 => "One recording needs attention; the notice at the top of the window opens the \
                  report, unless you hid it."
                .to_owned(),
            count => format!(
                "Recordings that need attention: {count}; the notice at the top of the window \
                 opens the report, unless you hid it."
            ),
        },
    };
    let mut now = vec![found];
    if !matches!(status, RecoveryStatus::Unavailable { .. }) {
        now.extend([
            "At startup Open Record looks for recordings cut short and offers to repair them."
                .to_owned(),
            "A repair writes a copy; the original is removed only when you confirm.".to_owned(),
        ]);
    }
    now.push(format!(
        "While recording, {} MiB of the drive is held in reserve and given back before a \
         low-space stop; the levels are on the Recording page.",
        DEFAULT_RESERVE_BYTES / (1024 * 1024)
    ));
    StatusPage {
        now,
        later: &["Replay buffer and a choice of the disk reserve."],
    }
}

/// The audio routing the Audio page shows.
#[derive(Debug, Default)]
pub(super) struct AudioSummary {
    /// The applied routing, once read.
    document: Option<RoutingDocument>,
    /// A read is running.
    reading: bool,
}

/// The routing service, or why there is none.
fn routing_service(services: Option<&UiServices>) -> Result<Arc<AudioRoutingService>, String> {
    let Some(services) = services else {
        return Err(NOT_WIRED.to_owned());
    };
    services
        .audio
        .routing
        .clone()
        .ok_or_else(|| services.audio.unavailable.clone())
}

/// A panel titled `title` listing `facts`, one per line.
fn facts_panel(title: &'static str, facts: &[SharedString], palette: &Palette) -> Div {
    let mut list = div().flex().flex_col().gap(px(spacing::S));
    for fact in facts {
        list = list.child(
            div()
                .flex()
                .gap(px(spacing::S))
                .child(div().flex_none().text_color(palette.text_faint).child("•"))
                .child(div().flex_1().min_w_0().child(fact.clone())),
        );
    }
    glass_panel(palette)
        .child(section_header(title, None, palette))
        .child(list)
}

impl SettingsView {
    /// Read the applied audio routing again, on the background executor.
    pub(super) fn read_audio_routing(&mut self, cx: &mut Context<'_, Self>) {
        if self.audio_summary.reading {
            return;
        }
        let Ok(routing) = routing_service(cx.try_global::<UiServices>()) else {
            return;
        };
        self.audio_summary.reading = true;
        cx.spawn(async move |this, cx| {
            let document = cx
                .background_executor()
                .spawn(async move { routing.document() })
                .await;
            this.update(cx, |view, cx| {
                view.audio_summary.reading = false;
                view.audio_summary.document = Some(document);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The model of `category`'s page, if it is one of these pages.
    fn status_page(
        &mut self,
        category: SettingsCategory,
        cx: &mut Context<'_, Self>,
    ) -> Option<StatusPage> {
        let services = cx.try_global::<UiServices>().cloned();
        let unwired = || RecorderStatus::Unavailable {
            reason: NOT_WIRED.to_owned(),
        };
        let recorder = || {
            services
                .as_ref()
                .map_or_else(unwired, |services| services.recorder.status())
        };
        let page = match category {
            SettingsCategory::Output => {
                let live = services.as_ref().map_or_else(
                    || LiveStatus::Unavailable {
                        reason: NOT_WIRED.to_owned(),
                    },
                    |services| services.live.status(),
                );
                output_page(&recorder(), &live)
            }
            SettingsCategory::Video => video_page(&recorder()),
            SettingsCategory::Audio => {
                let unavailable = routing_service(services.as_ref()).err();
                if unavailable.is_none() && self.audio_summary.document.is_none() {
                    self.read_audio_routing(cx);
                }
                let routing = match (unavailable, &self.audio_summary.document) {
                    (Some(reason), _) => AudioRouting::Unavailable(reason),
                    (None, Some(document)) => AudioRouting::Read(document),
                    (None, None) => AudioRouting::Reading,
                };
                audio_page(&routing)
            }
            SettingsCategory::Recovery => {
                let status = services.as_ref().map_or_else(
                    || RecoveryStatus::Unavailable {
                        reason: NOT_WIRED.to_owned(),
                    },
                    |services| services.recovery.status(),
                );
                recovery_page(&status)
            }
            _ => return None,
        };
        Some(page)
    }

    /// The page of `category`, if it is one of the Output, Video, Audio
    /// and Recovery pages.
    pub(super) fn render_status_page(
        &mut self,
        category: SettingsCategory,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let page = self.status_page(category, cx)?;
        let now: Vec<SharedString> = page.now.into_iter().map(SharedString::from).collect();
        let later: Vec<SharedString> = page
            .later
            .iter()
            .map(|line| SharedString::from(*line))
            .collect();
        Some(
            column()
                .child(page_header(category.label(), category.summary(), palette))
                .child(facts_panel("In this build", &now, palette))
                .child(facts_panel("Coming later", &later, palette))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use openrecord_application::ports::startup_recovery::{
        RecordingKey, RecoveryItem, RecoveryList, RecoveryStep,
    };
    use openrecord_domain::audio_routing::default_document;
    use openrecord_domain::audio_routing::model::{DeviceRef, InputKind};
    use openrecord_domain::audio_routing::routes::TrackEncoding;
    use openrecord_domain::audio_routing::InputId;

    use super::*;

    const SETUP: &str = "Primary display, 640×360 at 30 fps, AV1 (software).";

    fn ready() -> RecorderStatus {
        RecorderStatus::Ready {
            setup: SETUP.into(),
            last: None,
            problem: None,
        }
    }

    fn sentences(page: &StatusPage) {
        assert!(!page.now.is_empty() && !page.later.is_empty());
        for line in page
            .now
            .iter()
            .map(String::as_str)
            .chain(page.later.iter().copied())
        {
            assert!(line.ends_with('.'), "{line}");
            assert!(line.starts_with(char::is_uppercase), "{line}");
        }
    }

    #[test]
    fn the_output_page_shows_the_chosen_encoder_and_that_go_live_shares_it() {
        let page = output_page(&ready(), &LiveStatus::Ready { problem: None });
        sentences(&page);
        assert_eq!(page.now[0], format!("Chosen for this computer: {SETUP}"));
        assert!(page.now.iter().any(|line| line.contains("share one")));
        assert!(page.now.last().unwrap().contains("cannot be changed yet"));
    }

    #[test]
    fn the_output_page_says_why_nothing_can_be_recorded_once() {
        let reason = "Recording is not available in this build.";
        let recorder = RecorderStatus::Unavailable {
            reason: reason.into(),
        };
        let live = LiveStatus::Unavailable {
            reason: reason.into(),
        };
        let page = output_page(&recorder, &live);
        sentences(&page);
        assert_eq!(page.now.iter().filter(|line| *line == reason).count(), 1);
        assert!(!page.now.iter().any(|line| line.contains("share one")));

        let other = "Streaming is not available in this build.";
        let live = LiveStatus::Unavailable {
            reason: other.into(),
        };
        let page = output_page(&recorder, &live);
        assert!(page.now.iter().any(|line| line == other));
    }

    #[test]
    fn the_setup_waits_for_the_end_of_a_recording() {
        let recording = RecorderStatus::Recording {
            path: PathBuf::from("take.mkv"),
            recorded: Duration::from_secs(3),
            note: None,
            paused: false,
        };
        let page = video_page(&recording);
        sentences(&page);
        assert!(page.now[0].contains("once it ends"));
        assert!(!page.now.iter().any(|line| line.contains("take.mkv")));
        let page = video_page(&ready());
        assert!(page.now[0].ends_with(SETUP));
    }

    #[test]
    fn the_audio_page_lists_the_default_routing() {
        let page = audio_page(&AudioRouting::Read(&default_document()));
        sentences(&page);
        assert_eq!(page.now[0], "Inputs: Desktop Audio.");
        assert_eq!(
            page.now[1],
            "Recorded tracks: Track 1, Track 2, Track 3, Track 4, Track 5, Track 6."
        );
        assert_eq!(page.now[2], "Each recorded track is AAC at 160 kbit/s.");
        assert_eq!(page.now[3], "Streams carry the Master bus.");
        assert!(page.now[4].contains("mixer of the Production tab"));
        assert_eq!(page.now.len(), 5);
    }

    #[test]
    fn the_audio_page_names_silent_inputs_mixed_rates_and_no_stream_mix() {
        let mut document = default_document();
        // Copies of Desktop Audio, so the test does not depend on every
        // field of an input.
        let mut microphone = document.inputs[0].clone();
        microphone.id = InputId::from_raw(document.allocate_id());
        microphone.name = "Microphone".into();
        microphone.kind = InputKind::Capture(DeviceRef {
            endpoint_id: "endpoint".into(),
            name_hint: None,
            stable_id: None,
        });
        let mut game = document.inputs[0].clone();
        game.id = InputId::from_raw(document.allocate_id());
        game.name = "Game".into();
        game.kind = InputKind::Application {
            executable: "game.exe".into(),
        };
        document.inputs.extend([microphone, game]);
        document.routes.recording.truncate(2);
        document.routes.recording[1].encoding = TrackEncoding {
            bitrate_kbps: 320,
            ..TrackEncoding::default()
        };
        document.routes.streaming = None;
        let page = audio_page(&AudioRouting::Read(&document));
        sentences(&page);
        assert_eq!(page.now[0], "Inputs: Desktop Audio, Microphone, Game.");
        assert_eq!(
            page.now[1],
            "Silent until their kind of capture is built: Game."
        );
        assert_eq!(page.now[2], "Recorded tracks: Track 1, Track 2.");
        assert_eq!(page.now[3], "Recorded tracks are AAC at 160 to 320 kbit/s.");
        assert_eq!(page.now[4], "No mix is set for streams.");
        assert!(!page.now.iter().any(|line| line.contains("game.exe")));
        assert!(!page.now.iter().any(|line| line.contains("endpoint")));
    }

    #[test]
    fn the_audio_page_says_why_there_is_no_routing() {
        let reason = "The audio routing could not be read.";
        let page = audio_page(&AudioRouting::Unavailable(reason.into()));
        sentences(&page);
        assert_eq!(page.now, [reason]);
        let page = audio_page(&AudioRouting::Reading);
        sentences(&page);
        assert_eq!(page.now, ["Reading the audio routing."]);
    }

    fn item(index: u32) -> RecoveryItem {
        RecoveryItem {
            key: RecordingKey { scan: 1, index },
            name: format!("take {index}.mkv"),
            status: openrecord_application::ports::recovery::SessionStatus::Whole,
            details: Vec::new(),
            repairable: true,
            step: RecoveryStep::Found,
        }
    }

    #[test]
    fn the_recovery_page_says_what_the_last_look_found() {
        let cases = [
            (RecoveryStatus::NotScanned, "has not looked"),
            (RecoveryStatus::Scanning, "Looking for"),
            (
                RecoveryStatus::ScanFailed {
                    reason: "the folder is gone".into(),
                },
                "failed: the folder is gone.",
            ),
            (
                RecoveryStatus::Scanned(RecoveryList::default()),
                "No recording needs attention.",
            ),
            (
                RecoveryStatus::Scanned(RecoveryList {
                    recordings: vec![item(0)],
                    leftovers: 0,
                }),
                "One recording needs attention",
            ),
            (
                RecoveryStatus::Scanned(RecoveryList {
                    recordings: vec![item(0), item(1)],
                    leftovers: 0,
                }),
                "Recordings that need attention: 2;",
            ),
        ];
        for (status, said) in cases {
            let page = recovery_page(&status);
            sentences(&page);
            assert!(page.now[0].contains(said), "{:?}", page.now[0]);
            assert!(page.now.iter().any(|line| line.contains("repair")));
            assert!(page.now.last().unwrap().contains("256 MiB"));
            assert!(!page.now.iter().any(|line| line.contains(".mkv")));
        }
        let reason = "Recovery is not available in this build.";
        let page = recovery_page(&RecoveryStatus::Unavailable {
            reason: reason.into(),
        });
        sentences(&page);
        assert_eq!(page.now[0], reason);
        assert!(!page.now.iter().any(|line| line.contains("At startup")));
    }

    /// A Settings view in a headless test window, with `services`.
    fn settings(
        services: UiServices,
        category: SettingsCategory,
    ) -> (gpui::Entity<SettingsView>, gpui::VisualTestContext) {
        use gpui::{px, size, TestAppContext, VisualTestContext, WeakEntity, Window};

        use crate::theme::{Appearance, ThemeSettings};

        let mut app = TestAppContext::single();
        app.set_global(services);
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let window = app.open_window(size(px(960.0), px(600.0)), |_, cx| {
            let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
            view.select(category, cx);
            view
        });
        let view = window.root(&mut app).expect("the root is the view");
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        (view, cx)
    }

    #[test]
    fn the_audio_page_reads_the_applied_routing_off_the_ui_thread() {
        use openrecord_application::in_memory::{
            InMemoryAudioRoutingRepository, UnavailablePresetCodec,
        };

        use crate::services::AudioServices;

        let routing = Arc::new(
            AudioRoutingService::open(
                Arc::new(InMemoryAudioRoutingRepository::default()),
                Arc::new(UnavailablePresetCodec),
            )
            .expect("the routing opens"),
        );
        let mut audio = AudioServices::unavailable("unused");
        audio.routing = Some(Arc::clone(&routing));
        let services = UiServices {
            audio,
            ..UiServices::in_memory()
        };
        let (view, cx) = settings(services, SettingsCategory::Audio);
        let read = view.read_with(&cx, |view, _| {
            assert!(!view.audio_summary.reading);
            view.audio_summary.document.clone()
        });
        assert_eq!(read, Some(routing.document()));
    }

    #[test]
    fn every_page_of_this_module_draws_with_the_in_memory_services() {
        for category in [
            SettingsCategory::Output,
            SettingsCategory::Video,
            SettingsCategory::Audio,
            SettingsCategory::Recovery,
        ] {
            let (view, cx) = settings(UiServices::in_memory(), category);
            view.read_with(&cx, |view, _| {
                assert_eq!(view.category(), category);
                // No routing to read: the page says why instead.
                assert!(view.audio_summary.document.is_none());
                assert!(!view.audio_summary.reading);
            });
        }
    }
}
