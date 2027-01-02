//! The Direct3D 11 device shared by every stage of a pipeline.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

use windows::core::Interface;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP,
    D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_FLAG,
    D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter, IDXGIAdapter1, IDXGIDevice, IDXGIDevice3, IDXGIFactory1,
    DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_NOT_FOUND,
};
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice;

use super::context::{ContextGuard, ImmediateContext};
use crate::{GpuError, TransferCounters, TransferStats};

/// PCI vendor id of NVIDIA, whose adapters NVENC needs (ADR-0018).
pub const NVIDIA_VENDOR_ID: u32 = 0x10DE;

/// Which adapter [`D3d11Device::create`] opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AdapterPreference {
    /// The default adapter: the first one DXGI enumerates, usually the one
    /// driving the primary display.
    Default,
    /// The first hardware adapter of this PCI vendor, such as
    /// [`NVIDIA_VENDOR_ID`]. Software adapters are skipped.
    Vendor(u32),
    /// The adapter with this locally unique identifier
    /// ([`AdapterInfo::luid`]), its device made with video support, which
    /// the Media Foundation encoders of its driver ask of the device they
    /// read textures of (ADR-0330).
    Video(i64),
    /// The adapter with this locally unique identifier
    /// ([`AdapterInfo::luid`]), without asking for video support: the
    /// graphics card the user chose (ADR-0345).
    Adapter(i64),
    /// The WARP software rasterizer. For tests: it runs everywhere, slowly.
    Warp,
}

/// Process-unique identity of a [`D3d11Device`]. Every pooled texture
/// records the identity of the device that made it, so a consumer can
/// refuse textures it cannot read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeviceId(u64);

impl DeviceId {
    fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }

    /// The raw value, for logs.
    #[must_use]
    pub fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "d3d11#{}", self.0)
    }
}

/// What DXGI reports about an adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterInfo {
    /// Adapter name, such as "NVIDIA GeForce RTX 3090 Ti".
    pub description: String,
    /// PCI vendor id.
    pub vendor_id: u32,
    /// PCI device id.
    pub device_id: u32,
    /// Locally unique identifier of the adapter, high part first.
    pub luid: i64,
    /// Video memory not shared with the CPU, in bytes.
    pub dedicated_video_memory: u64,
    /// Whether DXGI flags it as a software adapter (WARP, Basic Render
    /// Driver).
    pub software: bool,
}

impl AdapterInfo {
    fn from_adapter(adapter: &IDXGIAdapter1) -> Result<Self, GpuError> {
        // SAFETY: `adapter` is a live DXGI adapter; GetDesc1 only fills
        // the returned structure.
        let desc = unsafe { adapter.GetDesc1() }.map_err(|e| api("IDXGIAdapter1::GetDesc1", &e))?;
        let name_len = desc
            .Description
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(desc.Description.len());
        Ok(Self {
            description: String::from_utf16_lossy(&desc.Description[..name_len]),
            vendor_id: desc.VendorId,
            device_id: desc.DeviceId,
            luid: (i64::from(desc.AdapterLuid.HighPart) << 32)
                | i64::from(desc.AdapterLuid.LowPart),
            dedicated_video_memory: desc.DedicatedVideoMemory as u64,
            software: desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0.cast_unsigned() != 0,
        })
    }
}

/// Every adapter DXGI enumerates, in its order (the first is the default).
pub fn enumerate_adapters() -> Result<Vec<AdapterInfo>, GpuError> {
    dxgi_adapters()?
        .iter()
        .map(AdapterInfo::from_adapter)
        .collect()
}

/// The version of the driver of the adapter `luid`, such as
/// `32.0.15.6094`; `None` when DXGI does not say.
#[must_use]
pub fn driver_version(luid: i64) -> Option<String> {
    let adapter = find_adapter(luid).ok()?;
    // SAFETY: `adapter` is a live DXGI adapter, and the identifier lives
    // for the call, which only reads it.
    let version = unsafe { adapter.CheckInterfaceSupport(&IDXGIDevice::IID) }.ok()?;
    let part = |shift: u32| (version >> shift) & 0xFFFF;
    Some(format!(
        "{}.{}.{}.{}",
        part(48),
        part(32),
        part(16),
        part(0)
    ))
}

