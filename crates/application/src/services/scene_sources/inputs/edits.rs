//! A source edited while it is on air (ADR-0295): it never leaves the
//! recording, the stream or the virtual camera for an edit, and what
//! plays starts again only when the edit asks for it.
//!
//! An edit is first followed in place ([`Input::follow`]): a video, a
//! playlist and a slideshow go on from where they are, a chat or alert
//! widget is drawn again, and a capture whose label alone changed runs on. Any other
//! edit closes the input and opens it again with the new settings. The
//! last picture stays meanwhile ([`Held`]), until the first new one comes
//! or the source says why there is none.
//!
//! A capture pointed at something else, or at another part of a display,
//! and a browser source given another page, show their last picture for
//! [`HOLD_LIMIT`] at most: that picture is not of what the source names any
//! more. A camera opened in another format is often refused first, by its
//! own former session closing in another view: its problem is believed only
//! after that same time.

use std::mem::discriminant;
use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::source::{CaptureTarget, Source, SourceKind};
use openrecord_media_core::{Timestamp, VideoFrame};

use super::{Input, InputPorts, Opening, State};
use crate::ports::browser_page::PageProblem;
use crate::ports::program::VideoFileReader;

/// Longest a picture of something the source no longer names is shown,
/// and longest a camera may take to accept its new format.
pub(super) const HOLD_LIMIT: Duration = Duration::from_secs(3);

/// The last picture of an edited source.
pub(super) struct Held {
    frame: VideoFrame,
    rule: HeldRule,
}

/// How long a held picture is shown.
#[derive(Debug, Clone, Copy)]
pub(super) struct HeldRule {
    /// The clock time, in nanoseconds, at which it goes even if nothing
    /// came; `None` while it is still a picture of what the source names.
    until_ns: Option<i128>,
    /// The clock time, in nanoseconds, before which a camera's problem, or
    /// a capture without a signal, does not take it away.
    patient_ns: i128,
}

fn nanos(at: Timestamp) -> i128 {
    i128::from(at.as_nanos().unwrap_or(0))
}

/// Whether two targets are one and the same, whatever their labels.
fn same_target(one: Option<&CaptureTarget>, other: Option<&CaptureTarget>) -> bool {
    one.map(|target| &target.key) == other.map(|target| &target.key)
}

/// Whether two kinds do not show different web pages.
fn same_page(one: &SourceKind, other: &SourceKind) -> bool {
    match (one, other) {
        (SourceKind::Browser(one), SourceKind::Browser(other)) => one.page == other.page,
        _ => true,
    }
}

/// Whether two capture kinds differ by the label of their target alone.
fn same_capture(one: &SourceKind, other: &SourceKind) -> bool {
    let same_settings = match (one, other) {
        (SourceKind::Display { cursor: a, .. }, SourceKind::Display { cursor: b, .. })
        | (SourceKind::Window { cursor: a, .. }, SourceKind::Window { cursor: b, .. }) => a == b,
        (SourceKind::VideoDevice { mode: a, .. }, SourceKind::VideoDevice { mode: b, .. }) => {
            a == b
        }
        (SourceKind::Plugin { settings: a, .. }, SourceKind::Plugin { settings: b, .. }) => a == b,
        _ => false,
    };
    same_settings && same_target(one.capture_target(), other.capture_target())
}

impl Input {
    /// Whether it plays something of its own, from a time it started at,
    /// or the alerts of its widget.
    pub(super) const fn plays(&self) -> bool {
        matches!(
            self.state,
            State::Video(_) | State::Playlist(_) | State::Slideshow(_) | State::Alert(_)
        )
    }

    /// Follow the new settings of `source` in place, at clock time `now`.
    /// `false` when the input must be opened again.
    pub(super) fn follow(
        &mut self,
        source: &Source,
        now: Timestamp,
        videos: Option<&Arc<dyn VideoFileReader>>,
    ) -> bool {
        if source.region != self.region {
            return false;
        }
        let followed = match (&mut self.state, &source.kind) {
            (State::Video(player), SourceKind::VideoFile(new)) => player.follow(new, now, videos),
            (State::Playlist(player), SourceKind::MediaPlaylist(new)) => {
                player.follow(new, now, videos);
                if player.problem().is_some() && player.frame().is_none() {
                    // No file is left to take the picture's place.
                    self.frame = None;
                    self.held = None;
                }
                true
            }
            (State::Slideshow(player), SourceKind::Slideshow(new)) => player.follow(new, now),
            (State::Chat(feed), SourceKind::ChatWidget(new)) => {
                feed.follow(new);
                true
            }
            (State::Alert(feed), SourceKind::AlertWidget(new)) => feed.follow(new),
            (State::Live(_) | State::Waiting(_) | State::Device(_) | State::Plugin(_), new) => {
                same_capture(&self.kind, new)
            }
            _ => false,
        };
        if followed {
            self.kind = source.kind.clone();
        }
        followed
    }

