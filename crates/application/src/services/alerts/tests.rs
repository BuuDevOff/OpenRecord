use std::sync::Mutex;

use openrecord_domain::alert::{AlertKind, MASK};
use openrecord_domain::canvas::Size;
use openrecord_domain::source::AlertAnimation;
use std::sync::Arc;

use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp};

use super::*;

const LEFT: SourceId = SourceId::from_raw(1);
const RIGHT: SourceId = SourceId::from_raw(2);

fn secs(value: u64) -> Duration {
    Duration::from_secs(value)
}

fn twitch() -> PlatformId {
    PlatformId::new("twitch")
}

fn follow(name: &str) -> AlertEvent {
    AlertEvent::new(
        twitch(),
        AlertKind::Follow,
        name,
        UnixMillis::from_millis(0),
    )
}

fn widget() -> AlertWidget {
    AlertWidget {
        animation: AlertAnimation::None,
        ..AlertWidget::default()
    }
}

fn headline(service: &AlertService, source: SourceId, now: Duration) -> Option<String> {
    service.shown(source, now).map(|(card, _)| card.headline)
}

#[test]
fn a_platforms_alert_reaches_every_widget_that_shows_it() {
    let service = Arc::new(AlertService::new());
    let mut only_raids = widget();
    only_raids.kinds = [AlertKindTag::Raid].into_iter().collect();
    let _drawn = [
        service.watch(LEFT, &widget()),
        service.watch(RIGHT, &only_raids),
    ];
    assert_eq!(service.receive(&follow("ada")), 1);
    assert_eq!(
        headline(&service, LEFT, secs(0)).as_deref(),
        Some("ada followed")
    );
    assert_eq!(headline(&service, RIGHT, secs(0)), None);
    assert_eq!(service.next_change(secs(1)), Some(secs(5)));
    assert_eq!(headline(&service, LEFT, secs(5)), None);
    assert_eq!(service.next_change(secs(5)), None);
}

#[test]
fn a_test_alert_reaches_only_the_widget_tested() {
    let service = Arc::new(AlertService::new());
    let mut no_follows = widget();
    no_follows.kinds.clear();
    no_follows.platforms.insert(PlatformId::new("youtube"));
    service.set_widgets([(LEFT, no_follows.clone()), (RIGHT, widget())]);
    let _drawn = [
        service.watch(LEFT, &no_follows),
        service.watch(RIGHT, &widget()),
    ];
    service
        .test(
            LEFT,
            AlertKindTag::Follow,
            twitch(),
            UnixMillis::from_millis(0),
        )
        .unwrap();
    let (card, look) = service.shown(LEFT, secs(0)).expect("the test alert");
    assert!(card.test);
    assert_eq!(card.headline, "Test viewer followed");
    assert_eq!(look, AlertLook::FULL);
    assert_eq!(service.shown(RIGHT, secs(0)), None);
    assert_eq!(
        service.test(
            SourceId::from_raw(9),
            AlertKindTag::Raid,
            twitch(),
            UnixMillis::from_millis(0)
        ),
        Err(TestAlertRefused::NoWidget)
    );
}

#[test]
fn test_alerts_are_refused_when_the_queue_is_full() {
    let service = Arc::new(AlertService::new());
    let _drawn = service.watch(LEFT, &widget());
    let mut refused = None;
    for _ in 0..=openrecord_domain::alert::MAX_PENDING_ALERTS {
        if let Err(why) = service.test(
            LEFT,
            AlertKindTag::Raid,
            twitch(),
            UnixMillis::from_millis(0),
        ) {
            refused = Some(why);
        }
    }
    assert_eq!(refused, Some(TestAlertRefused::QueueFull));
    assert_eq!(
        service.backlog(LEFT),
        Some((openrecord_domain::alert::MAX_PENDING_ALERTS, 1))
    );
}

#[test]
fn widgets_that_stay_keep_their_alerts_and_take_new_pacing() {
    let service = Arc::new(AlertService::new());
    service.set_widgets([(LEFT, widget()), (RIGHT, widget())]);
    let _drawn = service.watch(LEFT, &widget());
    service.receive(&AlertEvent::new(
        twitch(),
        AlertKind::Raid { viewers: 3 },
        "chan",
        UnixMillis::from_millis(0),
    ));
    service.receive(&follow("ada"));
    assert!(service.shown(LEFT, secs(0)).is_some());
    let revision = service.revision();
    let longer = AlertWidget {
        shown_secs: 20,
        ..widget()
    };
    service.set_widgets([(LEFT, longer)]);
    assert_ne!(service.revision(), revision);
    assert_eq!(service.backlog(RIGHT), None);
    // The raid keeps its five seconds; the follow takes twenty.
    assert_eq!(headline(&service, LEFT, secs(5)), None);
    assert_eq!(
        headline(&service, LEFT, secs(6)).as_deref(),
        Some("ada followed")
    );
    assert!(service.shown(LEFT, secs(25)).is_some());
    assert_eq!(service.shown(LEFT, secs(26)), None);
    // The same widgets again change nothing.
    let revision = service.revision();
    service.set_widgets([(
        LEFT,
        AlertWidget {
            shown_secs: 20,
            ..widget()
        },
    )]);
    assert_eq!(service.revision(), revision);
}

