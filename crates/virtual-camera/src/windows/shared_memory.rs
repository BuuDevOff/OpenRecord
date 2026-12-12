//! The frame ring's shared memory, seen from the app.
//!
//! The camera media source creates the ring inside Session 0, because
//! only Session 0 or privileged processes may create `Global\` file
//! mappings; the app only opens it (`OpenFileMappingW` needs no special
//! privilege). The one `unsafe` step of the ring path is turning the
//! mapped view into `&[AtomicU64]`, in [`RingMapping::as_ref`].

use std::sync::atomic::AtomicU64;

use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, HANDLE};
use windows::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, VirtualQuery, FILE_MAP_READ, FILE_MAP_WRITE,
    MEMORY_BASIC_INFORMATION, MEMORY_MAPPED_VIEW_ADDRESS,
};

use crate::shared::ring::Layout;

/// A mapped view of a frame ring.
#[derive(Debug)]
pub struct RingMapping {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    words: usize,
}

// SAFETY: the handle and the view belong to this value alone and are
// released once, in Drop; the view is only accessed as atomics, so it may
// be shared between threads like the `AtomicU64`s it holds.
unsafe impl Send for RingMapping {}
// SAFETY: see Send: shared access goes through atomics only.
unsafe impl Sync for RingMapping {}

impl RingMapping {
    /// Open the ring `name` for reading and writing and map `layout`'s
    /// size of it. `Ok(None)` when no ring of that name exists (no
    /// consumer has started the camera yet).
    pub fn open(name: &str, layout: &Layout) -> Result<Option<Self>, String> {
        let access = FILE_MAP_READ.0 | FILE_MAP_WRITE.0;
        // SAFETY: the name is a valid HSTRING alive for the call.
        let handle = match unsafe { OpenFileMappingW(access, false, &HSTRING::from(name)) } {
            Ok(handle) => handle,
            Err(error) if error.code() == ERROR_FILE_NOT_FOUND.to_hresult() => return Ok(None),
            Err(error) => return Err(format!("cannot open the frame ring: {error}")),
        };
        Self::map(handle, layout).map(Some)
    }

    /// Map `layout`'s size of the section `handle`, taking ownership of it.
    fn map(handle: HANDLE, layout: &Layout) -> Result<Self, String> {
        let bytes = layout.total_bytes();
        // SAFETY: `handle` is an open section handle with read and write
        // access. Mapping more than the section holds fails, which is the
        // first size check.
        let view = unsafe { MapViewOfFile(handle, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, bytes) };
        // From here on, Drop releases the handle and the view.
        let mapping = Self {
            handle,
            view,
            words: bytes / 8,
        };
        if view.Value.is_null() {
            return Err(format!(
                "cannot map the frame ring: {}",
                windows::core::Error::from_thread()
            ));
        }
        let mut info = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: `info` is a valid out-parameter of the size passed.
        let written = unsafe {
            VirtualQuery(
                Some(view.Value.cast_const()),
                &raw mut info,
                std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if written == 0 || info.RegionSize < bytes || view.Value.align_offset(8) != 0 {
            return Err("the frame ring is smaller than expected".into());
        }
        Ok(mapping)
    }

    /// Create a page-file backed section named `name` and map it. Test
    /// rings only: production rings are created by the media source.
    #[cfg(test)]
    pub(crate) fn create_for_test(name: &str, layout: &Layout) -> Result<Self, String> {
        use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
        use windows::Win32::System::Memory::{CreateFileMappingW, PAGE_READWRITE};

        let size = u64::try_from(layout.total_bytes()).map_err(|e| e.to_string())?;
        let high = u32::try_from(size >> 32).map_err(|e| e.to_string())?;
        let low = u32::try_from(size & 0xFFFF_FFFF).map_err(|e| e.to_string())?;
        // SAFETY: INVALID_HANDLE_VALUE asks for a page-file backed section
        // with the default security of the caller; the name is alive.
        let handle = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                high,
                low,
                &HSTRING::from(name),
            )
        }
        .map_err(|error| error.to_string())?;
        Self::map(handle, layout)
    }
}

impl AsRef<[AtomicU64]> for RingMapping {
    fn as_ref(&self) -> &[AtomicU64] {
        // SAFETY: `view` maps `words * 8` bytes (requested size, checked
        // with VirtualQuery) of committed shared memory, page aligned (so
        // aligned for u64), and stays mapped until Drop, which needs
        // `&mut self` and so cannot run while this borrow lives.
        // AtomicU64 has the layout of u64, and every access in either
        // process goes through atomic operations, so concurrent changes by
        // the other process are not data races.
        unsafe { std::slice::from_raw_parts(self.view.Value.cast::<AtomicU64>(), self.words) }
    }
}

impl Drop for RingMapping {
    fn drop(&mut self) {
        if !self.view.Value.is_null() {
            // SAFETY: the view was mapped by `map` and is unmapped once.
            let _ = unsafe { UnmapViewOfFile(self.view) };
        }
        // SAFETY: the handle is owned by this value and closed once.
        let _ = unsafe { CloseHandle(self.handle) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::formats::{Fourcc, MediaFormat};
    use crate::shared::ids::TEST_RING_PREFIX;
    use crate::shared::ring::{ReadOutcome, RingReader, RingWriter};

    fn test_name(tag: &str) -> String {
        format!("{TEST_RING_PREFIX}{tag}.{}", std::process::id())
    }

    #[test]
    fn a_missing_ring_is_not_an_error() {
        let layout = Layout::for_max_frame(4096).unwrap();
        assert!(RingMapping::open(&test_name("missing"), &layout)
            .unwrap()
            .is_none());
    }

    #[test]
    fn the_writer_sees_the_readers_ring_through_two_mappings() {
        let format = MediaFormat::new(64, 32, Fourcc::Nv12, 30, 1);
        let layout = Layout::for_max_frame(format.frame_len().unwrap()).unwrap();
        let name = test_name("mapping");
        let created = RingMapping::create_for_test(&name, &layout).unwrap();
        let reader = RingReader::create(&created, layout).unwrap();

        let opened = RingMapping::open(&name, &layout).unwrap().expect("ring");
        let writer = RingWriter::attach(opened, layout).unwrap();
        let frame: Vec<u8> = (0..format.frame_len().unwrap())
            .map(|i| u8::try_from(i % 251).unwrap())
            .collect();
        writer.publish(&format, &frame, 5).unwrap();

        let mut out = vec![0u8; frame.len()];
        assert_eq!(
            reader.read_latest(&format, &mut out),
            ReadOutcome::Frame {
                seq: 1,
                timestamp: 5
            }
        );
        assert_eq!(out, frame);
    }

    #[test]
    fn a_ring_smaller_than_the_layout_is_refused() {
        let small = Layout::for_max_frame(4096).unwrap();
        let large = Layout::for_max_frame(64 * 4096).unwrap();
        let name = test_name("small");
        let _created = RingMapping::create_for_test(&name, &small).unwrap();
        assert!(RingMapping::open(&name, &large).is_err());
        assert!(RingMapping::open(&name, &small).unwrap().is_some());
    }
}