/// The feature levels a device is created at, best first.
const DEVICE_LEVELS: [D3D_FEATURE_LEVEL; 2] = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];

/// The adapter and driver type `preference` names.
fn adapter_and_driver(
    preference: AdapterPreference,
) -> Result<(Option<IDXGIAdapter>, D3D_DRIVER_TYPE), GpuError> {
    Ok(match preference {
        AdapterPreference::Default => (None, D3D_DRIVER_TYPE_HARDWARE),
        AdapterPreference::Warp => (None, D3D_DRIVER_TYPE_WARP),
        // An explicit adapter requires D3D_DRIVER_TYPE_UNKNOWN; HARDWARE
        // fails with E_INVALIDARG (D3D11CreateDevice remarks).
        AdapterPreference::Vendor(vendor) => {
            (Some(find_vendor_adapter(vendor)?), D3D_DRIVER_TYPE_UNKNOWN)
        }
        AdapterPreference::Video(luid) | AdapterPreference::Adapter(luid) => {
            (Some(find_adapter(luid)?), D3D_DRIVER_TYPE_UNKNOWN)
        }
    })
}

/// The `(major, minor)` feature level a [`D3d11Device::create`] on
/// `preference` would get, found without creating the device: with no
/// device out-parameter `D3D11CreateDevice` only reports the level
/// (ADR-0167). An error means `create` would fail too.
pub fn probe_feature_level(preference: AdapterPreference) -> Result<(u32, u32), GpuError> {
    let (adapter, driver) = adapter_and_driver(preference)?;
    let levels = DEVICE_LEVELS;
    let mut feature_level = D3D_FEATURE_LEVEL::default();
    // SAFETY: the only out-parameter is a local that outlives the call;
    // `levels` is a valid array; without device and context out-parameters
    // nothing is created. The adapter, when given, is a live DXGI adapter
    // and the driver type is UNKNOWN as required.
    unsafe {
        D3D11CreateDevice(
            adapter.as_ref(),
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            None,
            Some(&raw mut feature_level),
            None,
        )
    }
    .map_err(|e| api("D3D11CreateDevice", &e))?;
    Ok(split_level(feature_level))
}

/// `(major, minor)` of a Direct3D feature level.
fn split_level(level: D3D_FEATURE_LEVEL) -> (u32, u32) {
    let level = level.0.cast_unsigned();
    ((level >> 12) & 0xF, (level >> 8) & 0xF)
}

/// How a device on `preference` is made. `alone`: its driver starts no
/// worker threads, and does their work on the thread that draws.
fn device_flags(preference: AdapterPreference, alone: bool) -> D3D11_CREATE_DEVICE_FLAG {
    let mut flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    if matches!(preference, AdapterPreference::Video(_)) {
        flags |= D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
    }
    if alone {
        flags |= D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
    }
    flags
}

/// Whether `OPENRECORD_GPU_NO_DRIVER_THREADS` is `1`: for measurements
/// only, until what it does to the time of a draw is known. Read once.
fn without_driver_threads() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        std::env::var_os("OPENRECORD_GPU_NO_DRIVER_THREADS").is_some_and(|value| value == "1")
    })
}

fn dxgi_adapters() -> Result<Vec<IDXGIAdapter1>, GpuError> {
    // SAFETY: CreateDXGIFactory1 has no preconditions.
    let factory: IDXGIFactory1 =
        unsafe { CreateDXGIFactory1() }.map_err(|e| api("CreateDXGIFactory1", &e))?;
    let mut adapters = Vec::new();
    for index in 0.. {
        // SAFETY: EnumAdapters1 accepts any index and reports
        // DXGI_ERROR_NOT_FOUND past the last adapter.
        match unsafe { factory.EnumAdapters1(index) } {
            Ok(adapter) => adapters.push(adapter),
            Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(error) => return Err(api("IDXGIFactory1::EnumAdapters1", &error)),
        }
    }
    Ok(adapters)
}

