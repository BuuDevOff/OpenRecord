//! The Vulkan or Metal device shared by the stages of a pipeline.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use pollster::block_on;

use super::passes::Passes;
use crate::{DeviceFactory, DeviceHealth, GpuError, TransferCounters, TransferStats};

/// Which adapter [`WgpuDevice::create`] opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AdapterPreference {
    /// The first graphics card the system lists. Software adapters are
    /// skipped: with nothing else there is none.
    Default,
    /// The adapter with this identifier ([`AdapterInfo::id`]): the graphics
    /// card the user chose.
    Adapter(i64),
    /// A software adapter, such as Mesa's lavapipe. For tests, and for a
    /// computer without a graphics card. macOS has none.
    Software,
}

/// Process-unique identity of a [`WgpuDevice`]. Every uploaded texture
/// records the identity of the device that made it.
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
        write!(f, "wgpu#{}", self.0)
    }
}

/// What the graphics layer reports about an adapter. Unlike DXGI it does
/// not tell the video memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterInfo {
    /// Adapter name, such as "AMD Radeon RX 7800 XT (RADV NAVI32)".
    pub description: String,
    /// PCI vendor id; 0 on Metal, which does not tell it.
    pub vendor_id: u32,
    /// PCI device id; 0 on Metal.
    pub device_id: u32,
    /// Identifier of the adapter, the same from one launch to the next while
    /// the card stays in its slot. Two identical cards whose slots the
    /// system does not tell are told apart by their order.
    pub id: i64,
    /// Name and version of the driver, as it words them. Empty when it does
    /// not say.
    pub driver: String,
    /// The graphics API it is reached through: "vulkan" or "metal".
    pub api: &'static str,
    /// Whether it draws on the processor (lavapipe).
    pub software: bool,
}

/// The adapters of `instance` with what is known of them, in the system's
/// order.
fn adapters(instance: &wgpu::Instance) -> Vec<(AdapterInfo, wgpu::Adapter)> {
    let mut listed: Vec<(AdapterInfo, wgpu::Adapter)> = Vec::new();
    for adapter in block_on(instance.enumerate_adapters(wgpu::Backends::all())) {
        let told = adapter.get_info();
        // The slot, when known, tells identical cards apart; else how many
        // were listed before.
        let mut twin = 0;
        let id = loop {
            let id = identifier(&told, twin);
            if !listed.iter().any(|(info, _)| info.id == id) {
                break id;
            }
            twin += 1;
        };
        let info = AdapterInfo {
            description: told.name,
            vendor_id: told.vendor,
            device_id: told.device,
            id,
            driver: format!("{} {}", told.driver, told.driver_info)
                .trim()
                .to_owned(),
            api: told.backend.to_str(),
            software: told.device_type == wgpu::DeviceType::Cpu,
        };
        listed.push((info, adapter));
    }
    listed
}

/// FNV-1a over what names a card, kept positive.
fn identifier(told: &wgpu::AdapterInfo, twin: u32) -> i64 {
    let words = [told.vendor, told.device, twin];
    let bytes = words
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .chain(told.name.bytes())
        .chain([0])
        .chain(told.device_pci_bus_id.bytes());
    let hash = bytes.fold(0xCBF2_9CE4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3)
    });
    (hash >> 1).cast_signed()
}

/// The connection to the graphics APIs of the system, one for the process.
/// Making it opens the Vulkan loader; without one, it lists no adapter.
/// Dropping one unloads the drivers, and the thread that lists adapters
/// must not do that while another opens a device.
fn instance() -> &'static wgpu::Instance {
    static INSTANCE: OnceLock<wgpu::Instance> = OnceLock::new();
    INSTANCE.get_or_init(connect)
}

fn connect() -> wgpu::Instance {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::VULKAN | wgpu::Backends::METAL;
    // No validation layer, in debug builds either: a computer that has them
    // would draw many times slower.
    descriptor.flags = wgpu::InstanceFlags::empty();
    wgpu::Instance::new(descriptor)
}

/// Every adapter Vulkan or Metal lists, in its order, software ones
/// included. Empty when the system has neither.
#[must_use]
pub fn enumerate_adapters() -> Vec<AdapterInfo> {
    adapters(instance())
        .into_iter()
        .map(|(info, _)| info)
        .collect()
}

