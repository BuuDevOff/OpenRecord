//! The device of a strip (ADR-0427): what a source takes its sound from,
//! what an output plays on, and where the user listens, said on the strip
//! and changed there.
//!
//! The line under a strip's name opens a menu with the devices the
//! computer has now, who hears a source, and its removal. What is
//! unplugged says so on the strip, with a warning, and its menu offers the
//! devices that are there; an application that is closed is only faint,
//! since it comes back when it is opened.
//!
//! Nothing here costs while it is not needed. A menu lists its devices as
//! it opens. While the strips are shown, the engine is asked every
//! [`WATCH_PERIOD`] whether every source streams, which lists nothing; the
//! report behind Settings > Audio is read only when one does not, and the
//! playback devices only while one is named or listened on. All of it runs
//! on the background executor.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, prelude::*, ClickEvent, Context, Div, KeyDownEvent, Role, SharedString, Stateful, Task,
    Window,
};
use openrecord_application::ports::audio_device_settings::{
    AudioDeviceSettings, InputDeviceState, PlaybackDevice, PlaybackDevices,
};
use openrecord_application::ports::audio_inputs::{AudioInputOffers, InputOffers};
use openrecord_domain::audio_routing::{
    BusId, BusKind, DeviceRef, Input, InputId, InputKind, MonitorMode, NodeRef, RoutingDocument,
};

use super::draw::{keep_focus, reachable};
use super::monitor::{mode_lines, ListenEdit};
use super::panel::{MixerEvent, MixerPanel};
use super::pick::{note_bounds, Did, Line, PickMenu};
use super::rows::StripRow;
use crate::components::{chevron, ghost_button, icon, pointer_tooltip, IconName};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, icon_size, line_height, px, spacing};
use crate::views::settings::audio_choices::{
    apply_input_edit, capture_options, default_words, device_name, kind_words, options, InputEdit,
    MonitorEdit,
};

/// Time between two looks at whether every source streams.
const WATCH_PERIOD: Duration = Duration::from_secs(2);
/// Looks between two reads of the devices while one is missing, or while
/// a playback device is named or listened on: ten seconds.
const LOOKS_PER_READ: u32 = 5;

/// Which menu of a strip is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MenuKind {
    /// Who hears the source, from its headphones.
    Listening,
    /// Its device, from the line under its name.
    Device,
}

/// What a choice of a device menu does.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum StripAction {
    /// Listen to the source of the strip this way.
    Mode(MonitorMode),
    /// Change the devices of the routing.
    Edit(InputEdit),
    /// Stop listening to everything.
    StopListening,
    /// Open every audio device.
    AllDevices,
}

/// The open menu of a strip.
pub(super) struct StripMenu {
    node: NodeRef,
    kind: MenuKind,
    /// The menu.
    pub(super) menu: PickMenu<StripAction>,
}

impl StripMenu {
    /// The node whose strip opened it.
    pub(super) fn node(&self) -> NodeRef {
        self.node
    }
}

/// What is wrong with a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Trouble {
    /// Nothing.
    #[default]
    None,
    /// It is unplugged or switched off.
    Gone,
    /// An application that is not running.
    Closed,
}

/// The device of a strip as drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DeviceLine {
    /// Its name, short.
    pub(super) label: SharedString,
    /// What a screen reader and the tooltip say of it.
    pub(super) spoken: SharedString,
    /// What is wrong with it.
    pub(super) trouble: Trouble,
}

/// What the mixer knows of the devices.
pub(super) struct DeviceWatch {
    settings: Arc<dyn AudioDeviceSettings>,
    playback_port: Arc<dyn PlaybackDevices>,
    inputs: Arc<dyn AudioInputOffers>,
    /// The sources whose device is not there.
    gone: Vec<InputId>,
    /// The playback devices, once they were listed.
    pub(super) playback: Option<Vec<PlaybackDevice>>,
    /// The loop of [`WATCH_PERIOD`]; dropping it stops the loop.
    task: Option<Task<()>>,
    /// The devices the routing names, as last read for.
    read_for: Option<Named>,
    /// Edits of the devices on their way to the routing.
    pub(super) edits: usize,
}

/// What of a routing the reads of the devices depend on.
#[derive(Debug, Clone, PartialEq)]
struct Named {
    inputs: Vec<(InputId, InputKind)>,
    plays_on: Vec<Option<DeviceRef>>,
    listened: bool,
}

