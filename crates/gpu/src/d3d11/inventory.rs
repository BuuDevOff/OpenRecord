//! What textures are alive, who asked for each and for how long (ADR-0475).
//!
//! Every texture this crate makes, and every texture of someone else it is
//! handed (a buffer of a capture), is given a token as private data.
//! Direct3D lets go of the token when it destroys the texture, not when the
//! last reference of ours drops: the list says what the graphics card still
//! holds, views and bindings included.
//!
//! The list costs one small allocation per texture made. Textures are made
//! when a pool grows or a size changes, never per frame.

use std::collections::HashMap;
use std::ffi::c_void;
use std::fmt::Write as _;
use std::panic::Location;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, Once, PoisonError};
use std::time::{Duration, Instant};

use windows::core::{IUnknown, Interface, GUID, HRESULT};
use windows::Win32::Foundation::{E_NOINTERFACE, E_POINTER, S_OK};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Texture2D, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_D16_UNORM, DXGI_FORMAT_D32_FLOAT, DXGI_FORMAT_R16_UNORM,
    DXGI_FORMAT_R32_FLOAT,
};

use super::copy::texture_bytes;
use super::device::DeviceId;

/// The private data the token of a texture is kept under.
const TOKEN: GUID = GUID::from_u128(0x6f1d_2a54_93c7_4b0e_a1d8_5e0c_7b3f_9a21);

/// One texture the graphics card holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveTexture {
    /// The device it belongs to.
    pub device: DeviceId,
    /// Who asked for it: the place in the code, or a name for a texture
    /// made by someone else.
    pub owner: String,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Its `DXGI_FORMAT`.
    pub format: i32,
    /// Its bytes, every mip level and array slice counted; 0 for a format
    /// this crate does not size.
    pub bytes: u64,
    /// Whether it lives in memory the processor reads (a staging texture):
    /// not dedicated video memory.
    pub staging: bool,
    /// How long ago it was made, or first seen.
    pub age: Duration,
}

struct Entry {
    device: DeviceId,
    owner: String,
    width: u32,
    height: u32,
    format: i32,
    bytes: u64,
    staging: bool,
    since: Instant,
}

static LIVE: Mutex<Option<HashMap<u64, Entry>>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(1);

/// A COM object of one interface, `IUnknown`, let go of by Direct3D when the
/// texture it is attached to is destroyed: its last release takes the
/// texture out of the list.
#[repr(C)]
struct Token {
    /// First, as COM reads an object.
    vtable: &'static TokenVtable,
    references: AtomicU32,
    id: u64,
}

