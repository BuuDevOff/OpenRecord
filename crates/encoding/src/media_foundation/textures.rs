//! Direct3D 11 textures as the input of an encoder MFT (Windows,
//! ADR-0330).
//!
//! - [`TextureDevice`] is the device whose NV12 textures a session reads,
//!   given by the composition root: this crate knows no other adapter
//!   (ADR-0002), so the device and each frame's texture come as COM
//!   references ([`ComRef`]) through [`TextureFrames`].
//! - [`DeviceManager`] hands that device to a Direct3D 11 aware MFT, which
//!   then reads the textures with no copy to the CPU. An MFT that is not
//!   aware gets the same samples: Media Foundation reads the texture back
//!   when the MFT locks its buffer.
//! - [`TexturesInFlight`] wraps each texture in a sample that keeps its
//!   frame until the MFT releases the sample: an asynchronous MFT reads a
//!   texture after `ProcessInput` returned, and the pool that made it must
//!   not draw on it before.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::sync::atomic::{fence, AtomicU32, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::encoding::EncoderError;
use openrecord_media_core::{GpuTextureHandle, VideoFrame};
use windows::core::{IUnknown, IUnknown_Vtbl, Interface, GUID, HRESULT};
use windows::Win32::Foundation::{E_NOINTERFACE, E_POINTER, S_OK};
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer, IMFDXGIDeviceManager, IMFSample, IMFTransform, MFCreateDXGIDeviceManager,
    MFCreateDXGISurfaceBuffer, MFCreateSample, MFT_MESSAGE_SET_D3D_MANAGER, MF_SA_D3D11_AWARE,
};

/// `IID_ID3D11Texture2D`, which `MFCreateDXGISurfaceBuffer` takes.
const ID3D11_TEXTURE_2D: GUID = GUID::from_u128(0x6f15_aaf2_d208_4e89_9ab4_4895_35d3_4f9c);

/// The sample attribute that keeps a frame: this crate's own key.
const HELD_FRAME: GUID = GUID::from_u128(0x5d0c_7a51_3c5e_4b1b_9f0e_2f86_61b7_a330);

/// The longest a closing session waits for the MFT to let go of the last
/// frames, before Media Foundation is released.
const RELEASE_WAIT: Duration = Duration::from_millis(200);

/// A COM reference of any interface that may be used from every thread,
/// such as a Direct3D 11 device or texture.
#[derive(Debug, Clone)]
pub struct ComRef(IUnknown);

// SAFETY: made only from an interface that is `Send` and `Sync`
// ([`ComRef::new`]), whose object therefore takes calls and releases from
// any thread.
unsafe impl Send for ComRef {}
// SAFETY: as above.
unsafe impl Sync for ComRef {}

impl ComRef {
    /// A reference of its own on `object`; `None` when the object refuses
    /// `IUnknown`, which no COM object does.
    #[must_use]
    pub fn new<T: Interface + Send + Sync>(object: &T) -> Option<Self> {
        object.cast::<IUnknown>().ok().map(Self)
    }
}

/// How the composition root gives the textures behind its frames.
pub trait TextureFrames: Send + Sync {
    /// The NV12 `ID3D11Texture2D` behind `handle`, one picture in its
    /// first subresource, when it is a texture of the device.
    ///
    /// # Errors
    ///
    /// Why the session cannot read the frame.
    fn texture(&self, handle: &GpuTextureHandle) -> Result<ComRef, String>;

    /// A grey NV12 frame of the device, `width` x `height`, for the
    /// frames a session is tried with.
    ///
    /// # Errors
    ///
    /// Why the device makes none.
    fn grey(&self, width: u32, height: u32) -> Result<VideoFrame, String>;
}

/// The Direct3D 11 device a session reads NV12 textures of.
#[derive(Clone)]
pub struct TextureDevice {
    device: ComRef,
    backend: &'static str,
    frames: Arc<dyn TextureFrames>,
}

impl std::fmt::Debug for TextureDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextureDevice")
            .field("backend", &self.backend)
            .finish_non_exhaustive()
    }
}

impl TextureDevice {
    /// `device`, an `ID3D11Device` with multithread protection on, whose
    /// frames carry [`GpuTextureHandle`]s of `backend` that `frames`
    /// resolves.
    #[must_use]
    pub fn new(device: ComRef, backend: &'static str, frames: Arc<dyn TextureFrames>) -> Self {
        Self {
            device,
            backend,
            frames,
        }
    }

    /// The backend of the frames it takes.
    #[must_use]
    pub const fn backend(&self) -> &'static str {
        self.backend
    }

    pub(super) fn texture(&self, handle: &GpuTextureHandle) -> Result<ComRef, String> {
        self.frames.texture(handle)
    }

    pub(super) fn grey(&self, width: u32, height: u32) -> Result<VideoFrame, EncoderError> {
        self.frames
            .grey(width, height)
            .map_err(EncoderError::InitializationFailed)
    }
}

/// The `IMFDXGIDeviceManager` a Direct3D 11 aware MFT was given.
pub(super) struct DeviceManager(#[allow(dead_code)] IMFDXGIDeviceManager);

impl DeviceManager {
    /// Give `transform` the device when it is Direct3D 11 aware; `None`
    /// when it is not and reads the textures through their buffers.
    pub(super) fn give(
        transform: &IMFTransform,
        device: &TextureDevice,
    ) -> windows::core::Result<Option<Self>> {
        // SAFETY: attribute reads on the MFT's own store, which an MFT
        // without attributes does not have.
        let aware = unsafe {
            transform
                .GetAttributes()
                .and_then(|attributes| attributes.GetUINT32(&MF_SA_D3D11_AWARE))
        }
        .is_ok_and(|aware| aware != 0);
        if !aware {
            return Ok(None);
        }
        let mut token = 0_u32;
        let mut manager = None;
        // SAFETY: both out-parameters are locals that outlive the call.
        unsafe { MFCreateDXGIDeviceManager(&raw mut token, &raw mut manager) }?;
        let manager: IMFDXGIDeviceManager = manager.ok_or_else(windows::core::Error::empty)?;
        // SAFETY: a live device and the token of this manager; then the
        // manager as the message's parameter, of which the MFT takes a
        // reference of its own.
        unsafe {
            manager.ResetDevice(&device.device.0, token)?;
            transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)?;
        }
        Ok(Some(Self(manager)))
    }
}