#[test]
fn known_secrets_never_reach_a_card() {
    let service = Arc::new(AlertService::new());
    let _drawn = service.watch(LEFT, &widget());
    service.set_secrets(["my-stream-key".to_owned()]);
    let event = AlertEvent::new(
        twitch(),
        AlertKind::Cheer { bits: 5 },
        "ada",
        UnixMillis::from_millis(0),
    )
    .with_message("the key is my-stream-key");
    service.receive(&event);
    let (card, _) = service.shown(LEFT, secs(0)).unwrap();
    assert_eq!(card.message, Some(format!("the key is {MASK}")));
    assert!(!format!("{service:?}").contains("my-stream-key"));
}

#[test]
fn the_widgets_sentences_follow_the_language() {
    let service = Arc::new(AlertService::new());
    let _drawn = service.watch(LEFT, &widget());
    service.set_phrases(AlertPhrases {
        follow: "{name} suit la chaîne".into(),
        ..AlertPhrases::english()
    });
    service.receive(&follow("ada"));
    assert_eq!(
        headline(&service, LEFT, secs(0)).as_deref(),
        Some("ada suit la chaîne")
    );
}

#[test]
fn skip_and_clear_end_the_alerts() {
    let service = Arc::new(AlertService::new());
    let _drawn = service.watch(LEFT, &widget());
    for name in ["a", "b"] {
        service.receive(&AlertEvent::new(
            twitch(),
            AlertKind::Raid { viewers: 1 },
            name,
            UnixMillis::from_millis(0),
        ));
    }
    assert!(service.shown(LEFT, secs(0)).is_some());
    service.skip(LEFT, secs(1));
    assert_eq!(service.shown(LEFT, secs(1)), None);
    assert!(service.shown(LEFT, secs(2)).is_some());
    service.clear(LEFT);
    assert_eq!(service.shown(LEFT, secs(3)), None);
    assert_eq!(service.backlog(LEFT), Some((0, 0)));
}

#[test]
fn the_look_follows_the_animation() {
    let service = Arc::new(AlertService::new());
    let _drawn = service.watch(LEFT, &AlertWidget::default());
    service.receive(&follow("ada"));
    let (_, start) = service.shown(LEFT, secs(10)).unwrap();
    assert_eq!(start.opacity_permille, 0);
    let (_, middle) = service
        .shown(LEFT, secs(10) + Duration::from_millis(150))
        .unwrap();
    assert_eq!(middle.opacity_permille, 500);
    let (_, full) = service.shown(LEFT, secs(12)).unwrap();
    assert_eq!(full, AlertLook::FULL);
}

/// Records what it was asked to draw.
#[derive(Default)]
struct Recorder {
    drawn: Mutex<Vec<(Option<String>, AlertLook)>>,
}

