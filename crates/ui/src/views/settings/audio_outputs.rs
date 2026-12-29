//! The device outputs of the Audio page (TASK.md 6.1x, ADR-0361): the
//! mix played on other devices, a virtual cable or a second card, each
//! added, given another device and removed here.
//!
//! An output added here plays every source of the Master mix, and goes on
//! doing so when a source is added; the patchbay sends it less.

use crate::views::settings::page::{section_title, settings_panel};
use gpui::{div, prelude::*, Context, Div};
use openrecord_domain::audio_routing::limits::MAX_DEVICE_OUTPUTS;
use openrecord_domain::audio_routing::{BusKind, DeviceRef, RoutingDocument};

use super::audio_choices::{options, InputEdit};
use super::audio_inputs::{device_row, Part};
use super::page::note;
use super::SettingsView;
use crate::locale::{self, fill, text, Key};
use crate::theme::Palette;

impl SettingsView {
    /// The Outputs panel.
    pub(super) fn outputs_panel(
        &mut self,
        document: &RoutingDocument,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let said = |key| text(key, language);
        let panel = settings_panel(palette)
            .child(section_title(said(Key::AudioOutputsTitle), None, palette))
            .child(note(said(Key::AudioOutputsCaption), palette));
        let devices = match self.playback(language) {
            Ok(devices) => devices,
            Err(line) => return panel.child(note(line, palette)),
        };
        let mut rows = div().flex().flex_col();
        let mut taken: Vec<&DeviceRef> = Vec::new();
        for bus in document.buses.iter().filter(|b| b.kind == BusKind::Output) {
            let id = bus.id;
            let current = document.device_output(id);
            taken.extend(current);
            let nowhere = Some(said(Key::PatchPlaysNowhere).to_owned());
            let (offers, selected) = options(&devices, current, nowhere, &[], language);
            let control = self.offer_select(
                "audio-output-device",
                id.get(),
                bus.name.clone(),
                offers,
                selected,
                palette,
                move |device| InputEdit::PlayOn(id, device),
                cx,
            );
            let name = fill(
                Key::AudioSourceRemoveName,
                language,
                &[("source", &bus.name)],
            );
            let remove = self.take_away_button(
                "audio-output-remove",
                id.get(),
                name,
                palette,
                InputEdit::RemoveOutput(id),
                cx,
            );
            let row = device_row(bus.name.clone(), None, control, Some(remove), palette);
            rows = rows.child(row);
        }
        let (offers, _) = options(&devices, None, None, &taken, language);
        let add = if document.routes.device_outputs.len() >= MAX_DEVICE_OUTPUTS {
            let max = MAX_DEVICE_OUTPUTS.to_string();
            note(
                fill(Key::AudioOutputsFull, language, &[("max", &max)]),
                palette,
            )
        } else if offers.is_empty() {
            note(said(Key::MonitorDeviceNoOther), palette)
        } else {
            self.add_row(
                "audio-output-add",
                said(Key::AudioOutputsAdd),
                &offers,
                palette,
                |name, device| Some(InputEdit::AddOutput(name, device?)),
                cx,
            )
        };
        panel
            .child(rows)
            .child(add)
            .children(self.edit_problem_line(Part::Outputs, palette, cx))
    }
}