/// What a read of the devices found.
struct Found {
    gone: Option<Vec<InputId>>,
    playback: Option<Vec<PlaybackDevice>>,
}

impl DeviceWatch {
    pub(super) fn new(cx: &gpui::App) -> Self {
        let audio = cx.global::<UiServices>();
        Self {
            settings: Arc::clone(&audio.audio_devices),
            playback_port: Arc::clone(&audio.playback_devices),
            inputs: Arc::clone(&audio.audio_inputs),
            gone: Vec::new(),
            playback: None,
            task: None,
            read_for: None,
            edits: 0,
        }
    }

    /// Whether `device` is known not to be there.
    pub(super) fn is_missing(&self, device: &DeviceRef) -> bool {
        self.playback.as_ref().is_some_and(|devices| {
            devices
                .iter()
                .all(|listed| listed.endpoint_id != device.endpoint_id)
        })
    }
}

/// Read the devices: which sources lost theirs, and the playback devices
/// when `playback`. Blocking.
fn read(settings: &dyn AudioDeviceSettings, port: &dyn PlaybackDevices, playback: bool) -> Found {
    let gone = if settings.all_streaming() {
        Some(Vec::new())
    } else {
        settings.report().ok().map(|report| {
            let inputs = report.inputs.iter();
            inputs
                .filter(|input| input.state == InputDeviceState::Gone)
                .map(|input| InputId::from_raw(input.source.0))
                .collect()
        })
    };
    Found {
        gone,
        playback: playback.then(|| port.playback_devices().ok()).flatten(),
    }
}

/// `name` without the end of a program's file name.
fn program(name: &str) -> &str {
    name.strip_suffix(".exe").unwrap_or(name)
}

/// The device of `input`, short.
fn source_words(input: &Input, language: Language) -> String {
    match &input.kind {
        InputKind::DefaultCapture => text(Key::StripDefaultMic, language).to_owned(),
        InputKind::DefaultLoopback => text(Key::StripDefaultSound, language).to_owned(),
        InputKind::Capture(device) | InputKind::Loopback(device) => device_name(device, language),
        InputKind::Application { executable } => program(executable).to_owned(),
        kind => kind_words(kind, language),
    }
}

/// The devices the user listens on, in words, and whether none of them is
/// there.
pub(super) fn listening_devices(
    document: &RoutingDocument,
    watch: &DeviceWatch,
    language: Language,
) -> (String, bool) {
    let devices: Vec<_> = document.routes.monitoring.devices().collect();
    let default = || {
        let listed = watch.playback.iter().flatten();
        let mut defaults = listed.filter(|device| device.is_default);
        defaults.next().map_or_else(
            || text(Key::StripDefaultOutput, language).to_owned(),
            |device| device.name.clone(),
        )
    };
    let name = match devices.first() {
        Some(Some(device)) => device_name(device, language),
        _ => default(),
    };
    let gone = !devices.is_empty()
        && devices
            .iter()
            .all(|device| device.is_some_and(|device| watch.is_missing(device)));
    let more = devices.len().saturating_sub(1);
    if more == 0 {
        return (name, gone);
    }
    let slots = [("device", name.as_str()), ("count", &more.to_string())];
    (fill(Key::ListenDevices, language, &slots), gone)
}

/// The device of the strip of `node`, or `None` for one without a device.
fn line_of(
    document: &RoutingDocument,
    node: NodeRef,
    watch: &DeviceWatch,
    language: Language,
) -> Option<DeviceLine> {
    let (name, label, trouble) = match node {
        NodeRef::Input(id) => {
            let input = document.input(id)?;
            let trouble = if !watch.gone.contains(&id) {
                Trouble::None
            } else if matches!(input.kind, InputKind::Application { .. }) {
                Trouble::Closed
            } else {
                Trouble::Gone
            };
            (&input.name, source_words(input, language), trouble)
        }
        NodeRef::Bus(id) => {
            let bus = document.bus(id)?;
            let (label, gone) = if document.monitoring_bus().is_some_and(|b| b.id == id) {
                listening_devices(document, watch, language)
            } else if bus.kind == BusKind::Output {
                match document.device_output(id) {
                    Some(device) => (device_name(device, language), watch.is_missing(device)),
                    None => (text(Key::StripNoDevice, language).to_owned(), false),
                }
            } else {
                return None;
            };
            let trouble = if gone { Trouble::Gone } else { Trouble::None };
            (&bus.name, label, trouble)
        }
        _ => return None,
    };
    let key = match trouble {
        Trouble::None => Key::StripDevice,
        Trouble::Gone => Key::StripDeviceGone,
        Trouble::Closed => Key::StripAppGone,
    };
    let slots = [("name", name.as_str()), ("device", label.as_str())];
    Some(DeviceLine {
        spoken: fill(key, language, &slots).into(),
        label: label.into(),
        trouble,
    })
}