/// The adapter `preference` names.
fn pick(preference: AdapterPreference) -> Result<(AdapterInfo, wgpu::Adapter), GpuError> {
    let listed = adapters(instance());
    let none = listed.is_empty();
    listed
        .into_iter()
        .find(|(info, _)| match preference {
            AdapterPreference::Default => !info.software,
            AdapterPreference::Adapter(id) => info.id == id,
            AdapterPreference::Software => info.software,
        })
        .ok_or_else(|| {
            GpuError::NoAdapter(match preference {
                _ if none => "the system lists no graphics adapter (is a driver installed?)".into(),
                AdapterPreference::Default => {
                    "the system lists no graphics card, only a software adapter".into()
                }
                AdapterPreference::Adapter(_) => "the graphics adapter asked for is gone".into(),
                AdapterPreference::Software => "the system has no software adapter".into(),
            })
        })
}

/// The largest side of a source, as on Direct3D 11.
const MAX_TEXTURE_SIDE: u32 = 16_384;

/// What the passes ask of `adapter`: little, but buffers as large as it
/// takes, since a canvas is one.
fn limits(adapter: &wgpu::Adapter) -> wgpu::Limits {
    let most = adapter.limits();
    let mut limits = wgpu::Limits::downlevel_defaults();
    limits.max_texture_dimension_2d = most.max_texture_dimension_2d.min(MAX_TEXTURE_SIDE);
    limits.max_buffer_size = most.max_buffer_size;
    limits.max_storage_buffer_binding_size = most.max_storage_buffer_binding_size;
    limits
}

/// One Vulkan or Metal device, shared as `Arc<WgpuDevice>` by the engines
/// that draw with it. Free-threaded: engines of several threads may use it
/// at once.
pub struct WgpuDevice {
    id: DeviceId,
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter: AdapterInfo,
    /// Why the device was lost, once it was.
    lost: Arc<OnceLock<String>>,
    transfers: TransferCounters,
    /// The compiled passes, made by the first engine.
    passes: OnceLock<Passes>,
}

impl fmt::Debug for WgpuDevice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WgpuDevice")
            .field("id", &self.id)
            .field("adapter", &self.adapter.description)
            .field("api", &self.adapter.api)
            .field("driver", &self.adapter.driver)
            .finish_non_exhaustive()
    }
}

type Shared = (AdapterPreference, Weak<WgpuDevice>);

/// The devices shared, each as long as someone holds it.
static SHARED: Mutex<Vec<Shared>> = Mutex::new(Vec::new());

/// The device of `shared` on the adapter `preference` selects, when it is
/// held and was not lost.
fn held(shared: &[Shared], preference: AdapterPreference) -> Option<Arc<WgpuDevice>> {
    shared
        .iter()
        .filter(|(on, _)| *on == preference)
        .filter_map(|(_, device)| device.upgrade())
        .find(|device| device.removed_reason().is_ok())
}

