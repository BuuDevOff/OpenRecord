//! A chat widget source fed from Chat Global (ADR-0232, ADR-0255).
//!
//! The input reads the messages the widget shows
//! ([`ChatService::widget_lines`]) and has them drawn by the chat widget
//! renderer on a helper thread of its own, one drawing at a time. It
//! draws again when the chat's revision changes, or once the time a
//! message reaches the widget's lifetime has passed; otherwise a poll
//! reads one revision number and nothing else.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use crossbeam_channel::{Receiver, TryRecvError};
use openrecord_domain::chat::UnixMillis;
use openrecord_domain::source::ChatWidget;
use openrecord_media_core::VideoFrame;
use tracing::warn;

use crate::ports::chat::ChatWidgetRenderer;
use crate::services::chat::ChatService;

/// The wall clock messages are timed by, in milliseconds since the Unix
/// epoch.
pub(crate) type WallClock = Arc<dyn Fn() -> UnixMillis + Send + Sync>;

/// The system's wall clock.
#[must_use]
pub(crate) fn system_wall_clock() -> WallClock {
    Arc::new(|| {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| {
                i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
            });
        UnixMillis::from_millis(millis)
    })
}

/// What chat widget inputs are drawn with.
#[derive(Clone)]
pub(crate) struct ChatPorts {
    /// The chat the messages come from.
    pub chat: Arc<ChatService>,
    /// Draws the widget.
    pub renderer: Arc<dyn ChatWidgetRenderer>,
    /// Times the messages' lifetimes.
    pub wall: WallClock,
}

/// One chat widget's drawings.
pub(super) struct ChatFeed {
    ports: ChatPorts,
    widget: ChatWidget,
    /// The revision drawn last, and when that drawing changes on its own.
    drawn: Option<(u64, Option<UnixMillis>)>,
    /// The drawing in flight.
    pending: Option<Receiver<Result<VideoFrame, String>>>,
    problem: Option<String>,
}

impl ChatFeed {
    pub(super) fn open(widget: &ChatWidget, ports: &ChatPorts) -> Self {
        Self {
            ports: ports.clone(),
            widget: widget.clone(),
            drawn: None,
            pending: None,
            problem: None,
        }
    }

    /// Draw `widget`, the same source with other settings, from the next
    /// poll on; the last drawing is shown until then, and one in flight
    /// still arrives, so a setting dragged along is followed.
    pub(super) fn follow(&mut self, widget: &ChatWidget) {
        self.widget = widget.clone();
        self.drawn = None;
    }

    /// Why the widget is not drawn, if it is not.
    pub(super) fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Take a drawing that finished, and start the next one when the chat
    /// or the time asks for it. Returns the new frame, if one arrived;
    /// `changed` is set when the problem changed too.
    pub(super) fn poll(&mut self, changed: &mut bool) -> Option<VideoFrame> {
        if let Some(receiver) = &self.pending {
            match receiver.try_recv() {
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.set_problem(Some("The chat widget could not be drawn.".into()), changed);
                    return None;
                }
                Ok(Ok(frame)) => {
                    self.pending = None;
                    self.set_problem(None, changed);
                    return Some(frame);
                }
                Ok(Err(reason)) => {
                    self.pending = None;
                    self.set_problem(Some(reason), changed);
                    return None;
                }
            }
        }
        let now = (self.ports.wall)();
        let due = match self.drawn {
            None => true,
            Some((revision, redraw_at)) => {
                revision != self.ports.chat.revision()
                    || redraw_at.is_some_and(|at| now.as_millis() >= at.as_millis())
            }
        };
        if due {
            self.draw(now, changed);
        }
        None
    }

    fn draw(&mut self, now: UnixMillis, changed: &mut bool) {
        let lines = self.ports.chat.widget_lines(&self.widget, now);
        self.drawn = Some((lines.revision, lines.redraw_at));
        let (sender, receiver) = crossbeam_channel::bounded(1);
        let renderer = Arc::clone(&self.ports.renderer);
        let widget = self.widget.clone();
        let spawned = std::thread::Builder::new()
            .name("openrecord-chat-widget".to_owned())
            .spawn(move || {
                let _ = sender.send(renderer.render(&widget, &lines.lines));
            });
        match spawned {
            Ok(_) => self.pending = Some(receiver),
            Err(error) => {
                warn!(%error, "could not start a chat widget helper thread");
                self.set_problem(Some("The chat widget could not be drawn.".into()), changed);
            }
        }
    }

    fn set_problem(&mut self, problem: Option<String>, changed: &mut bool) {
        if self.problem != problem {
            self.problem = problem;
            *changed = true;
        }
    }
}
