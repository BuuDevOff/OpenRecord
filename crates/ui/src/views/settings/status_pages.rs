//! The Output page, and the facts of the Audio page: what the ports
//! report about this computer and this build (TASK.md 11.7). The Audio
//! page's controls are in `audio_settings.rs`, the Video page, which
//! shows the recorder's setup line from here, is in `video.rs`, and the
//! Recovery page, which has controls of its own, is in
//! `recovery_settings.rs`; the Output page's encoder section is in
//! `output_encoder.rs`. Whether Go Live and Record share an encoder
//! follows the video path in use (`program_facts.rs`, ADR-0292).
//!
//! Each page is a plain model built from a port's status, tested without
//! a window: the recorder's setup sentence (what is captured, at what
//! size and rate, by which encoder), Go Live's status and the applied
//! audio routing. The recorder and Go Live statuses are cheap reads that
//! never touch the disk; the audio routing is read on the background
//! executor each time the Audio page is selected, as the mixer reads it.

use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, App, Context, Div, SharedString};
use openrecord_application::ports::live::LiveStatus;
use openrecord_application::ports::recorder::RecorderStatus;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::encoder_settings::program_facts::ProgramFacts;
use openrecord_domain::audio_routing::{InputKind, RoutingDocument};

use super::page::{column, page_header};
use super::{encoder_why, program_facts, service_status, SettingsCategory, SettingsView};
use crate::components::{glass_panel, section_header};
use crate::locale::{self, fill, text, Key, Language, Reason};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, spacing};

/// Said when the composition root handed the views no services.
const NOT_WIRED: Key = Key::StatusNotWired;

/// What one of these pages says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StatusPage {
    /// What is true now, one sentence each.
    pub now: Vec<String>,
    /// What the category will hold; nothing once it is all there.
    pub later: Vec<&'static str>,
}

/// The setup line of the recorder, shared by the Output and Video pages:
/// what is captured, at what size and rate, by which encoder. The setup
/// and a reason are the recorder's own words.
pub(super) fn setup_line(recorder: &RecorderStatus, language: Language) -> String {
    match recorder {
        RecorderStatus::Unavailable { reason } => Reason::from(reason.clone()).said_in(language),
        RecorderStatus::Ready { setup, .. } => {
            fill(Key::StatusChosen, language, &[("setup", setup)])
        }
        RecorderStatus::Starting
        | RecorderStatus::Recording { .. }
        | RecorderStatus::Stopping { .. } => text(Key::StatusRecordingRuns, language).to_owned(),
    }
}

/// [`setup_line`] of the recorder in `cx`.
pub(super) fn setup_now(cx: &App, language: Language) -> String {
    if cx.try_global::<UiServices>().is_none() {
        return text(NOT_WIRED, language).to_owned();
    }
    service_status::recorder(cx).map_or_else(
        || text(Key::StatusReadingSetup, language).to_owned(),
        |recorder| setup_line(&recorder, language),
    )
}

