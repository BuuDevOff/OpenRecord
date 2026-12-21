//! The DXGI side of a duplication: find the output by its GDI device name,
//! create a Direct3D 11 device on the adapter that drives it, duplicate it,
//! and copy each new desktop image to the CPU through a staging texture.
//!
//! Every object here is created and used on the session's capture thread.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_gpu::is_device_lost_code;
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};
use tracing::warn;
use windows::core::Interface;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_MODE_ROTATION, DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput, IDXGIOutput1,
    IDXGIOutputDuplication, IDXGIResource, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_NOT_FOUND,
    DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
};
use windows::Win32::System::Performance::QueryPerformanceFrequency;

use super::pump::{AcquireError, Acquired, Duplicator, ReopenError};
use super::DuplicationStats;
use crate::windows::qpc_nanos;

/// One live duplication and the device it copies frames with.
struct Duplication {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    output: IDXGIOutputDuplication,
    staging: Option<(ID3D11Texture2D, D3D11_TEXTURE2D_DESC)>,
}

/// The [`Duplicator`] of one display, identified by its GDI device name.
pub(super) struct DesktopDuplicator {
    device_name: String,
    /// Media-clock nanoseconds minus QPC nanoseconds, sampled at open.
    /// Duplication stamps frames with QPC counts, so converting them to
    /// nanoseconds and adding this offset puts them on the media clock
    /// (ADR-0007), as for WGC.
    qpc_offset_nanos: i64,
    qpc_frequency: i64,
    /// The previous frame's time; at first, the open time. The first image
    /// of a new duplication may carry the time the desktop last changed,
    /// long before the session existed: it is stamped at the open time.
    last_pts: i64,
    stats: Arc<DuplicationStats>,
    current: Option<Duplication>,
    warned_rotation: bool,
}

impl DesktopDuplicator {
    pub(super) fn new(
        device_name: String,
        qpc_offset_nanos: i64,
        stats: Arc<DuplicationStats>,
    ) -> Self {
        let mut frequency = 0_i64;
        // SAFETY: the pointer is valid for writes; the call cannot fail on
        // Windows XP and later.
        let _ = unsafe { QueryPerformanceFrequency(&raw mut frequency) };
        Self {
            device_name,
            qpc_offset_nanos,
            qpc_frequency: frequency.max(1),
            last_pts: qpc_nanos().saturating_add(qpc_offset_nanos),
            stats,
            current: None,
            warned_rotation: false,
        }
    }

    /// The media-clock time of a QPC count, never earlier than the previous
    /// frame's.
    fn pts(&mut self, qpc_counts: i64) -> Timestamp {
        let nanos = i128::from(qpc_counts) * 1_000_000_000 / i128::from(self.qpc_frequency);
        let nanos = i64::try_from(nanos)
            .unwrap_or(i64::MAX)
            .saturating_add(self.qpc_offset_nanos)
            .max(self.last_pts);
        self.last_pts = nanos;
        Timestamp::from_nanos(nanos)
    }

    /// Copy the acquired desktop image into CPU memory.
    fn read(
        &mut self,
        info: &DXGI_OUTDUPL_FRAME_INFO,
        resource: Option<IDXGIResource>,
    ) -> Result<Acquired, AcquireError> {
        // A zero present time means only the pointer changed: the desktop
        // image is the previous one.
        if info.LastPresentTime == 0 {
            self.stats.pointer_only.fetch_add(1, Ordering::Relaxed);
            return Ok(Acquired::NoNewFrame);
        }
        let pts = self.pts(info.LastPresentTime);
        let Some(current) = self.current.as_mut() else {
            return Err(AcquireError::AccessLost);
        };
        let texture: ID3D11Texture2D = resource
            .ok_or_else(|| AcquireError::Failed("no desktop image with a new frame".into()))?
            .cast()
            .map_err(|error| classify(&error))?;
        let started = Instant::now();
        let image = current.copy(&texture).map_err(|error| classify(&error))?;
        self.stats
            .record_readback(started.elapsed(), image.data.len() as u64);
        Ok(Acquired::Frame(VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: image.width,
            height: image.height,
            stride: image.stride,
            data: image.data,
            color_space: ColorSpace::SRGB,
            pts,
        }))
    }
}

