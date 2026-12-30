//! The graphics card and the threads chosen in Settings > Advanced
//! (`TASK.md` 11.7, ADR-0345), as the program and the recorder follow them.
//!
//! The choice is read when a start is prepared, never kept: a pipeline
//! that runs keeps its card and its threads, and so does an output that
//! joins it. What was prepared for another card is dropped once nothing
//! runs on it ([`PreparedSlot::leave_other_card`]). A card chosen and not
//! there gives the automatic choice, Record says so
//! ([`PassedOver::ChosenCardMissing`]), and each start looks for it again.
//!
//! On the card chosen the order is the automatic one, held to that card:
//! NVENC when NVIDIA made it, its own Media Foundation encoder, then
//! Microsoft's and rav1e, whose scenes that card still composes.

use std::fmt;
use std::num::NonZeroU8;
use std::sync::Arc;

use openrecord_application::ports::compositor::{CanvasFormat, CompositorError, FrameConverter};
use openrecord_application::ports::encoding::EncodingPort;
use openrecord_application::ports::graphics_cards::{
    identities, resolve, CardChoice, GraphicsCard, GraphicsCardId, GraphicsCards,
};
use openrecord_application::ports::preferences::{PreferencesStore, ProcessingPreferences};
use openrecord_application::services::encoder_settings::encoder_choice::PassedOver;
use openrecord_application::services::program_canvas::ProgramCanvas;
use openrecord_application::ApplicationError;
use openrecord_encoding::ThreadedRav1e;
use openrecord_media_core::{FrameStorage, VideoFrame};
use tracing::{info, warn};

use super::super::plan::VideoPath;
use super::prepared::{InUse, PreparedSlot};
use super::{
    prepare, software_scene, system_encoder, Assembly, DisplayVideo, EncoderChoice, Prepared,
    SystemProgram,
};
use crate::recording::graphics::{
    enumerate_adapters, AdapterInfo, AdapterPreference, Device, NVIDIA_VENDOR_ID,
};

/// What a start is prepared with: the encoders it may use and the card
/// chosen. The probe of the hardware, or what a test puts in its place.
#[derive(Clone)]
pub(super) struct Probe(
    pub(super) Arc<dyn Fn(EncoderChoice, Option<GraphicsCardId>) -> Prepared + Send + Sync>,
);

impl Default for Probe {
    fn default() -> Self {
        Self(Arc::new(|encoders, chosen| prepare(encoders, &now(chosen))))
    }
}

impl fmt::Debug for Probe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Probe")
    }
}

/// The hardware cards among `adapters`, in their order, by identity.
fn hardware(adapters: Vec<AdapterInfo>) -> impl Iterator<Item = (GraphicsCardId, AdapterInfo)> {
    let cards: Vec<AdapterInfo> = adapters
        .into_iter()
        .filter(|adapter| !adapter.software)
        .collect();
    let numbers: Vec<(u32, u32)> = cards
        .iter()
        .map(|card| (card.vendor_id, card.device_id))
        .collect();
    identities(&numbers).into_iter().zip(cards)
}

/// What `chosen` is among the cards there are now; they are listed only
/// when one was chosen.
fn now(chosen: Option<GraphicsCardId>) -> CardChoice<AdapterInfo> {
    if chosen.is_none() {
        return CardChoice::Automatic;
    }
    let adapters = enumerate_adapters().unwrap_or_else(|error| {
        warn!(%error, "the graphics adapters are not listed");
        Vec::new()
    });
    let found = resolve(chosen, hardware(adapters));
    if found == CardChoice::Missing {
        warn!("the graphics card chosen is not there: the automatic choice is used");
    }
    found
}

