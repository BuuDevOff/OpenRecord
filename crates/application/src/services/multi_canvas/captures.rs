//! One capture session per source, shared by every canvas (ADR-0061,
//! section 2; ADR-0130).

use std::collections::BTreeMap;

use openrecord_domain::ids::CanvasId;
use openrecord_domain::source::SourceKind;
use openrecord_media_core::FrameRate;

use super::plan::CaptureNeed;

/// What a capture session captures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CaptureKind {
    /// A whole display.
    Display,
    /// One window.
    Window,
    /// A webcam or a capture card.
    VideoDevice,
}

/// The identity of a capture session: two canvases asking for the same
/// key read one session. The cursor switch is part of it, since it is a
/// setting of the session.
///
/// The target is the adapter's opaque key, never the label the user sees;
/// it is still not logged.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CaptureKey {
    /// What it captures.
    pub kind: CaptureKind,
    /// The adapter's key of the display, window or device.
    pub target: String,
    /// Whether the cursor is drawn.
    pub cursor: bool,
}

impl CaptureKey {
    /// The capture behind a source, or `None` when the source captures
    /// nothing or has no target chosen yet.
    #[must_use]
    pub fn of(kind: &SourceKind) -> Option<Self> {
        let (kind, target, cursor) = match kind {
            SourceKind::Display { target, cursor } => (CaptureKind::Display, target, *cursor),
            SourceKind::Window { target, cursor } => (CaptureKind::Window, target, *cursor),
            SourceKind::VideoDevice { device, .. } => (CaptureKind::VideoDevice, device, false),
            _ => return None,
        };
        target.as_ref().map(|target| Self {
            kind,
            target: target.key.clone(),
            cursor,
        })
    }
}

struct Held<S> {
    session: S,
    frame_rate: FrameRate,
    canvases: Vec<CanvasId>,
}

/// A capture whose rate changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retimed {
    /// The capture.
    pub key: CaptureKey,
    /// Its rate before.
    pub from: FrameRate,
    /// Its rate now.
    pub to: FrameRate,
}

/// A capture that could not be opened, or reopened at a new rate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedCapture<E> {
    /// The capture.
    pub key: CaptureKey,
    /// The error the opener returned.
    pub error: E,
}

/// What one [`SharedCaptures::apply`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureChanges<E> {
    /// Sessions opened, sorted by key.
    pub opened: Vec<CaptureKey>,
    /// Sessions closed, sorted by key.
    pub closed: Vec<CaptureKey>,
    /// Sessions reopened at another rate, sorted by key.
    pub retimed: Vec<Retimed>,
    /// Sessions kept whose canvases changed, sorted by key.
    pub reshared: Vec<CaptureKey>,
    /// Opens that failed, sorted by key. A failed reopen keeps the
    /// session at its former rate.
    pub failed: Vec<FailedCapture<E>>,
}

impl<E> CaptureChanges<E> {
    /// Whether nothing changed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.opened.is_empty()
            && self.closed.is_empty()
            && self.retimed.is_empty()
            && self.reshared.is_empty()
            && self.failed.is_empty()
    }
}

/// The open capture sessions, one per key.
///
/// `S` is the session handle; dropping it stops the session, as the
/// capture port's sessions are stopped when their owner drops them.
pub struct SharedCaptures<S> {
    held: BTreeMap<CaptureKey, Held<S>>,
}

impl<S> std::fmt::Debug for SharedCaptures<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedCaptures")
            .field("sessions", &self.held.len())
            .finish_non_exhaustive()
    }
}