    /// The picture to show while `source`, this input's source with other
    /// settings, is opened again at clock time `now`.
    pub(super) fn hand_over(&mut self, source: &Source, now: Timestamp) -> Option<Held> {
        if discriminant(&source.kind) != discriminant(&self.kind) {
            return None;
        }
        let frame = self.frame.take()?;
        let limit = nanos(now) + i128::try_from(HOLD_LIMIT.as_nanos()).unwrap_or(0);
        let same_subject = source.region == self.region
            && same_page(&source.kind, &self.kind)
            && same_target(source.kind.capture_target(), self.kind.capture_target());
        let until_ns = if same_subject {
            // Still that of an earlier edit, if one did not end yet.
            self.held.and_then(|held| held.until_ns)
        } else {
            Some(limit)
        };
        let patient_ns = if same_subject { limit } else { nanos(now) };
        Some(Held {
            frame,
            rule: HeldRule {
                until_ns,
                patient_ns,
            },
        })
    }

    /// Open the capture of this input again with `ports` and `opening`, at
    /// another rate: what it names is the same, so its last picture stays
    /// until the first new one, however long that takes.
    pub(super) fn open_at_new_rate(&mut self, ports: &InputPorts, opening: &Opening<'_>) {
        let limit = i128::try_from(HOLD_LIMIT.as_nanos()).unwrap_or(0);
        let newer = match &self.state {
            State::Live(live) => live.frames.take().map(|captured| captured.frame),
            _ => None,
        };
        let held = self.frame.take().or(newer).map(|frame| Held {
            frame,
            rule: self.held.take().unwrap_or(HeldRule {
                until_ns: None,
                patient_ns: nanos(opening.now) + limit,
            }),
        });
        // The former session is closed first: a region of a display is not
        // captured twice.
        self.close();
        self.state = Self::open(&self.kind, ports, opening).state;
        if let Some(held) = held {
            self.keep_showing(held, opening.now);
        }
    }

    /// Show `held` until this input, just opened, has a picture of its
    /// own, unless it already says why it will not.
    pub(super) fn keep_showing(&mut self, held: Held, now: Timestamp) {
        if self.frame.is_none() && !self.gives_up(&held.rule, now) {
            self.frame = Some(held.frame);
            self.held = Some(held.rule);
        }
    }

    /// Whether a picture held by `rule` goes without a new one at `now`.
    fn gives_up(&self, rule: &HeldRule, now: Timestamp) -> bool {
        let now = nanos(now);
        let patient = now < rule.patient_ns;
        let over = match &self.state {
            State::Device(device) => device.problem().is_some() && !patient,
            // Nothing is there to be seen any more: a region its display
            // shrank out of. A capture may also start that way.
            State::Live(live) => !live.signal && !patient,
            _ => self.problem().is_some(),
        };
        over || rule.until_ns.is_some_and(|until| now >= until)
    }

    /// Let go of a picture held for an edit; `true` when there was one.
    pub(super) fn drop_held(&mut self) -> bool {
        let held = self.held.take().is_some();
        if held {
            self.frame = None;
        }
        held
    }

    /// Leave the frame of a capture with the capture until the next poll. One
    /// held for an edit stays.
    pub(super) fn lay_by(&mut self) {
        if let (State::Live(live), None) = (&self.state, &self.held) {
            if let Some(frame) = self.frame.take() {
                live.frames.lay_by(frame);
            }
        }
    }

    /// Take the frame laid by back, if no newer one took its place.
    pub(super) fn take_back(&mut self) {
        if let (State::Live(live), None) = (&self.state, &self.frame) {
            self.frame = live.frames.take_back();
        }
    }

    /// Take what arrived by `now`, captured frames on the GPU included
    /// with `gpu_frames`; `true` when something changed.
    pub(super) fn poll(&mut self, now: Timestamp, gpu_frames: bool) -> bool {
        self.take_back();
        let Some(rule) = self.held.take() else {
            return self.take(now, gpu_frames);
        };
        let kept = self.frame.take();
        self.take(now, gpu_frames);
        if self.frame.is_some() || self.gives_up(&rule, now) {
            return true;
        }
        self.frame = kept;
        self.held = Some(rule);
        false
    }

    /// Why the source is not drawn, while no picture is shown in its
    /// place.
    pub(super) fn reason(&self) -> Option<&str> {
        self.problem().filter(|_| self.held.is_none())
    }

    fn problem(&self) -> Option<&str> {
        match &self.state {
            State::Problem(reason) => Some(reason.as_str()),
            State::Slideshow(player) => player.problem(),
            State::Chat(feed) => feed.problem(),
            State::Alert(feed) => feed.problem(),
            State::Video(player) => player.problem(),
            State::Playlist(player) => player.problem(),
            State::Device(device) => device.problem(),
            State::Plugin(feed) => feed.problem(),
            State::Network(feed) => feed.problem(),
            State::Browser(feed) => feed.problem().map(PageProblem::reason),
            State::Ready | State::Waiting(_) | State::Live(_) => None,
        }
    }
}