/// What a device menu lists, read as it opens.
#[derive(Default)]
pub(super) struct Listed {
    pub(super) offers: Option<Result<InputOffers, String>>,
    playback: Option<Result<Vec<PlaybackDevice>, String>>,
}

/// The lines of the devices the user listens on.
pub(super) fn listening_lines(
    document: &RoutingDocument,
    listed: &Listed,
    language: Language,
) -> Vec<Line<StripAction>> {
    let mut lines = vec![Line::Section(text(Key::ListenMenu, language).into())];
    let devices = match &listed.playback {
        None => {
            lines.push(Line::Note(text(Key::StripDeviceReading, language).into()));
            return lines;
        }
        Some(Ok(devices)) => devices.as_slice(),
        Some(Err(error)) => {
            lines.push(Line::Note(error.clone().into()));
            &[]
        }
    };
    let monitoring = &document.routes.monitoring;
    let used: Vec<Option<&DeviceRef>> = monitoring.devices().collect();
    let default = Some(default_words(devices, language));
    let first = used.first().copied().flatten();
    let (choices, _) = options(devices, first, default, &[], language);
    for (label, device) in choices {
        let id = device.as_ref().map(|device| device.endpoint_id.as_str());
        let place = used
            .iter()
            .position(|used| used.map(|used| used.endpoint_id.as_str()) == id);
        // On one device a choice replaces it; on several, each choice
        // puts a device in or out.
        let edit = match place {
            Some(place) if used.len() > 1 => MonitorEdit::Remove(place),
            None if used.len() > 1 => MonitorEdit::Add(device),
            _ => MonitorEdit::Replace(0, device),
        };
        lines.push(Line::choice(
            label,
            place.is_some(),
            StripAction::Edit(InputEdit::Listen(edit)),
        ));
    }
    lines
}

/// The line that opens every audio device.
pub(super) fn all_devices(language: Language) -> Line<StripAction> {
    Line::act(text(Key::ListenAll, language), StripAction::AllDevices)
}

fn output_lines(
    document: &RoutingDocument,
    bus: BusId,
    listed: &Listed,
    language: Language,
) -> Vec<Line<StripAction>> {
    let mut lines = vec![Line::Section(text(Key::StripPlays, language).into())];
    match &listed.playback {
        None => lines.push(Line::Note(text(Key::StripDeviceReading, language).into())),
        Some(devices) => {
            let empty = Vec::new();
            let devices = devices.as_ref().unwrap_or_else(|error| {
                lines.push(Line::Note(error.clone().into()));
                &empty
            });
            let none = Some(text(Key::StripNoDevice, language).to_owned());
            let current = document.device_output(bus);
            let (choices, place) = options(devices, current, none, &[], language);
            for (index, (label, device)) in choices.into_iter().enumerate() {
                let edit = InputEdit::PlayOn(bus, device);
                lines.push(Line::choice(label, index == place, StripAction::Edit(edit)));
            }
        }
    }
    lines.push(Line::Separator);
    lines.push(Line::act(
        text(Key::StripRemoveOutput, language),
        StripAction::Edit(InputEdit::RemoveOutput(bus)),
    ));
    lines
}