#[repr(C)]
struct TokenVtable {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

static TOKEN_VTABLE: TokenVtable = TokenVtable {
    query_interface: token_query_interface,
    add_ref: token_add_ref,
    release: token_release,
};

impl Token {
    /// A token of the texture listed under `id`, with one reference.
    fn unknown(id: u64) -> IUnknown {
        let token = Box::into_raw(Box::new(Self {
            vtable: &TOKEN_VTABLE,
            references: AtomicU32::new(1),
            id,
        }));
        // SAFETY: `token` points to a live object whose first field is a
        // table of the three methods of IUnknown, with the one reference
        // the returned interface owns; `token_release` frees it.
        unsafe { IUnknown::from_raw(token.cast()) }
    }
}

unsafe extern "system" fn token_query_interface(
    this: *mut c_void,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: COM passes a valid interface identifier and, checked above,
    // a place for the answer; `this` is a live `Token`.
    unsafe {
        if !iid.is_null() && *iid == IUnknown::IID {
            token_add_ref(this);
            *out = this;
            S_OK
        } else {
            *out = std::ptr::null_mut();
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn token_add_ref(this: *mut c_void) -> u32 {
    // SAFETY: COM calls this on a live `Token` only.
    let token = unsafe { &*this.cast::<Token>() };
    token.references.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn token_release(this: *mut c_void) -> u32 {
    // SAFETY: COM calls this on a live `Token` only.
    let left = unsafe { &*this.cast::<Token>() }
        .references
        .fetch_sub(1, Ordering::AcqRel)
        - 1;
    if left == 0 {
        // SAFETY: the last reference is gone, so nobody else reaches the
        // object `Token::unknown` boxed; it is freed once, here.
        let token = unsafe { Box::from_raw(this.cast::<Token>()) };
        let mut live = LIVE.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(live) = live.as_mut() {
            live.remove(&token.id);
        }
    }
    left
}

/// The bytes of a texture described by `desc`.
fn bytes_of(desc: &D3D11_TEXTURE2D_DESC) -> u64 {
    let level = |width: u32, height: u32| match desc.Format {
        DXGI_FORMAT_D32_FLOAT | DXGI_FORMAT_R32_FLOAT => u64::from(width) * u64::from(height) * 4,
        DXGI_FORMAT_D16_UNORM | DXGI_FORMAT_R16_UNORM => u64::from(width) * u64::from(height) * 2,
        format => texture_bytes(format, width, height),
    };
    let mut bytes = 0;
    let (mut width, mut height) = (desc.Width, desc.Height);
    // 0 asks for the whole chain.
    let levels = if desc.MipLevels == 0 {
        desc.Width.max(desc.Height).bit_width()
    } else {
        desc.MipLevels
    };
    for _ in 0..levels {
        bytes += level(width, height);
        width = (width / 2).max(1);
        height = (height / 2).max(1);
    }
    bytes * u64::from(desc.ArraySize.max(1))
}

/// Count `texture` of `device` as alive until Direct3D destroys it. A
/// texture already counted is left as it is.
pub(crate) fn note(texture: &ID3D11Texture2D, device: DeviceId, owner: &str) {
    let mut size = 0_u32;
    // SAFETY: with no buffer, GetPrivateData only writes the size of the
    // data into `size`, a local that outlives the call.
    let known = unsafe { texture.GetPrivateData(&TOKEN, &raw mut size, None) }.is_ok();
    if known && size != 0 {
        return;
    }
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: `desc` is a valid out-parameter for the call.
    unsafe { texture.GetDesc(&raw mut desc) };
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let entry = Entry {
        device,
        owner: owner.to_owned(),
        width: desc.Width,
        height: desc.Height,
        format: desc.Format.0,
        bytes: bytes_of(&desc),
        staging: desc.Usage == D3D11_USAGE_STAGING,
        since: Instant::now(),
    };
    LIVE.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(HashMap::new)
        .insert(id, entry);
    let token = Token::unknown(id);
    // SAFETY: `token` is a live COM object; the texture takes a reference
    // of its own and releases it when it is destroyed.
    if unsafe { texture.SetPrivateDataInterface(&TOKEN, &token) }.is_err() {
        // Not attached: dropping `token` below takes the entry out again.
    }
}

static DEVICES: Mutex<Vec<(DeviceId, String, Instant)>> = Mutex::new(Vec::new());

/// `place` as it is written in the list: from the folder of its crate on.
fn written(place: &Location<'_>) -> String {
    let file = place.file().replace('\\', "/");
    let file = file
        .rsplit_once("crates/")
        .map_or(file.as_str(), |(_, rest)| rest);
    format!("{file}:{}", place.line())
}

/// Count the device `id`, made at `maker`, until it is forgotten.
pub(crate) fn note_device(id: DeviceId, maker: &Location<'_>) {
    DEVICES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((id, written(maker), Instant::now()));
}

/// The device `id` is gone.
pub(crate) fn forget_device(id: DeviceId) {
    DEVICES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .retain(|(device, _, _)| *device != id);
}

/// The devices of this crate that are alive: each with where it was made
/// and how long ago. A device costs video memory before its first texture
/// (8.4 MiB on a GeForce RTX 3090 Ti, ADR-0475).
#[must_use]
pub fn live_devices() -> Vec<(DeviceId, String, Duration)> {
    DEVICES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .map(|(id, maker, since)| (*id, maker.clone(), since.elapsed()))
        .collect()
}

/// Count a texture made where the caller stands.
#[track_caller]
pub(crate) fn note_here(texture: &ID3D11Texture2D, device: DeviceId) {
    note(texture, device, &written(Location::caller()));
}

/// Every texture alive, the largest first.
#[must_use]
pub fn live_textures() -> Vec<LiveTexture> {
    let live = LIVE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut out: Vec<LiveTexture> = live
        .iter()
        .flat_map(HashMap::values)
        .map(|entry| LiveTexture {
            device: entry.device,
            owner: entry.owner.clone(),
            width: entry.width,
            height: entry.height,
            format: entry.format,
            bytes: entry.bytes,
            staging: entry.staging,
            age: entry.since.elapsed(),
        })
        .collect();
    out.sort_by(|a, b| {
        b.bytes
            .cmp(&a.bytes)
            .then_with(|| a.owner.cmp(&b.owner))
            .then_with(|| a.device.cmp(&b.device))
    });
    out
}

/// `(count, bytes)` of the textures alive that are video memory: staging
/// textures left out. Of `device` alone when one is given.
#[must_use]
pub fn live_video_memory(device: Option<DeviceId>) -> (usize, u64) {
    live_textures()
        .iter()
        .filter(|texture| !texture.staging && device.is_none_or(|id| texture.device == id))
        .fold((0, 0), |(count, bytes), texture| {
            (count + 1, bytes + texture.bytes)
        })
}

/// The textures alive as a table, same ones grouped: device, count, size,
/// format, MiB each, where it lives, age of the oldest in seconds, owner.
#[must_use]
pub fn live_table() -> String {
    let mut groups: Vec<(LiveTexture, usize)> = Vec::new();
    for texture in live_textures() {
        match groups.iter_mut().find(|(first, _)| {
            (first.device, &first.owner, first.width, first.height)
                == (
                    texture.device,
                    &texture.owner,
                    texture.width,
                    texture.height,
                )
                && (first.format, first.staging) == (texture.format, texture.staging)
        }) {
            Some((first, count)) => {
                *count += 1;
                first.age = first.age.max(texture.age);
            }
            None => groups.push((texture, 1)),
        }
    }
    let mut out = String::from("device\tcount\tsize\tformat\tMiB each\twhere\toldest s\towner\n");
    for (id, maker, age) in live_devices() {
        let _ = writeln!(
            out,
            "{}\t1\t\tdevice\t\t\t{:.0}\t{maker}",
            id.get(),
            age.as_secs_f64()
        );
    }
    for (texture, count) in groups {
        let _ = writeln!(
            out,
            "{}\t{count}\t{}x{}\t{}\t{:.2}\t{}\t{:.0}\t{}",
            texture.device.get(),
            texture.width,
            texture.height,
            format_name(DXGI_FORMAT(texture.format)),
            mib(texture.bytes),
            if texture.staging { "staging" } else { "video" },
            texture.age.as_secs_f64(),
            texture.owner,
        );
    }
    let (count, bytes) = live_video_memory(None);
    let _ = writeln!(out, "total video\t{count}\t\t\t{:.2}", mib(bytes));
    out
}

#[allow(clippy::cast_precision_loss)] // a size for a table
fn mib(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1_u32 << 20)
}

fn format_name(format: DXGI_FORMAT) -> String {
    match format.0 {
        2 => "RGBA32F".into(),
        10 => "RGBA16F".into(),
        24 => "RGB10A2".into(),
        28 => "RGBA8".into(),
        30 => "RGBA8UI".into(),
        40 => "D32F".into(),
        49 => "RG8".into(),
        55 => "D16".into(),
        61 => "R8".into(),
        87 => "BGRA8".into(),
        103 => "NV12".into(),
        104 => "P010".into(),
        other => format!("format {other}"),
    }
}

/// Writes [`live_table`] to the file the environment variable
/// `OPENRECORD_GPU_INVENTORY` names, every second: what a measurement of
/// video memory is set against (ADR-0475). Nothing without the variable,
/// which is read once, when the first device is made.
pub(crate) fn watch() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let Some(path) = std::env::var_os("OPENRECORD_GPU_INVENTORY") else {
            return;
        };
        let spawned = std::thread::Builder::new()
            .name("openrecord-gpu-inventory".into())
            .spawn(move || loop {
                std::thread::sleep(Duration::from_secs(1));
                let _ = std::fs::write(&path, live_table());
            });
        if let Err(error) = spawned {
            tracing::debug!(%error, "the inventory of textures is not written");
        }
    });
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC,
    };