/// One Direct3D 11 device and its immediate context, shared as
/// `Arc<D3d11Device>` by capture, compositor and encoder (ADR-0017).
///
/// - The device itself is free-threaded: textures and queries may be
///   created from any thread at any time.
/// - The immediate context is not: it is reached only through
///   [`lock_context`](Self::lock_context), which serializes every user,
///   including the Direct3D work WGC and drivers issue on their own threads
///   (`ID3D11Multithread` protection is turned on at creation).
pub struct D3d11Device {
    id: DeviceId,
    device: ID3D11Device,
    context: ImmediateContext,
    adapter: AdapterInfo,
    feature_level: D3D_FEATURE_LEVEL,
    transfers: TransferCounters,
    spare: Spare,
    /// Whether it was made with video support ([`AdapterPreference::Video`]).
    video: bool,
}

impl Drop for D3d11Device {
    fn drop(&mut self) {
        super::inventory::forget_device(self.id);
    }
}

impl fmt::Debug for D3d11Device {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (major, minor) = self.feature_level();
        f.debug_struct("D3d11Device")
            .field("id", &self.id)
            .field("adapter", &self.adapter.description)
            .field(
                "vendor_id",
                &format_args!("{:#06x}", self.adapter.vendor_id),
            )
            .field("feature_level", &format_args!("{major}_{minor}"))
            .finish_non_exhaustive()
    }
}

/// How long after its last change what a device keeps in textures counts as
/// settled.
const SETTLED_AFTER: Duration = Duration::from_secs(2);

/// Whether the driver keeps memory of textures that are gone.
///
/// A driver may keep the memory of a released texture for the next one of the
/// same kind, however long none is asked for: NVIDIA's does (ADR-0441).
#[derive(Debug)]
struct Spare {
    since: Instant,
    /// When textures were last made or let go of, in milliseconds after
    /// `since`; 0 when the driver was asked to give back since.
    changed: AtomicU64,
}

impl Spare {
    fn new() -> Self {
        Self {
            since: Instant::now(),
            changed: AtomicU64::new(0),
        }
    }

