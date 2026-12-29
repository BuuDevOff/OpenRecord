//! Decoding on the graphics card, for the Library's player (ADR-0357) and
//! for the video files of the scenes (ADR-0432).
//!
//! Media Foundation's source reader decodes on the Direct3D 11 device it
//! is given. For the player it makes the pictures smaller there: only the
//! pixels that are shown come back to the processor. The device is the one
//! the previews share (ADR-0355), so no other is made while the window
//! shows one.
//!
//! For a scene the card only decodes: the NV12 picture comes back as the
//! decoder wrote it and is converted like one the processor decoded. The
//! scenes' files share a device of their own, since what is recorded must
//! not wait for the previews, nor stop with them.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};
use tracing::debug;
use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Texture2D, D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFDXGIBuffer, IMFDXGIDeviceManager, IMFMediaBuffer, IMFSourceReader,
    MFCreateDXGIDeviceManager, MFCreateMediaType, MFMediaType_Video, MFVideoFormat_RGB32,
    MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
    MF_SOURCE_READER_D3D_MANAGER, MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING,
};

use super::stream_index;

/// The device a source reader decodes on.
pub(super) struct Card {
    manager: IMFDXGIDeviceManager,
    /// Shared for as long as the reader uses it.
    device: Arc<D3d11Device>,
    /// Whether it only decodes, for a scene.
    whole: bool,
    /// The memory of the pictures that came back, for the next ones.
    spare: Spare,
}

/// The device the scenes' video files decode on, while one is open and
/// [`KEPT_FOR`] after.
static OF_SCENES: Mutex<Weak<D3d11Device>> = Mutex::new(Weak::new());

/// How long the scenes' device outlives a file: making one takes longer
/// than opening the next file of a playlist, or of the next scene.
const KEPT_FOR: Duration = Duration::from_secs(5);

/// Let `device`, a scenes' one, go in a while if no file is open on it
/// then. One that is keeps it, and what the closed ones took: a device is
/// not trimmed between two pictures. The next file to close comes here
/// again.
fn let_go_later(device: &Arc<D3d11Device>) {
    static WAITING: AtomicBool = AtomicBool::new(false);
    if WAITING.swap(true, Ordering::AcqRel) {
        return;
    }
    let device = Arc::clone(device);
    let waits = std::thread::Builder::new()
        .name("openrecord-video-card".to_owned())
        .spawn(move || {
            std::thread::sleep(KEPT_FOR);
            WAITING.store(false, Ordering::Release);
            // Alone, nothing decodes on it.
            if Arc::strong_count(&device) == 1 {
                device.trim();
            }
        });
    if waits.is_err() {
        // The device went with the thread that did not start.
        WAITING.store(false, Ordering::Release);
    }
}

/// That device, made when no file holds one or when it was lost.
fn device_of_scenes() -> Option<Arc<D3d11Device>> {
    // Held while a device is made: two files opened together share it.
    let mut shared = OF_SCENES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(device) = shared.upgrade() {
        if device.removed_reason().is_ok() {
            return Some(device);
        }
    }
    let device = D3d11Device::create(AdapterPreference::Default)
        .inspect_err(|error| debug!(%error, "no graphics card decodes the scenes' videos"))
        .ok()?;
    if device.adapter().software {
        // It would decode on the processor, and dearer.
        return None;
    }
    *shared = Arc::downgrade(&device);
    Some(device)
}

impl Drop for Card {
    /// The reader is gone: the driver gives back what decoding took, which
    /// it would keep for as long as something else holds the device.
    fn drop(&mut self) {
        if self.whole {
            let_go_later(&self.device);
        } else {
            self.device.trim();
        }
    }
}

impl Card {
    /// The default adapter's shared device; `None` where there is none.
    /// Media Foundation has started.
    pub(super) fn shared() -> Option<Self> {
        let device = D3d11Device::shared(AdapterPreference::Default)
            .inspect_err(|error| debug!(%error, "no graphics card decodes this video"))
            .ok()?;
        Self::on(device, false)
    }

    /// The device of the scenes' files, which decodes whole pictures;
    /// `None` where no graphics card does. Media Foundation has started.
    pub(super) fn of_scenes() -> Option<Self> {
        Self::on(device_of_scenes()?, true)
    }

    /// Whether the pictures stay as the decoder wrote them.
    pub(super) fn is_whole(&self) -> bool {
        self.whole
    }

    fn on(device: Arc<D3d11Device>, whole: bool) -> Option<Self> {
        let (mut token, mut manager) = (0_u32, None);
        // SAFETY: two locals that outlive the call.
        unsafe { MFCreateDXGIDeviceManager(&raw mut token, &raw mut manager) }.ok()?;
        let manager = manager?;
        // SAFETY: a live Direct3D 11 device with multithread protection on,
        // as the manager asks, and the token it came with.
        unsafe { manager.ResetDevice(device.device(), token) }.ok()?;
        Some(Self {
            manager,
            device,
            whole,
            spare: Spare::default(),
        })
    }

    /// Have the reader made with `attributes` decode here.
    pub(super) fn ask(&self, attributes: &IMFAttributes) -> windows::core::Result<()> {
        // SAFETY: attributes of a live store, which keeps its own reference
        // to the manager.
        unsafe {
            attributes.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &self.manager)?;
            attributes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            if self.whole {
                return Ok(());
            }
            attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)
        }
    }
}

