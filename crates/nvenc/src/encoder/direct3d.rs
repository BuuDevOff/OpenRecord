//! Windows: textures of the session's Direct3D 11 device, registered and
//! mapped, with no copy but of a texture already in use.
//!
//! A mapped texture stays alive until its picture is encoded and unmapped.

use std::fmt;
use std::sync::Arc;

use openrecord_application::ports::encoding::{BackendId, EncoderError};
use openrecord_gpu::d3d11::{copy_texture, PooledTexture, TexturePool, TexturePoolConfig, BACKEND};
use openrecord_gpu::GpuError;
use openrecord_media_core::{FrameStorage, GpuTextureHandle, PixelFormat, Timestamp, VideoFrame};
use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;

use super::{bitstream_buffers, NvencEncoder};
use crate::config::Settings;
use crate::device::{Device, Guard};
use crate::session::{Bitstream, Input, Mapping, Registration, Session};
use crate::NVENC_BACKEND_ID;

/// The frames [`check`] takes.
pub(super) const STORAGE: FrameStorage = FrameStorage::Gpu { backend: BACKEND };

/// Registered textures kept before the idle one encoded longest ago is
/// unregistered. The compositor's pool hands out a handful of textures again
/// and again.
const MAX_REGISTRATIONS: usize = 32;

/// Pictures after which a texture none of them used is unregistered: ten
/// seconds at 60 a second. A registered texture keeps its memory, and an
/// encoder that fell behind for a moment has seen more of them than it
/// needs.
const IDLE_PICTURES: u64 = 600;

/// Encoder-owned NV12 textures for frames whose texture is still mapped,
/// made on demand. On a still screen every picture is the same texture:
/// all those queued but one are copies, and the copies of the pictures
/// just read are released only after the next one is submitted, so there
/// may be as many as pictures in flight.
fn copy_textures(b_frames: u8) -> usize {
    bitstream_buffers(b_frames)
}

/// A frame [`check`] accepted.
pub(super) type Picture<'a> = (&'a PooledTexture, &'a GpuTextureHandle);

/// The input of a submitted picture.
pub(super) struct Held {
    mapping: Mapping,
    registration: Registration,
    /// The frame's texture (or the encoder's copy), alive while mapped.
    _texture: GpuTextureHandle,
}

impl Held {
    pub(super) const fn input(&self) -> Input {
        self.mapping
    }
}

/// Registered textures by address. The session holds a reference to each,
/// so an address is never reused while it is listed.
struct Registered<R> {
    textures: Vec<Known<R>>,
    /// Pictures submitted so far.
    pictures: u64,
}

struct Known<R> {
    key: usize,
    registration: R,
    /// The picture that last used it.
    used: u64,
}

impl<R: Copy + PartialEq> Registered<R> {
    fn new() -> Self {
        Self {
            textures: Vec::with_capacity(MAX_REGISTRATIONS),
            pictures: 0,
        }
    }

    fn get(&self, key: usize) -> Option<R> {
        self.textures
            .iter()
            .find(|known| known.key == key)
            .map(|known| known.registration)
    }

    /// The registration of `key`, used by the picture being submitted.
    fn take_up(&mut self, key: usize) -> Option<R> {
        let known = self.textures.iter_mut().find(|known| known.key == key)?;
        known.used = self.pictures;
        Some(known.registration)
    }

    fn add(&mut self, key: usize, registration: R) {
        self.textures.push(Known {
            key,
            registration,
            used: self.pictures,
        });
    }

    /// Forget the texture used longest ago of those not `mapped`, and
    /// return its registration.
    fn forget_oldest(&mut self, mapped: impl Fn(R) -> bool) -> Option<R> {
        let (oldest, _) = self
            .textures
            .iter()
            .enumerate()
            .filter(|(_, known)| !mapped(known.registration))
            .min_by_key(|(_, known)| known.used)?;
        Some(self.textures.remove(oldest).registration)
    }

    /// Count a picture submitted, and forget one texture not `mapped` that
    /// none of the last [`IDLE_PICTURES`] used, if there is one.
    fn submitted(&mut self, mapped: impl Fn(R) -> bool) -> Option<R> {
        self.pictures += 1;
        let pictures = self.pictures;
        self.textures
            .iter()
            .any(|known| pictures - known.used > IDLE_PICTURES && !mapped(known.registration))
            .then(|| self.forget_oldest(mapped))
            .flatten()
    }
}

/// The textures an encoder knows.
pub(super) struct Inputs {
    registered: Registered<Registration>,
    copies: TexturePool,
}

impl fmt::Debug for Inputs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Inputs")
            .field("registered", &self.registered.textures.len())
            .finish_non_exhaustive()
    }
}

