//! Sends to Aux buses (TASK.md 6.6, ADR-0184).
//!
//! A send is not a kind of its own: it is a [`Connection`] whose
//! destination is a bus of kind [`BusKind::Aux`]. Its gain is the send
//! level, its mute silences that send only, and its tap point says
//! whether it reads its source before the fader ([`TapPoint::PreFader`]:
//! the source's fader, mute and pan do not reach it), before its effects
//! too ([`TapPoint::PreEffects`], ADR-0352) or after everything
//! ([`TapPoint::PostFader`]: it follows them). Its channel map, if any,
//! is kept by every edit made here.
//!
//! This module gives the views of a mixer strip what they need: the
//! sends of a node ([`RoutingDocument::sends_of`]), the Aux buses it may
//! still send to ([`RoutingDocument::send_targets`]), and the commands
//! that add, change and remove a send, each one undo step. A send is
//! added with [`check_connect`], so a send that would close a feedback
//! loop, double a connection or break the routing is refused before it
//! reaches the routing.

use thiserror::Error;

use super::commands::RoutingCommand;
use super::ids::{BusId, ConnectionId};
use super::limits::is_valid_gain;
use super::model::{BusKind, Connection, NodeRef, RoutingDocument, TapPoint};
use super::node_editor::edit::{check_connect, link_tap_command, EditError};

/// One send: a connection into an Aux bus, as a strip shows it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AuxSend {
    /// The connection it is.
    pub connection: ConnectionId,
    /// The node that sends.
    pub from: NodeRef,
    /// The Aux bus it feeds.
    pub aux: BusId,
    /// What it sets.
    pub settings: SendSettings,
}

/// What a send sets: its level, its mute and where it reads its source.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SendSettings {
    /// Linear level (1.0 = unity), in `0..=MAX_GAIN`.
    pub level: f32,
    /// Silences this send only.
    pub muted: bool,
    /// Before the source's effects, before its fader or after it.
    pub tap: TapPoint,
}

impl SendSettings {
    fn of(connection: &Connection) -> Self {
        Self {
            level: connection.gain,
            muted: connection.muted,
            tap: connection.tap,
        }
    }
}

/// Why a send edit was refused. The document is unchanged (its
/// identifier counter aside).
#[derive(Debug, Clone, PartialEq, Error)]
pub enum SendError {
    /// The bus does not exist or is not an Aux bus.
    #[error("{0} is not an Aux bus")]
    NotAnAux(BusId),
    /// The connection does not exist or does not enter an Aux bus.
    #[error("{0} is not a send")]
    NotASend(ConnectionId),
    /// A level outside silence to +24 dB.
    #[error("the level of {0} must be from silence to +24 dB")]
    InvalidLevel(ConnectionId),
    /// The send cannot be added: an unknown source, a connection that
    /// already joins the two nodes, a feedback loop, a full routing, or
    /// an issue the routing did not have. Or it cannot read the source
    /// where it is asked to: another send to the same bus does.
    #[error(transparent)]
    Refused(#[from] EditError),
}

impl RoutingDocument {
    /// Whether `node` is an Aux bus of the document.
    #[must_use]
    pub fn is_aux(&self, node: NodeRef) -> bool {
        match node {
            NodeRef::Bus(id) => self.bus(id).is_some_and(|b| b.kind == BusKind::Aux),
            _ => false,
        }
    }

    /// The send of `connection`, if it is one.
    #[must_use]
    pub fn send(&self, connection: ConnectionId) -> Option<AuxSend> {
        let c = self.connection(connection)?;
        let NodeRef::Bus(aux) = c.to else {
            return None;
        };
        self.is_aux(c.to).then(|| AuxSend {
            connection: c.id,
            from: c.from,
            aux,
            settings: SendSettings::of(c),
        })
    }

    /// The sends of `from`, in the order of the connections.
    #[must_use]
    pub fn sends_of(&self, from: NodeRef) -> Vec<AuxSend> {
        self.connections
            .iter()
            .filter(|c| c.from == from)
            .filter_map(|c| self.send(c.id))
            .collect()
    }