/// Ask `reader`, opened on a card, for pictures of `size`; `false` when it
/// does not give them.
pub(super) fn fit_output(reader: &IMFSourceReader, size: (u32, u32)) -> bool {
    // SAFETY: a media type this thread owns, its attributes, and a live
    // reader.
    let set = unsafe {
        MFCreateMediaType().and_then(|wanted| {
            wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            let packed = (u64::from(size.0) << 32) | u64::from(size.1);
            wanted.SetUINT64(&MF_MT_FRAME_SIZE, packed)?;
            reader.SetCurrentMediaType(stream_index(), None, &wanted)
        })
    };
    if let Err(error) = &set {
        debug!(code = %error.code(), "the graphics card does not fit this video");
    }
    set.is_ok()
}

/// Pictures of a file whose copies are read back or wait to be: the one
/// being converted and the one the card decodes meanwhile, and one more.
const COPIES: usize = 3;

/// The memory the copies of a file's pictures come back in.
type Spare = Rc<RefCell<Vec<ID3D11Texture2D>>>;

/// An NV12 picture on its way back from the card. The copy was asked for
/// when this was made: the card does it while the processor converts the
/// picture before.
pub(super) struct Fetched {
    copy: ID3D11Texture2D,
    device: Arc<D3d11Device>,
    spare: Spare,
}

/// The size and format of `texture`.
fn desc_of(texture: &ID3D11Texture2D) -> D3D11_TEXTURE2D_DESC {
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: a live texture and a local that outlives the call.
    unsafe { texture.GetDesc(&raw mut desc) };
    desc
}

impl Card {
    /// Have the card copy the picture in `buffer` where the processor
    /// reads it. `Ok(None)` for one the processor decoded, which is in
    /// memory already, and `Err` for one that cannot be copied.
    pub(super) fn fetch(&self, buffer: &IMFMediaBuffer) -> Result<Option<Fetched>, ()> {
        let Ok(on_the_card) = buffer.cast::<IMFDXGIBuffer>() else {
            return Ok(None);
        };
        let mut picture: Option<ID3D11Texture2D> = None;
        // SAFETY: a live buffer, the identifier of the interface asked for,
        // and a local that takes the reference returned.
        unsafe {
            on_the_card.GetResource(
                &ID3D11Texture2D::IID,
                std::ptr::from_mut(&mut picture).cast(),
            )
        }
        .map_err(|_| ())?;
        let picture = picture.ok_or(())?;
        // SAFETY: a live buffer.
        let index = unsafe { on_the_card.GetSubresourceIndex() }.map_err(|_| ())?;
        let desc = desc_of(&picture);
        if desc.Format != DXGI_FORMAT_NV12 {
            return Err(());
        }
        let copy = self.copy_of(&desc)?;
        let context = self.device.lock_context();
        // SAFETY: both textures are of this device, of one format and size,
        // and `index` is the part of the first that holds the picture. The
        // guard gives this thread the context.
        unsafe {
            context
                .context()
                .CopySubresourceRegion(&copy, 0, 0, 0, 0, &picture, index, None);
        }
        context.flush();
        drop(context);
        Ok(Some(Fetched {
            copy,
            device: Arc::clone(&self.device),
            spare: Rc::clone(&self.spare),
        }))
    }

    /// A texture the processor reads, of the size of `picture`: one that
    /// served before, else a new one.
    fn copy_of(&self, picture: &D3D11_TEXTURE2D_DESC) -> Result<ID3D11Texture2D, ()> {
        let mut spare = self.spare.borrow_mut();
        spare.retain(|copy| {
            let desc = desc_of(copy);
            (desc.Width, desc.Height) == (picture.Width, picture.Height)
        });
        if let Some(copy) = spare.pop() {
            return Ok(copy);
        }
        self.device
            .create_texture_from_desc(&D3D11_TEXTURE2D_DESC {
                Width: picture.Width,
                Height: picture.Height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0.cast_unsigned(),
                MiscFlags: 0,
            })
            .map_err(|_| ())
    }
}

impl Fetched {
    /// Give `read` the bytes of the picture, with the bytes and the number
    /// of rows of its luma, which its chroma follows. Waits for the card.
    pub(super) fn read<T>(self, read: impl FnOnce(&[u8], usize, usize) -> Option<T>) -> Option<T> {
        let rows = desc_of(&self.copy).Height as usize;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        let context = self.device.lock_context();
        // SAFETY: a texture of this device made for the processor to read,
        // not mapped now, and a local that outlives the call. The guard
        // gives this thread the context.
        unsafe {
            context
                .context()
                .Map(&self.copy, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))
        }
        .ok()?;
        // Others may use the device while the picture is converted.
        drop(context);
        let pitch = mapped.RowPitch as usize;
        // SAFETY: a mapped NV12 texture exposes `RowPitch` bytes for each of
        // its luma rows, then of its chroma rows, half as many, until it is
        // unmapped below; `read` keeps nothing of them.
        let bytes = unsafe {
            std::slice::from_raw_parts(mapped.pData.cast::<u8>(), pitch * (rows + rows / 2))
        };
        let out = read(bytes, pitch, rows);
        let context = self.device.lock_context();
        // SAFETY: balances the Map above; its bytes are not used past here.
        unsafe { context.context().Unmap(&self.copy, 0) };
        drop(context);
        let mut spare = self.spare.borrow_mut();
        if spare.len() < COPIES {
            spare.push(self.copy.clone());
        }
        out
    }
}