/// The adapter NVENC is asked for on `card`.
///
/// # Errors
///
/// [`PassedOver::ChosenCardNotNvidia`] on another maker's card.
pub(super) fn nvenc_adapter(
    card: &CardChoice<AdapterInfo>,
) -> Result<AdapterPreference, PassedOver> {
    match card {
        CardChoice::Card(card) if card.vendor_id == NVIDIA_VENDOR_ID => {
            Ok(AdapterPreference::Adapter(card.luid))
        }
        CardChoice::Card(_) => Err(PassedOver::ChosenCardNotNvidia),
        CardChoice::Automatic | CardChoice::Missing => {
            Ok(AdapterPreference::Vendor(NVIDIA_VENDOR_ID))
        }
    }
}

/// The adapter that composes on `card` when no card encodes.
pub(super) fn scene_adapter(card: &CardChoice<AdapterInfo>) -> AdapterPreference {
    match card {
        CardChoice::Card(card) => AdapterPreference::Adapter(card.luid),
        CardChoice::Automatic | CardChoice::Missing => AdapterPreference::Default,
    }
}

/// Whether an encoder of `adapter` may be used on `card`.
pub(super) fn may_encode(card: &CardChoice<AdapterInfo>, adapter: &AdapterInfo) -> bool {
    match card {
        CardChoice::Card(card) => adapter.luid == card.luid,
        CardChoice::Automatic | CardChoice::Missing => true,
    }
}

/// `passed`, a card without an encoder said to be the one chosen when
/// `card` is.
pub(super) fn said_of_the_card(card: &CardChoice<AdapterInfo>, passed: &mut [PassedOver]) {
    if matches!(card, CardChoice::Card(_)) {
        for reason in passed {
            if *reason == PassedOver::NoHardwareEncoder {
                *reason = PassedOver::ChosenCardNoEncoder;
            }
        }
    }
}

/// The choices kept in `preferences`, all automatic without a store or
/// when it cannot be read.
fn saved(preferences: Option<&dyn PreferencesStore>) -> ProcessingPreferences {
    preferences.map_or_default(|preferences| {
        preferences.processing().unwrap_or_else(|error| {
            warn!(%error, "the graphics card and the threads are not read: both are automatic");
            ProcessingPreferences::default()
        })
    })
}

/// The threads of `chosen` on this computer.
fn threads_here(chosen: ProcessingPreferences) -> Option<NonZeroU8> {
    let processors = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    chosen.threads_on(processors)
}

impl VideoPath {
    /// As [`encoding`](Self::encoding), an encoder that runs on the
    /// processor given `threads`.
    pub(super) fn encoding_with(
        self,
        device: Option<&Arc<Device>>,
        threads: Option<NonZeroU8>,
    ) -> Box<dyn EncodingPort> {
        if threads.is_none() || self.reads_textures() {
            return self.encoding(device);
        }
        match (self, device) {
            (Self::SoftwareAv1, Some(device)) => {
                Box::new(software_scene::bound_to(ThreadedRav1e { threads }, device))
            }
            (Self::SoftwareAv1, None) => Box::new(ThreadedRav1e { threads }),
            (_, Some(device)) => Box::new(software_scene::bound_to(
                system_encoder::backend(device, false).with_software_threads(threads),
                device,
            )),
            (_, None) => self.encoding(None),
        }
    }
}

impl SystemProgram {
    /// The program's choices as they are saved now.
    pub(super) fn processing(&self) -> ProcessingPreferences {
        saved(self.canvases.as_deref())
    }

    /// The threads a software encoder that starts now is given.
    pub(super) fn threads(&self) -> Option<NonZeroU8> {
        threads_here(self.processing())
    }

    /// Probe for `slot` with the encoders of `encoders`, on the card
    /// chosen now.
    fn probe_for(&self, slot: &PreparedSlot, encoders: EncoderChoice) -> Prepared {
        let chosen = self.processing().graphics_card;
        slot.serves(chosen);
        self.probe.0(encoders, chosen)
    }

    /// Prepare what the program records with.
    pub(super) fn probe(&self) -> Prepared {
        self.probe_for(&self.prepared, self.choice)
    }

    /// Drop what is prepared for another card than the one chosen now, or
    /// for want of it when it is back, unless a pipeline runs on it.
    pub(super) fn follow_card(&self) {
        self.follow_card_in(&self.prepared);
    }