impl Duplicator for DesktopDuplicator {
    fn acquire(&mut self, timeout: Duration) -> Result<Acquired, AcquireError> {
        let Some(current) = self.current.as_ref() else {
            return Err(AcquireError::AccessLost);
        };
        let duplication = current.output.clone();
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: both out-pointers point to locals that outlive the call.
        let acquired =
            unsafe { duplication.AcquireNextFrame(millis, &raw mut info, &raw mut resource) };
        match acquired {
            Ok(()) => {}
            Err(error) if error.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                // Nothing changed on the display: no frame to release.
                self.stats.timeouts.fetch_add(1, Ordering::Relaxed);
                return Ok(Acquired::NoNewFrame);
            }
            Err(error) => return Err(classify(&error)),
        }
        self.stats.acquired.fetch_add(1, Ordering::Relaxed);
        let read = self.read(&info, resource);
        // The copy has completed (the staging map waited for it), so the
        // desktop image can go back to DWM.
        // A release that fails (the duplication was lost meanwhile) fails
        // the next acquisition too, which handles it; the frame read
        // before is still good.
        // SAFETY: a frame was acquired above and not released yet.
        let _ = unsafe { duplication.ReleaseFrame() };
        read
    }

    fn release(&mut self) {
        self.current = None;
    }

    fn reopen(&mut self) -> Result<(), ReopenError> {
        self.current = None;
        let (duplication, rotation) = Duplication::open(&self.device_name)?;
        if !is_identity(rotation) && !self.warned_rotation {
            self.warned_rotation = true;
            warn!(
                rotation = rotation.0,
                "the duplicated display is rotated; frames are delivered unrotated"
            );
        }
        self.current = Some(duplication);
        Ok(())
    }
}

fn is_identity(rotation: DXGI_MODE_ROTATION) -> bool {
    rotation == DXGI_MODE_ROTATION_IDENTITY || rotation == DXGI_MODE_ROTATION_UNSPECIFIED
}

/// Sort a DXGI or Direct3D error from acquisition or readback.
fn classify(error: &windows::core::Error) -> AcquireError {
    let code = error.code();
    if code == DXGI_ERROR_ACCESS_LOST {
        AcquireError::AccessLost
    } else if is_device_lost_code(code.0) {
        AcquireError::DeviceLost(error.to_string())
    } else {
        AcquireError::Failed(error.to_string())
    }
}

/// Sort a DXGI or Direct3D error from creating the duplication. Apart from
/// a lost device, every failure is retried: `E_ACCESSDENIED` (the secure
/// desktop is shown), `DXGI_ERROR_SESSION_DISCONNECTED`,
/// `DXGI_ERROR_NOT_CURRENTLY_AVAILABLE` (too many duplications) and
/// `DXGI_ERROR_UNSUPPORTED` during a mode change all pass.
fn classify_open(error: &windows::core::Error) -> ReopenError {
    if is_device_lost_code(error.code().0) {
        ReopenError::DeviceLost(error.to_string())
    } else {
        ReopenError::NotNow(error.to_string())
    }
}

/// The NUL-terminated device name of an output description.
fn device_name(units: &[u16]) -> String {
    let len = units
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(units.len());
    String::from_utf16_lossy(&units[..len])
}

/// The adapter and output that show the display named `name`, from a fresh
/// factory: after a mode change the old factory's lists may be stale.
fn find_output(name: &str) -> Result<(IDXGIAdapter1, IDXGIOutput), ReopenError> {
    // SAFETY: CreateDXGIFactory1 has no preconditions.
    let factory: IDXGIFactory1 =
        unsafe { CreateDXGIFactory1() }.map_err(|error| classify_open(&error))?;
    for adapter_index in 0.. {
        // SAFETY: enumeration by index; past the end it returns NOT_FOUND.
        let adapter = match unsafe { factory.EnumAdapters1(adapter_index) } {
            Ok(adapter) => adapter,
            Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(error) => return Err(classify_open(&error)),
        };
        for output_index in 0.. {
            // SAFETY: enumeration by index; past the end it returns
            // NOT_FOUND.
            let output = match unsafe { adapter.EnumOutputs(output_index) } {
                Ok(output) => output,
                Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(error) => return Err(classify_open(&error)),
            };
            // SAFETY: `output` is a valid output of `adapter`.
            let desc = unsafe { output.GetDesc() }.map_err(|error| classify_open(&error))?;
            if desc.AttachedToDesktop.as_bool() && device_name(&desc.DeviceName) == name {
                return Ok((adapter, output));
            }
        }
    }
    Err(ReopenError::OutputMissing)
}

