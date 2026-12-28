//! macOS has no NVENC.

use std::convert::Infallible;
use std::sync::Arc;

use openrecord_application::ports::encoding::EncodingPort;
use openrecord_application::services::encoder_settings::encoder_choice::PassedOver;
use openrecord_application::services::encoder_settings::output::EncoderControls;
use openrecord_gpu::GpuError;

use super::Device;

/// No card is ever found.
pub(super) type Card = Infallible;

pub(super) fn card(_name: Option<&str>) -> Result<Card, GpuError> {
    Err(GpuError::NoAdapter("NVENC does not exist here".to_owned()))
}

pub(super) const fn h264(card: &Card) -> Result<EncoderControls, PassedOver> {
    match *card {}
}

pub(super) fn port(card: &Card, _device: &Arc<Device>) -> Box<dyn EncodingPort> {
    match *card {}
}
