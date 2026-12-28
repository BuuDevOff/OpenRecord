//! Linux: the H.264 encoder of a graphics card through VA-API (ADR-0388).
//!
//! A card that draws is matched to the render node with its PCI
//! identifiers; two identical cards share the first one's encoder. A card
//! that encodes but is not listed by Vulkan is still offered: another card,
//! or the processor, draws what it encodes.

use std::future::Future;
use std::num::NonZeroU8;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::OnceLock;

use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncoderError, EncodingPort,
    RateControlMode, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::services::encoder_settings::output::EncoderControls;
use openrecord_application::ApplicationError;
use openrecord_encoding::vaapi::{self, VaEntry, VaapiBackend, VAAPI_BACKEND_ID};
use tracing::info;

use super::AdapterInfo;

/// The encoder of a graphics card, reached through the system.
pub(in crate::recording) const HARDWARE_ENCODER_ID: &str = VAAPI_BACKEND_ID;

/// The encoder of the system that runs on the processor; Linux has none,
/// and nothing lists this one.
pub(in crate::recording) const SOFTWARE_ENCODER_ID: &str = "system.software";

/// A render node that encodes H.264.
#[derive(Debug, Clone)]
struct Node {
    path: PathBuf,
    /// Its PCI vendor and device, 0 when the system does not tell them.
    pci: (u32, u32),
    entries: Vec<VaEntry>,
}

/// The render nodes that encode H.264. Asked once: it starts the driver of
/// each card, and none changes while the application runs.
fn nodes() -> &'static [Node] {
    static NODES: OnceLock<Vec<Node>> = OnceLock::new();
    NODES.get_or_init(|| {
        let inventory = VaapiBackend::new().inventory();
        for reason in inventory.reasons() {
            info!(%reason, "no graphics card encodes through VA-API");
        }
        inventory
            .nodes
            .into_iter()
            .flatten()
            .filter_map(|report| {
                let entries = report.outcome.ok()?;
                let h264 = entries.iter().any(|entry| entry.codec == VideoCodec::H264);
                h264.then(|| Node {
                    pci: pci(&report.node),
                    path: report.node,
                    entries,
                })
            })
            .collect()
    })
}

/// The PCI identifiers of the card behind the render node `node`.
fn pci(node: &Path) -> (u32, u32) {
    let read = |what: &str| {
        let name = node.file_name()?;
        let file = Path::new("/sys/class/drm").join(name).join("device");
        parse_pci(&std::fs::read_to_string(file.join(what)).ok()?)
    };
    (
        read("vendor").unwrap_or_default(),
        read("device").unwrap_or_default(),
    )
}

/// "0x1002" and a line end, as the kernel writes an identifier.
fn parse_pci(text: &str) -> Option<u32> {
    u32::from_str_radix(text.trim().strip_prefix("0x")?, 16).ok()
}

/// Whether `node` is the card `adapter`.
fn is_card(node: &Node, adapter: &AdapterInfo) -> bool {
    !adapter.software && node.pci != (0, 0) && node.pci == (adapter.vendor_id, adapter.device_id)
}

/// The identifier of a card that only encodes: its place among the nodes,
/// below zero, where no drawing card's is.
fn unseen_id(place: usize) -> i64 {
    -1 - i64::try_from(place).unwrap_or_default()
}

fn unseen(place: usize, node: &Node) -> AdapterInfo {
    AdapterInfo {
        description: node
            .entries
            .first()
            .map_or_else(String::new, |entry| entry.driver.clone()),
        vendor_id: node.pci.0,
        device_id: node.pci.1,
        luid: unseen_id(place),
        dedicated_video_memory: 0,
        software: false,
    }
}

fn unseen_among(nodes: &[Node], drawing: &[AdapterInfo]) -> Vec<AdapterInfo> {
    nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| !drawing.iter().any(|adapter| is_card(node, adapter)))
        .map(|(place, node)| unseen(place, node))
        .collect()
}

/// The cards that encode and are not among `drawing`.
pub(super) fn cards_unseen(drawing: &[AdapterInfo]) -> Vec<AdapterInfo> {
    unseen_among(nodes(), drawing)
}

/// The card [`cards_unseen`] gave this identifier.
pub(super) fn card_unseen(id: i64) -> Option<AdapterInfo> {
    if id >= 0 {
        return None;
    }
    nodes()
        .iter()
        .enumerate()
        .find(|(place, _)| unseen_id(*place) == id)
        .map(|(place, node)| unseen(place, node))
}

/// The node of the card with this identifier.
fn node_of(id: i64) -> Option<&'static Node> {
    // The nodes first: without one, no card is looked for.
    let nodes = nodes();
    if nodes.is_empty() {
        return None;
    }
    if let Some(place) = (0..nodes.len()).find(|place| unseen_id(*place) == id) {
        return nodes.get(place);
    }
    let cards = super::card::enumerate_adapters();
    let card = AdapterInfo::from(cards.iter().find(|card| card.id == id)?);
    nodes.iter().find(|node| is_card(node, &card))
}

