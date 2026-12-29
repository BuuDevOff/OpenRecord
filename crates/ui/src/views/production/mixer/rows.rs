//! The mixer's strips, one per input, bus and track of the routing
//! (TASK.md 6.5, ADR-0074), and what each one keeps between frames. An
//! input's strip also has its trim (ADR-0110) and its monitoring mode
//! (ADR-0154); any strip has its sends to Aux buses (ADR-0184).
//!
//! A strip's texts are built when the routing is read or the strip
//! changes, never while drawing: the meters redraw the mixer many times a
//! second, and a frame must not format.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{App, Bounds, FocusHandle, Hsla, Pixels, SharedString};
use openrecord_application::ports::audio_engine::{MeterTarget, SourceKey};
use openrecord_application::services::audio_routing::EditGesture;
use openrecord_domain::audio_routing::{
    BusKind, ChannelLayout, MonitorMode, NodeRef, Rgb, RoutingDocument, Strip,
};

use super::devices::DeviceLine;
use super::fader;
use super::meter::{MeterView, StripMeter};
use super::monitor::ListenEdit;
use super::pan;
use super::pick::ButtonBounds;
use super::routes::RouteBadge;
use crate::locale::{self, fill, Key, Language};

pub(super) mod sends;
#[cfg(test)]
mod sends_tests;

use self::sends::SendRow;

/// The Tab stops of one strip, in Tab order.
#[derive(Debug, Clone)]
pub(super) struct StripFocus {
    /// The name, which opens the menu to rename the strip or recolour it
    /// (ADR-0182).
    pub(super) label: FocusHandle,
    /// The fader.
    pub(super) fader: FocusHandle,
    /// The mute button.
    pub(super) mute: FocusHandle,
    /// The solo button.
    pub(super) solo: FocusHandle,
    /// The clipping indicator, which a press puts out.
    pub(super) clip: FocusHandle,
    /// The button that opens the strip's effects.
    pub(super) effects: FocusHandle,
    /// The trim control, drawn on input strips only.
    pub(super) trim: FocusHandle,
    /// The pan control, drawn on stereo strips only.
    pub(super) pan: FocusHandle,
    /// The switch that listens to an input, drawn on input strips only.
    pub(super) monitor: FocusHandle,
    /// The device, drawn on strips that have one.
    pub(super) device: FocusHandle,
}

impl StripFocus {
    fn new(cx: &mut App) -> Self {
        let stop = || cx.focus_handle().tab_stop(true);
        Self {
            label: stop(),
            fader: stop(),
            mute: stop(),
            solo: stop(),
            clip: stop(),
            effects: stop(),
            trim: stop(),
            pan: stop(),
            monitor: stop(),
            device: stop(),
        }
    }
}

/// The texts of a strip, built once per change.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct StripTexts {
    /// The language they were said in.
    pub(super) language: Language,
    /// What a screen reader says of the name, which opens its menu.
    pub(super) label: SharedString,
    /// The fader's readout, such as "-6.0 dB".
    pub(super) gain: SharedString,
    /// What a screen reader says of the fader.
    pub(super) fader: SharedString,
    /// Of the mute button.
    pub(super) mute: SharedString,
    /// Of the solo button.
    pub(super) solo: SharedString,
    /// Of the clipping indicator.
    pub(super) clip: SharedString,
    /// Of the button that opens the effects.
    pub(super) effects: SharedString,
    /// The pan's readout, such as "L25".
    pub(super) pan: SharedString,
    /// What a screen reader says of the pan's value, such as "25% left".
    pub(super) pan_value: SharedString,
    /// What a screen reader says of the pan control.
    pub(super) pan_name: SharedString,
    /// The trim's readout, such as "+6.0 dB"; empty on a strip without
    /// a trim.
    pub(super) trim: SharedString,
    /// What a screen reader says of the trim control.
    pub(super) trim_name: SharedString,
    /// What the listening switch does while the input is not listened to.
    pub(super) listen: SharedString,
    /// What it does while the input is listened to.
    pub(super) unlisten: SharedString,
}