    /// The Aux buses `from` may still send to, in the order of the
    /// buses: those it has no connection to and that
    /// [`check_connect`] accepts.
    #[must_use]
    pub fn send_targets(&self, from: NodeRef) -> Vec<BusId> {
        self.buses
            .iter()
            .filter(|b| b.kind == BusKind::Aux)
            .filter(|b| check_connect(self, from, NodeRef::Bus(b.id)).is_ok())
            .map(|b| b.id)
            .collect()
    }

    /// A command adding a send from `from` to the Aux bus `aux` at unity,
    /// reading `tap`. Allocates the connection's identifier.
    ///
    /// # Errors
    ///
    /// [`SendError::NotAnAux`] when `aux` is not an Aux bus;
    /// [`SendError::Refused`] with the reason [`check_connect`] gives.
    pub fn add_send_command(
        &mut self,
        from: NodeRef,
        aux: BusId,
        tap: TapPoint,
    ) -> Result<RoutingCommand, SendError> {
        let to = NodeRef::Bus(aux);
        if !self.is_aux(to) {
            return Err(SendError::NotAnAux(aux));
        }
        check_connect(self, from, to)?;
        Ok(self.connect_command(from, to, tap))
    }

    /// A command giving the send `connection` the settings `settings`,
    /// its channel map kept, or `None` when it already has them.
    ///
    /// # Errors
    ///
    /// [`SendError::NotASend`] for a connection that is not a send;
    /// [`SendError::InvalidLevel`] for a level outside `0..=MAX_GAIN`;
    /// [`SendError::Refused`] with the reason [`link_tap_command`] gives.
    pub fn set_send_command(
        &self,
        connection: ConnectionId,
        settings: SendSettings,
    ) -> Result<Option<RoutingCommand>, SendError> {
        let send = self
            .send(connection)
            .ok_or(SendError::NotASend(connection))?;
        if !is_valid_gain(settings.level) {
            return Err(SendError::InvalidLevel(connection));
        }
        let current = send.settings;
        if current.level.to_bits() == settings.level.to_bits()
            && current.muted == settings.muted
            && current.tap == settings.tap
        {
            return Ok(None);
        }
        if current.tap != settings.tap {
            link_tap_command(self, connection, settings.tap)?;
        }
        let Some(existing) = self.connection(connection) else {
            return Err(SendError::NotASend(connection));
        };
        Ok(Some(RoutingCommand::UpdateConnection(Box::new(
            Connection {
                gain: settings.level,
                muted: settings.muted,
                tap: settings.tap,
                ..existing.clone()
            },
        ))))
    }