/// A CPU copy of one desktop image.
struct CpuImage {
    width: u32,
    height: u32,
    stride: u32,
    data: Arc<[u8]>,
}

impl Duplication {
    /// Duplicate the display named `name` on a device of its own adapter,
    /// and report the output's rotation.
    fn open(name: &str) -> Result<(Self, DXGI_MODE_ROTATION), ReopenError> {
        let (adapter, output) = find_output(name)?;
        let mut device = None;
        let mut context = None;
        // SAFETY: every out-parameter points to a local Option that lives
        // for the duration of the call; an explicit adapter requires the
        // UNKNOWN driver type.
        unsafe {
            D3D11CreateDevice(
                &adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&raw mut device),
                None,
                Some(&raw mut context),
            )
        }
        .map_err(|error| classify_open(&error))?;
        let missing = || ReopenError::NotNow("Direct3D 11 returned no device".into());
        let device: ID3D11Device = device.ok_or_else(missing)?;
        let context: ID3D11DeviceContext = context.ok_or_else(missing)?;
        let output: IDXGIOutput1 = output.cast().map_err(|error| classify_open(&error))?;
        // SAFETY: `device` was created on the adapter that owns `output`, as
        // DuplicateOutput requires.
        let duplication =
            unsafe { output.DuplicateOutput(&device) }.map_err(|error| classify_open(&error))?;
        // SAFETY: `duplication` is valid; GetDesc only fills a struct.
        let desc = unsafe { duplication.GetDesc() };
        Ok((
            Self {
                device,
                context,
                output: duplication,
                staging: None,
            },
            desc.Rotation,
        ))
    }

    /// Copy `source` into a new CPU buffer that keeps the GPU row pitch.
    fn copy(&mut self, source: &ID3D11Texture2D) -> windows::core::Result<CpuImage> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: `desc` is a valid out-parameter for the description.
        unsafe { source.GetDesc(&raw mut desc) };
        let staging = self.staging_for(&desc)?;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: both textures belong to `self.device` and share size and
        // format; the staging texture is CPU-readable, so it can be mapped
        // for reading, and it is unmapped before the block ends. Only this
        // thread uses the context.
        let data = unsafe {
            self.context.CopyResource(&staging, source);
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))?;
            let len = mapped.RowPitch as usize * desc.Height as usize;
            let bytes = std::slice::from_raw_parts(mapped.pData.cast::<u8>(), len);
            let data: Arc<[u8]> = Arc::from(bytes);
            self.context.Unmap(&staging, 0);
            data
        };
        Ok(CpuImage {
            width: desc.Width,
            height: desc.Height,
            stride: mapped.RowPitch,
            data,
        })
    }

    /// The staging texture matching `source`, recreated when the size or
    /// format changes.
    fn staging_for(
        &mut self,
        source: &D3D11_TEXTURE2D_DESC,
    ) -> windows::core::Result<ID3D11Texture2D> {
        if let Some((texture, desc)) = &self.staging {
            if desc.Width == source.Width
                && desc.Height == source.Height
                && desc.Format == source.Format
            {
                return Ok(texture.clone());
            }
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: source.Width,
            Height: source.Height,
            MipLevels: 1,
            ArraySize: 1,
            Format: source.Format,
            SampleDesc: source.SampleDesc,
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0.cast_unsigned(),
            MiscFlags: 0,
        };
        let mut texture = None;
        // SAFETY: `desc` describes a valid staging texture and `texture` is
        // a valid out-parameter.
        unsafe {
            self.device
                .CreateTexture2D(&raw const desc, None, Some(&raw mut texture))?;
        }
        let texture = texture.ok_or_else(windows::core::Error::empty)?;
        self.staging = Some((texture.clone(), desc));
        Ok(texture)
    }
}

#[cfg(test)]
mod tests {
    use windows::core::HRESULT;
    use windows::Win32::Foundation::E_ACCESSDENIED;
    use windows::Win32::Graphics::Dxgi::{
        DXGI_ERROR_INVALID_CALL, DXGI_ERROR_SESSION_DISCONNECTED, DXGI_ERROR_UNSUPPORTED,
    };

    use super::*;

    fn error(code: HRESULT) -> windows::core::Error {
        windows::core::Error::from_hresult(code)
    }