impl<S> Default for SharedCaptures<S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S> SharedCaptures<S> {
    /// No session open.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            held: BTreeMap::new(),
        }
    }

    /// Number of open sessions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.held.len()
    }

    /// Whether no session is open.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// The session of `key`.
    #[must_use]
    pub fn session(&self, key: &CaptureKey) -> Option<&S> {
        self.held.get(key).map(|held| &held.session)
    }

    /// The rate the session of `key` runs at.
    #[must_use]
    pub fn frame_rate(&self, key: &CaptureKey) -> Option<FrameRate> {
        self.held.get(key).map(|held| held.frame_rate)
    }

    /// The canvases reading the session of `key`.
    #[must_use]
    pub fn canvases(&self, key: &CaptureKey) -> &[CanvasId] {
        self.held
            .get(key)
            .map_or(&[], |held| held.canvases.as_slice())
    }

    /// Make the open sessions match `needs` (a plan's captures): close
    /// what no canvas reads any more, open what is new, and reopen at the
    /// new rate a session whose fastest canvas changed. A reopen opens
    /// the new session before the old one is dropped, so the canvases keep
    /// their frames; if it fails, the old session stays.
    ///
    /// A video device cannot be opened twice (ADR-0276): its session is
    /// never reopened at a lower rate, the canvases left reading the
    /// faster frames, and to go faster it is closed before it is opened
    /// again; if that open fails, it is opened again at its former rate,
    /// and closed for good when that fails too.
    pub fn apply<E>(
        &mut self,
        needs: &[CaptureNeed],
        mut open: impl FnMut(&CaptureKey, FrameRate) -> Result<S, E>,
    ) -> CaptureChanges<E> {
        let mut changes = CaptureChanges {
            opened: Vec::new(),
            closed: Vec::new(),
            retimed: Vec::new(),
            reshared: Vec::new(),
            failed: Vec::new(),
        };

        let gone: Vec<CaptureKey> = self
            .held
            .keys()
            .filter(|key| !needs.iter().any(|need| &need.key == *key))
            .cloned()
            .collect();
        for key in gone {
            drop(self.held.remove(&key));
            changes.closed.push(key);
        }

        let mut needs: Vec<&CaptureNeed> = needs.iter().collect();
        needs.sort_by(|a, b| a.key.cmp(&b.key));
        needs.dedup_by(|a, b| a.key == b.key);
        for need in needs {
            let Some(held) = self.held.get_mut(&need.key) else {
                match open(&need.key, need.frame_rate) {
                    Ok(session) => {
                        self.held.insert(
                            need.key.clone(),
                            Held {
                                session,
                                frame_rate: need.frame_rate,
                                canvases: need.canvases.clone(),
                            },
                        );
                        changes.opened.push(need.key.clone());
                    }
                    Err(error) => changes.failed.push(FailedCapture {
                        key: need.key.clone(),
                        error,
                    }),
                }
                continue;
            };
            if need.key.kind == CaptureKind::VideoDevice {
                if need.frame_rate.exceeds(held.frame_rate) {
                    self.speed_up_device(need, &mut open, &mut changes);
                    continue;
                }
            } else if held.frame_rate != need.frame_rate {
                match open(&need.key, need.frame_rate) {
                    Ok(session) => {
                        let from = held.frame_rate;
                        drop(std::mem::replace(&mut held.session, session));
                        held.frame_rate = need.frame_rate;
                        changes.retimed.push(Retimed {
                            key: need.key.clone(),
                            from,
                            to: need.frame_rate,
                        });
                    }
                    Err(error) => changes.failed.push(FailedCapture {
                        key: need.key.clone(),
                        error,
                    }),
                }
            }
            if held.canvases != need.canvases {
                held.canvases.clone_from(&need.canvases);
                changes.reshared.push(need.key.clone());
            }
        }
        changes
    }

    /// Reopen the video device of `need` faster: closed first, since it
    /// opens once; opened again at its former rate when the faster open
    /// fails, and closed for good when that fails too.
    fn speed_up_device<E>(
        &mut self,
        need: &CaptureNeed,
        open: &mut impl FnMut(&CaptureKey, FrameRate) -> Result<S, E>,
        changes: &mut CaptureChanges<E>,
    ) {
        let Some(closed) = self.held.remove(&need.key) else {
            return;
        };
        let from = closed.frame_rate;
        drop(closed.session);
        let reopened = match open(&need.key, need.frame_rate) {
            Ok(session) => {
                changes.retimed.push(Retimed {
                    key: need.key.clone(),
                    from,
                    to: need.frame_rate,
                });
                Some((session, need.frame_rate))
            }
            Err(error) => {
                changes.failed.push(FailedCapture {
                    key: need.key.clone(),
                    error,
                });
                open(&need.key, from).ok().map(|session| (session, from))
            }
        };
        let Some((session, frame_rate)) = reopened else {
            changes.closed.push(need.key.clone());
            return;
        };
        if closed.canvases != need.canvases {
            changes.reshared.push(need.key.clone());
        }
        self.held.insert(
            need.key.clone(),
            Held {
                session,
                frame_rate,
                canvases: need.canvases.clone(),
            },
        );
    }

    /// Close every session.
    pub fn close_all(&mut self) -> Vec<CaptureKey> {
        std::mem::take(&mut self.held).into_keys().collect()
    }
}