    /// A command removing the send `connection`.
    ///
    /// # Errors
    ///
    /// [`SendError::NotASend`] for a connection that is not a send.
    pub fn remove_send_command(
        &self,
        connection: ConnectionId,
    ) -> Result<RoutingCommand, SendError> {
        self.send(connection)
            .map(|_| RoutingCommand::Disconnect { connection })
            .ok_or(SendError::NotASend(connection))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_routing::limits::MAX_GAIN;
    use crate::audio_routing::model::{ChannelRoute, InputKind};
    use crate::audio_routing::{default_document, validate, ChannelLayout};

    struct Fixture {
        document: RoutingDocument,
        desktop: NodeRef,
        master: NodeRef,
        reverb: BusId,
        cue: BusId,
    }

    fn add_aux(document: &mut RoutingDocument, name: &str) -> BusId {
        let command = document.add_bus_command(name, BusKind::Aux, ChannelLayout::Stereo);
        command.apply(document).unwrap();
        document.buses.last().unwrap().id
    }

    fn fixture() -> Fixture {
        let mut document = default_document();
        let reverb = add_aux(&mut document, "Reverb");
        let cue = add_aux(&mut document, "Cue");
        let desktop = NodeRef::Input(document.inputs[0].id);
        let master = NodeRef::Bus(document.master().unwrap().id);
        Fixture {
            document,
            desktop,
            master,
            reverb,
            cue,
        }
    }

    fn apply(document: &mut RoutingDocument, command: &RoutingCommand) -> RoutingCommand {
        let inverse = command.apply(document).unwrap();
        validate(document).unwrap();
        inverse
    }

    #[test]
    fn a_send_is_a_connection_into_an_aux_bus_and_nothing_else_is() {
        let mut f = fixture();
        assert!(f.document.is_aux(NodeRef::Bus(f.reverb)));
        assert!(!f.document.is_aux(f.master));
        assert!(!f.document.is_aux(f.desktop));
        // The default routing has no send: Desktop into Master is not one.
        assert_eq!(f.document.sends_of(f.desktop), Vec::<AuxSend>::new());
        let into_master = f.document.connections[0].id;
        assert_eq!(f.document.send(into_master), None);

        let pre = f
            .document
            .add_send_command(f.desktop, f.reverb, TapPoint::PreFader)
            .unwrap();
        apply(&mut f.document, &pre);
        let post = f
            .document
            .add_send_command(f.desktop, f.cue, TapPoint::PostFader)
            .unwrap();
        apply(&mut f.document, &post);
        let sends = f.document.sends_of(f.desktop);
        let summary: Vec<(BusId, TapPoint, f32, bool)> = sends
            .iter()
            .map(|s| (s.aux, s.settings.tap, s.settings.level, s.settings.muted))
            .collect();
        assert_eq!(
            summary,
            [
                (f.reverb, TapPoint::PreFader, 1.0, false),
                (f.cue, TapPoint::PostFader, 1.0, false)
            ]
        );
        assert!(sends.iter().all(|s| s.from == f.desktop));
        // Master sends nothing.
        assert_eq!(f.document.sends_of(f.master), Vec::<AuxSend>::new());
    }

    #[test]
    fn the_targets_leave_out_aux_buses_already_sent_to_and_loops() {
        let mut f = fixture();
        assert_eq!(f.document.send_targets(f.desktop), [f.reverb, f.cue]);
        let send = f
            .document
            .add_send_command(f.desktop, f.reverb, TapPoint::PostFader)
            .unwrap();
        apply(&mut f.document, &send);
        assert_eq!(f.document.send_targets(f.desktop), [f.cue]);
        // Reverb into Cue: Cue may no longer send to Reverb.
        let chain = f
            .document
            .add_send_command(NodeRef::Bus(f.reverb), f.cue, TapPoint::PostFader)
            .unwrap();
        apply(&mut f.document, &chain);
        assert_eq!(
            f.document.send_targets(NodeRef::Bus(f.cue)),
            Vec::<BusId>::new()
        );
        assert_eq!(
            f.document
                .add_send_command(NodeRef::Bus(f.cue), f.reverb, TapPoint::PostFader)
                .unwrap_err(),
            SendError::Refused(EditError::Feedback)
        );
        // An Aux bus never sends to itself.
        assert_eq!(
            f.document
                .add_send_command(NodeRef::Bus(f.cue), f.cue, TapPoint::PostFader)
                .unwrap_err(),
            SendError::Refused(EditError::SameNode)
        );
    }

    #[test]
    fn a_send_to_a_bus_that_is_not_an_aux_or_a_second_one_is_refused() {
        let mut f = fixture();
        let NodeRef::Bus(master) = f.master else {
            unreachable!()
        };
        let before = f.document.clone();
        assert_eq!(
            f.document
                .add_send_command(f.desktop, master, TapPoint::PreFader)
                .unwrap_err(),
            SendError::NotAnAux(master)
        );
        assert_eq!(f.document, before);
        let send = f
            .document
            .add_send_command(f.desktop, f.cue, TapPoint::PreFader)
            .unwrap();
        apply(&mut f.document, &send);
        let id = f.document.sends_of(f.desktop)[0].connection;
        assert_eq!(
            f.document
                .add_send_command(f.desktop, f.cue, TapPoint::PostFader)
                .unwrap_err(),
            SendError::Refused(EditError::Duplicate(id))
        );
    }

    #[test]
    fn level_mute_and_tap_change_in_one_step_that_undoes_and_keep_the_map() {
        let mut f = fixture();
        let send = f
            .document
            .add_send_command(f.desktop, f.cue, TapPoint::PostFader)
            .unwrap();
        apply(&mut f.document, &send);
        let id = f.document.sends_of(f.desktop)[0].connection;
        // A map that swaps the channels, kept by every change.
        let swap = vec![
            ChannelRoute {
                from: 0,
                to: 1,
                gain: 1.0,
            },
            ChannelRoute {
                from: 1,
                to: 0,
                gain: 1.0,
            },
        ];
        f.document
            .connections
            .iter_mut()
            .find(|c| c.id == id)
            .unwrap()
            .map = Some(swap.clone());
        let before = f.document.clone();

        let settings = SendSettings {
            level: 0.5,
            muted: true,
            tap: TapPoint::PreFader,
        };
        let command = f.document.set_send_command(id, settings).unwrap().unwrap();
        let inverse = apply(&mut f.document, &command);
        let changed = f.document.send(id).unwrap();
        assert_eq!(changed.settings, settings);
        assert_eq!(f.document.connection(id).unwrap().map, Some(swap));
        // The same settings again change nothing.
        assert_eq!(f.document.set_send_command(id, settings).unwrap(), None);
        apply(&mut f.document, &inverse);
        assert_eq!(f.document, before);
    }

    #[test]
    fn a_level_out_of_range_or_a_connection_that_is_not_a_send_is_refused() {
        let mut f = fixture();
        let send = f
            .document
            .add_send_command(f.desktop, f.cue, TapPoint::PostFader)
            .unwrap();
        apply(&mut f.document, &send);
        let id = f.document.sends_of(f.desktop)[0].connection;
        for level in [-0.1, MAX_GAIN * 1.01, f32::NAN, f32::INFINITY] {
            let settings = SendSettings {
                level,
                muted: false,
                tap: TapPoint::PostFader,
            };
            assert_eq!(
                f.document.set_send_command(id, settings).unwrap_err(),
                SendError::InvalidLevel(id)
            );
        }
        let at_max = SendSettings {
            level: MAX_GAIN,
            muted: false,
            tap: TapPoint::PostFader,
        };
        assert!(f.document.set_send_command(id, at_max).unwrap().is_some());
        // Desktop into Master is a connection, not a send.
        let into_master = f.document.connections[0].id;
        assert_eq!(
            f.document
                .set_send_command(into_master, at_max)
                .unwrap_err(),
            SendError::NotASend(into_master)
        );
        assert_eq!(
            f.document.remove_send_command(into_master).unwrap_err(),
            SendError::NotASend(into_master)
        );
    }

    #[test]
    fn removing_a_send_disconnects_it_and_undo_brings_it_back() {
        let mut f = fixture();
        let command = f
            .document
            .add_input_command("Mic", InputKind::DefaultCapture);
        apply(&mut f.document, &command);
        let mic = NodeRef::Input(f.document.inputs[1].id);
        let send = f
            .document
            .add_send_command(mic, f.reverb, TapPoint::PreFader)
            .unwrap();
        apply(&mut f.document, &send);
        let before = f.document.clone();
        let id = f.document.sends_of(mic)[0].connection;
        let remove = f.document.remove_send_command(id).unwrap();
        let inverse = apply(&mut f.document, &remove);
        assert_eq!(f.document.sends_of(mic), Vec::<AuxSend>::new());
        assert_eq!(f.document.send_targets(mic), [f.reverb, f.cue]);
        apply(&mut f.document, &inverse);
        assert_eq!(f.document.sends_of(mic), before.sends_of(mic));
    }
}
