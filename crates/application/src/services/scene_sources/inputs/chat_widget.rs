//! A chat widget source fed from Chat Global (ADR-0232, ADR-0255).
//!
//! The input reads the messages the widget shows
//! ([`ChatService::widget_lines`]) and has them drawn by the chat widget
//! renderer on a helper thread of its own, one drawing at a time. It
//! draws again when the chat's revision changes, or once the time a
//! message reaches the widget's lifetime has passed; otherwise a poll
//! reads one revision number and nothing else.
//!
//! With an animation (ADR-0305), it also draws while a message comes in,
//! from the poll that first saw it, or goes: a platform's clock and ours
//! differ, so the time a message was sent says nothing of when it came.
//! The messages there when the widget opens are drawn in full.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use openrecord_domain::canvas::Size;
use openrecord_domain::chat::{ChatMessageId, UnixMillis};
use openrecord_domain::source::{ChatAnimation, ChatLineLook, ChatWidget};
use openrecord_media_core::VideoFrame;

use super::drawer::Drawer;
use crate::ports::chat::ChatWidgetRenderer;
use crate::services::chat::{ChatService, WidgetLines};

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
    /// The size of the canvas drawn, for a widget with a layout of its own
    /// there.
    pub canvas: Size,
}

/// One chat widget's drawings.
pub(super) struct ChatFeed {
    ports: ChatPorts,
    /// The widget as it is on this canvas.
    widget: ChatWidget,
    /// The messages read last.
    read: Option<WidgetLines>,
    /// The looks of the messages drawn last; `None` once other messages
    /// or settings are to be drawn.
    drawn: Option<Vec<ChatLineLook>>,
    /// When each message shown was first seen; `None` for one that was
    /// there when the widget opened.
    arrivals: HashMap<ChatMessageId, Option<UnixMillis>>,
    drawer: Drawer,
    problem: Option<String>,
}

impl ChatFeed {
    pub(super) fn open(widget: &ChatWidget, ports: &ChatPorts) -> Self {
        Self {
            ports: ports.clone(),
            widget: widget.on_canvas(ports.canvas),
            read: None,
            drawn: None,
            arrivals: HashMap::new(),
            drawer: Drawer::new(
                "openrecord-chat-widget",
                "The chat widget could not be drawn.",
            ),
            problem: None,
        }
    }

    /// Draw `widget`, the same source with other settings, from the next
    /// poll on; the last drawing is shown until then, and one in flight
    /// still arrives, so a setting dragged along is followed.
    pub(super) fn follow(&mut self, widget: &ChatWidget) {
        self.widget = widget.on_canvas(self.ports.canvas);
        // Read again with the new filter: no message comes in for that.
        self.read = None;
        self.drawn = None;
        self.arrivals.clear();
    }

    /// Why the widget is not drawn, if it is not.
    pub(super) fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Take a drawing that finished, and start the next one when the chat
    /// or the time asks for it. Returns the new frame, if one arrived;
    /// `changed` is set when the problem changed too.
    pub(super) fn poll(&mut self, changed: &mut bool) -> Option<VideoFrame> {
        let frame = match self.drawer.take() {
            None => None,
            Some(Ok(frame)) => {
                self.set_problem(None, changed);
                Some(frame)
            }
            Some(Err(reason)) => {
                self.set_problem(Some(reason), changed);
                None
            }
        };
        if self.drawer.busy() {
            return frame;
        }
        let now = (self.ports.wall)();
        let stale = self.read.as_ref().is_none_or(|read| {
            read.revision != self.ports.chat.revision()
                || read
                    .redraw_at
                    .is_some_and(|at| now.as_millis() >= at.as_millis())
        });
        if stale {
            self.read(now);
        }
        // Drawn and still: nothing to work out.
        if self.drawn.is_some() && self.widget.animation == ChatAnimation::None {
            return frame;
        }
        let looks = self.looks(now);
        if self.drawn.as_ref() != Some(&looks) {
            self.draw(looks, changed);
        }
        frame
    }

    /// Read the messages the widget shows at `now`.
    fn read(&mut self, now: UnixMillis) {
        let read = self.ports.chat.widget_lines(&self.widget, now);
        // Already there: the widget has just opened, or was edited.
        let arrival = self.read.is_some().then_some(now);
        let known = std::mem::take(&mut self.arrivals);
        self.arrivals = read
            .lives
            .iter()
            .map(|life| {
                let arrived = known.get(&life.id).copied().unwrap_or(arrival);
                (life.id, arrived)
            })
            .collect();
        self.read = Some(read);
        self.drawn = None;
    }

    /// How each message read is drawn at `now`.
    fn looks(&self, now: UnixMillis) -> Vec<ChatLineLook> {
        let between = |from: UnixMillis, to: UnixMillis| {
            let millis = to.as_millis().saturating_sub(from.as_millis());
            Duration::from_millis(u64::try_from(millis).unwrap_or(0))
        };
        let lives = self
            .read
            .as_ref()
            .map_or(&[][..], |read| read.lives.as_slice());
        lives
            .iter()
            .map(|life| {
                let arrived = self.arrivals.get(&life.id).copied().flatten();
                let age = arrived.map_or(Duration::MAX, |at| between(at, now));
                let left = life.leaves_at.map(|at| between(now, at));
                self.widget.animation.at(age, left)
            })
            .collect()
    }

    fn draw(&mut self, looks: Vec<ChatLineLook>, changed: &mut bool) {
        let mut lines = self
            .read
            .as_ref()
            .map_or_else(Vec::new, |read| read.lines.clone());
        for (line, look) in lines.iter_mut().zip(&looks) {
            line.look = *look;
        }
        self.drawn = Some(looks);
        let renderer = Arc::clone(&self.ports.renderer);
        let widget = self.widget.clone();
        let started = self.drawer.draw(move || renderer.render(&widget, &lines));
        if let Err(reason) = started {
            self.set_problem(Some(reason), changed);
        }
    }

    fn set_problem(&mut self, problem: Option<String>, changed: &mut bool) {
        if self.problem != problem {
            self.problem = problem;
            *changed = true;
        }
    }
}