impl AlertWidgetRenderer for Recorder {
    fn render(
        &self,
        widget: &AlertWidget,
        card: Option<&AlertCard>,
        look: AlertLook,
    ) -> Result<VideoFrame, String> {
        self.drawn
            .lock()
            .unwrap()
            .push((card.map(|card| card.headline.clone()), look));
        let Size { width, height } = widget.size;
        let bytes = vec![0u8; (width * height * 4) as usize];
        Ok(VideoFrame::Cpu {
            format: PixelFormat::Rgba8,
            width,
            height,
            stride: width * 4,
            data: Arc::from(bytes.into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        })
    }
}

#[test]
fn draw_hands_the_card_or_nothing_to_the_renderer() {
    let service = Arc::new(AlertService::new());
    let _drawn = service.watch(LEFT, &widget());
    let recorder = Recorder::default();
    service.draw(&recorder, LEFT, secs(0)).unwrap();
    service.receive(&follow("ada"));
    let frame = service.draw(&recorder, LEFT, secs(1)).unwrap();
    assert_eq!(frame.size(), (960, 200));
    assert_eq!(
        *recorder.drawn.lock().unwrap(),
        [
            (None, AlertLook::GONE),
            (Some("ada followed".to_owned()), AlertLook::FULL)
        ]
    );
    assert!(service
        .draw(&recorder, SourceId::from_raw(5), secs(0))
        .is_err());
}

#[test]
fn only_a_widget_being_drawn_takes_a_platforms_alert() {
    let service = Arc::new(AlertService::new());
    service.set_widgets([(LEFT, widget())]);
    assert_eq!(service.receive(&follow("ada")), 0, "no canvas draws it");
    let preview = service.watch(LEFT, &widget());
    let canvas = service.watch(LEFT, &widget());
    assert_eq!(service.receive(&follow("ada")), 1);
    // Both show the same alert.
    assert!(preview.shown(secs(0)).is_some());
    assert_eq!(preview.shown(secs(1)), canvas.shown(secs(1)));
    drop(preview);
    // The widgets of another collection are listed: the canvas goes on.
    service.set_widgets([(RIGHT, widget())]);
    assert!(canvas.shown(secs(2)).is_some());
    drop(canvas);
    assert_eq!(service.backlog(LEFT), None);
    assert_eq!(service.receive(&follow("late")), 0);
}

fn test_raid(service: &AlertService) -> Result<(), TestAlertRefused> {
    service.test(
        LEFT,
        AlertKindTag::Raid,
        twitch(),
        UnixMillis::from_millis(0),
    )
}

/// The menu lists every widget of the scenes, drawn or not: the scene of
/// one must not come on air with alerts from long before.
#[test]
fn a_widget_comes_back_with_no_alert_from_before() {
    let service = Arc::new(AlertService::new());
    service.set_widgets([(LEFT, widget())]);
    assert_eq!(test_raid(&service), Err(TestAlertRefused::NotDrawn));
    let drawn = service.watch(LEFT, &widget());
    assert_eq!(drawn.shown(secs(0)), None);
    test_raid(&service).unwrap();
    service.receive(&follow("ada"));
    assert!(drawn.shown(secs(1)).is_some());
    drop(drawn);
    let back = service.watch(LEFT, &widget());
    assert_eq!(service.backlog(LEFT), Some((0, 0)));
    assert_eq!(back.shown(secs(2)), None);
    assert_eq!(back.shown(secs(600)), None);
}

/// In studio mode the Program keeps the widget of the last Transition
/// while the user edits it in the Preview (ADR-0273).
#[test]
fn an_edit_in_the_preview_stays_off_the_program() {
    let service = Arc::new(AlertService::new());
    let on_air = AlertWidget {
        kinds: [AlertKindTag::Cheer].into_iter().collect(),
        show_message: false,
        ..widget()
    };
    let program = service.watch(LEFT, &on_air);
    let preview = service.watch(LEFT, &on_air);
    preview.follow(&AlertWidget {
        kinds: [AlertKindTag::Cheer, AlertKindTag::Follow]
            .into_iter()
            .collect(),
        show_message: true,
        animation: AlertAnimation::Fade,
        ..widget()
    });
    let cheer = AlertEvent::new(
        twitch(),
        AlertKind::Cheer { bits: 5 },
        "ada",
        UnixMillis::from_millis(0),
    )
    .with_message("hello");
    assert_eq!(service.receive(&cheer), 1);
    let (card, look) = program.shown(secs(0)).expect("the cheer on air");
    assert_eq!((card.message, look), (None, AlertLook::FULL));
    let (card, look) = preview.shown(secs(0)).expect("the cheer in the preview");
    assert_eq!(card.message.as_deref(), Some("hello"));
    assert_eq!(look.opacity_permille, 0);

    // A kind only the edited widget shows, then one only the Program does.
    service.clear(LEFT);
    assert_eq!(service.receive(&follow("ada")), 1);
    assert!(preview.shown(secs(1)).is_some());
    assert_eq!(program.shown(secs(1)), None);
    service.clear(LEFT);
    preview.follow(&AlertWidget {
        kinds: [AlertKindTag::Follow].into_iter().collect(),
        ..widget()
    });
    assert_eq!(service.receive(&cheer), 1);
    assert!(program.shown(secs(2)).is_some());
    assert_eq!(preview.shown(secs(2)), None);
}

/// Two collections may each have an alert widget of the same number: the
/// view that follows a switch first watches the new one while another
/// still draws the former.
#[test]
fn the_alerts_of_a_widget_stay_in_its_collection() {
    let service = Arc::new(AlertService::new());
    let former = service.watch((0, LEFT), &widget());
    service.set_widgets([((0, LEFT), widget())]);
    assert_eq!(service.receive(&follow("ada")), 1);
    assert_eq!(service.receive(&follow("grace")), 1);
    assert!(former.shown(secs(0)).is_some());

    let opened = service.watch((1, LEFT), &widget());
    service.set_widgets([((1, LEFT), widget())]);
    assert_eq!(opened.shown(secs(1)), None);
    assert_eq!(service.backlog((1, LEFT)), Some((0, 0)));
    assert!(
        former.shown(secs(1)).is_some(),
        "still drawn from the former"
    );
    service.clear((1, LEFT));
    assert!(former.shown(secs(1)).is_some(), "cleared in the other one");
    drop(former);
    assert_eq!(
        service.backlog((0, LEFT)),
        None,
        "gone with its last drawer"
    );
    assert_eq!(opened.shown(secs(600)), None);
}
