//! Where the sound ends, in the patchbay (ADR-0471): a Recording box and
//! one box per stream channel, at the right of the graph, each wired from
//! what it carries.
//!
//! The boxes draw the routes of the routing document; the domain's
//! [`sinks`](openrecord_domain::audio_routing::node_editor::sinks) holds
//! the rules. A wire is made like a link: from the right side of a track
//! or a bus to the box, with the pointer or with Enter and the arrows.
//! Choosing a box already wired takes the wire away, and so does the menu
//! of the box, which lists its wires. A wire made or taken away is one
//! undo step of the routing, refused while a recording or a stream runs,
//! as the same change is on the Audio page of the settings: each keeps
//! the tracks and the mix it started with. Their statuses are read with
//! the edit, on the background executor.
//!
//! The channels are read from the destinations port on the background
//! executor, when the patchbay is made and each time it comes forward.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui::Context;
use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::ports::live::GoLive;
use openrecord_application::ports::recorder::Recorder;
use openrecord_domain::audio_routing::node_editor::{
    unwire_command, wire_command, Item, SceneNode, Sink, SinkBox,
};
use openrecord_domain::audio_routing::{DestinationMix, NodeRef, RoutingDocument};
use openrecord_domain::ids::DestinationId;

use super::menu::{Command, Entry, Line};
use super::PatchbayView;
use crate::locale::{fill, text, Key, Language};

/// What refuses a wire while a recording or a stream runs: the sentence
/// of the Audio page, which the line under the graph says in the
/// interface's language ([`notice_words`]).
fn outputs_run_words() -> &'static str {
    text(Key::AudioOutputsRun, Language::English)
}

/// `notice` as the line under the graph says it in `language`.
pub(super) fn notice_words(notice: &str, language: Language) -> String {
    if notice == outputs_run_words() {
        return text(Key::AudioOutputsRun, language).to_owned();
    }
    crate::locale::service_words(notice)
}

/// A stream channel, as the patchbay names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Channel {
    pub id: DestinationId,
    /// What the user called it.
    pub name: String,
}

/// The boxes where the sound ends.
pub(super) struct Sinks {
    destinations: Arc<dyn DestinationRepository>,
    recorder: Arc<dyn Recorder>,
    live: Arc<dyn GoLive>,
    /// The saved channels, in the user's order; none until read.
    pub channels: Vec<Channel>,
    reading: bool,
}

impl Sinks {
    /// Whether what the recording and the streams carry may change: not
    /// while one runs. Asked off the UI thread: a first status may take
    /// seconds.
    fn free(&self) -> impl FnOnce() -> Result<(), String> + Send + 'static {
        let (recorder, live) = (Arc::clone(&self.recorder), Arc::clone(&self.live));
        move || {
            if crate::views::settings::outputs_run(&recorder.status(), &live.status()) {
                return Err(outputs_run_words().to_owned());
            }
            Ok(())
        }
    }
}

/// Where a link ends: a node of the routing, or a sink.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum End {
    Node(NodeRef),
    Sink(Sink),
}

impl End {
    /// The end a box stands for; a collapsed group stands for none.
    pub(super) fn of(item: Item) -> Option<Self> {
        match item {
            Item::Node(node) => Some(Self::Node(node)),
            Item::Sink(sink) => Some(Self::Sink(sink)),
            Item::Group(_) => None,
        }
    }
}

/// The name of `sink`: "Recording", or the channel's own name.
pub(super) fn sink_name(sink: Sink, channels: &[Channel], language: Language) -> String {
    match sink {
        Sink::Recording => text(Key::PatchSinkRecording, language).to_owned(),
        Sink::Channel(id) => channels
            .iter()
            .find(|channel| channel.id == id)
            .map_or_else(
                || text(Key::PatchKindChannel, language).to_owned(),
                |channel| channel.name.clone(),
            ),
    }
}

/// The boxes to draw: the recording, then each channel.
pub(super) fn boxes(channels: &[Channel], language: Language) -> Vec<SinkBox> {
    let recording = std::iter::once(Sink::Recording);
    let streamed = channels.iter().map(|channel| Sink::Channel(channel.id));
    recording
        .chain(streamed)
        .map(|sink| SinkBox {
            sink,
            title: sink_name(sink, channels, language),
        })
        .collect()
}

/// What the box of `sink` is, in words, with `wires` wires into it: how
/// many tracks the file holds, or that a channel carries a mix of its own
/// made in the settings.
pub(super) fn kind(sink: Sink, wires: usize, own: bool, language: Language) -> String {
    match sink {
        Sink::Recording if wires == 1 => text(Key::PatchKindRecordingOne, language).to_owned(),
        Sink::Recording => fill(
            Key::PatchKindRecordingMany,
            language,
            &[("count", &wires.to_string())],
        ),
        Sink::Channel(_) => {
            let key = if own {
                Key::PatchKindChannelOwn
            } else {
                Key::PatchKindChannel
            };
            text(key, language).to_owned()
        }
    }
}

