//! Listening as one switch (ADR-0427): hear an input, stop hearing it,
//! stop hearing everything.
//!
//! Three things of the routing make a source heard on the monitoring
//! bus: its monitoring mode (ADR-0154), a link drawn into the bus, its
//! own or that of a bus it feeds, and solo, its own or that of a node it
//! feeds. Someone who hears themself knows none of them, so to stop
//! listening here undoes whichever it is, in one undo step:
//!
//! - an input monitored beside its other routes is monitored no more;
//! - an input monitored *only* is muted and keeps its mode. Turned off,
//!   that mode would send it into the recording and the stream, where the
//!   user chose not to have it. To listen to it again unmutes it;
//! - a link that still carries the source into the bus is muted, not
//!   removed: it stays in the patch bay, where a click brings it back;
//! - a solo that makes it heard is released. Solo changes only what the
//!   monitoring buses hear.
//!
//! What a device output plays (ADR-0323) is no listening: it may be a
//! virtual cable another program needs, so it is left alone.

use openrecord_domain::audio_routing::{
    validate, BusId, Connection, Input, InputId, MonitorMode, NodeRef, RoutingCommand,
    RoutingDocument, Strip,
};

use super::{AudioRoutingError, AudioRoutingService, EditOutcome};
use crate::services::audio_plan::heard::feeders;

/// Whether the switch of `input` shows it is listened to: it is monitored
/// (when monitored only, while it is not muted) and there is a monitoring
/// bus to hear it, or that bus hears it another way (`heard`, from
/// [`AudioRoutingService::heard_on_monitor`]).
#[must_use]
pub fn is_listened(document: &RoutingDocument, input: &Input, heard: bool) -> bool {
    heard
        || document.monitoring_bus().is_some()
            && match input.monitor {
                MonitorMode::Off => false,
                MonitorMode::MonitorOnly => !input.strip.muted,
                MonitorMode::MonitorAndOutput => true,
            }
}

/// A draft being changed, with the commands that change it.
struct Work {
    document: RoutingDocument,
    commands: Vec<RoutingCommand>,
}

impl Work {
    fn new(draft: &RoutingDocument) -> Self {
        Self {
            document: draft.clone(),
            commands: Vec::new(),
        }
    }

    fn push(&mut self, command: RoutingCommand) {
        // Every command here updates something the document holds.
        if command.apply(&mut self.document).is_ok() {
            self.commands.push(command);
        }
    }

    fn command(self) -> Option<RoutingCommand> {
        (!self.commands.is_empty()).then_some(RoutingCommand::Batch(self.commands))
    }

    /// Stop the monitoring of `input` by its mode.
    fn stop_monitoring(&mut self, input: InputId) {
        let Some(input) = self.document.input(input).cloned() else {
            return;
        };
        match input.monitor {
            MonitorMode::Off => {}
            MonitorMode::MonitorOnly if input.strip.muted => {}
            MonitorMode::MonitorOnly => self.push(RoutingCommand::SetStrip {
                node: NodeRef::Input(input.id),
                strip: Strip {
                    muted: true,
                    ..input.strip
                },
            }),
            MonitorMode::MonitorAndOutput => {
                self.push(RoutingCommand::UpdateInput(Box::new(Input {
                    monitor: MonitorMode::Off,
                    ..input
                })));
            }
        }
    }

    /// Release the solo of `node`, if it has one.
    fn release_solo(&mut self, node: NodeRef) {
        let Some(strip) = self.document.strip(node).filter(|strip| strip.solo) else {
            return;
        };
        self.push(RoutingCommand::SetStrip {
            node,
            strip: Strip {
                solo: false,
                ..strip
            },
        });
    }

    /// Mute the links from `from` (`None`: from any node) into `bus`.
    fn mute_links(&mut self, from: Option<NodeRef>, bus: BusId) {
        let links: Vec<Connection> = self
            .document
            .connections
            .iter()
            .filter(|c| c.to == NodeRef::Bus(bus) && !c.muted)
            .filter(|c| from.is_none_or(|from| c.from == from))
            .cloned()
            .collect();
        for link in links {
            self.push(RoutingCommand::UpdateConnection(Box::new(Connection {
                muted: true,
                ..link
            })));
        }
    }

    /// Stop hearing `input`, however it is heard.
    fn silence(&mut self, input: InputId) {
        self.stop_monitoring(input);
        let Some(bus) = self.document.monitoring_bus().map(|bus| bus.id) else {
            return;
        };
        // A released solo gives the bus its drawn links back, and muting
        // one may leave another path: look again until none is left. Each
        // round takes a solo or a link away, so this ends.
        loop {
            let done = self.commands.len();
            let Ok(valid) = validate(&self.document) else {
                return;
            };
            for node in feeders(&valid, input, bus) {
                self.release_solo(node);
                self.mute_links(Some(node), bus);
            }
            if self.commands.len() == done {
                return;
            }
        }
    }
}

/// What stops `input` from being heard, or `None` when it is not.
fn stop_one(draft: &RoutingDocument, input: InputId) -> Option<RoutingCommand> {
    let mut work = Work::new(draft);
    work.silence(input);
    work.command()
}

/// What stops everything from being heard, or `None` when nothing is.
fn stop_all(draft: &RoutingDocument) -> Option<RoutingCommand> {
    let mut work = Work::new(draft);
    for input in &draft.inputs {
        work.stop_monitoring(input.id);
    }
    if let Some(bus) = draft.monitoring_bus().map(|bus| bus.id) {
        for node in draft.nodes() {
            work.release_solo(node);
        }
        work.mute_links(None, bus);
    }
    work.command()
}

/// Whether something of `document` is set to be listened to, so that
/// [`AudioRoutingService::stop_listening`] has something to do.
#[must_use]
pub fn can_stop_listening(document: &RoutingDocument) -> bool {
    stop_all(document).is_some()
}

impl AudioRoutingService {
    /// Listen to `input` (`on`), or stop hearing it whatever makes it
    /// heard (see the module), as one undo step. An input that was not
    /// monitored is listened to beside its other routes
    /// ([`MonitorMode::MonitorAndOutput`]), so that listening never takes
    /// it out of the recording or the stream.
    ///
    /// # Errors
    ///
    /// As [`set_input_monitoring`](Self::set_input_monitoring).
    pub fn set_listening(
        &self,
        input: InputId,
        on: bool,
    ) -> Result<EditOutcome, AudioRoutingError> {
        if !on {
            return self.edit_with(|draft| stop_one(draft, input));
        }
        let only = self
            .draft()
            .input(input)
            .is_some_and(|input| input.monitor == MonitorMode::MonitorOnly);
        if !only {
            return self.set_input_monitoring(input, MonitorMode::MonitorAndOutput);
        }
        // Its bus may have been removed since; then what muted it.
        self.set_input_monitoring(input, MonitorMode::MonitorOnly)?;
        self.edit_with(|draft| {
            let strip = draft.input(input)?.strip;
            strip.muted.then_some(RoutingCommand::SetStrip {
                node: NodeRef::Input(input),
                strip: Strip {
                    muted: false,
                    ..strip
                },
            })
        })
    }

    /// Stop hearing everything on the monitoring bus, as one undo step:
    /// afterwards [`heard_on_monitor`](Self::heard_on_monitor) is empty.
    /// Nothing recorded or streamed changes.
    ///
    /// # Errors
    ///
    /// Those of an edit (storage, engine).
    pub fn stop_listening(&self) -> Result<EditOutcome, AudioRoutingError> {
        self.edit_with(|draft| stop_all(draft))
    }
}

#[cfg(test)]
#[path = "listening_tests.rs"]
mod tests;
