//! The H.264 encoder of a computer without NVENC (TASK.md 7.1c.2 and
//! 7.2b, ADR-0237, ADR-0324): a Media Foundation encoder, the GPU's own
//! first (AMD AMF, Intel Quick Sync and any other the driver registers),
//! then Microsoft's software one.
//!
//! A card's encoder runs on the card's own Direct3D 11 device, which also
//! composes the program: the composed textures go to it as they are
//! ([`super::encoder_textures`], ADR-0330). Microsoft's reads frames copied
//! to the CPU.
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
use openrecord_application::ports::graphics_cards::CardChoice;
use openrecord_application::services::encoder_settings::encoder_choice::PassedOver;
use openrecord_application::services::encoder_settings::output::EncoderControls;
use openrecord_application::services::program_output::ProgramRate;
use openrecord_encoding::media_foundation::controls;
use openrecord_encoding::{MediaFoundationBackend, MF_HARDWARE_BACKEND_ID};
use openrecord_gpu::d3d11::{enumerate_adapters, AdapterInfo, AdapterPreference, D3d11Device};
use tracing::info;

use super::super::plan::VideoPath;
use super::encoder_retry::Asked;
use super::prepared::{device_or_warp, SceneDevice};
use super::{encoder_textures, processing, Prepared};

const HARDWARE: VideoPath = VideoPath::MediaFoundationH264 { hardware: true };
const SOFTWARE: VideoPath = VideoPath::MediaFoundationH264 { hardware: false };

/// The Media Foundation backend of a program composed on `device`: its
/// adapter's own encoder reading the composed textures when `hardware`,
/// Microsoft's reading CPU frames otherwise (ADR-0330).
pub(super) fn backend(device: &Arc<D3d11Device>, hardware: bool) -> MediaFoundationBackend {
    let backend = MediaFoundationBackend::on_adapter(device.adapter().luid);
    if hardware {
        encoder_textures::reading(backend, device)
    } else {
        backend
    }
}

/// An H.264 encoder of Media Foundation, and what it offers.
type Candidate = (VideoPath, EncoderControls);

/// The path of the first Media Foundation H.264 encoder listed, the
/// device to compose on and what the encoder offers: a graphics card's on
/// that card's own device, then Microsoft's on the default adapter's, or
/// on WARP's when there is no graphics card;
/// `None` when there is no device or no such encoder. With a `card` chosen,
/// its own encoder, then Microsoft's on it (ADR-0345). Why each one before
/// it is not used is added to `passed`.
pub(super) fn h264_device(
    card: &CardChoice<AdapterInfo>,
    passed: &mut Vec<PassedOver>,
) -> Option<(VideoPath, Arc<D3d11Device>, EncoderControls)> {
    h264_on_a_card(|adapter| processing::may_encode(card, adapter), passed).or_else(|| {
        processing::said_of_the_card(card, passed);
        microsofts(processing::scene_adapter(card), passed)
    })
}

/// The hardware half of [`h264_device`], among the cards `wanted` keeps.
pub(super) fn h264_on_a_card(
    wanted: impl Fn(&AdapterInfo) -> bool,
    passed: &mut Vec<PassedOver>,
) -> Option<(VideoPath, Arc<D3d11Device>, EncoderControls)> {
    let mut adapters = enumerate_adapters().unwrap_or_else(|error| {
        info!(%error, "the graphics adapters are not listed");
        Vec::new()
    });
    adapters.retain(wanted);
    let (device, controls) = first_card(
        &adapters,
        |adapter| candidate(adapter.luid, true),
        |adapter| {
            D3d11Device::create(AdapterPreference::Video(adapter.luid))
                .inspect_err(|error| info!(%error, "no Direct3D 11 device on the encoder's card"))
                .ok()
        },
        passed,
    )?;
    Some((HARDWARE, device, controls))
}

/// Microsoft's encoder and the device its scenes are composed on: that of
/// `adapter`, WARP's when it makes none. Added to `passed` when it is not
/// listed.
pub(super) fn microsofts(
    adapter: AdapterPreference,
    passed: &mut Vec<PassedOver>,
) -> Option<(VideoPath, Arc<D3d11Device>, EncoderControls)> {
    let device = device_or_warp(adapter)?;
    let Some(controls) = candidate(device.adapter().luid, false) else {
        passed.push(PassedOver::NoMicrosoftEncoder);
        return None;
    };
    Some((SOFTWARE, device, controls))
}

/// The first graphics card of `adapters`, the default one first, for which
/// `encoder` lists an H.264 encoder and `open` makes a device. Why there is
/// none, or why an earlier one is not used, is added to `passed`.
pub(super) fn first_card<D>(
    adapters: &[AdapterInfo],
    encoder: impl Fn(&AdapterInfo) -> Option<EncoderControls>,
    open: impl Fn(&AdapterInfo) -> Option<D>,
    passed: &mut Vec<PassedOver>,
) -> Option<(D, EncoderControls)> {
    let before = passed.len();
    for adapter in adapters.iter().filter(|adapter| !adapter.software) {
        let Some(controls) = encoder(adapter) else {
            continue;
        };
        match open(adapter) {
            Some(device) => return Some((device, controls)),
            None => passed.push(PassedOver::HardwareNoDevice(controls.descriptor.kind)),
        }
    }
    if passed.len() == before {
        passed.push(PassedOver::NoHardwareEncoder);
    }
    None
}