    fn now(&self) -> u64 {
        u64::try_from(self.since.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// Textures were made or let go of.
    fn change(&self) {
        self.changed.store(self.now().max(1), Ordering::Relaxed);
    }

    /// Whether a change settled, told once.
    fn take_settled(&self) -> bool {
        let changed = self.changed.load(Ordering::Relaxed);
        changed != 0
            && u128::from(self.now().saturating_sub(changed)) >= SETTLED_AFTER.as_millis()
            && self
                .changed
                .compare_exchange(changed, 0, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
    }
}

/// The devices shared, each as long as someone holds it.
static SHARED: Mutex<Vec<Shared>> = Mutex::new(Vec::new());

type Shared = (AdapterPreference, Weak<D3d11Device>);

/// The device of `shared` on the adapter `preference` selects, when it is
/// held and was not lost: the one shared under `preference`, else one shared
/// under another name of the same card ([`same_card`]).
fn held(shared: &[Shared], preference: AdapterPreference) -> Option<Arc<D3d11Device>> {
    let works = |device: &Arc<D3d11Device>| device.removed_reason().is_ok();
    let named = shared
        .iter()
        .filter(|(on, _)| *on == preference)
        .filter_map(|(_, device)| device.upgrade())
        .find(works);
    if named.is_some() {
        return named;
    }
    let (luid, video) = card_of(preference)?;
    shared
        .iter()
        .filter(|(on, _)| *on != AdapterPreference::Warp)
        .filter_map(|(_, device)| device.upgrade())
        .find(|device| works(device) && same_card((luid, video), device.adapter.luid, device.video))
}

/// The card `preference` names and whether its device is made with video
/// support; `None` for WARP, which is shared under its own name only, and
/// when the card cannot be found.
fn card_of(preference: AdapterPreference) -> Option<(i64, bool)> {
    match preference {
        AdapterPreference::Warp => None,
        // What Direct3D opens when it is given no adapter: the first listed.
        AdapterPreference::Default => {
            let first = dxgi_adapters().ok()?.into_iter().next()?;
            Some((AdapterInfo::from_adapter(&first).ok()?.luid, false))
        }
        AdapterPreference::Vendor(vendor) => {
            let adapter: IDXGIAdapter1 = find_vendor_adapter(vendor).ok()?.cast().ok()?;
            Some((AdapterInfo::from_adapter(&adapter).ok()?.luid, false))
        }
        AdapterPreference::Adapter(luid) => Some((luid, false)),
        AdapterPreference::Video(luid) => Some((luid, true)),
    }
}

/// Whether a device on the card `luid`, made with video support or not
/// (`video`), is the one `asked` would make: the same card, made the same
/// way. "The default card", "the first NVIDIA card" and "the card with this
/// identifier" are often one card, and a device costs video memory before
/// its first texture (ADR-0475).
fn same_card(asked: (i64, bool), luid: i64, video: bool) -> bool {
    asked == (luid, video)
}

impl D3d11Device {
    /// Create a device on the adapter `preference` selects.
    ///
    /// The device supports BGRA (WGC needs it), runs at feature level 11_1
    /// or 11_0, and has multithread protection on.
    #[track_caller]
    pub fn create(preference: AdapterPreference) -> Result<Arc<Self>, GpuError> {
        let maker = std::panic::Location::caller();
        super::inventory::watch();
        let (adapter, driver) = adapter_and_driver(preference)?;
        let flags = device_flags(preference, without_driver_threads());
        let levels = DEVICE_LEVELS;
        let mut device = None;
        let mut context = None;
        let mut feature_level = D3D_FEATURE_LEVEL::default();
        // SAFETY: every out-parameter points to a local that outlives the
        // call; `levels` is a valid array; the adapter, when given, is a
        // live DXGI adapter and the driver type is UNKNOWN as required.
        unsafe {
            D3D11CreateDevice(
                adapter.as_ref(),
                driver,
                HMODULE::default(),
                flags,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&raw mut device),
                Some(&raw mut feature_level),
                Some(&raw mut context),
            )
        }
        .map_err(|e| api("D3D11CreateDevice", &e))?;
        let device: ID3D11Device = device.ok_or_else(|| missing("D3D11CreateDevice device"))?;
        let context: ID3D11DeviceContext =
            context.ok_or_else(|| missing("D3D11CreateDevice context"))?;

        // ID3D11Multithread is obtained from the immediate context;
        // protection is off by default.
        let multithread: ID3D11Multithread = context
            .cast()
            .map_err(|e| api("QueryInterface(ID3D11Multithread)", &e))?;
        // SAFETY: `multithread` belongs to the context just created, which
        // no other thread can reach yet.
        let _previous = unsafe { multithread.SetMultithreadProtected(true) };

        let dxgi: IDXGIDevice = device
            .cast()
            .map_err(|e| api("QueryInterface(IDXGIDevice)", &e))?;
        // SAFETY: `dxgi` is the DXGI view of the live device.
        let adapter =
            unsafe { dxgi.GetAdapter() }.map_err(|e| api("IDXGIDevice::GetAdapter", &e))?;
        let adapter: IDXGIAdapter1 = adapter
            .cast()
            .map_err(|e| api("QueryInterface(IDXGIAdapter1)", &e))?;
        let adapter = AdapterInfo::from_adapter(&adapter)?;

        let created = Arc::new(Self {
            id: DeviceId::next(),
            device,
            context: ImmediateContext::new(context, multithread),
            adapter,
            feature_level,
            transfers: TransferCounters::new(),
            spare: Spare::new(),
            video: matches!(preference, AdapterPreference::Video(_)),
        });
        super::inventory::note_device(created.id, maker);
        tracing::info!(device = ?created, "Direct3D 11 device created");
        Ok(created)
    }

    /// The device this process shares on the adapter `preference` selects,
    /// made when nothing holds one or when the one held was lost.
    ///
    /// A device costs memory and a pool of driver threads whatever is done
    /// with it, and textures cannot be drawn on another one: the previews,
    /// their captures and what is recorded use this one (ADR-0355,
    /// ADR-0475). Two preferences that name the same card, made the same
    /// way, give the same device. Nothing is kept once its last user drops
    /// it. [`create`](Self::create) makes a device of one's own.
    #[track_caller]
    pub fn shared(preference: AdapterPreference) -> Result<Arc<Self>, GpuError> {
        // Held while a device is made: two users starting together share it.
        let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
        shared.retain(|(_, device)| device.strong_count() > 0);
        if let Some(device) = held(&shared, preference) {
            return Ok(device);
        }
        let device = Self::create(preference)?;
        shared.retain(|(on, _)| *on != preference);
        shared.push((preference, Arc::downgrade(&device)));
        Ok(device)
    }

    /// The device [`shared`](Self::shared) would give, when someone holds
    /// one that works. Never makes one.
    #[must_use]
    pub fn shared_now(preference: AdapterPreference) -> Option<Arc<Self>> {
        held(
            &SHARED.lock().unwrap_or_else(PoisonError::into_inner),
            preference,
        )
    }

    /// This device's process-unique identity.
    #[must_use]
    pub fn id(&self) -> DeviceId {
        self.id
    }

    /// The adapter the device runs on.
    #[must_use]
    pub fn adapter(&self) -> &AdapterInfo {
        &self.adapter
    }

    /// `(major, minor)` feature level, `(11, 1)` or `(11, 0)`.
    #[must_use]
    pub fn feature_level(&self) -> (u32, u32) {
        split_level(self.feature_level)
    }

    /// Copies, uploads and readbacks this device has run so far through
    /// `openrecord-gpu` (ADR-0128). Take two snapshots and
    /// [`since`](TransferStats::since) for the transfers of a run.
    #[must_use]
    pub fn transfers(&self) -> TransferStats {
        self.transfers.snapshot()
    }

    /// The counters behind [`transfers`](Self::transfers), for code outside
    /// this crate that moves data on this device by its own means.
    #[must_use]
    pub fn transfer_counters(&self) -> &TransferCounters {
        &self.transfers
    }

    /// The free-threaded device, for creating resources.
    ///
    /// Never take its immediate context (`GetImmediateContext`): every use
    /// of the context must go through [`lock_context`](Self::lock_context).
    #[must_use]
    pub fn device(&self) -> &ID3D11Device {
        &self.device
    }

    /// Exclusive use of the immediate context until the guard drops.
    ///
    /// Blocks while another thread holds it. The guard is not reentrant:
    /// a thread holding one must not ask for another.
    #[must_use]
    pub fn lock_context(&self) -> ContextGuard<'_> {
        let context = self.context.lock(self);
        if self.spare.take_settled() {
            // Some 2 to 4 ms, once per change (ADR-0441). Nothing is bound
            // between two guards that the next one counts on.
            self.trim_under(&context);
        }
        context
    }

    /// Textures of this device were let go of: once nothing changes for
    /// [`SETTLED_AFTER`], the driver is asked for their memory by whoever
    /// next takes the context.
    pub(crate) fn let_go(&self) {
        self.spare.change();
    }

    /// The context and its multithread interface, for [`ContextGuard`].
    pub(super) fn immediate(&self) -> &ImmediateContext {
        &self.context
    }

    /// Whether `ID3D11Multithread` protection is on, as `create` sets it.
    #[must_use]
    pub fn is_multithread_protected(&self) -> bool {
        self.context.is_protected()
    }

    /// A WinRT wrapper of the device, as `Direct3D11CaptureFramePool`
    /// needs. Made on demand rather than stored: the `windows` crate gives
    /// the WinRT interface no `Send`/`Sync`, and nothing here needs to keep
    /// it.
    pub fn winrt_device(&self) -> Result<IDirect3DDevice, GpuError> {
        let dxgi: IDXGIDevice = self
            .device
            .cast()
            .map_err(|e| self.error("QueryInterface(IDXGIDevice)", &e))?;
        // SAFETY: `dxgi` is the DXGI view of this live device.
        let inspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }
            .map_err(|e| self.error("CreateDirect3D11DeviceFromDXGIDevice", &e))?;
        inspectable
            .cast()
            .map_err(|e| self.error("QueryInterface(IDirect3DDevice)", &e))
    }

