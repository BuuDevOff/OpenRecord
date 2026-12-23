//! The notification of a channel that dropped (ADR-0206): the window's
//! notifications read the stream's status per destination every
//! [`WATCH_PERIOD`], whichever tab is shown, and post a notification
//! when a channel that was live starts reconnecting, or when a channel
//! gives up. A channel that stays in the same state is said once, at its
//! change; channels that dropped the same way at the same read are said
//! in one notification.
//!
//! The port never waits on a destination; it is still read on the
//! background executor, as the views read it. [`dropped`] and
//! [`drop_notification`] are pure.

use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, Task};
use openrecord_application::ports::streaming::{
    DestinationStatus, LinkStatus, StreamFailure, StreamStatusPort,
};
use openrecord_domain::ids::DestinationId;

use super::notifications::{Notification, NotificationTone, Notifications};
use super::system_notices::BackgroundEvent;
use crate::locale::{self, fill, stream_advice, text, Key, Language};

/// How often the statuses are read.
pub(crate) const WATCH_PERIOD: Duration = Duration::from_secs(1);

/// How a channel that was on its way stopped publishing, between two
/// reads of the statuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Drop {
    /// It was live and is waiting to connect again.
    Reconnecting(StreamFailure),
    /// It was live, connecting or reconnecting, and gave up.
    Failed(StreamFailure),
}

/// The channels of `after` that dropped since `before`, in `after`'s
/// order. A channel new in `after` has not dropped; a stop the user
/// asked for is not a drop.
pub(crate) fn dropped(
    before: &[DestinationStatus],
    after: &[DestinationStatus],
) -> Vec<(DestinationId, Drop)> {
    after
        .iter()
        .filter_map(|now| {
            let was = before
                .iter()
                .find(|was| was.destination == now.destination)?;
            let drop = match (&was.status, &now.status) {
                (LinkStatus::Live { .. }, LinkStatus::Reconnecting { reason, .. }) => {
                    Drop::Reconnecting(*reason)
                }
                (
                    LinkStatus::Live { .. }
                    | LinkStatus::Connecting
                    | LinkStatus::Reconnecting { .. },
                    LinkStatus::Failed { reason },
                ) => Drop::Failed(*reason),
                _ => return None,
            };
            Some((now.destination, drop))
        })
        .collect()
}

/// [`StreamFailure::message`] in `language`, a clause said after a
/// colon: the reasons the channel rows give (the Production view's
/// `stream_status::failure_message`, which its module keeps to itself).
fn failure_message(failure: StreamFailure, language: Language) -> &'static str {
    let key = match failure {
        StreamFailure::NotConfigured => Key::StreamWhyNotConfigured,
        StreamFailure::UnsupportedProtocol => Key::StreamWhyUnsupportedProtocol,
        StreamFailure::UnsupportedCodec => Key::StreamWhyUnsupportedCodec,
        StreamFailure::InvalidServerUrl => Key::StreamWhyInvalidServerUrl,
        StreamFailure::HostNotFound => Key::StreamWhyHostNotFound,
        StreamFailure::ConnectionRefused => Key::StreamWhyConnectionRefused,
        StreamFailure::TimedOut => Key::StreamWhyTimedOut,
        StreamFailure::ConnectionLost => Key::StreamWhyConnectionLost,
        StreamFailure::Stalled => Key::StreamWhyStalled,
        StreamFailure::Certificate => Key::StreamWhyCertificate,
        StreamFailure::Tls => Key::StreamWhyTls,
        StreamFailure::Handshake => Key::StreamWhyHandshake,
        StreamFailure::Rejected => Key::StreamWhyRejected,
        StreamFailure::Protocol => Key::StreamWhyProtocol,
        StreamFailure::Internal => Key::StreamWhyInternal,
    };
    text(key, language)
}

/// What the notification centre says, in `language`, of `count` channels
/// dropping as `drop` says. The details copied are the reason in English,
/// as a report to the project wants it.
pub(crate) fn drop_notification(drop: Drop, count: usize, language: Language) -> Notification {
    // One that connects again on its own asks nothing of the user.
    let (one, many, body, reason, tone) = match drop {
        Drop::Reconnecting(reason) => (
            Key::NotifyDroppedOne,
            Key::NotifyDroppedMany,
            text(Key::NotifyDroppedBody, language),
            reason,
            NotificationTone::Warning,
        ),
        Drop::Failed(reason) => (
            Key::NotifyStoppedOne,
            Key::NotifyStoppedMany,
            stream_advice(reason, language),
            reason,
            NotificationTone::Failure,
        ),
    };
    let count_text = count.to_string();
    let title = fill(
        if count == 1 { one } else { many },
        language,
        &[
            ("count", &count_text),
            ("reason", failure_message(reason, language)),
        ],
    );
    Notification::new(tone, title)
        .with_body(body)
        .with_details(reason.message())
        .told_outside(BackgroundEvent::ChannelDropped)
}

