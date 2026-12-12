//! Sample data and typing for the Destinations page, used by the debug
//! start state of the Settings tab (`settings/debug_start.rs`). Compiled
//! only with `debug_assertions`.
//!
//! Everything here is made up: channels start with "Sample", servers end
//! in `.invalid` (RFC 2606, a name that can never resolve), and the one
//! stored key is the stand-in `not-a-real-key`. It goes through the same
//! ports and the same input path as the user would.

use gpui::{App, Context, EntityInputHandler, FocusHandle, Focusable, Window};
use openrecord_application::ports::destinations::Secret;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::{Destination, Protocol};

use super::store::{self, Ports};
use super::{services, Flow, NO_STORAGE};
use crate::views::settings::SettingsView;

/// A field of the add flow that the debug start can focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views::settings) enum Field {
    /// The picker's search.
    Search,
    /// The form's channel.
    Channel,
    /// The form's server address.
    Url,
    /// The form's key.
    Key,
}

/// The stand-in key stored for the first sample destination.
const SAMPLE_KEY: &str = "not-a-real-key";

/// The three sample destinations, without identifiers: what a user with
/// a studio feed, a disabled backup and a destination whose platform left
/// the catalog would see. The second has a long address, to show how a
/// row truncates it.
fn samples() -> [(Destination, Option<Secret>); 3] {
    let destination =
        |platform: PlatformId, channel: &str, protocol: Protocol, url: &str, enabled: bool| {
            Destination {
                id: DestinationId::from_raw(0),
                platform,
                channel: channel.to_owned(),
                protocol,
                ingest_url: Some(url.to_owned()),
                enabled,
            }
        };
    [
        (
            destination(
                PlatformId::custom(),
                "Sample studio feed",
                Protocol::Rtmps,
                "rtmps://ingest.example.invalid/live",
                true,
            ),
            Some(Secret::new(SAMPLE_KEY)),
        ),
        (
            destination(
                PlatformId::custom(),
                "Sample backup over SRT",
                Protocol::Srt,
                "srt://backup-ingest-with-a-long-host-name.region-eu-west.example.invalid:9000?latency=200",
                false,
            ),
            None,
        ),
        (
            destination(
                PlatformId::new("sample-retired-platform"),
                "Sample channel on a retired platform",
                Protocol::Whip,
                "https://whip.example.invalid/endpoint",
                true,
            ),
            None,
        ),
    ]
}

/// The identifier of the destination at `position` in the list, from 1.
pub(in crate::views::settings) fn destination_at(
    position: usize,
    cx: &App,
) -> Option<DestinationId> {
    let listed = services(cx)?.destinations.list().ok()?;
    listed
        .get(position.checked_sub(1)?)
        .map(|destination| destination.id)
}

impl SettingsView {
    /// Write the sample destinations through the ports, unless some are
    /// configured already. Returns how many were written.
    pub(in crate::views::settings) fn demo_seed(
        &mut self,
        cx: &mut Context<'_, Self>,
    ) -> Result<usize, String> {
        let services = services(cx).ok_or_else(|| NO_STORAGE.to_owned())?;
        let ports = Ports {
            destinations: services.destinations.as_ref(),
            credentials: services.credentials.as_ref(),
        };
        let listed = ports
            .destinations
            .list()
            .map_err(|error| format!("Sample destinations not written: {error}."))?;
        if !listed.is_empty() {
            return Ok(0);
        }
        let mut written = 0;
        for (sample, key) in samples() {
            store::add(
                ports,
                &mut self.destinations.ids,
                |id| Destination { id, ..sample },
                key,
            )
            .map_err(|error| format!("Sample destinations not written: {error}."))?;
            written += 1;
        }
        Ok(written)
    }

    /// The focus handle of `field`, if the page shows it.
    pub(in crate::views::settings) fn demo_field_focus(
        &self,
        field: Field,
        cx: &App,
    ) -> Option<FocusHandle> {
        let input = match (&self.destinations.flow, field) {
            (Flow::Picker(picker), Field::Search) => &picker.search,
            (Flow::Form(form), Field::Channel) => &form.channel,
            (Flow::Form(form), Field::Url) => &form.url,
            (Flow::Form(form), Field::Key) => &form.key,
            _ => return None,
        };
        Some(input.read(cx).focus_handle(cx))
    }

    /// Type values that fail validation into the open add form, through
    /// the same input path as the keyboard, then validate as a press of
    /// Save would, without saving: a channel the sample destinations
    /// already use, an `srt://` address without a port (wrong for every
    /// protocol), and a key with spaces.
    pub(in crate::views::settings) fn demo_fill_invalid(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), String> {
        let Flow::Form(form) = &mut self.destinations.flow else {
            return Err("OPENRECORD_UI_DEMO=invalid needs an open add form.".to_owned());
        };
        let fields = [
            (form.channel.clone(), "Sample studio feed"),
            (form.url.clone(), "srt://ingest.example.invalid"),
            (form.key.clone(), "not a real key"),
        ];
        form.model.attempted = true;
        for (input, text) in fields {
            input.update(cx, |input, cx| {
                input.replace_text_in_range(None, text, window, cx);
            });
        }
        // Whatever the outcome, the form stays open: nothing is saved.
        let _ = self.validate_form(cx);
        cx.notify();
        Ok(())
    }
}