/// The frames whose samples the MFT still holds.
#[derive(Debug, Default)]
pub(super) struct TexturesInFlight(Arc<AtomicUsize>);

impl TexturesInFlight {
    /// `texture`, the texture behind `frame`, as an input sample at `time`
    /// for `duration` (100 ns). The sample keeps `frame` until its last
    /// reference is released.
    pub(super) fn sample(
        &self,
        texture: &ComRef,
        frame: GpuTextureHandle,
        time: i64,
        duration: i64,
    ) -> windows::core::Result<IMFSample> {
        // SAFETY: factory calls and setters on objects owned here; the
        // interface asked of the texture is the one named.
        unsafe {
            let buffer = MFCreateDXGISurfaceBuffer(&ID3D11_TEXTURE_2D, &texture.0, 0, false)?;
            let length = buffer.cast::<IMF2DBuffer>()?.GetContiguousLength()?;
            buffer.SetCurrentLength(length)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(time)?;
            sample.SetSampleDuration(duration)?;
            sample.SetUnknown(&HELD_FRAME, &HeldFrame::hold(frame, &self.0))?;
            Ok(sample)
        }
    }

    /// How many frames the MFT holds.
    fn held(&self) -> usize {
        self.0.load(Ordering::Acquire)
    }
}

impl Drop for TexturesInFlight {
    /// Wait until the MFT, already released, let go of its last frames.
    fn drop(&mut self) {
        let deadline = Instant::now() + RELEASE_WAIT;
        while self.held() > 0 {
            if Instant::now() >= deadline {
                tracing::debug!(frames = self.held(), "the encoder MFT still holds frames");
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// A COM object of `IUnknown` alone that owns a frame: written by hand,
/// as this crate has no `windows-core` for the `implement` macro.
#[repr(C)]
struct HeldFrame {
    vtable: *const IUnknown_Vtbl,
    references: AtomicU32,
    /// Dropped with the object, which gives the texture back to its pool.
    _frame: GpuTextureHandle,
    held: Arc<AtomicUsize>,
}

impl HeldFrame {
    const VTABLE: IUnknown_Vtbl = IUnknown_Vtbl {
        QueryInterface: Self::query_interface,
        AddRef: Self::add_ref,
        Release: Self::release,
    };

    /// An object keeping `frame`, counted in `held` until it is gone.
    fn hold(frame: GpuTextureHandle, held: &Arc<AtomicUsize>) -> IUnknown {
        held.fetch_add(1, Ordering::AcqRel);
        let object = Box::new(Self {
            vtable: &Self::VTABLE,
            references: AtomicU32::new(1),
            _frame: frame,
            held: Arc::clone(held),
        });
        // SAFETY: the object starts with a pointer to an `IUnknown` vtable
        // whose functions match its layout, and its one reference is
        // handed to the interface pointer, which releases it.
        unsafe { IUnknown::from_raw(Box::into_raw(object).cast()) }
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        iid: *const GUID,
        interface: *mut *mut c_void,
    ) -> HRESULT {
        if iid.is_null() || interface.is_null() {
            return E_POINTER;
        }
        // SAFETY: COM calls this with a live object and valid pointers,
        // checked above not to be null.
        unsafe {
            if *iid == IUnknown::IID {
                Self::add_ref(this);
                *interface = this;
                S_OK
            } else {
                *interface = std::ptr::null_mut();
                E_NOINTERFACE
            }
        }
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        // SAFETY: the caller holds a reference, so the object is alive.
        let object = unsafe { &*this.cast::<Self>() };
        object.references.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        // SAFETY: the caller gives up a reference it holds, so the object
        // is alive until the count below reaches zero.
        let left = unsafe { &*this.cast::<Self>() }
            .references
            .fetch_sub(1, Ordering::Release)
            - 1;
        if left == 0 {
            fence(Ordering::Acquire);
            // SAFETY: the last reference is gone, so nobody else reads the
            // object; it was made by `Box::new` in `hold`.
            let object = unsafe { Box::from_raw(this.cast::<Self>()) };
            let held = Arc::clone(&object.held);
            // The frame first, so that a count of zero means every
            // texture is back.
            drop(object);
            held.fetch_sub(1, Ordering::AcqRel);
        }
        left
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_frame_goes_with_the_last_reference() {
        let texture = Arc::new(7_u8);
        let held = Arc::new(AtomicUsize::new(0));
        let object = HeldFrame::hold(GpuTextureHandle::new("test", Arc::clone(&texture)), &held);
        let again = object.cast::<IUnknown>().expect("it is an IUnknown");
        assert!(object.cast::<IMFSample>().is_err(), "and nothing else");
        assert_eq!(
            (Arc::strong_count(&texture), held.load(Ordering::Acquire)),
            (2, 1)
        );
        drop(object);
        assert_eq!(Arc::strong_count(&texture), 2);
        std::thread::scope(|scope| {
            let again = ComRef(again);
            scope.spawn(move || drop(again));
        });
        assert_eq!(
            (Arc::strong_count(&texture), held.load(Ordering::Acquire)),
            (1, 0)
        );
    }
}