    /// Have the driver give back the memory it keeps for later work, once
    /// this device has none (`IDXGIDevice3::Trim`).
    ///
    /// The context forgets everything bound to it, and the next draw has to
    /// make the driver's buffers again: call it when a pipeline ends, not
    /// between two frames.
    pub fn trim(&self) {
        self.trim_under(&self.context.lock(self));
    }

    fn trim_under(&self, context: &ContextGuard<'_>) {
        // SAFETY: the guard gives this thread the live context alone; every
        // pipeline binds all it needs before it draws.
        unsafe { context.context().ClearState() };
        context.flush();
        if let Ok(dxgi) = self.device.cast::<IDXGIDevice3>() {
            // SAFETY: `dxgi` is the DXGI view of this live device; Trim has
            // no other precondition.
            unsafe { dxgi.Trim() };
        }
    }

    /// `Ok` while the device works; [`GpuError::DeviceRemoved`] with the
    /// reason once it has been removed, hung or reset.
    pub fn removed_reason(&self) -> Result<(), GpuError> {
        // SAFETY: GetDeviceRemovedReason has no preconditions.
        unsafe { self.device.GetDeviceRemovedReason() }.map_err(|error| GpuError::DeviceRemoved {
            call: "GetDeviceRemovedReason",
            hresult: error.code().0,
        })
    }

