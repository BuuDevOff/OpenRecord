//! Buses played on a device of their own (TASK.md 6.1x, ADR-0323).

use super::commands::{CommandError, RoutingCommand};
use super::ids::BusId;
use super::model::{BusKind, DeviceRef, NodeRef, RoutingDocument};
use super::routes::DeviceOutput;

impl RoutingDocument {
    /// The device `bus` plays on, when it is a device output with one.
    #[must_use]
    pub fn device_output(&self, bus: BusId) -> Option<&DeviceRef> {
        self.routes
            .device_outputs
            .iter()
            .find(|output| output.bus == bus)
            .map(|output| &output.device)
    }

    /// A command making the device output `bus` play on `device` (`None`:
    /// nowhere), as one undo step, or `None` when it already does. How
    /// many buses may play is the validation's to say.
    ///
    /// # Errors
    ///
    /// [`CommandError::UnknownNode`] when `bus` is no device output of
    /// the document.
    pub fn device_output_command(
        &self,
        bus: BusId,
        device: Option<DeviceRef>,
    ) -> Result<Option<RoutingCommand>, CommandError> {
        if self.bus(bus).is_none_or(|b| b.kind != BusKind::Output) {
            return Err(CommandError::UnknownNode(NodeRef::Bus(bus)));
        }
        if self.device_output(bus) == device.as_ref() {
            return Ok(None);
        }
        let mut routes = self.routes.clone();
        let outputs = &mut routes.device_outputs;
        match (outputs.iter_mut().find(|o| o.bus == bus), device) {
            (Some(output), Some(device)) => output.device = device,
            (None, Some(device)) => outputs.push(DeviceOutput { bus, device }),
            (_, None) => outputs.retain(|output| output.bus != bus),
        }
        Ok(Some(RoutingCommand::SetRoutes(Box::new(routes))))
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::ChannelLayout;

    use super::*;
    use crate::audio_routing::limits::MAX_DEVICE_OUTPUTS;
    use crate::audio_routing::node_editor::scene::Scene;
    use crate::audio_routing::{default_document, validate, RoutingIssue};

    fn device(id: &str) -> DeviceRef {
        DeviceRef {
            endpoint_id: id.into(),
            name_hint: Some(format!("The {id}")),
            stable_id: None,
        }
    }

    fn add_output(document: &mut RoutingDocument) -> BusId {
        document
            .add_bus_command("Out", BusKind::Output, ChannelLayout::Stereo)
            .apply(document)
            .unwrap();
        document.buses.last().unwrap().id
    }

    fn play(document: &mut RoutingDocument, bus: BusId, on: Option<DeviceRef>) {
        let command = document.device_output_command(bus, on).unwrap().unwrap();
        command.apply(document).unwrap();
    }

    #[test]
    fn an_output_plays_on_the_device_chosen_until_it_is_undone_or_removed() {
        let mut document = default_document();
        let bus = add_output(&mut document);
        validate(&document).unwrap();
        assert_eq!(document.device_output(bus), None);

        let before = document.clone();
        let command = document
            .device_output_command(bus, Some(device("cable")))
            .unwrap()
            .unwrap();
        let undo = command.apply(&mut document).unwrap();
        assert_eq!(document.device_output(bus), Some(&device("cable")));
        validate(&document).unwrap();
        assert_eq!(
            document.device_output_command(bus, Some(device("cable"))),
            Ok(None)
        );
        let scene = Scene::build(&document, &[]);
        assert!(scene
            .nodes()
            .iter()
            .any(|n| n.title == "Out \u{2192} The cable"));

        undo.apply(&mut document).unwrap();
        assert_eq!(document, before);
        play(&mut document, bus, Some(device("cable")));
        play(&mut document, bus, Some(device("speakers")));
        assert_eq!(document.routes.device_outputs.len(), 1);
        play(&mut document, bus, None);
        assert_eq!(document, before);

        play(&mut document, bus, Some(device("cable")));
        let node = NodeRef::Bus(bus);
        RoutingCommand::Remove { node }
            .apply(&mut document)
            .unwrap();
        assert_eq!(document.routes.device_outputs, []);
        validate(&document).unwrap();
    }

    #[test]
    fn only_device_outputs_play_and_only_a_few_of_them() {
        let mut document = default_document();
        let master = document.master().unwrap().id;
        assert_eq!(
            document.device_output_command(master, Some(device("speakers"))),
            Err(CommandError::UnknownNode(NodeRef::Bus(master)))
        );
        let outputs = &mut document.routes.device_outputs;
        outputs.push(DeviceOutput {
            bus: master,
            device: device("speakers"),
        });
        outputs.push(outputs[0].clone());
        let issues = validate(&document).unwrap_err();
        assert!(issues.contains(&RoutingIssue::NotADeviceOutput(master)));
        assert!(issues
            .iter()
            .any(|i| matches!(i, RoutingIssue::InvalidValue { .. })));

        document.routes.device_outputs.clear();
        for index in 0..=MAX_DEVICE_OUTPUTS {
            validate(&document).unwrap();
            let bus = add_output(&mut document);
            play(&mut document, bus, Some(device(&index.to_string())));
        }
        assert_eq!(
            validate(&document).unwrap_err(),
            [RoutingIssue::TooMany {
                what: "device outputs",
                count: MAX_DEVICE_OUTPUTS + 1,
                max: MAX_DEVICE_OUTPUTS,
            }]
        );
    }
}