impl StripTexts {
    fn new(name: &str, strip: Strip, trim: Option<f32>, language: Language) -> Self {
        let named = |key: Key| SharedString::from(fill(key, language, &[("name", name)]));
        Self {
            language,
            label: named(Key::StripLabelName),
            gain: fader::label(strip.gain),
            fader: named(Key::StripFaderName),
            mute: named(Key::SimpleMuteName),
            solo: named(Key::StripSoloName),
            clip: named(Key::StripClipName),
            effects: named(Key::StripEffectsName),
            pan: pan::label(strip.pan, language),
            pan_value: pan::spoken(strip.pan, language),
            pan_name: named(Key::StripPanName),
            trim: trim.map_or_else(SharedString::default, fader::label),
            trim_name: named(Key::StripTrimName),
            listen: named(Key::ListenTo),
            unlisten: named(Key::ListenToStop),
        }
    }
}

/// An edit of the strip (or of an input's trim) on its way to the
/// routing service: one at a time, and the latest value wins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct EditQueue<T = Strip> {
    /// An edit is with the service.
    pub(super) in_flight: bool,
    /// The value to send once it answers.
    pub(super) pending: Option<(T, Option<EditGesture>)>,
}

impl<T> Default for EditQueue<T> {
    fn default() -> Self {
        Self {
            in_flight: false,
            pending: None,
        }
    }
}

impl<T> EditQueue<T> {
    /// Whether an edit is in flight or waiting.
    pub(super) fn busy(&self) -> bool {
        self.in_flight || self.pending.is_some()
    }
}

/// One strip of the mixer.
#[derive(Debug, Clone)]
pub(super) struct StripRow {
    /// The routing node.
    pub(super) node: NodeRef,
    /// The engine meter that reads its post-fader signal.
    pub(super) target: MeterTarget,
    /// Its name.
    pub(super) name: SharedString,
    /// What it is: "Input", "Master", "Monitor", "Track"...
    pub(super) role: &'static str,
    /// Its colour; an input has none until the user picks one.
    pub(super) color: Option<Hsla>,
    /// Whether it is stereo, and so has a pan control.
    pub(super) stereo: bool,
    /// Fader, mute and solo as shown: the routing's, or the user's last
    /// change while it is on its way.
    pub(super) strip: Strip,
    /// The trim of an input as shown, the same way; `None` on a strip
    /// that is not an input.
    pub(super) trim: Option<f32>,
    pub(super) texts: StripTexts,
    pub(super) meter: StripMeter,
    /// What the meter showed when last drawn.
    pub(super) shown: MeterView,
    pub(super) focus: StripFocus,
    pub(super) edits: EditQueue,
    /// The trim edits on their way to the routing.
    pub(super) trim_edits: EditQueue<f32>,
    /// How an input is monitored as shown, the same way; `None` on a
    /// strip that is not an input.
    pub(super) monitor: Option<MonitorMode>,
    /// Whether an input is listened to as shown: by its mode, or because
    /// the monitoring bus hears it another way (ADR-0427).
    pub(super) listened: bool,
    /// The changes of the listening on their way to the routing.
    pub(super) monitor_edits: EditQueue<ListenEdit>,
    /// Where the listening switch was laid out in the last frame, for its
    /// menu.
    pub(super) monitor_button: ButtonBounds,
    /// The device of a source, an output or the listening, as shown
    /// ([`super::devices`]); set by the panel once the strips are rebuilt.
    pub(super) device: Option<DeviceLine>,
    /// Where the device was laid out in the last frame, for its menu.
    pub(super) device_button: ButtonBounds,
    /// The gesture the fader's last edits belong to: a drag, or a key
    /// held down.
    pub(super) gesture: Option<EditGesture>,
    /// Where the fader's travel was laid out in the last frame, for a
    /// press: a press event carries the pointer, not the bounds.
    pub(super) travel: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Where the pan control was laid out in the last frame, for a press.
    pub(super) pan_travel: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Where the trim control was laid out in the last frame, for a press.
    pub(super) trim_travel: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Whether the monitor hears it, at a glance
    /// ([`super::routes`]); set by the panel once the strips are rebuilt.
    pub(super) routes: RouteBadge,
    /// Its sends to Aux buses (ADR-0184).
    pub(super) sends: Vec<SendRow>,
}