    /// The error for `call` failing with `error` on this device. A failure
    /// whose own code does not say so is still reported as
    /// [`GpuError::DeviceRemoved`] when the device turns out to be removed.
    #[must_use]
    pub fn error(&self, call: &'static str, error: &windows::core::Error) -> GpuError {
        let mapped = api(call, error);
        if mapped.is_device_lost() {
            return mapped;
        }
        match self.removed_reason() {
            Err(GpuError::DeviceRemoved { hresult, .. }) => {
                GpuError::DeviceRemoved { call, hresult }
            }
            _ => mapped,
        }
    }

    /// A 2D texture of one mip level and one slice, in default usage.
    #[track_caller]
    pub fn create_texture(
        &self,
        width: u32,
        height: u32,
        format: DXGI_FORMAT,
        bind_flags: u32,
        misc_flags: u32,
    ) -> Result<ID3D11Texture2D, GpuError> {
        if width == 0 || height == 0 {
            return Err(GpuError::Invalid(format!(
                "texture size {width}x{height} is empty"
            )));
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: bind_flags,
            CPUAccessFlags: 0,
            MiscFlags: misc_flags,
        };
        self.create_texture_from_desc(&desc)
    }

    /// A 2D texture described by `desc`, without initial data.
    #[track_caller]
    pub fn create_texture_from_desc(
        &self,
        desc: &D3D11_TEXTURE2D_DESC,
    ) -> Result<ID3D11Texture2D, GpuError> {
        let mut texture = None;
        // SAFETY: `desc` is a valid description that outlives the call and
        // `texture` is a valid out-parameter. The device is free-threaded.
        unsafe {
            self.device
                .CreateTexture2D(desc, None, Some(&raw mut texture))
        }
        .map_err(|e| self.error("CreateTexture2D", &e))?;
        self.spare.change();
        let texture: ID3D11Texture2D = texture.ok_or_else(|| missing("CreateTexture2D texture"))?;
        super::inventory::note_here(&texture, self.id);
        Ok(texture)
    }
}