/// The notifications, in `language`, for the drops between `before` and
/// `after`: one per way of dropping, in the order first seen.
pub(crate) fn notifications_between(
    before: &[DestinationStatus],
    after: &[DestinationStatus],
    language: Language,
) -> Vec<Notification> {
    let mut kinds: Vec<(Drop, usize)> = Vec::new();
    for (_, drop) in dropped(before, after) {
        match kinds.iter_mut().find(|(kind, _)| *kind == drop) {
            Some((_, count)) => *count += 1,
            None => kinds.push((drop, 1)),
        }
    }
    kinds
        .into_iter()
        .map(|(drop, count)| drop_notification(drop, count, language))
        .collect()
}

/// Read `stream` every [`WATCH_PERIOD`] and post the drops to the
/// notifications of `cx`, until they go.
pub(crate) fn watch(
    stream: Arc<dyn StreamStatusPort>,
    cx: &mut Context<'_, Notifications>,
) -> Task<()> {
    cx.spawn(async move |this, cx| {
        let mut last: Vec<DestinationStatus> = Vec::new();
        loop {
            cx.background_executor().timer(WATCH_PERIOD).await;
            let read = Arc::clone(&stream);
            let now = cx
                .background_executor()
                .spawn(async move { read.statuses() })
                .await;
            let before = std::mem::replace(&mut last, now);
            if dropped(&before, &last).is_empty() {
                continue;
            }
            let alive = this.update(cx, |notifications, cx| {
                for notification in notifications_between(&before, &last, locale::language(cx)) {
                    notifications.add(notification, cx);
                }
            });
            if alive.is_err() {
                break;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use gpui::{
        div, px, size, AppContext as _, Entity, IntoElement, ParentElement as _, Render,
        Styled as _, TestAppContext, VisualTestContext, Window,
    };
    use openrecord_application::ports::streaming::OutputCounters;

    use super::*;

    fn status(id: u64, status: LinkStatus) -> DestinationStatus {
        DestinationStatus {
            destination: DestinationId::from_raw(id),
            status,
            counters: OutputCounters::default(),
            live_for: None,
        }
    }

    fn live(id: u64) -> DestinationStatus {
        status(
            id,
            LinkStatus::Live {
                bitrate_kbps: 6_000,
                dropped_frames: 0,
                congested: false,
            },
        )
    }

    fn reconnecting(id: u64, reason: StreamFailure) -> DestinationStatus {
        status(
            id,
            LinkStatus::Reconnecting {
                attempt: 1,
                next_delay: Duration::from_secs(2),
                reason,
            },
        )
    }

    #[test]
    fn a_channel_dropped_is_found_once_at_its_change() {
        let lost = StreamFailure::ConnectionLost;
        let before = [live(1), live(2), status(3, LinkStatus::Connecting)];
        let after = [
            reconnecting(1, lost),
            live(2),
            status(3, LinkStatus::Failed { reason: lost }),
            reconnecting(4, lost),
        ];
        assert_eq!(
            dropped(&before, &after),
            [
                (DestinationId::from_raw(1), Drop::Reconnecting(lost)),
                (DestinationId::from_raw(3), Drop::Failed(lost)),
            ],
            "the new channel 4 and the live channel 2 did not drop"
        );
        assert_eq!(dropped(&after, &after), [], "said once");
        let gave_up = [status(1, LinkStatus::Failed { reason: lost })];
        assert_eq!(
            dropped(&after, &gave_up),
            [(DestinationId::from_raw(1), Drop::Failed(lost))]
        );
        assert_eq!(
            dropped(&[live(2)], &[status(2, LinkStatus::Stopping)]),
            [],
            "a stop asked for"
        );
    }

    #[test]
    fn drops_of_one_kind_are_said_together() {
        let lost = StreamFailure::ConnectionLost;
        let said = notifications_between(
            &[live(1), live(2), live(3)],
            &[
                reconnecting(1, lost),
                reconnecting(2, lost),
                status(
                    3,
                    LinkStatus::Failed {
                        reason: StreamFailure::Rejected,
                    },
                ),
            ],
            Language::English,
        );
        assert_eq!(said.len(), 2);
        assert_eq!(said[0].tone, NotificationTone::Warning);
        assert_eq!(
            said[0].title.as_ref(),
            format!("2 channels dropped: {}.", lost.message())
        );
        assert_eq!(said[1].tone, NotificationTone::Failure);
        assert_eq!(
            said[1].title.as_ref(),
            "A channel stopped streaming: the server rejected the stream; check the stream key."
        );
        let body = said[1].body.as_deref().expect("what to do");
        assert!(body.contains("the stream key again"), "{body}");
        assert_eq!(
            said[1].details.as_deref(),
            Some(StreamFailure::Rejected.message())
        );
    }

    #[test]
    fn the_notification_speaks_french_with_the_reason_in_english_in_details() {
        let lost = StreamFailure::ConnectionLost;
        let note = drop_notification(Drop::Reconnecting(lost), 2, Language::French);
        assert_eq!(
            note.title.as_ref(),
            "2 chaînes ont décroché\u{a0}: la connexion a été perdue."
        );
        assert_eq!(note.details.as_deref(), Some(lost.message()));
        assert_eq!(note.outside, Some(BackgroundEvent::ChannelDropped));
    }

    #[test]
    fn the_notifications_of_the_services_take_their_inbox_and_their_stream() {
        let stream = Arc::new(FakeStream::default());
        *stream.0.lock().unwrap() = vec![live(1)];
        let inbox = Arc::new(super::super::NotificationInbox::default());
        let mut app = TestAppContext::single();
        app.update(|cx| {
            cx.set_global(crate::services::UiServices {
                notifications: Some(Arc::clone(&inbox)),
                stream_status: Arc::clone(&stream) as _,
                ..crate::services::UiServices::in_memory()
            });
        });
        let window = app.open_window(size(px(800.0), px(600.0)), |_, cx| {
            Host(cx.new(Notifications::from_services))
        });
        let host = window.root(&mut app).unwrap();
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        let notifications = host.read_with(&cx, |host, _| host.0.clone());
        let titles = |cx: &mut VisualTestContext| -> Vec<String> {
            notifications.read_with(cx, |n, _| {
                n.centre()
                    .all()
                    .map(|posted| posted.notification.title.to_string())
                    .collect()
            })
        };
        // The stream's first read, then a channel that drops.
        cx.executor()
            .advance_clock(WATCH_PERIOD + Duration::from_millis(10));
        cx.run_until_parked();
        *stream.0.lock().unwrap() = vec![reconnecting(1, StreamFailure::Stalled)];
        inbox.post(Notification::new(
            NotificationTone::Done,
            "The recording was converted to MP4.",
        ));
        cx.executor()
            .advance_clock(WATCH_PERIOD + Duration::from_millis(10));
        cx.run_until_parked();
        let said = titles(&mut cx);
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said
            .iter()
            .any(|title| title.starts_with("A channel dropped: ")));
        assert!(said.contains(&"The recording was converted to MP4.".to_owned()));
    }

    /// A window holding the notifications.
    struct Host(Entity<Notifications>);

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
            div().size_full().child(self.0.clone())
        }
    }

    /// Statuses the test sets.
    #[derive(Default)]
    struct FakeStream(Mutex<Vec<DestinationStatus>>);

    impl StreamStatusPort for FakeStream {
        fn statuses(&self) -> Vec<DestinationStatus> {
            self.0.lock().expect("the statuses").clone()
        }

        fn subscribe(&self) -> crossbeam_channel::Receiver<DestinationStatus> {
            crossbeam_channel::never()
        }
    }

    #[test]
    fn a_channel_dropping_while_any_tab_is_shown_is_notified() {
        let stream = Arc::new(FakeStream::default());
        *stream.0.lock().unwrap() = vec![live(1)];
        let mut app = TestAppContext::single();
        let port = Arc::clone(&stream) as Arc<dyn StreamStatusPort>;
        let window = app.open_window(size(px(800.0), px(600.0)), move |_, cx| {
            Host(cx.new(|cx| {
                let mut notifications = Notifications::new(None, cx);
                notifications.watch_stream(port, cx);
                notifications
            }))
        });
        let host = window.root(&mut app).unwrap();
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        let notifications = host.read_with(&cx, |host, _| host.0.clone());
        let count = |cx: &mut VisualTestContext| {
            notifications.read_with(cx, |n, _| n.centre().all().count())
        };
        cx.executor()
            .advance_clock(WATCH_PERIOD + Duration::from_millis(10));
        cx.run_until_parked();
        assert_eq!(count(&mut cx), 0, "live: nothing to say");

        *stream.0.lock().unwrap() = vec![reconnecting(1, StreamFailure::Stalled)];
        cx.executor()
            .advance_clock(WATCH_PERIOD + Duration::from_millis(10));
        cx.run_until_parked();
        assert_eq!(count(&mut cx), 1);
        cx.executor().advance_clock(WATCH_PERIOD * 3);
        cx.run_until_parked();
        assert_eq!(count(&mut cx), 1, "said once while it reconnects");
    }
}