/// What the first start records with instead of `prepared` when its Media
/// Foundation encoder fails its trial: the next encoder that passes one,
/// or rav1e; `None` when `prepared` stands.
pub(super) fn proven(prepared: &Prepared) -> Option<Prepared> {
    working(prepared, true, |_, _| None)
}

/// As [`proven`], each encoder tried with what `asked` says a start asks
/// of it, a recording's settings when that is nothing.
pub(super) fn proven_for(
    prepared: &Prepared,
    asked: impl Fn(VideoPath, &EncoderControls) -> Option<Asked>,
) -> Option<Prepared> {
    working(prepared, true, asked)
}

/// What later starts record with once the encoder of `prepared` did not
/// open: the next one that passes its trial, or rav1e; `None` when nothing
/// comes after it.
pub(super) fn after_refusal(prepared: &Prepared) -> Option<Prepared> {
    working(prepared, false, |_, _| None)
}

/// The first encoder that passes its trial, from the one of `prepared` on
/// when `with_itself`, after it otherwise; `None` when that is the one of
/// `prepared`, or when no other comes after it.
fn working(
    prepared: &Prepared,
    with_itself: bool,
    asked: impl Fn(VideoPath, &EncoderControls) -> Option<Asked>,
) -> Option<Prepared> {
    let refusal = prepared.in_use().refusal()?;
    let device = prepared.device.as_ref()?;
    // Never back to an encoder that was not chosen.
    let left: Vec<Candidate> = candidates(&offered(device.adapter().luid))
        .into_iter()
        .filter(|(path, _)| {
            (with_itself && *path == prepared.path)
                || (prepared.path == HARDWARE && *path == SOFTWARE)
        })
        .collect();
    let microsoft_listed = left.iter().any(|(path, _)| *path == SOFTWARE);
    let asks: Vec<_> = left
        .iter()
        .map(|(path, controls)| (*path, asked(*path, controls)))
        .collect();
    let found = first_working(left, |id, config, then| {
        let hardware = id.as_str() == MF_HARDWARE_BACKEND_ID;
        let path = VideoPath::MediaFoundationH264 { hardware };
        let asked = asks.iter().find(|(of, _)| *of == path);
        let (config, then) = match asked {
            Some((_, Some(asked))) => (asked.config.clone(), asked.then),
            _ => (config, then),
        };
        backend(device, hardware).trial(id, config, then)
    });
    if matches!(&found, Some((path, _)) if *path == prepared.path) {
        return None;
    }
    let mut passed = prepared.passed.clone();
    passed.push(refusal);
    let Some((path, controls)) = found else {
        if prepared.path == HARDWARE {
            passed.push(if microsoft_listed {
                PassedOver::MicrosoftNotOpened
            } else {
                PassedOver::NoMicrosoftEncoder
            });
        }
        return Some(Prepared {
            path: VideoPath::SoftwareAv1,
            device: None,
            display: prepared.display,
            encoder: None,
            // rav1e's scenes stay where the captures are.
            scene_device: SceneDevice::holding(Arc::clone(device)),
            passed,
        });
    };
    Some(Prepared {
        path,
        device: Some(Arc::clone(device)),
        display: prepared.display,
        encoder: Some(controls),
        scene_device: SceneDevice::default(),
        passed,
    })
}

/// The Media Foundation backends of this system, the hardware ones those
/// of the adapter `luid`; none when they cannot be listed.
fn offered(luid: i64) -> Vec<BackendDescriptor> {
    let backend = MediaFoundationBackend::on_adapter(luid);
    match backend.inventory() {
        Ok(entries) => backend.descriptors(&entries),
        Err(error) => {
            info!(%error, "Media Foundation does not list its encoders");
            Vec::new()
        }
    }
}

/// What the H.264 encoder of the adapter `luid` offers when `hardware`,
/// what Microsoft's offers otherwise; `None` when it is not listed.
fn candidate(luid: i64, hardware: bool) -> Option<EncoderControls> {
    candidates(&offered(luid))
        .into_iter()
        .find_map(|(path, controls)| {
            (path == VideoPath::MediaFoundationH264 { hardware }).then_some(controls)
        })
}

/// The Media Foundation backends the program would open here, listed
/// without a device: those of the first graphics card with an H.264
/// encoder, Microsoft's alone when no card has one.
pub fn listed_backend() -> MediaFoundationBackend {
    /// No adapter has this identifier.
    const NO_CARD: i64 = 0;
    let card = enumerate_adapters()
        .unwrap_or_default()
        .into_iter()
        .find(|adapter| !adapter.software && candidate(adapter.luid, true).is_some());
    MediaFoundationBackend::on_adapter(card.map_or(NO_CARD, |adapter| adapter.luid))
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
