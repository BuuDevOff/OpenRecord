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

use std::sync::{Arc, Mutex, PoisonError};

use openrecord_application::ports::encoding::{
    BackendDescriptor, BackendId, EncoderError, RateControlMode, VideoCodec, VideoEncoderConfig,
};
use openrecord_application::ports::graphics_cards::CardChoice;
use openrecord_application::services::encoder_settings::encoder_choice::{CardRefusal, PassedOver};
use openrecord_application::services::encoder_settings::output::EncoderControls;
use openrecord_application::services::program_output::ProgramRate;
use tracing::info;

use super::super::plan::VideoPath;
use super::encoder_retry::Asked;
use super::prepared::{device_or_warp, KeptDevice};
use super::{processing, Prepared};
use crate::recording::graphics::{
    controls, enumerate_adapters, listed, AdapterInfo, AdapterPreference, Device, SystemEncoder,
    HARDWARE_ENCODER_ID,
};

const HARDWARE: VideoPath = VideoPath::SystemH264 { hardware: true };
const SOFTWARE: VideoPath = VideoPath::SystemH264 { hardware: false };

/// The Media Foundation backend of a program composed on `device`: its
/// adapter's own encoder reading the composed textures when `hardware`,
/// Microsoft's reading CPU frames otherwise (ADR-0330).
pub(super) fn backend(device: &Arc<Device>, hardware: bool) -> SystemEncoder {
    let backend = SystemEncoder::on_adapter(device.adapter().luid);
    #[cfg(windows)]
    if hardware {
        return super::encoder_textures::reading(backend, device);
    }
    #[cfg(not(windows))]
    let _ = hardware;
    backend
}

/// Why the encoder of a graphics card was last passed over, for the reports
/// (ADR-0436).
static CARD_REFUSED: Mutex<Option<CardRefusal>> = Mutex::new(None);

fn card_refused(why: Option<CardRefusal>) {
    *CARD_REFUSED.lock().unwrap_or_else(PoisonError::into_inner) = why;
}

/// Why this run does not encode H.264 on a graphics card; `None` when it
/// does, or when it never looked for one, as with NVENC.
pub fn card_refusal() -> Option<CardRefusal> {
    *CARD_REFUSED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What `passed` says of the cards when none gave an encoder.
fn unlisted(passed: &[PassedOver]) -> CardRefusal {
    if passed
        .iter()
        .any(|why| matches!(why, PassedOver::HardwareNoDevice(_)))
    {
        CardRefusal::NoDevice
    } else {
        CardRefusal::NotListed
    }
}

/// Try `id` of `encoder`, and say how far a card's came.
#[cfg(windows)]
fn tried(
    encoder: &SystemEncoder,
    id: &BackendId,
    config: VideoEncoderConfig,
    then: RateControlMode,
) -> Result<(), (Option<CardRefusal>, EncoderError)> {
    encoder
        .tried(id, config, then)
        .map_err(|(step, error)| (Some(step), error))
}

/// Try `id` of `encoder`: this system's says no more than its error.
#[cfg(not(windows))]
// Holds nothing on macOS; the same call as on Windows.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn tried(
    encoder: &SystemEncoder,
    id: &BackendId,
    config: VideoEncoderConfig,
    then: RateControlMode,
) -> Result<(), (Option<CardRefusal>, EncoderError)> {
    encoder
        .trial(id, config, then)
        .map_err(|error| (None, error))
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
) -> Option<(VideoPath, Arc<Device>, EncoderControls)> {
    h264_on_a_card(|adapter| processing::may_encode(card, adapter), passed).or_else(|| {
        card_refused(Some(unlisted(passed)));
        processing::said_of_the_card(card, passed);
        microsofts(processing::scene_adapter(card), passed)
    })
}

/// The hardware half of [`h264_device`], among the cards `wanted` keeps.
pub(super) fn h264_on_a_card(
    wanted: impl Fn(&AdapterInfo) -> bool,
    passed: &mut Vec<PassedOver>,
) -> Option<(VideoPath, Arc<Device>, EncoderControls)> {
    let mut adapters = enumerate_adapters().unwrap_or_else(|error| {
        info!(%error, "the graphics adapters are not listed");
        Vec::new()
    });
    adapters.retain(wanted);
    let (device, controls) = first_card(
        &adapters,
        |adapter| candidate(adapter.luid, true),
        |adapter| {
            Device::create(AdapterPreference::Video(adapter.luid))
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
) -> Option<(VideoPath, Arc<Device>, EncoderControls)> {
    let device = device_or_warp(adapter)?;
    let Some(controls) = candidate(device.adapter().luid, false) else {
        passed.push(PassedOver::NoMicrosoftEncoder);
        return None;
    };
    Some((SOFTWARE, device, controls))
}

/// What Microsoft's encoder offers on `device`; `None` when it is not
/// listed.
pub(super) fn microsofts_controls(device: &Device) -> Option<EncoderControls> {
    candidate(device.adapter().luid, false)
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
    let kept = prepared.device.as_ref()?;
    let device = &kept.get()?;
    if prepared.path == HARDWARE && !with_itself {
        card_refused(Some(CardRefusal::Later));
    }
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
        let hardware = id.as_str() == HARDWARE_ENCODER_ID;
        let path = VideoPath::SystemH264 { hardware };
        let asked = asks.iter().find(|(of, _)| *of == path);
        let (config, then) = match asked {
            Some((_, Some(asked))) => (asked.config.clone(), asked.then),
            _ => (config, then),
        };
        let trial = tried(&backend(device, hardware), id, config, then);
        if hardware {
            card_refused(trial.as_ref().err().and_then(|(step, _)| *step));
        }
        trial.map_err(|(_, error)| error)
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
            scene_device: kept.clone(),
            passed,
        });
    };
    Some(Prepared {
        path,
        device: Some(kept.clone()),
        display: prepared.display,
        encoder: Some(controls),
        scene_device: KeptDevice::default(),
        passed,
    })
}

/// The Media Foundation backends of this system, the hardware ones those
/// of the adapter `luid`; none when they cannot be listed.
fn offered(luid: i64) -> Vec<BackendDescriptor> {
    listed(&SystemEncoder::on_adapter(luid))
}

/// What the H.264 encoder of the adapter `luid` offers when `hardware`,
/// what Microsoft's offers otherwise; `None` when it is not listed.
fn candidate(luid: i64, hardware: bool) -> Option<EncoderControls> {
    candidates(&offered(luid))
        .into_iter()
        .find_map(|(path, controls)| {
            (path == VideoPath::SystemH264 { hardware }).then_some(controls)
        })
}

/// The Media Foundation backends the program would open here, listed
/// without a device: those of the first graphics card with an H.264
/// encoder, Microsoft's alone when no card has one.
pub fn listed_backend() -> SystemEncoder {
    /// No adapter has this identifier.
    const NO_CARD: i64 = 0;
    let card = enumerate_adapters()
        .unwrap_or_default()
        .into_iter()
        .find(|adapter| !adapter.software && candidate(adapter.luid, true).is_some());
    SystemEncoder::on_adapter(card.map_or(NO_CARD, |adapter| adapter.luid))
}

/// The H.264 encoders of `offered`, the GPU's first.
pub(super) fn candidates(offered: &[BackendDescriptor]) -> Vec<Candidate> {
    [true, false]
        .into_iter()
        .filter_map(|hardware| {
            let path = VideoPath::SystemH264 { hardware };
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
