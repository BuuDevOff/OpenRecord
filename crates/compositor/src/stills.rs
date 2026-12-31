//! CPU sources that stand still while an effect of a plugin moves on them
//! (ADR-0455): their texture is kept, so that a picture is not uploaded
//! again at each frame.

use openrecord_media_core::VideoFrame;

use crate::filters::stamped;
use crate::kept_uploads::FrameKey;

/// Calls that draw one frame: two for a transition.
pub(crate) const CALLS_A_FRAME: u64 = 2;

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