    #[test]
    fn acquisition_errors_are_sorted() {
        assert!(matches!(
            classify(&error(DXGI_ERROR_ACCESS_LOST)),
            AcquireError::AccessLost
        ));
        assert!(matches!(
            classify(&error(HRESULT(openrecord_gpu::DXGI_ERROR_DEVICE_REMOVED))),
            AcquireError::DeviceLost(_)
        ));
        assert!(matches!(
            classify(&error(DXGI_ERROR_INVALID_CALL)),
            AcquireError::Failed(_)
        ));
    }

    #[test]
    fn only_a_lost_device_stops_the_duplication_from_being_recreated() {
        for code in [
            E_ACCESSDENIED,
            DXGI_ERROR_SESSION_DISCONNECTED,
            DXGI_ERROR_UNSUPPORTED,
            DXGI_ERROR_ACCESS_LOST,
        ] {
            assert!(
                matches!(classify_open(&error(code)), ReopenError::NotNow(_)),
                "{code:?}"
            );
        }
        assert!(matches!(
            classify_open(&error(HRESULT(openrecord_gpu::DXGI_ERROR_DEVICE_RESET))),
            ReopenError::DeviceLost(_)
        ));
    }

    #[test]
    fn device_names_stop_at_the_first_nul() {
        let mut units = [0_u16; 32];
        for (slot, unit) in units.iter_mut().zip(r"\\.\DISPLAY2".encode_utf16()) {
            *slot = unit;
        }
        assert_eq!(device_name(&units), r"\\.\DISPLAY2");
        assert_eq!(device_name(&[0x41, 0x42]), "AB");
    }

    /// Acquire until a desktop image arrives, or fail after ten seconds.
    fn first_frame(duplicator: &mut DesktopDuplicator) -> VideoFrame {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            match duplicator.acquire(Duration::from_millis(50)) {
                Ok(Acquired::Frame(frame)) => return frame,
                Ok(Acquired::NoNewFrame) => {}
                Err(error) => panic!("acquisition failed: {error:?}"),
            }
        }
        panic!("no desktop image in ten seconds");
    }

    /// The recovery path of `ACCESS_LOST` on the real primary display: the
    /// duplication is dropped and created again, and frames come back.
    #[test]
    #[ignore = "needs an interactive Windows desktop session; run with --ignored"]
    fn a_dropped_duplication_is_recreated_on_the_real_primary_display() {
        let primary = crate::windows::monitors::enumerate()
            .into_iter()
            .next()
            .expect("a display");
        let stats = Arc::new(DuplicationStats::default());
        let opened_at = qpc_nanos();
        let mut duplicator = DesktopDuplicator::new(primary.device_name, 0, Arc::clone(&stats));
        assert!(matches!(
            duplicator.acquire(Duration::from_millis(1)),
            Err(AcquireError::AccessLost)
        ));
        duplicator.reopen().expect("duplicate the primary display");
        let before = first_frame(&mut duplicator);
        println!(
            "first image stamped {} ns after the duplicator was created (never before it)",
            before.pts().ticks - opened_at
        );
        assert!(before.pts().ticks >= opened_at);
        for _ in 0..3 {
            duplicator.release();
            duplicator.reopen().expect("re-create the duplication");
        }
        let after = first_frame(&mut duplicator);
        for frame in [&before, &after] {
            let VideoFrame::Cpu { width, height, .. } = frame else {
                panic!("CPU frames expected");
            };
            assert_eq!((*width, *height), (primary.width, primary.height));
        }
        assert!(after.pts().ticks >= before.pts().ticks);
        println!(
            "acquired {}, timeouts {}, pointer-only {}, read {}",
            stats.acquired(),
            stats.timeouts(),
            stats.pointer_only(),
            stats.frames_read()
        );
    }

    #[test]
    fn present_times_become_non_decreasing_media_clock_times() {
        let mut duplicator =
            DesktopDuplicator::new(String::new(), 1_000, Arc::new(DuplicationStats::default()));
        duplicator.qpc_frequency = 10_000_000;
        duplicator.last_pts = 2_500;
        // Before the open time: stamped at the open time.
        assert_eq!(duplicator.pts(1).as_nanos().unwrap(), 2_500);
        assert_eq!(duplicator.pts(20).as_nanos().unwrap(), 3_000);
        assert_eq!(duplicator.pts(30).as_nanos().unwrap(), 4_000);
        // An earlier count (a pointer update stamped before the last
        // present) does not move the clock back.
        assert_eq!(duplicator.pts(10).as_nanos().unwrap(), 4_000);
    }
}