impl Inputs {
    /// The inputs of an encoder with `settings`.
    pub(super) fn open(
        session: &mut Session,
        settings: &Settings,
        _pictures: usize,
    ) -> Result<Self, EncoderError> {
        let copies = copy_textures(settings.b_frames);
        let copies = TexturePool::new(
            Arc::clone(session.attached().device()),
            TexturePoolConfig::nv12_render_target(copies, copies),
        )
        .map_err(|error| EncoderError::InitializationFailed(error.to_string()))?;
        Ok(Self {
            registered: Registered::new(),
            copies,
        })
    }
}

/// `frame` as this encoder takes it: an NV12 texture of `device`, of
/// `expected` size.
pub(super) fn check<'a>(
    frame: &'a VideoFrame,
    expected: (u32, u32),
    device: &Arc<Device>,
) -> Result<Picture<'a>, EncoderError> {
    let VideoFrame::Gpu {
        format,
        width,
        height,
        handle,
        ..
    } = frame
    else {
        return Err(EncoderError::InvalidFrame(
            "NVENC encodes Direct3D 11 textures, not CPU frames".into(),
        ));
    };
    if *format != PixelFormat::Nv12 || (*width, *height) != expected {
        return Err(EncoderError::InvalidFrame(format!(
            "a {width}x{height} {format:?} frame; this encoder takes {}x{} NV12",
            expected.0, expected.1
        )));
    }
    let texture = PooledTexture::from_handle(handle, device)
        .map_err(|error| EncoderError::InvalidFrame(error.to_string()))?;
    if texture.pixel_format() != Some(PixelFormat::Nv12) || texture.size() != expected {
        return Err(EncoderError::InvalidFrame(format!(
            "the frame's texture is {:?} {}x{}, not NV12 {}x{}",
            texture.pixel_format(),
            texture.size().0,
            texture.size().1,
            expected.0,
            expected.1
        )));
    }
    Ok((texture, handle))
}

fn gpu_error(error: &GpuError) -> EncoderError {
    if error.is_device_lost() {
        EncoderError::DeviceLost
    } else {
        EncoderError::BackendError {
            backend: BackendId::new(NVENC_BACKEND_ID),
            message: error.to_string(),
        }
    }
}

impl NvencEncoder {
    fn is_mapped(&self, key: usize) -> bool {
        self.inputs.registered.get(key).is_some_and(|registration| {
            self.pending
                .iter()
                .any(|pending| pending.input.registration == registration)
        })
    }

    /// The registration of `texture`, registering it if needed.
    fn registration_for(
        &mut self,
        guard: &Guard<'_>,
        texture: &ID3D11Texture2D,
    ) -> Result<Registration, EncoderError> {
        let key = texture.as_raw() as usize;
        if let Some(registration) = self.inputs.registered.take_up(key) {
            return Ok(registration);
        }
        if self.inputs.registered.textures.len() >= MAX_REGISTRATIONS {
            let pending = &self.pending;
            let idle = self.inputs.registered.forget_oldest(|registration| {
                pending
                    .iter()
                    .any(|pending| pending.input.registration == registration)
            });
            if let Some(registration) = idle {
                self.session
                    .unregister(guard, registration)
                    .map_err(|failure| self.encode_error(&failure))?;
            }
        }
        let registration = self
            .session
            .register(guard, texture, self.settings.width, self.settings.height)
            .map_err(|failure| self.encode_error(&failure))?;
        self.inputs.registered.add(key, registration);
        Ok(registration)
    }

    /// Map and submit the frame's texture into `output`.
    pub(super) fn submit(
        &mut self,
        guard: &Guard<'_>,
        &(texture, handle): &Picture<'_>,
        pts: Timestamp,
        output: Bitstream,
    ) -> Result<(), EncoderError> {
        let (width, height) = (self.settings.width, self.settings.height);
        let mut source = texture.texture().clone();
        let mut keep = handle.clone();
        if self.is_mapped(source.as_raw() as usize) {
            // The canvas repeats a frame whose texture is still an input of
            // a queued picture: encode a copy instead.
            let copy = self
                .inputs
                .copies
                .acquire(width, height)
                .map_err(|error| gpu_error(&error))?;
            copy_texture(guard, copy.texture(), &source).map_err(|error| gpu_error(&error))?;
            source = copy.texture().clone();
            keep = copy.into_handle();
        }
        let registration = self.registration_for(guard, &source)?;
        let mapping = self
            .session
            .map(guard, registration)
            .map_err(|failure| self.encode_error(&failure))?;
        let held = Held {
            mapping,
            registration,
            _texture: keep,
        };
        let submitted = self.encode(guard, held, width, pts, output);
        if submitted.is_err() {
            if let Err(unmap) = self.session.unmap(guard, mapping) {
                tracing::warn!(error = %unmap.describe(), "unmapping a refused input failed");
            }
            return submitted;
        }
        self.unregister_idle(guard);
        submitted
    }

