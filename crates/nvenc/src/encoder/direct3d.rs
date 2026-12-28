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

/// Registered textures kept before the oldest idle one is unregistered.
/// The compositor's pool hands out a handful of textures again and again.
const MAX_REGISTRATIONS: usize = 32;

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

/// The textures an encoder knows.
pub(super) struct Inputs {
    /// Registered textures by address. The session holds a reference to
    /// each, so an address is never reused while it is listed.
    registered: Vec<(usize, Registration)>,
    copies: TexturePool,
}

impl fmt::Debug for Inputs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Inputs")
            .field("registered", &self.registered.len())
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
            registered: Vec::with_capacity(MAX_REGISTRATIONS),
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
        self.inputs
            .registered
            .iter()
            .find(|(known, _)| *known == key)
            .is_some_and(|(_, registration)| {
                self.pending
                    .iter()
                    .any(|pending| pending.input.registration == *registration)
            })
    }

    /// The registration of `texture`, registering it if needed.
    fn registration_for(
        &mut self,
        guard: &Guard<'_>,
        texture: &ID3D11Texture2D,
    ) -> Result<Registration, EncoderError> {
        let key = texture.as_raw() as usize;
        if let Some((_, registration)) = self
            .inputs
            .registered
            .iter()
            .find(|(known, _)| *known == key)
        {
            return Ok(*registration);
        }
        if self.inputs.registered.len() >= MAX_REGISTRATIONS {
            let idle = self.inputs.registered.iter().position(|(_, registration)| {
                !self
                    .pending
                    .iter()
                    .any(|pending| pending.input.registration == *registration)
            });
            if let Some(position) = idle {
                let (_, registration) = self.inputs.registered.remove(position);
                self.session
                    .unregister(guard, registration)
                    .map_err(|failure| self.encode_error(&failure))?;
            }
        }
        let registration = self
            .session
            .register(guard, texture, self.settings.width, self.settings.height)
            .map_err(|failure| self.encode_error(&failure))?;
        self.inputs.registered.push((key, registration));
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
        }
        submitted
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