/// The menu of the box of `sink`: one entry per wire into it, which takes
/// the wire away, or says why it stays.
pub(super) fn menu_lines(
    document: &RoutingDocument,
    sink: Sink,
    wires: &[NodeRef],
    language: Language,
) -> Vec<Line> {
    let mut lines = vec![Line::Section(text(Key::PatchSinkWires, language))];
    lines.extend(wires.iter().map(|from| {
        let name = document.name_of(*from).unwrap_or_default();
        Line::Entry(Entry {
            label: fill(Key::PatchUnwire, language, &[("name", name)]),
            keys: None,
            hint: None,
            disabled: unwire_command(document, *from, sink)
                .err()
                .map(|error| crate::locale::Reason::from(error.to_string()).said_in(language)),
            command: Command::Unwire(*from, sink),
        })
    }));
    if wires.is_empty() {
        lines.push(Line::Section(text(Key::PatchSinkNoWire, language)));
    }
    lines
}

impl PatchbayView {
    /// Draw where the sound ends too: the recording and the channels
    /// `destinations` holds. `recorder` and `live` say when what they
    /// carry may not change.
    pub(crate) fn with_sinks(
        mut self,
        destinations: Arc<dyn DestinationRepository>,
        recorder: Arc<dyn Recorder>,
        live: Arc<dyn GoLive>,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        self.sinks = Some(Sinks {
            destinations,
            recorder,
            live,
            channels: Vec::new(),
            reading: false,
        });
        self.read_channels(cx);
        self
    }

    /// Name the Recording box in the interface's language of now.
    pub(super) fn follow_language(&mut self, cx: &mut Context<'_, Self>) {
        let language = crate::locale::language(cx);
        if self.language != language {
            self.language = language;
            self.rebuild();
            cx.notify();
        }
    }

    /// The channels the patchbay knows.
    pub(super) fn channels(&self) -> &[Channel] {
        self.sinks.as_ref().map_or(&[], |sinks| &sinks.channels)
    }

    /// The name of `end`.
    pub(super) fn end_name(&self, end: End, language: Language) -> String {
        match end {
            End::Node(node) => self.document.name_of(node).unwrap_or_default().to_owned(),
            End::Sink(sink) => sink_name(sink, self.channels(), language),
        }
    }

    /// The box of `end`, or of the group it is folded in.
    pub(super) fn end_box(&self, end: End) -> Option<&SceneNode> {
        let item = match end {
            End::Node(node) => self.scene.owner(node)?,
            End::Sink(sink) => Item::Sink(sink),
        };
        self.scene.node(item)
    }

    /// The channels that carry a mix of their own, made in the settings.
    pub(super) fn own_mixes(&self) -> BTreeSet<DestinationId> {
        let mixes = self.document.routes.destination_mixes.iter();
        mixes
            .filter(|(_, mix)| matches!(mix, DestinationMix::Custom(_)))
            .map(|(id, _)| *id)
            .collect()
    }

    /// The nodes wired into `sink`, in the scene's order.
    pub(super) fn wired_into(&self, sink: Sink) -> Vec<NodeRef> {
        let wires = self.scene.wires().iter();
        wires
            .filter(|wire| wire.to == sink)
            .map(|wire| wire.from)
            .collect()
    }

    /// Read the saved channels again, on the background executor. A list
    /// that cannot be read leaves the channels as they were.
    pub(super) fn read_channels(&mut self, cx: &mut Context<'_, Self>) {
        let Some(sinks) = &mut self.sinks else {
            return;
        };
        if sinks.reading {
            return;
        }
        sinks.reading = true;
        let destinations = Arc::clone(&sinks.destinations);
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { destinations.list() })
                .await;
            // The view only goes away with its window.
            this.update(cx, |view, cx| {
                let Some(sinks) = &mut view.sinks else {
                    return;
                };
                sinks.reading = false;
                let Ok(list) = read else {
                    return;
                };
                let channels: Vec<Channel> = list
                    .into_iter()
                    .map(|destination| Channel {
                        id: destination.id,
                        name: destination.channel,
                    })
                    .collect();
                if sinks.channels != channels {
                    sinks.channels = channels;
                    view.rebuild();
                    view.retain_linking();
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Wire `from` into `sink`, as one undo step.
    pub(super) fn wire(&mut self, from: NodeRef, sink: Sink, cx: &mut Context<'_, Self>) {
        let Some(free) = self.sinks.as_ref().map(Sinks::free) else {
            return;
        };
        self.request_edit(
            move |draft| {
                free()?;
                wire_command(draft, from, sink)
                    .map(Some)
                    .map_err(|error| error.to_string())
            },
            false,
            cx,
        );
    }

    /// Take the wire from `from` into `sink` away, as one undo step.
    pub(super) fn unwire(&mut self, from: NodeRef, sink: Sink, cx: &mut Context<'_, Self>) {
        let Some(free) = self.sinks.as_ref().map(Sinks::free) else {
            return;
        };
        self.request_edit(
            move |draft| {
                free()?;
                unwire_command(draft, from, sink)
                    .map(Some)
                    .map_err(|error| error.to_string())
            },
            false,
            cx,
        );
    }
}