    /// Count the picture just submitted, and let go of a texture not
    /// encoded for a while.
    fn unregister_idle(&mut self, guard: &Guard<'_>) {
        let pending = &self.pending;
        let idle = self.inputs.registered.submitted(|registration| {
            pending
                .iter()
                .any(|pending| pending.input.registration == registration)
        });
        if let Some(registration) = idle {
            // The picture is submitted either way.
            if let Err(failure) = self.session.unregister(guard, registration) {
                tracing::warn!(error = %failure.describe(), "unregistering an idle texture failed");
            }
        }
    }

    /// Unmap the inputs of the pictures in `done`. Their textures stay
    /// listed until the caller has released `guard` and clears the list:
    /// returning a texture to its pool takes the pool's lock, which is
    /// taken before the context guard elsewhere.
    pub(super) fn release_done(&mut self, guard: &Guard<'_>) -> Result<(), EncoderError> {
        let mut result = Ok(());
        for entry in &self.done {
            if let Err(failure) = self.session.unmap(guard, entry.input.mapping) {
                if result.is_ok() {
                    result = Err(self.encode_error(&failure));
                }
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Submit a picture of texture `key`, registered as itself, while the
    /// textures `mapped` are in use; returns the one let go.
    fn encode(known: &mut Registered<usize>, key: usize, mapped: &[usize]) -> Option<usize> {
        if known.take_up(key).is_none() {
            known.add(key, key);
        }
        known.submitted(|registration| registration == key || mapped.contains(&registration))
    }

    #[test]
    fn textures_of_a_stall_are_unregistered_once_idle_and_those_in_use_never() {
        let mut known = Registered::new();
        // An encoder that fell behind saw twelve textures.
        for key in 0..12 {
            assert_eq!(encode(&mut known, key, &[]), None);
        }
        // Then five go round; one of the stall stays mapped.
        let mut gone = Vec::new();
        for picture in 0..2 * usize::try_from(IDLE_PICTURES).unwrap() {
            let let_go = encode(&mut known, picture % 5, &[7]);
            assert!(
                let_go.is_none() || picture + 12 >= usize::try_from(IDLE_PICTURES).unwrap(),
                "too early: {picture}"
            );
            gone.extend(let_go);
        }
        assert_eq!(gone, [5, 6, 8, 9, 10, 11]);
        assert_eq!(known.get(7), Some(7));
        // It goes once it is read.
        assert_eq!(encode(&mut known, 0, &[]), Some(7));
        assert_eq!(known.textures.len(), 5);
    }

    #[test]
    fn a_full_table_lets_go_of_the_idle_texture_used_longest_ago() {
        let mut known = Registered::new();
        for key in 0..MAX_REGISTRATIONS {
            encode(&mut known, key, &[]);
        }
        // The first one registered is the one in constant use.
        encode(&mut known, 0, &[]);
        assert_eq!(known.forget_oldest(|key| key == 1), Some(2));
        assert_eq!(known.forget_oldest(|_| false), Some(1));
        assert_eq!(known.forget_oldest(|_| true), None);
        assert_eq!(known.get(0), Some(0));
    }

    /// The most copies alive at once while one texture is encoded again
    /// and again: the bookkeeping of `feed`, `submit` and `drain`, without
    /// a driver. Packets are read after every picture, or only once no
    /// bitstream buffer is free.
    fn most_copies_of_a_still_screen(b_frames: u8, read_when_busy: bool) -> usize {
        let group = usize::from(b_frames) + 1;
        // Whether each picture is a copy; the first `ready` can be read.
        let (mut pending, mut done) = (Vec::<bool>::new(), Vec::<bool>::new());
        let (mut ready, mut most) = (0, 0);
        for picture in 0..10 * group {
            if !read_when_busy || pending.len() == bitstream_buffers(b_frames) {
                done.extend(pending.drain(..ready));
                ready = 0;
            }
            assert!(pending.len() < bitstream_buffers(b_frames), "a free buffer");
            let copy = pending.contains(&false);
            let held = pending.iter().chain(&done).filter(|&&copy| copy).count();
            most = most.max(held + usize::from(copy));
            done.clear();
            pending.push(copy);
            if picture % group == 0 {
                ready = pending.len();
            }
        }
        most
    }

    #[test]
    fn a_still_screen_never_runs_out_of_copies_whatever_the_b_frames() {
        // The most the driver reports is 7, for H.264 (ADR-0018).
        for b_frames in 0..=7 {
            for read_when_busy in [false, true] {
                let copies = most_copies_of_a_still_screen(b_frames, read_when_busy);
                assert!(
                    copies <= copy_textures(b_frames),
                    "{copies} copies with {b_frames} B-frames, read when busy: {read_when_busy}"
                );
            }
        }
        // More than the four textures there once were.
        assert_eq!(most_copies_of_a_still_screen(5, false), 5);
    }
}