    use super::super::{AdapterPreference, D3d11Device};
    use super::*;

    fn of(device: &D3d11Device) -> Vec<LiveTexture> {
        live_textures()
            .into_iter()
            .filter(|texture| texture.device == device.id())
            .collect()
    }

    #[test]
    fn a_texture_is_listed_until_direct3d_destroys_it() {
        let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP");
        assert_eq!(of(&device), []);
        let texture = device
            .create_texture(64, 32, DXGI_FORMAT_B8G8R8A8_UNORM, 0, 0)
            .unwrap();
        let listed = of(&device);
        assert_eq!(listed.len(), 1);
        assert_eq!((listed[0].width, listed[0].height), (64, 32));
        assert_eq!(listed[0].bytes, 64 * 32 * 4);
        assert!(!listed[0].staging);
        assert!(
            listed[0].owner.starts_with("gpu/src/d3d11/inventory.rs:"),
            "{}",
            listed[0].owner
        );
        assert_eq!(live_video_memory(Some(device.id())), (1, 64 * 32 * 4));

        // A second reference keeps it alive, and listed once.
        let again = texture.clone();
        note(&again, device.id(), "someone else");
        drop(texture);
        assert_eq!(of(&device).len(), 1);
        drop(again);
        // Direct3D destroys what was released when the commands are sent.
        device.lock_context().flush();
        assert_eq!(of(&device), []);
        assert!(live_table().starts_with("device\tcount"));
        let id = device.id();
        assert!(live_devices().iter().any(
            |(live, maker, _)| *live == id && maker.starts_with("gpu/src/d3d11/inventory.rs:")
        ));
        drop(device);
        assert!(live_devices().iter().all(|(live, _, _)| *live != id));
    }

    #[test]
    fn mip_levels_slices_and_two_planes_are_counted() {
        let desc = |format, mips, slices| D3D11_TEXTURE2D_DESC {
            Width: 8,
            Height: 4,
            MipLevels: mips,
            ArraySize: slices,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            ..Default::default()
        };
        assert_eq!(bytes_of(&desc(DXGI_FORMAT_B8G8R8A8_UNORM, 1, 1)), 128);
        assert_eq!(bytes_of(&desc(DXGI_FORMAT_B8G8R8A8_UNORM, 1, 3)), 384);
        // 8x4, 4x2, 2x1, 1x1
        assert_eq!(bytes_of(&desc(DXGI_FORMAT_B8G8R8A8_UNORM, 0, 1)), 4 * 43);
        assert_eq!(bytes_of(&desc(DXGI_FORMAT_NV12, 1, 1)), 48);
        assert_eq!(bytes_of(&desc(DXGI_FORMAT_D32_FLOAT, 1, 1)), 128);
    }
}