fn source_lines(
    document: &RoutingDocument,
    input: &Input,
    blocked: bool,
    listed: &Listed,
    language: Language,
) -> Vec<Line<StripAction>> {
    let mut lines = vec![Line::Section(text(Key::StripCaptures, language).into())];
    let none = InputOffers::default();
    let offers = match &listed.offers {
        None => None,
        Some(Ok(offers)) => Some(offers),
        Some(Err(error)) => {
            lines.push(Line::Note(error.clone().into()));
            Some(&none)
        }
    };
    let has_device = capture_options(input, document, &none, language).is_some();
    match offers.and_then(|offers| capture_options(input, document, offers, language)) {
        Some((choices, place)) => {
            for (index, (label, kind)) in choices.into_iter().enumerate() {
                let edit = InputEdit::Capture(input.id, kind);
                lines.push(Line::choice(label, index == place, StripAction::Edit(edit)));
            }
        }
        None if has_device => {
            lines.push(Line::Note(text(Key::StripDeviceReading, language).into()));
        }
        // A source without a device says what it is.
        None => lines.push(Line::Note(kind_words(&input.kind, language).into())),
    }
    lines.push(Line::Separator);
    lines.extend(mode_lines(input.monitor, blocked, language));
    lines.push(Line::Separator);
    lines.push(Line::act(
        text(Key::StripRemoveSource, language),
        StripAction::Edit(InputEdit::Remove(input.id)),
    ));
    lines
}

impl MixerPanel {
    /// The lines of the menu `kind` of `node`, from what was `listed`.
    fn strip_lines(
        &self,
        node: NodeRef,
        kind: MenuKind,
        listed: &Listed,
        language: Language,
    ) -> Vec<Line<StripAction>> {
        let Some(document) = &self.document else {
            return Vec::new();
        };
        let blocked = self.feeds_back(node);
        let mut lines = match node {
            NodeRef::Input(id) => match (document.input(id), kind) {
                (Some(input), MenuKind::Listening) => {
                    return mode_lines(input.monitor, blocked, language);
                }
                (Some(input), MenuKind::Device) => {
                    source_lines(document, input, blocked, listed, language)
                }
                (None, _) => return Vec::new(),
            },
            NodeRef::Bus(id) if document.monitoring_bus().is_some_and(|b| b.id == id) => {
                let mut lines = listening_lines(document, listed, language);
                lines.push(Line::Separator);
                lines
            }
            NodeRef::Bus(id) => output_lines(document, id, listed, language),
            _ => return Vec::new(),
        };
        lines.push(all_devices(language));
        lines
    }

