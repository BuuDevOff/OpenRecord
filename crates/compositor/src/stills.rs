//! CPU sources that stand still while an effect of a plugin moves on them
//! (ADR-0455): their texture is kept, so that a picture is not uploaded
//! again at each frame.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use openrecord_media_core::VideoFrame;

use crate::filters::stamped;
use crate::kept_uploads::FrameKey;

/// Calls that draw one frame: two for a transition.
pub(crate) const CALLS_A_FRAME: u64 = 2;

/// Calls what no call uses is kept for: a second or two, so that a window
/// going between two sizes does not make its textures again and again.
pub(crate) const KEPT_CALLS: u64 = 120;

/// How long it is kept at most, when a scene that hardly changes is filtered
/// once in a while.
const KEPT_FOR: Duration = Duration::from_secs(2);

/// When the last calls were, to tell what has not been used for a while.
#[derive(Debug)]
pub(crate) struct Calls {
    /// The number of each of the last calls and when it was, the newest last.
    times: VecDeque<(u64, Instant)>,
    /// The first call still kept for.
    oldest: u64,
}

impl Default for Calls {
    /// Before the first call: what is used until then is of call 0.
    fn default() -> Self {
        Self {
            times: VecDeque::from([(0, Instant::now())]),
            oldest: 0,
        }
    }
}

impl Calls {
    /// Another call, number `call`. What was last used before the call
    /// returned has to go.
    pub(crate) fn next(&mut self, call: u64) -> u64 {
        let now = Instant::now();
        self.times.push_back((call, now));
        while let Some((_, first)) = self.times.front() {
            let kept = self.times.len() as u64;
            // Whatever the time, the frame before is not a while ago.
            let old = now.duration_since(*first) > KEPT_FOR && kept > CALLS_A_FRAME + 1;
            if !old && kept <= KEPT_CALLS + 1 {
                break;
            }
            self.times.pop_front();
            self.oldest = self.times.front().map_or(call, |(number, _)| *number);
        }
        self.oldest
    }
}

/// Times the same CPU frame is met before its texture is kept. A camera
/// slower than the canvas gives each of its frames two or three times:
/// keeping those would only hold one texture more.
const STILL_AFTER: u32 = 8;

/// The CPU frames of the last calls.
#[derive(Default)]
pub(crate) struct Stills(Vec<Still>);

struct Still {
    frame: FrameKey,
    met: u32,
    texture: Option<VideoFrame>,
    /// The call that last met it.
    used: u64,
}

impl std::fmt::Debug for Stills {
    // Frames would print their pixels: counts only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kept = self.0.iter().filter(|still| still.texture.is_some());
        f.debug_struct("Stills")
            .field("met", &self.0.len())
            .field("kept", &kept.count())
            .finish()
    }
}

impl Stills {
    /// Let go of the frames the last calls did not meet.
    pub(crate) fn next_call(&mut self, call: u64) {
        self.0.retain(|still| call - still.used <= CALLS_A_FRAME);
    }

    /// The texture of `source`, a CPU frame met at `call`: the one kept, or
    /// the one `upload` makes.
    pub(crate) fn texture<E>(
        &mut self,
        source: &VideoFrame,
        call: u64,
        upload: impl FnOnce() -> Result<VideoFrame, E>,
    ) -> Result<VideoFrame, E> {
        let Some(key) = FrameKey::of(source) else {
            return Ok(source.clone());
        };
        let at = if let Some(at) = self.0.iter().position(|still| still.frame.same(&key)) {
            at
        } else {
            self.0.push(Still {
                frame: key,
                met: 0,
                texture: None,
                used: call,
            });
            self.0.len() - 1
        };
        let still = &mut self.0[at];
        still.used = call;
        still.met = still.met.saturating_add(1);
        if let Some(texture) = &still.texture {
            return Ok(stamped(texture, source));
        }
        let texture = upload()?;
        if still.met >= STILL_AFTER {
            still.texture = Some(texture.clone());
        }
        Ok(texture)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_call_used_goes_after_many_calls_or_a_while() {
        let mut calls = Calls::default();
        assert_eq!((1..=KEPT_CALLS).map(|call| calls.next(call)).max(), Some(0));
        assert_eq!(calls.next(KEPT_CALLS + 1), 1);

        let mut calls = Calls::default();
        let long_ago = Instant::now().checked_sub(KEPT_FOR * 2);
        let Some(long_ago) = long_ago else { return };
        for call in 1..=3 {
            for (_, time) in &mut calls.times {
                *time = long_ago;
            }
            // The two calls before are kept however long ago they were.
            assert_eq!(calls.next(call), call.saturating_sub(CALLS_A_FRAME));
        }
    }
}