/// The adapter with the locally unique identifier `luid`.
fn find_adapter(luid: i64) -> Result<IDXGIAdapter, GpuError> {
    for adapter in dxgi_adapters()? {
        if AdapterInfo::from_adapter(&adapter)?.luid == luid {
            return adapter
                .cast()
                .map_err(|e| api("QueryInterface(IDXGIAdapter)", &e));
        }
    }
    Err(GpuError::NoAdapter(
        "the graphics adapter asked for is gone".into(),
    ))
}

/// The first hardware adapter of `vendor`.
fn find_vendor_adapter(vendor: u32) -> Result<IDXGIAdapter, GpuError> {
    let mut seen = Vec::new();
    for adapter in dxgi_adapters()? {
        let info = AdapterInfo::from_adapter(&adapter)?;
        if info.vendor_id == vendor && !info.software {
            return adapter
                .cast()
                .map_err(|e| api("QueryInterface(IDXGIAdapter)", &e));
        }
        seen.push(format!("{} ({:#06x})", info.description, info.vendor_id));
    }
    Err(GpuError::NoAdapter(format!(
        "no hardware adapter of vendor {vendor:#06x}; found: {}",
        if seen.is_empty() {
            "none".into()
        } else {
            seen.join(", ")
        }
    )))
}

/// `error` from `call`, classified by its own code only.
pub(crate) fn api(call: &'static str, error: &windows::core::Error) -> GpuError {
    GpuError::from_hresult(call, error.code().0, error.message())
}

