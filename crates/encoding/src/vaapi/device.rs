//! Render nodes: which ones there are, and a libva display on one with what
//! its driver encodes.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::{c_char, c_int, c_void, CStr};
use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Arc;

use openrecord_application::ports::encoding::VideoCodec;

use super::choice::{VaAbsence, VaEntry, MAX_HEIGHT, MAX_WIDTH};
use super::library::Library;
use super::sys::{self, VAEnum};

/// Where the kernel lists graphics cards.
const DEVICES: &str = "/dev/dri";

/// The render nodes of this computer, in order.
pub fn render_nodes() -> Vec<PathBuf> {
    let mut nodes: Vec<PathBuf> = std::fs::read_dir(DEVICES)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().as_encoded_bytes().starts_with(b"renderD"))
        .map(|entry| entry.path())
        .collect();
    nodes.sort();
    nodes
}

/// A libva display, open on a render node.
#[derive(Debug)]
pub struct Display {
    /// libva.
    pub va: Arc<Library>,
    /// The display every call takes.
    pub handle: sys::VADisplay,
    node: PathBuf,
    driver: String,
    // Closed after `vaTerminate`.
    _file: File,
}

// SAFETY: libva's calls may come from any thread (`va.h`: a display is
// shared by the threads of a process, and drivers lock their own state);
// the handle is freed once, by the last owner.
unsafe impl Send for Display {}
// SAFETY: as above.
unsafe impl Sync for Display {}

/// Drops libva's messages: they name driver files, and every failure is
/// reported through its status.
unsafe extern "C" fn quiet(_: *mut c_void, _: *const c_char) {}

impl Display {
    /// Open `node` and start its driver.
    pub fn open(va: Arc<Library>, node: &Path) -> Result<Self, VaAbsence> {
        let file = File::options()
            .read(true)
            .write(true)
            .open(node)
            .map_err(|error| VaAbsence::NotOpened {
                denied: error.kind() == std::io::ErrorKind::PermissionDenied,
                reason: error.to_string(),
            })?;
        // SAFETY: an open descriptor, kept open for as long as the display.
        let handle = unsafe { (va.get_display_drm)(file.as_raw_fd()) };
        if handle.is_null() {
            return Err(VaAbsence::NoDriver {
                reason: "libva makes no display on this node".to_owned(),
            });
        }
        // From here on, dropping it frees the handle.
        let mut display = Self {
            va,
            handle,
            node: node.to_owned(),
            driver: String::new(),
            _file: file,
        };
        let (mut major, mut minor) = (0, 0);
        // SAFETY: a live display, a callback that touches nothing, and two
        // integers to write to.
        let status = unsafe {
            (display.va.set_error_callback)(handle, Some(quiet), ptr::null_mut());
            (display.va.set_info_callback)(handle, Some(quiet), ptr::null_mut());
            (display.va.initialize)(handle, &raw mut major, &raw mut minor)
        };
        if status != sys::VA_STATUS_SUCCESS {
            return Err(VaAbsence::NoDriver {
                reason: display.va.text(status),
            });
        }
        // SAFETY: an initialized display; the string belongs to the driver
        // and is copied at once.
        display.driver = unsafe {
            let vendor = (display.va.vendor)(handle);
            if vendor.is_null() {
                "unnamed driver".to_owned()
            } else {
                CStr::from_ptr(vendor).to_string_lossy().into_owned()
            }
        };
        let driver = &display.driver;
        tracing::debug!(%driver, major, minor, "a VA-API driver started");
        Ok(display)
    }

    /// What the driver encodes, H.264 first.
    pub fn entries(&self) -> Result<Vec<VaEntry>, VaAbsence> {
        let failed = |status| VaAbsence::NoDriver {
            reason: self.va.text(status),
        };
        // SAFETY: the display is initialized. The array has room for as
        // many profiles as the driver says it writes.
        let profiles = unsafe {
            list((self.va.max_profiles)(self.handle), |array, count| {
                (self.va.query_profiles)(self.handle, array, count)
            })
        }
        .map_err(failed)?;
        let mut entries = Vec::new();
        for (codec, wanted) in [
            (
                VideoCodec::H264,
                &[
                    sys::VAProfileH264High,
                    sys::VAProfileH264Main,
                    sys::VAProfileH264ConstrainedBaseline,
                ][..],
            ),
            (VideoCodec::Hevc, &[sys::VAProfileHEVCMain][..]),
        ] {
            let entry = wanted
                .iter()
                .filter(|profile| profiles.contains(profile))
                .find_map(|&profile| self.entry(codec, profile));
            entries.extend(entry);
        }
        if entries.is_empty() {
            return Err(VaAbsence::NoEncoder {
                driver: self.driver.clone(),
            });
        }
        Ok(entries)
    }

