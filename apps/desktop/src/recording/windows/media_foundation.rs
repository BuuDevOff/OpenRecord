//! The H.264 encoder of a computer without NVENC (TASK.md 7.1c.2 and
//! 7.2b, ADR-0237, ADR-0324): a Media Foundation encoder, the GPU's own
//! first (AMD AMF, Intel Quick Sync and any other the driver registers),
//! then Microsoft's software one.
//!
//! The program names the first encoder listed: listing reads the system's
//! registry of encoders and opens none. A driver registers its encoder
//! whether or not it takes the program's settings, so the first start
//! gives it a trial ([`proven`]): a session opened with the settings a
//! recording has, a few grey frames, and the switch to a stream's bitrate
//! that Go Live makes. One that fails is left for the next, and the log
//! says why.

use std::sync::Arc;

use openrecord_application::ports::encoding::{
    BackendDescriptor, BackendId, EncoderError, RateControlMode, VideoCodec, VideoEncoderConfig,
};
use openrecord_application::services::encoder_settings::output::EncoderControls;
use openrecord_application::services::program_output::ProgramRate;
use openrecord_encoding::media_foundation::controls;
use openrecord_encoding::MediaFoundationBackend;
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};
use tracing::info;

use super::super::plan::VideoPath;
use super::prepared::SceneDevice;
use super::Prepared;

/// The Media Foundation backends of the program composed on `device`: the
/// encoder of that adapter's vendor before any other's.
pub(super) fn backend(device: &D3d11Device) -> MediaFoundationBackend {
    match u16::try_from(device.adapter().vendor_id) {
        Ok(vendor) => MediaFoundationBackend::for_vendor(vendor),
        // The basic render driver and WARP have no encoder.
        Err(_) => MediaFoundationBackend::new(),
    }
}

/// An H.264 encoder of Media Foundation, and what it offers.
type Candidate = (VideoPath, EncoderControls);

/// The path of the first Media Foundation H.264 encoder listed, the
/// default adapter's device to compose on and what the encoder offers;
/// `None` when there is no device or no such encoder.
pub(super) fn h264_device() -> Option<(VideoPath, Arc<D3d11Device>, EncoderControls)> {
    let device = D3d11Device::create(AdapterPreference::Default)
        .inspect_err(|error| {
            info!(%error, "no Direct3D 11 device: Media Foundation does not encode the recordings");
        })
        .ok()?;
    let (path, controls) = candidates(&offered(&device)).into_iter().next()?;
    Some((path, device, controls))
}

/// What the first start records with instead of `prepared` when its Media
/// Foundation encoder fails its trial: the next encoder that passes one,
/// or rav1e; `None` when `prepared` stands.
pub(super) fn proven(prepared: &Prepared) -> Option<Prepared> {
    let VideoPath::MediaFoundationH264 { .. } = prepared.path else {
        return None;
    };
    let device = prepared.device.as_ref()?;
    let backend = backend(device);
    // Only the one in use and those after it: never back to an encoder
    // that was not chosen.
    let left: Vec<Candidate> = candidates(&offered(device))
        .into_iter()
        .skip_while(|(path, _)| *path != prepared.path)
        .collect();
    let working = first_working(left, |id, config, then| backend.trial(id, config, then));
    match working {
        Some((path, _)) if path == prepared.path => None,
        Some((path, controls)) => Some(Prepared {
            path,
            device: Some(Arc::clone(device)),
            display: prepared.display,
            encoder: Some(controls),
            scene_device: SceneDevice::default(),
        }),
        None => Some(Prepared {
            path: VideoPath::SoftwareAv1,
            device: None,
            display: prepared.display,
            encoder: None,
            // rav1e's scenes stay where the captures are.
            scene_device: SceneDevice::holding(Arc::clone(device)),
        }),
    }
}

/// The Media Foundation backends of this system, seen from `device`'s
/// adapter; none when they cannot be listed.
fn offered(device: &D3d11Device) -> Vec<BackendDescriptor> {
    let backend = backend(device);
    match backend.inventory() {
        Ok(entries) => backend.descriptors(&entries),
        Err(error) => {
            info!(%error, "Media Foundation does not list its encoders");
            Vec::new()
        }
    }
}

/// The H.264 encoders of `offered`, the GPU's first.
pub(super) fn candidates(offered: &[BackendDescriptor]) -> Vec<Candidate> {
    [true, false]
        .into_iter()
        .filter_map(|hardware| {
            let path = VideoPath::MediaFoundationH264 { hardware };
            let (id, _) = path.encoder(ProgramRate::Recording);
            let descriptor = offered
                .iter()
                .find(|found| found.id == id && found.supports_video_codec(VideoCodec::H264))?;
            Some((path, controls(descriptor.clone())))
        })
        .collect()
}

/// The first of `candidates` that passes `trial` with a recording's
/// settings, then a stream's rate.
pub(super) fn first_working(
    candidates: Vec<Candidate>,
    trial: impl Fn(&BackendId, VideoEncoderConfig, RateControlMode) -> Result<(), EncoderError>,
) -> Option<Candidate> {
    candidates.into_iter().find(|(path, _)| {
        let (id, config) = path.encoder(ProgramRate::Recording);
        let stream = path.rate_control(ProgramRate::Stream { max_kbps: None });
        trial(&id, config, stream)
            .inspect_err(|error| {
                info!(%error, backend = %id, "an H.264 encoder failed its trial");
            })
            .is_ok()
    })
}