impl StripRow {
    /// Show `strip`, and rebuild the texts that depend on it.
    pub(super) fn show(&mut self, strip: Strip) {
        if self.strip.gain.to_bits() != strip.gain.to_bits() {
            self.texts.gain = fader::label(strip.gain);
        }
        if self.strip.pan.to_bits() != strip.pan.to_bits() {
            self.texts.pan = pan::label(strip.pan, self.texts.language);
            self.texts.pan_value = pan::spoken(strip.pan, self.texts.language);
        }
        self.strip = strip;
    }

    /// Show `mode` on an input's strip. A strip that is not an input
    /// keeps none.
    pub(super) fn show_monitor(&mut self, mode: MonitorMode) {
        if let Some(shown) = self.monitor.as_mut() {
            *shown = mode;
        }
    }

    /// Show `trim` on an input's strip, and rebuild its readout. A strip
    /// that is not an input keeps none.
    pub(super) fn show_trim(&mut self, trim: f32) {
        let Some(shown) = self.trim.as_mut() else {
            return;
        };
        if shown.to_bits() != trim.to_bits() {
            *shown = trim;
            self.texts.trim = fader::label(trim);
        }
    }
}

/// What a strip is made from, read from the routing document.
struct Spec {
    node: NodeRef,
    target: MeterTarget,
    name: String,
    role: &'static str,
    color: Option<Rgb>,
    strip: Strip,
    trim: Option<f32>,
    monitor: Option<MonitorMode>,
    stereo: bool,
}

/// A routing colour as the views draw it.
pub(super) fn swatch(color: Rgb) -> Hsla {
    gpui::rgb(u32::from(color.r) << 16 | u32::from(color.g) << 8 | u32::from(color.b)).into()
}

fn bus_role(kind: BusKind) -> &'static str {
    match kind {
        BusKind::Master => "Master",
        BusKind::Submix => "Submix",
        BusKind::Group => "Group",
        BusKind::Aux => "Aux",
        BusKind::Monitor => "Monitor",
        BusKind::Output => "Output",
    }
}

fn specs(document: &RoutingDocument) -> Vec<Spec> {
    let inputs = document.inputs.iter().map(|input| Spec {
        node: NodeRef::Input(input.id),
        target: MeterTarget::Source(SourceKey(input.id.get())),
        name: input.name.clone(),
        role: "Input",
        color: input.color,
        strip: input.strip,
        trim: Some(input.trim),
        monitor: Some(input.monitor),
        // Inputs are mixed in stereo (ADR-0021).
        stereo: true,
    });
    let buses = document.buses.iter().map(|bus| Spec {
        node: NodeRef::Bus(bus.id),
        target: if bus.kind == BusKind::Master {
            MeterTarget::Master
        } else {
            MeterTarget::Bus(bus.id)
        },
        name: bus.name.clone(),
        role: bus_role(bus.kind),
        color: Some(bus.color),
        strip: bus.strip,
        trim: None,
        monitor: None,
        stereo: bus.layout == ChannelLayout::Stereo,
    });
    let tracks = document.tracks.iter().map(|track| Spec {
        node: NodeRef::Track(track.id),
        target: MeterTarget::Track(track.id),
        name: track.name.clone(),
        role: "Track",
        color: Some(track.color),
        strip: track.strip,
        trim: None,
        monitor: None,
        stereo: track.layout == ChannelLayout::Stereo,
    });
    inputs.chain(buses).chain(tracks).collect()
}