    /// `codec` in `profile`, when the driver encodes it from NV12.
    fn entry(&self, codec: VideoCodec, profile: VAEnum) -> Option<VaEntry> {
        // SAFETY: as in `entries`, for the entry points of a profile the
        // driver listed.
        let entrypoints = unsafe {
            list((self.va.max_entrypoints)(self.handle), |array, count| {
                (self.va.query_entrypoints)(self.handle, profile, array, count)
            })
        }
        .ok()?;
        let entrypoint = [sys::VAEntrypointEncSlice, sys::VAEntrypointEncSliceLP]
            .into_iter()
            .find(|entrypoint| entrypoints.contains(entrypoint))?;
        let kinds = [
            sys::VAConfigAttribRTFormat,
            sys::VAConfigAttribRateControl,
            sys::VAConfigAttribEncPackedHeaders,
            sys::VAConfigAttribEncMaxRefFrames,
            sys::VAConfigAttribMaxPictureWidth,
            sys::VAConfigAttribMaxPictureHeight,
            sys::VAConfigAttribEncQualityRange,
            sys::VAConfigAttribPredictionDirection,
            sys::VAConfigAttribEncHEVCFeatures,
            sys::VAConfigAttribEncHEVCBlockSizes,
        ];
        let mut attributes = kinds.map(|r#type| sys::VAConfigAttrib {
            r#type,
            value: sys::VA_ATTRIB_NOT_SUPPORTED,
        });
        // SAFETY: a profile and an entry point the driver listed, and an
        // array of the length given, which it fills in.
        let status = unsafe {
            (self.va.get_config_attributes)(
                self.handle,
                profile,
                entrypoint,
                attributes.as_mut_ptr(),
                c_int::try_from(kinds.len()).unwrap_or(0),
            )
        };
        if status != sys::VA_STATUS_SUCCESS {
            return None;
        }
        let [format, rate, headers, references, width, height, quality, direction, features, blocks] =
            attributes.map(|attribute| {
                (attribute.value != sys::VA_ATTRIB_NOT_SUPPORTED).then_some(attribute.value)
            });
        let reads_nv12 = format.is_some_and(|bits| bits & sys::VA_RT_FORMAT_YUV420 != 0);
        // The low half counts the pictures of the first reference list.
        let predicts = references.is_none_or(|counts| counts & 0xFFFF != 0);
        if !reads_nv12 || !predicts {
            return None;
        }
        let side =
            |said: Option<u32>, most: u32| said.filter(|&s| s > 0).map_or(most, |s| s.min(most));
        Some(VaEntry {
            codec,
            node: self.node.clone(),
            driver: self.driver.clone(),
            profile,
            entrypoint,
            rate_controls: rate.unwrap_or(0),
            packed_headers: headers.unwrap_or(0),
            both_lists: codec == VideoCodec::Hevc
                && direction
                    .is_some_and(|bits| bits & sys::VA_PREDICTION_DIRECTION_BI_NOT_EMPTY != 0),
            quality_levels: quality.unwrap_or(0),
            max_size: (side(width, MAX_WIDTH), side(height, MAX_HEIGHT)),
            hevc_features: features,
            hevc_blocks: blocks,
        })
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        // SAFETY: the display's only owner; every object made on it holds
        // a reference to it and is gone.
        unsafe { (self.va.terminate)(self.handle) };
    }
}

/// The enumeration `query` writes into an array of `most` values.
fn list(
    most: c_int,
    query: impl FnOnce(*mut VAEnum, *mut c_int) -> sys::VAStatus,
) -> Result<Vec<VAEnum>, sys::VAStatus> {
    let mut values = vec![0; usize::try_from(most).unwrap_or(0).max(1)];
    let mut count = 0;
    let status = query(values.as_mut_ptr(), &raw mut count);
    if status != sys::VA_STATUS_SUCCESS {
        return Err(status);
    }
    values.truncate(usize::try_from(count).unwrap_or(0));
    Ok(values)
}