fn missing(what: &str) -> GpuError {
    GpuError::Invalid(format!("{what} was not returned"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_settles_once_and_a_later_one_puts_it_back() {
        let mut spare = Spare::new();
        spare.since -= Duration::from_secs(1);
        assert!(!spare.take_settled(), "nothing was made");
        spare.change();
        assert!(!spare.take_settled(), "it just changed");
        spare.since -= SETTLED_AFTER;
        assert!(spare.take_settled());
        assert!(!spare.take_settled(), "told once");
        spare.change();
        spare.since -= SETTLED_AFTER / 2;
        spare.change();
        spare.since -= SETTLED_AFTER / 2;
        assert!(!spare.take_settled(), "it changed again meanwhile");
    }

    #[test]
    fn the_drivers_threads_are_left_out_only_when_asked() {
        let alone = D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
        for preference in [AdapterPreference::Default, AdapterPreference::Video(7)] {
            let usual = device_flags(preference, false);
            assert!(!usual.contains(alone));
            assert_eq!(device_flags(preference, true), usual | alone);
        }
        let video = D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
        assert!(device_flags(AdapterPreference::Video(7), false).contains(video));
        assert!(!device_flags(AdapterPreference::Default, false).contains(video));
        // A device of each kind is still made.
        D3d11Device::create(AdapterPreference::Warp).unwrap();
    }

    #[test]
    fn a_card_asked_for_under_two_names_is_shared_once() {
        assert!(same_card((7, false), 7, false));
        assert!(!same_card((7, false), 8, false), "another card");
        assert!(!same_card((7, true), 7, false), "made another way");
        assert_eq!(card_of(AdapterPreference::Adapter(7)), Some((7, false)));
        assert_eq!(card_of(AdapterPreference::Video(7)), Some((7, true)));
        assert_eq!(card_of(AdapterPreference::Warp), None);

        // On a computer with a graphics card: the default one, by its name.
        let Ok(default) = D3d11Device::shared(AdapterPreference::Default) else {
            println!("SKIPPED: no default Direct3D 11 device");
            return;
        };
        let luid = default.adapter().luid;
        if card_of(AdapterPreference::Default) != Some((luid, false)) {
            println!("SKIPPED: the default device is not on the first adapter listed");
            return;
        }
        let named = D3d11Device::shared(AdapterPreference::Adapter(luid)).expect("the same card");
        assert_eq!(named.id(), default.id());
        // A device made for video is another one. A software adapter (a
        // virtual machine, the Basic Render Driver) makes none.
        match D3d11Device::shared(AdapterPreference::Video(luid)) {
            Ok(video) => assert_ne!(video.id(), default.id()),
            Err(error) => println!("nothing checked for video on this adapter: {error}"),
        }
        drop(default);
        let again = D3d11Device::shared(AdapterPreference::Default).expect("still held");
        assert_eq!(again.id(), named.id());
    }

    #[test]
    fn a_shared_device_is_one_until_its_last_user_lets_go() {
        // No other test of this process shares one.
        assert!(D3d11Device::shared_now(AdapterPreference::Warp).is_none());
        let first = D3d11Device::shared(AdapterPreference::Warp).expect("WARP");
        let id = first.id();
        let second = D3d11Device::shared(AdapterPreference::Warp).expect("WARP");
        assert_eq!(second.id(), id);
        let own = D3d11Device::create(AdapterPreference::Warp).expect("WARP");
        assert_ne!(own.id(), id, "a device of its own stays its own");
        drop(first);
        let third = D3d11Device::shared(AdapterPreference::Warp).expect("WARP");
        assert_eq!(third.id(), id);
        let now = D3d11Device::shared_now(AdapterPreference::Warp);
        assert_eq!(now.map(|device| device.id()), Some(id));
        drop((second, third));
        assert!(D3d11Device::shared_now(AdapterPreference::Warp).is_none());
        let after = D3d11Device::shared(AdapterPreference::Warp).expect("WARP");
        assert_ne!(after.id(), id, "nothing is kept once unused");
    }

    #[test]
    fn feature_levels_split_into_major_and_minor() {
        assert_eq!(split_level(D3D_FEATURE_LEVEL_11_1), (11, 1));
        assert_eq!(split_level(D3D_FEATURE_LEVEL_11_0), (11, 0));
    }

    /// The software adapter DXGI lists is WARP: no hardware is opened.
    #[test]
    fn an_adapter_is_opened_by_its_identifier_with_video_support() {
        let adapters = enumerate_adapters().expect("DXGI lists the adapters");
        let Some(warp) = adapters.iter().find(|adapter| adapter.software) else {
            println!("SKIPPED: DXGI lists no software adapter");
            return;
        };
        match D3d11Device::create(AdapterPreference::Video(warp.luid)) {
            Ok(device) => {
                assert_eq!(device.adapter().luid, warp.luid);
                assert!(device.is_multithread_protected());
            }
            // WARP drives no video codec before Windows 11 24H2.
            Err(error) => println!("WARP takes no video support here: {error}"),
        }
        let gone = D3d11Device::create(AdapterPreference::Video(i64::MAX));
        assert!(matches!(gone, Err(GpuError::NoAdapter(_))), "{gone:?}");
    }

    /// WARP by its identifier, as a graphics card the user chose is opened.
    #[test]
    fn an_adapter_is_opened_by_its_identifier_and_a_missing_one_is_said() {
        let listed = enumerate_adapters().expect("DXGI lists its adapters");
        let Some(warp) = listed.iter().find(|adapter| adapter.software) else {
            println!("SKIPPED: DXGI lists no software adapter");
            return;
        };
        let device = D3d11Device::create(AdapterPreference::Adapter(warp.luid)).expect("WARP");
        assert_eq!(device.adapter().luid, warp.luid);
        let gone = D3d11Device::create(AdapterPreference::Adapter(i64::MAX));
        assert!(matches!(gone, Err(GpuError::NoAdapter(_))), "{gone:?}");
    }

    /// WARP only: the probe must never open the hardware adapter in tests.
    #[test]
    fn probing_warp_reports_the_level_a_warp_device_gets() {
        let probed = probe_feature_level(AdapterPreference::Warp).expect("WARP ships with Windows");
        let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP device");
        assert_eq!(probed, device.feature_level());
        assert!(probed >= (11, 0), "{probed:?}");
    }
}