/// What Settings > Output offers on `descriptor`, with the words of the
/// driver it comes from.
pub(in crate::recording) fn controls(descriptor: BackendDescriptor) -> EncoderControls {
    nodes()
        .iter()
        .find(|node| {
            vaapi::descriptor(&node.entries)
                .is_some_and(|found| found.display_name == descriptor.display_name)
        })
        .and_then(|node| vaapi::controls(&node.entries))
        .unwrap_or_else(|| openrecord_encoding::media_foundation::controls(descriptor))
}

/// The H.264 encoder of one card, or of the first that has one.
#[derive(Debug, Clone)]
pub(in crate::recording) struct SystemEncoder {
    node: Option<&'static Node>,
}

impl SystemEncoder {
    /// The first card's.
    pub(in crate::recording) fn new() -> Self {
        Self {
            node: nodes().first(),
        }
    }

    /// The encoders of the adapter with this identifier.
    pub(in crate::recording) fn on_adapter(adapter: i64) -> Self {
        Self {
            node: node_of(adapter),
        }
    }

    /// Whether `backend` encodes `config` here and can switch to `then`.
    ///
    /// # Errors
    ///
    /// Why it does not.
    pub(in crate::recording) fn trial(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
        then: RateControlMode,
    ) -> Result<(), EncoderError> {
        self.backend(backend)?.trial(backend, config, then)
    }

    /// VA-API on this card, when `backend` is it.
    fn backend(&self, backend: &BackendId) -> Result<VaapiBackend, EncoderError> {
        self.node
            .filter(|_| backend.as_str() == VAAPI_BACKEND_ID)
            .map(|node| VaapiBackend::new().on_device(&node.path))
            .ok_or_else(|| {
                EncoderError::UnsupportedConfig(format!("{backend} is not offered on this card"))
            })
    }

    /// The system has no software H.264 encoder to run on fewer threads.
    #[must_use]
    pub(in crate::recording) const fn with_software_threads(
        self,
        _threads: Option<NonZeroU8>,
    ) -> Self {
        self
    }
}

/// The encoders `backend` lists.
pub(in crate::recording) fn listed(backend: &SystemEncoder) -> Vec<BackendDescriptor> {
    backend
        .node
        .and_then(|node| vaapi::descriptor(&node.entries))
        .into_iter()
        .collect()
}

/// What an async method of the port returns.
type Reply<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

// `async_trait` written out: the app does not depend on the macro.
impl EncodingPort for SystemEncoder {
    fn describe_backends<'port, 'reply>(
        &'port self,
    ) -> Reply<'reply, Result<Vec<BackendDescriptor>, ApplicationError>>
    where
        'port: 'reply,
        Self: 'reply,
    {
        Box::pin(async move { Ok(listed(self)) })
    }

    fn open_video_encoder<'port, 'id, 'reply>(
        &'port self,
        backend: &'id BackendId,
        config: VideoEncoderConfig,
    ) -> Reply<'reply, Result<Box<dyn VideoEncoder + Send>, EncoderError>>
    where
        'port: 'reply,
        'id: 'reply,
        Self: 'reply,
    {
        Box::pin(async move {
            self.backend(backend)?
                .open_video_encoder(backend, config)
                .await
        })
    }

    fn open_audio_encoder<'port, 'id, 'reply>(
        &'port self,
        backend: &'id BackendId,
        config: AudioEncoderConfig,
    ) -> Reply<'reply, Result<Box<dyn AudioEncoder + Send>, EncoderError>>
    where
        'port: 'reply,
        'id: 'reply,
        Self: 'reply,
    {
        Box::pin(async move {
            self.backend(backend)?
                .open_audio_encoder(backend, config)
                .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(path: &str, pci: (u32, u32)) -> Node {
        Node {
            path: path.into(),
            pci,
            entries: Vec::new(),
        }
    }

    fn card(vendor_id: u32, device_id: u32, software: bool) -> AdapterInfo {
        AdapterInfo {
            description: String::new(),
            vendor_id,
            device_id,
            luid: 7,
            dedicated_video_memory: 0,
            software,
        }
    }

    #[test]
    fn an_identifier_is_read_as_the_kernel_writes_it() {
        assert_eq!(parse_pci("0x1002\n"), Some(0x1002));
        assert_eq!(parse_pci("1002"), None);
        assert_eq!(parse_pci(""), None);
    }

    #[test]
    fn only_the_cards_that_do_not_draw_are_added() {
        let nodes = [
            node("/dev/dri/renderD128", (0x8086, 0x0412)),
            node("/dev/dri/renderD129", (0x1002, 0x73FF)),
            node("/dev/dri/renderD130", (0, 0)),
        ];
        let added = unseen_among(&nodes, &[card(0x1002, 0x73FF, false), card(0, 0, true)]);
        let ids: Vec<i64> = added.iter().map(|card| card.luid).collect();
        assert_eq!(ids, [-1, -3]);
        assert!(added.iter().all(|card| !card.software));
    }
}