    /// Open the menu `kind` of strip `index`, or close it if it is the
    /// one open.
    pub(super) fn toggle_strip_menu(
        &mut self,
        index: usize,
        kind: MenuKind,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(node) = self.strips.get(index).map(|row| row.node) else {
            return;
        };
        let open = self.strip_menu.as_ref();
        if open.is_some_and(|open| open.node == node && open.kind == kind) {
            self.close_strip_menu(true, cx);
            return;
        }
        let language = locale::language(cx);
        let lines = self.strip_lines(node, kind, &Listed::default(), language);
        if lines.is_empty() {
            return;
        }
        let menu = PickMenu::new(lines, cx);
        self.pending_focus = Some(menu.focus.clone());
        self.strip_menu = Some(StripMenu { node, kind, menu });
        cx.notify();
        if kind == MenuKind::Listening {
            return;
        }
        let source = matches!(node, NodeRef::Input(_));
        let read = self.list_devices(source, !source, cx);
        cx.spawn(async move |this, cx| {
            let listed = read.await;
            this.update(cx, |panel, cx| {
                let language = locale::language(cx);
                let lines = panel.strip_lines(node, kind, &listed, language);
                let open = panel.strip_menu.as_mut();
                if let Some(open) = open.filter(|o| o.node == node && o.kind == kind) {
                    open.menu.set(lines);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// List what sources can take their sound from (`offers`) and the
    /// playback devices (`playback`), on the background executor.
    pub(super) fn list_devices(
        &self,
        offers: bool,
        playback: bool,
        cx: &gpui::App,
    ) -> Task<Listed> {
        let inputs = Arc::clone(&self.devices.inputs);
        let port = Arc::clone(&self.devices.playback_port);
        cx.background_executor().spawn(async move {
            Listed {
                offers: offers.then(|| inputs.offers().map_err(|error| error.to_string())),
                playback: playback
                    .then(|| port.playback_devices().map_err(|error| error.to_string())),
            }
        })
    }

    /// Close the open menu; `refocus` gives the focus back to its button.
    pub(super) fn close_strip_menu(&mut self, refocus: bool, cx: &mut Context<'_, Self>) {
        let Some(open) = self.strip_menu.take() else {
            return;
        };
        if refocus {
            if let Some(row) = self.strips.iter().find(|row| row.node == open.node) {
                self.pending_focus = Some(match open.kind {
                    MenuKind::Listening => row.focus.monitor.clone(),
                    MenuKind::Device => row.focus.device.clone(),
                });
            }
        }
        cx.notify();
    }

    /// What a key or a press did to the open menu.
    fn strip_menu_did(
        &mut self,
        did: Option<Did<StripAction>>,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match did {
            Some(Did::Stayed) => cx.notify(),
            Some(Did::Closed) => self.close_strip_menu(true, cx),
            None => self.close_strip_menu(false, cx),
            Some(Did::Chose(action)) => {
                let node = self.strip_menu.as_ref().map(|open| open.node);
                self.close_strip_menu(true, cx);
                match (action, node) {
                    (StripAction::Mode(mode), Some(node)) => {
                        let index = self.strips.iter().position(|row| row.node == node);
                        if let Some(index) = index {
                            self.change_listening(index, ListenEdit::Mode(mode), cx);
                        }
                    }
                    (action, _) => self.do_device_action(action, cx),
                }
            }
        }
    }

    /// Do what a device menu of the strips or of the header chose.
    pub(super) fn do_device_action(&mut self, action: StripAction, cx: &mut Context<'_, Self>) {
        match action {
            StripAction::Mode(_) => {}
            StripAction::StopListening => self.stop_listening(cx),
            StripAction::AllDevices => cx.emit(MixerEvent::AllDevices),
            StripAction::Edit(edit) => self.edit_devices(edit, cx),
        }
    }

    /// Make a change of the devices, on the background executor.
    fn edit_devices(&mut self, edit: InputEdit, cx: &mut Context<'_, Self>) {
        let Some(routing) = self.routing.clone() else {
            return;
        };
        self.devices.edits += 1;
        self.error = None;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    apply_input_edit(&routing, edit).map_err(|error| error.to_string())
                })
                .await;
            this.update(cx, |panel, cx| {
                panel.devices.edits -= 1;
                if let Err(error) = result {
                    let slots = [("error", error.as_str())];
                    let said = fill(Key::StripDeviceNotChanged, locale::language(cx), &slots);
                    panel.error = Some(said.into());
                }
                panel.reload(cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Say the devices of the strips again, and read them when the
    /// routing now names others.
    pub(super) fn show_devices(&mut self, cx: &mut Context<'_, Self>) {
        let Some(document) = &self.document else {
            return;
        };
        let language = locale::language(cx);
        let mut changed = false;
        for row in &mut self.strips {
            let line = line_of(document, row.node, &self.devices, language);
            if row.device != line {
                row.device = line;
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
        let named = Named {
            inputs: document
                .inputs
                .iter()
                .map(|input| (input.id, input.kind.clone()))
                .collect(),
            plays_on: document
                .routes
                .monitoring
                .devices()
                .map(Option::<&_>::cloned)
                .chain(
                    document
                        .buses
                        .iter()
                        .map(|bus| document.device_output(bus.id).cloned()),
                )
                .collect(),
            listened: self.listening.on,
        };
        if self.devices.read_for.as_ref() != Some(&named) {
            self.devices.read_for = Some(named);
            self.read_devices(cx);
        }
    }

    /// Whether what the playback devices are matters: one is named, or
    /// the user listens.
    fn plays(&self) -> bool {
        self.devices
            .read_for
            .as_ref()
            .is_some_and(|named| named.listened || named.plays_on.iter().any(Option::is_some))
    }

    fn read_devices(&mut self, cx: &mut Context<'_, Self>) {
        let settings = Arc::clone(&self.devices.settings);
        let port = Arc::clone(&self.devices.playback_port);
        let playback = self.plays();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { read(&*settings, &*port, playback) })
                .await;
            this.update(cx, |panel, cx| panel.devices_found(found, cx))
                .ok();
        })
        .detach();
    }

    fn devices_found(&mut self, found: Found, cx: &mut Context<'_, Self>) {
        let mut changed = false;
        if let Some(gone) = found.gone.filter(|gone| *gone != self.devices.gone) {
            self.devices.gone = gone;
            changed = true;
        }
        if found.playback.is_some() && found.playback != self.devices.playback {
            self.devices.playback = found.playback;
            changed = true;
        }
        if changed {
            self.show_listening(cx);
            self.show_devices(cx);
        }
    }

    /// Watch the devices (`on`) while the strips are shown, or stop.
    pub(super) fn watch_devices(&mut self, on: bool, cx: &mut Context<'_, Self>) {
        if !on {
            self.devices.task = None;
            return;
        }
        if self.devices.task.is_some() {
            return;
        }
        let settings = Arc::clone(&self.devices.settings);
        self.devices.task = Some(cx.spawn(async move |this, cx| {
            let mut looks = 0_u32;
            let mut streaming = true;
            loop {
                cx.background_executor().timer(WATCH_PERIOD).await;
                let port = Arc::clone(&settings);
                let now = cx
                    .background_executor()
                    .spawn(async move { port.all_streaming() })
                    .await;
                looks = (looks + 1) % LOOKS_PER_READ;
                // At once when a device goes or comes back, then seldom.
                let due = looks == 0;
                let turned = now != streaming;
                streaming = now;
                let read = this.update(cx, |panel, cx| {
                    if turned || (due && (!now || panel.plays())) {
                        panel.read_devices(cx);
                    }
                });
                if read.is_err() {
                    return;
                }
            }
        }));
    }

    /// The open menu of the strip of `row`, when it is of `kind`.
    pub(super) fn strip_menu_view(
        &self,
        row: &StripRow,
        kind: MenuKind,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let open = self
            .strip_menu
            .as_ref()
            .filter(|open| open.node == row.node && open.kind == kind)?;
        let (selector, name, button) = match kind {
            MenuKind::Listening => (
                "mixer-monitor-menu",
                Key::MonitorMenuName,
                &row.monitor_button,
            ),
            MenuKind::Device => (
                "mixer-device-menu",
                Key::StripDeviceMenu,
                &row.device_button,
            ),
        };
        Some(open.menu.render(
            selector,
            text(name, locale::language(cx)),
            button,
            palette,
            window,
            cx,
            |panel| panel.strip_menu.as_mut().map(|open| &mut open.menu),
            Self::strip_menu_did,
        ))
    }
}

/// The device of strip `index`, a button that opens its menu (`menu`, when
/// open).
#[allow(clippy::too_many_arguments)]
pub(super) fn device_button(
    index: usize,
    row: &StripRow,
    line: &DeviceLine,
    menu: Option<Div>,
    keyboard: bool,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Stateful<Div> {
    let color = match line.trouble {
        Trouble::None => palette.text_muted,
        Trouble::Gone => palette.error_text,
        Trouble::Closed => palette.text_faint,
    };
    let button =
        ghost_button(("mixer-device", index), false, false, palette)
            .debug_selector(move || format!("mixer-device-{index}"))
            .role(Role::Button)
            .aria_label(line.spoken.clone())
            .aria_expanded(menu.is_some())
            .flex_1()
            .min_w(px(0.0))
            .h(px(line_height::CAPTION))
            .px(px(2.0))
            .gap(px(2.0))
            .justify_start()
            .text_size(px(font_size::CAPTION))
            .line_height(px(line_height::CAPTION - 2.0))
            .text_color(color)
            .when(menu.is_some(), |button| button.bg(palette.raised_hover))
            .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                panel.toggle_strip_menu(index, MenuKind::Device, cx);
            }))
            .on_key_down(cx.listener(move |panel, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "down" && !event.keystroke.modifiers.modified() {
                    panel.toggle_strip_menu(index, MenuKind::Device, cx);
                    cx.stop_propagation();
                }
            }))
            .child(note_bounds(&row.device_button))
            .children((line.trouble == Trouble::Gone).then(|| {
                icon(IconName::Warning, icon_size::SM, palette.error_text).into_any_element()
            }))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .child(line.label.clone()),
            )
            .child(chevron(true, icon_size::SM - spacing::XS / 2.0, color));
    let button = reachable(
        keep_focus(button),
        &row.focus.device,
        keyboard,
        palette,
        window,
    );
    match menu {
        Some(menu) => button.child(menu),
        None => pointer_tooltip(
            button,
            ("mixer-device-tip", index),
            line.spoken.clone(),
            palette,
            window,
            cx,
        ),
    }
}
