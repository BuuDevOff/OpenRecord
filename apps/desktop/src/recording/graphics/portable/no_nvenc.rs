//! macOS has no NVENC.

use std::sync::Arc;

use openrecord_application::ports::encoding::EncodingPort;
use openrecord_application::services::encoder_settings::encoder_choice::PassedOver;
use openrecord_application::services::encoder_settings::output::EncoderControls;
use openrecord_gpu::GpuError;

use super::{Device, SystemEncoder};

/// Stands for a card. None is ever made.
pub(super) type Card = Arc<()>;

pub(super) fn card(_name: Option<&str>) -> Result<Card, GpuError> {
    Err(GpuError::NoAdapter("NVENC does not exist here".to_owned()))
}

pub(super) const fn h264(_card: &Card) -> Result<EncoderControls, PassedOver> {
    Err(PassedOver::NoNvidia)
}

pub(super) fn port(_card: &Card, _device: &Arc<Device>) -> Box<dyn EncodingPort> {
    Box::new(SystemEncoder::new())
}