/// The strips of `document`, keeping from `previous` what belongs to the
/// same nodes: the meter, the focus, an edit on its way (whose value is
/// shown rather than the routing's, for the strip and the trim apart) and
/// the gesture.
pub(super) fn rebuild(
    document: &RoutingDocument,
    previous: Vec<StripRow>,
    cx: &mut App,
) -> Vec<StripRow> {
    let language = locale::language(cx);
    let mut previous = previous;
    specs(document)
        .into_iter()
        .map(|spec| {
            let kept = previous
                .iter()
                .position(|row| row.node == spec.node)
                .map(|index| previous.swap_remove(index));
            let name: SharedString = spec.name.into();
            match kept {
                Some(mut row) => {
                    if row.name != name || row.texts.language != language {
                        row.texts = StripTexts::new(&name, row.strip, row.trim, language);
                        row.name = name;
                    }
                    if !row.edits.busy() {
                        row.show(spec.strip);
                    }
                    if let Some(trim) = spec.trim {
                        if !row.trim_edits.busy() {
                            row.show_trim(trim);
                        }
                    }
                    if let Some(mode) = spec.monitor {
                        if !row.monitor_edits.busy() {
                            row.show_monitor(mode);
                        }
                    }
                    let kept_sends = std::mem::take(&mut row.sends);
                    row.sends = sends::rebuild(document, spec.node, &row.name, kept_sends, cx);
                    row.target = spec.target;
                    row.role = spec.role;
                    row.color = spec.color.map(swatch);
                    row.stereo = spec.stereo;
                    row
                }
                None => StripRow {
                    sends: sends::rebuild(document, spec.node, &name, Vec::new(), cx),
                    node: spec.node,
                    target: spec.target,
                    texts: StripTexts::new(&name, spec.strip, spec.trim, language),
                    name,
                    role: spec.role,
                    color: spec.color.map(swatch),
                    stereo: spec.stereo,
                    strip: spec.strip,
                    trim: spec.trim,
                    meter: StripMeter::default(),
                    shown: MeterView::default(),
                    focus: StripFocus::new(cx),
                    edits: EditQueue::default(),
                    trim_edits: EditQueue::default(),
                    monitor: spec.monitor,
                    listened: false,
                    monitor_edits: EditQueue::default(),
                    monitor_button: ButtonBounds::default(),
                    device: None,
                    device_button: ButtonBounds::default(),
                    gesture: None,
                    travel: Rc::new(Cell::new(None)),
                    pan_travel: Rc::new(Cell::new(None)),
                    trim_travel: Rc::new(Cell::new(None)),
                    routes: RouteBadge::default(),
                },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::default_document;

    use super::*;

    #[test]
    fn the_default_routing_has_desktop_audio_the_master_and_six_tracks() {
        let document = default_document();
        let specs = specs(&document);
        let roles: Vec<&str> = specs.iter().map(|spec| spec.role).collect();
        assert_eq!(
            roles,
            ["Input", "Master", "Track", "Track", "Track", "Track", "Track", "Track"]
        );
        assert_eq!(specs[0].name, "Desktop Audio");
        assert!(matches!(specs[0].target, MeterTarget::Source(_)));
        assert_eq!(specs[1].target, MeterTarget::Master);
        // Only the input has a trim.
        let trims: Vec<Option<f32>> = specs.iter().map(|spec| spec.trim).collect();
        assert_eq!(trims[0], Some(1.0));
        assert!(trims[1..].iter().all(Option::is_none), "{trims:?}");
        // Only the input is monitored, and it starts off.
        assert_eq!(specs[0].monitor, Some(MonitorMode::Off));
        assert!(specs[1..].iter().all(|spec| spec.monitor.is_none()));
    }
}