    /// Whether the next start is prepared again for the card chosen since,
    /// nothing running on the one kept.
    pub(super) fn leaves_its_card(&self) -> bool {
        self.prepared.is_left_for(self.processing().graphics_card)
    }

    fn follow_card_in(&self, slot: &PreparedSlot) {
        let chosen = self.processing().graphics_card;
        slot.leave_other_card(chosen, || matches!(now(chosen), CardChoice::Card(_)));
    }
}

impl DisplayVideo {
    /// Prepare what the recorder's own pipeline records with, on the card
    /// chosen for its program.
    pub(super) fn probe(&self) -> Prepared {
        match &self.program {
            Some(program) => program.probe_for(&self.prepared, self.choice),
            None => prepare(self.choice, &CardChoice::Automatic),
        }
    }

    /// As [`SystemProgram::follow_card`], for the recorder's own pipeline.
    pub(super) fn follow_card(&self) {
        if let Some(program) = &self.program {
            program.follow_card_in(&self.prepared);
        }
    }

    /// `parts` with the threads chosen for its program.
    pub(super) fn on_threads(&self, prepared: &Prepared, parts: Assembly) -> Assembly {
        let threads = self.program.as_ref().and_then(|program| program.threads());
        on_threads(prepared, parts, threads)
    }
}

/// `parts` of a captured display on `prepared`, its encoder given
/// `threads` when it runs on the processor.
pub(super) fn on_threads(
    prepared: &Prepared,
    parts: Assembly,
    threads: Option<NonZeroU8>,
) -> Assembly {
    Assembly {
        encoding: prepared
            .path
            .encoding_with(prepared.device().as_ref(), threads),
        ..parts
    }
}

/// The converter of a pipeline that runs on what a slot prepared: until it
/// is dropped, the slot keeps it for the outputs that join.
#[derive(Debug)]
pub(super) struct Running {
    converter: Box<dyn FrameConverter>,
    /// What it composes. The program follows it only while the pipeline
    /// lives, as the canvas keeps the graphics device (ADR-0440).
    _composed: Option<Arc<ProgramCanvas>>,
    _on: InUse,
}

impl Running {
    /// `converter`, whose pipeline runs on what `slot` prepared.
    pub(super) fn on(slot: &PreparedSlot, converter: Box<dyn FrameConverter>) -> Self {
        Self {
            converter,
            _composed: None,
            _on: slot.in_use(),
        }
    }

    /// The same, composing `canvas`.
    pub(super) fn composing(self, canvas: Option<Arc<ProgramCanvas>>) -> Self {
        Self {
            _composed: canvas,
            ..self
        }
    }
}

impl FrameConverter for Running {
    fn canvas(&self) -> CanvasFormat {
        self.converter.canvas()
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        self.converter.convert(frame)
    }

    fn output_storage(&self) -> FrameStorage {
        self.converter.output_storage()
    }
}

/// The graphics cards of this computer, offered in Settings > Advanced for
/// the program.
#[derive(Debug)]
pub struct SystemCards {
    program: Arc<SystemProgram>,
}

impl SystemCards {
    /// The cards `program` may run on. Lists nothing.
    #[must_use]
    pub const fn new(program: Arc<SystemProgram>) -> Self {
        Self { program }
    }
}

impl GraphicsCards for SystemCards {
    fn cards(&self) -> Result<Vec<GraphicsCard>, ApplicationError> {
        let adapters =
            enumerate_adapters().map_err(|error| ApplicationError::Adapter(error.to_string()))?;
        Ok(hardware(adapters)
            .map(|(id, adapter)| GraphicsCard {
                id,
                name: adapter.description,
                dedicated_memory: adapter.dedicated_video_memory,
            })
            .collect())
    }

    fn choice_saved(&self) {
        self.program.follow_card();
        // Settings and Record name what the next start uses.
        let path = self.program.prepared().path;
        info!(
            path = path.name(),
            "the choice of the graphics card is followed"
        );
    }
}