impl WgpuDevice {
    /// Create a device on the adapter `preference` selects.
    ///
    /// # Errors
    ///
    /// [`GpuError::NoAdapter`] when there is none, as on a computer without
    /// a Vulkan driver; [`GpuError::Backend`] when the driver refuses.
    pub fn create(preference: AdapterPreference) -> Result<Arc<Self>, GpuError> {
        let (info, adapter) = pick(preference)?;
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("Open Record"),
            // To tell what an effect of a plugin costs, where the card can.
            required_features: adapter.features() & wgpu::Features::TIMESTAMP_QUERY,
            required_limits: limits(&adapter),
            // Small blocks: a pipeline makes a handful of buffers.
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..wgpu::DeviceDescriptor::default()
        }))
        .map_err(|error| GpuError::Backend {
            call: "making the device",
            message: error.to_string(),
        })?;
        let lost = Arc::new(OnceLock::new());
        let reason = Arc::clone(&lost);
        device.set_device_lost_callback(move |why, message| {
            // Only the first reason counts.
            let _ = reason.set(if message.is_empty() {
                format!("{why:?}")
            } else {
                message
            });
        });
        // By default an error outside `checked` ends the process.
        device.on_uncaptured_error(Arc::new(|error: wgpu::Error| {
            tracing::error!(%error, "a graphics call failed");
        }));
        let created = Arc::new(Self {
            id: DeviceId::next(),
            device,
            queue,
            adapter: info,
            lost,
            transfers: TransferCounters::new(),
            passes: OnceLock::new(),
        });
        tracing::info!(device = ?created, "graphics device created");
        Ok(created)
    }

    /// The device this process shares on the adapter `preference` selects,
    /// made when nothing holds one or when the one held was lost. Nothing is
    /// kept once its last user drops it. A pipeline that must not wait for
    /// the previews' work makes its own with [`create`](Self::create).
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

    /// Uploads and readbacks this device has run so far (ADR-0128). Take two
    /// snapshots and [`since`](TransferStats::since) for those of a run.
    #[must_use]
    pub fn transfers(&self) -> TransferStats {
        self.transfers.snapshot()
    }

    /// Give back the memory of the work that finished, once a pipeline
    /// ends. The memory of an engine is given back when it is dropped.
    pub fn trim(&self) {
        // A lost device has nothing to give back.
        let _ = self.device.poll(wgpu::PollType::Poll);
    }

    /// `Ok` while the device works; [`GpuError::DeviceLost`] with the
    /// driver's reason once it was lost.
    pub fn removed_reason(&self) -> Result<(), GpuError> {
        self.lost_during("a check of the device")
    }

    /// End the device now, as a driver that resets does: for the tests of
    /// what follows a loss.
    pub fn destroy(&self) {
        self.device.destroy();
        self.trim();
    }

    /// [`GpuError::DeviceLost`] during `call` once the device was lost.
    pub(super) fn lost_during(&self, call: &'static str) -> Result<(), GpuError> {
        match self.lost.get() {
            None => Ok(()),
            Some(reason) => Err(GpuError::DeviceLost {
                call,
                reason: reason.clone(),
            }),
        }
    }

    pub(super) fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub(super) fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub(super) fn transfer_counters(&self) -> &TransferCounters {
        &self.transfers
    }

    /// The compiled passes, compiled now if no engine did.
    pub(super) fn passes(&self) -> Result<&Passes, GpuError> {
        if self.passes.get().is_none() {
            let passes = self.checked("compiling the shaders", || Passes::new(&self.device))?;
            // Another thread may have been first: its passes serve as well.
            let _ = self.passes.set(passes);
        }
        self.passes
            .get()
            .ok_or_else(|| GpuError::Invalid("the shaders were not kept".into()))
    }

    /// Run `work`, whose graphics calls report their errors aside, and
    /// return the first one as the error of `call`.
    pub(super) fn checked<T>(
        &self,
        call: &'static str,
        work: impl FnOnce() -> T,
    ) -> Result<T, GpuError> {
        self.lost_during(call)?;
        // Scopes belong to the calling thread: other engines of the device
        // do not see each other's errors.
        let scopes = [
            wgpu::ErrorFilter::Internal,
            wgpu::ErrorFilter::OutOfMemory,
            wgpu::ErrorFilter::Validation,
        ]
        .map(|filter| self.device.push_error_scope(filter));
        let done = work();
        // Popped in the reverse order, as they must be.
        let mut error = None;
        for scope in scopes.into_iter().rev() {
            error = error.or(block_on(scope.pop()));
        }
        self.lost_during(call)?;
        match error {
            None => Ok(done),
            Some(error) => Err(GpuError::Backend {
                call,
                message: error.to_string(),
            }),
        }
    }
}

/// Why the device was lost.
impl DeviceHealth for WgpuDevice {
    fn check_health(&self) -> Result<(), GpuError> {
        self.removed_reason()
    }
}

/// Makes a [`WgpuDevice`] on the adapter a preference picks.
#[derive(Debug, Clone, Copy)]
pub struct WgpuDeviceFactory {
    /// Which adapter.
    pub preference: AdapterPreference,
}

impl DeviceFactory for WgpuDeviceFactory {
    type Device = Arc<WgpuDevice>;

    fn create(&mut self) -> Result<Self::Device, GpuError> {
        WgpuDevice::create(self.preference)
    }
}