/// The Output page: the encoder the recorder chose and whether Go Live
/// shares it (ADR-0072), as `facts` say.
pub(super) fn output_page(
    recorder: &RecorderStatus,
    live: &LiveStatus,
    facts: Option<ProgramFacts>,
    language: Language,
) -> StatusPage {
    let mut now = vec![setup_line(recorder, language)];
    match live {
        LiveStatus::Unavailable { reason } => {
            if !matches!(recorder, RecorderStatus::Unavailable { reason: r } if r == reason) {
                now.push(Reason::from(reason.clone()).said_in(language));
            }
        }
        LiveStatus::Ready { .. }
        | LiveStatus::Starting
        | LiveStatus::Live { .. }
        | LiveStatus::Stopping => {
            now.extend(
                program_facts::encoder_shared(facts).map(|key| text(key, language).to_owned()),
            );
        }
    }
    StatusPage {
        now,
        later: Vec::new(),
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

/// `names` joined with commas.
fn listed(names: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    let names: Vec<String> = names
        .into_iter()
        .map(|name| name.as_ref().to_owned())
        .collect();
    names.join(", ")
}

/// Whether an input of `kind` is never heard: its kind of capture is not
/// built. Devices, applications and audio files are played, and so is an
/// audio file source of a scene, by the input linked to it (ADR-0274).
fn is_silent(kind: &InputKind) -> bool {
    !kind.is_played() && !matches!(kind, InputKind::SceneSource(_))
}

/// What the routing `document` captures and mixes besides the recorded
/// tracks and the stream mix, which the Audio page sets
/// (`audio_settings.rs`).
fn routing_facts(document: &RoutingDocument, language: Language) -> Vec<String> {
    let mut now = Vec::new();
    if document.inputs.is_empty() {
        now.push(text(Key::StatusNoInput, language).to_owned());
    } else {
        now.push(fill(
            Key::StatusInputs,
            language,
            &[(
                "names",
                &listed(document.inputs.iter().map(|input| &input.name)),
            )],
        ));
        let silent: Vec<&str> = document
            .inputs
            .iter()
            .filter(|input| is_silent(&input.kind))
            .map(|input| input.name.as_str())
            .collect();
        if !silent.is_empty() {
            now.push(fill(
                Key::StatusSilent,
                language,
                &[("names", &listed(silent))],
            ));
        }
    }
    match document.routes.destination_mixes.len() {
        0 => {}
        1 => now.push(text(Key::StatusOneMix, language).to_owned()),
        count => now.push(fill(
            Key::StatusMixes,
            language,
            &[("count", &count.to_string())],
        )),
    }
    now.push(text(Key::StatusMixer, language).to_owned());
    now
}

/// The Audio page.
pub(super) fn audio_page(routing: &AudioRouting<'_>, language: Language) -> StatusPage {
    let now = match routing {
        AudioRouting::Unavailable(reason) => {
            vec![Reason::from(reason.clone()).said_in(language)]
        }
        AudioRouting::Reading => vec![text(Key::StatusReadingRouting, language).to_owned()],
        AudioRouting::Read(document) => routing_facts(document, language),
    };
    StatusPage {
        now,
        later: Vec::new(),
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

impl AudioSummary {
    /// The applied routing, once read.
    pub(super) fn document(&self) -> Option<&RoutingDocument> {
        self.document.as_ref()
    }

    /// Show `document`, read after an edit.
    pub(super) fn replace(&mut self, document: RoutingDocument) {
        self.document = Some(document);
    }
}

/// The routing service, or why there is none.
pub(super) fn routing_service(
    services: Option<&UiServices>,
    language: Language,
) -> Result<Arc<AudioRoutingService>, String> {
    let Some(services) = services else {
        return Err(text(NOT_WIRED, language).to_owned());
    };
    services
        .audio
        .routing
        .clone()
        .ok_or_else(|| services.audio.unavailable.clone())
}

/// A panel titled `title` listing `facts`, one per line.
pub(super) fn facts_panel(title: &'static str, facts: &[SharedString], palette: &Palette) -> Div {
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
        let Ok(routing) = routing_service(cx.try_global::<UiServices>(), Language::English) else {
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
}

/// The model of `category`'s page, if it is one of these pages.
fn status_page(category: SettingsCategory, cx: &App) -> Option<StatusPage> {
    let language = locale::language(cx);
    let mut page = match category {
        SettingsCategory::Output => {
            let statuses = service_status::recorder(cx).zip(service_status::live(cx));
            if let Some((recorder, live)) = statuses {
                output_page(&recorder, &live, program_facts::current(cx), language)
            } else {
                // Not wired, or not answered yet.
                StatusPage {
                    now: vec![setup_now(cx, language)],
                    later: Vec::new(),
                }
            }
        }
        _ => return None,
    };
    // The encoder and why it was chosen, after what the recorder says.
    let why = page.now.len().min(1);
    page.now
        .splice(why..why, encoder_why::current(cx, language));
    Some(page)
}

/// What the Output page says now, for the tests of its parts.
#[cfg(test)]
pub(super) fn output_now(cx: &App) -> Vec<String> {
    status_page(SettingsCategory::Output, cx).map_or_else(Vec::new, |page| page.now)
}

/// The page of `category`, if it is the Output page.
pub(super) fn render_status_page(
    category: SettingsCategory,
    palette: &Palette,
    cx: &App,
) -> Option<AnyElement> {
    let page = status_page(category, cx)?;
    let language = locale::language(cx);
    // What the line under the title says already is not said again.
    let notice = super::service_notice::current(category, cx);
    let now: Vec<SharedString> = page
        .now
        .into_iter()
        .filter(|fact| notice.as_ref() != Some(fact))
        .map(SharedString::from)
        .collect();
    let later: Vec<SharedString> = page.later.into_iter().map(SharedString::from).collect();
    Some(
        column()
            .child(page_header(
                category.label_in(language),
                category.summary_in(language),
                palette,
            ))
            .child(facts_panel(
                text(Key::PageInThisBuild, language),
                &now,
                palette,
            ))
            .when(!later.is_empty(), |page| {
                page.child(facts_panel(
                    text(Key::PageComingLater, language),
                    &later,
                    palette,
                ))
            })
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use openrecord_domain::audio_routing::default_document;
    use openrecord_domain::audio_routing::model::{DeviceRef, InputKind};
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
        assert_ne!(page.now.len(), 0);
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

    /// The facts of a path whose encoder is shared, or not.
    fn encoder(shared: bool) -> ProgramFacts {
        ProgramFacts {
            draws_canvases: shared,
            encodes_small: false,
            shares_encoder: shared,
        }
    }

    #[test]
    fn the_output_page_shows_the_chosen_encoder_and_whether_go_live_shares_it() {
        let live = LiveStatus::Ready { problem: None };
        let said = |facts| {
            let page = output_page(&ready(), &live, facts, Language::English);
            sentences(&page);
            assert_eq!(page.now[0], format!("Chosen for this computer: {SETUP}"));
            assert!(page.later.is_empty(), "its settings are on the page");
            page.now[1..].join(" ")
        };
        assert!(said(Some(encoder(true))).contains("share one capture"));
        assert!(said(Some(encoder(false))).contains("each have a capture"));
        assert_eq!(said(None), "", "not known: nothing is said");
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
        let page = output_page(&recorder, &live, Some(encoder(true)), Language::English);
        sentences(&page);
        assert_eq!(page.now.iter().filter(|line| *line == reason).count(), 1);
        assert!(!page.now.iter().any(|line| line.contains("share one")));

        let other = "Streaming is not available in this build.";
        let live = LiveStatus::Unavailable {
            reason: other.into(),
        };
        let page = output_page(&recorder, &live, None, Language::English);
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
        let line = setup_line(&recording, Language::English);
        assert!(line.contains("once it ends"), "{line}");
        assert!(!line.contains("take.mkv"), "{line}");
        assert!(setup_line(&ready(), Language::English).ends_with(SETUP));
    }

    #[test]
    fn the_audio_page_lists_the_default_routing() {
        let page = audio_page(&AudioRouting::Read(&default_document()), Language::English);
        sentences(&page);
        assert_eq!(page.now[0], "Inputs: Desktop Audio.");
        assert!(page.now[1].contains("mixer of the Production tab"));
        assert_eq!(page.now.len(), 2);
    }

    #[test]
    fn the_audio_page_names_silent_inputs_and_leaves_paths_out() {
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
        let mut synth = document.inputs[0].clone();
        synth.id = InputId::from_raw(document.allocate_id());
        synth.name = "Synth".into();
        synth.kind = InputKind::Plugin {
            plugin: "synth".into(),
            source: "main".into(),
        };
        // The engine plays audio files (ADR-0173, ADR-0274).
        let mut music = document.inputs[0].clone();
        music.id = InputId::from_raw(document.allocate_id());
        music.name = "Music".into();
        music.kind = InputKind::MediaFile {
            path: "music.wav".into(),
            looping: true,
        };
        // So is an audio file source of a scene, by the input linked to it.
        let mut jingle = document.inputs[0].clone();
        jingle.id = InputId::from_raw(document.allocate_id());
        jingle.name = "Jingle".into();
        jingle.kind = InputKind::SceneSource(openrecord_domain::ids::SourceId::from_raw(1));
        document
            .inputs
            .extend([microphone, game, synth, music, jingle]);
        let page = audio_page(&AudioRouting::Read(&document), Language::English);
        sentences(&page);
        assert_eq!(
            page.now[0],
            "Inputs: Desktop Audio, Microphone, Game, Synth, Music, Jingle."
        );
        assert_eq!(
            page.now[1],
            "Silent until their kind of capture is built: Synth."
        );
        assert!(!page.now.iter().any(|line| line.contains("game.exe")));
        assert!(!page.now.iter().any(|line| line.contains("music.wav")));
        assert!(!page.now.iter().any(|line| line.contains("endpoint")));
    }

    #[test]
    fn the_audio_page_says_why_there_is_no_routing() {
        let reason = "The audio routing could not be read.";
        let page = audio_page(&AudioRouting::Unavailable(reason.into()), Language::English);
        sentences(&page);
        assert_eq!(page.now, [reason]);
        let page = audio_page(&AudioRouting::Reading, Language::English);
        sentences(&page);
        assert_eq!(page.now, ["Reading the audio routing."]);
    }

    #[test]
    fn the_pages_and_the_ports_words_are_in_french() {
        let page = output_page(
            &ready(),
            &LiveStatus::Ready { problem: None },
            None,
            Language::French,
        );
        sentences(&page);
        assert_eq!(
            page.now[0],
            "Choisi pour cet ordinateur\u{a0}: Écran principal, 640×360 à 30\u{a0}images/s, AV1 \
             (logiciel)."
        );
        let page = audio_page(&AudioRouting::Read(&default_document()), Language::French);
        sentences(&page);
        assert_eq!(page.now[0], "Entrées\u{a0}: Desktop Audio.");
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
