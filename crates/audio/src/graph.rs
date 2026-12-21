//! The mix graph (ADR-0021).
//!
//! A [`GraphPlan`](openrecord_application::ports::audio_engine::GraphPlan)
//! is compiled on the control thread ([`compile`]) into a
//! [`CompiledGraph`](compiled::CompiledGraph): nodes in topological
//! order, every buffer in one preallocated arena, every gain a slot of
//! the [`ParamBank`](crate::rt::params::ParamBank). The mixer swaps a new
//! compiled graph in at a block boundary and renders it without
//! allocating ([`compiled`]); the graph it replaces goes back to the
//! control thread on the garbage ring.
//!
//! Between two graphs, nodes and connections that are the same keep their
//! parameter slots, so their gains continue from where they were; a new
//! connection ramps in from silence over one block, and a removed
//! connection between two remaining nodes ramps out over one block (it
//! stays in the new graph as a *ghost* for that). A removed node stops at
//! the block boundary, unless it is fed by an input and feeds a node that
//! remains, or is replaced by a node of another operation or channel
//! count: then the running graph renders one more block with those
//! connections (and those into the replaced node) ramping out, and the
//! new graph follows (ADR-0112, proposed). Every graph is checked against its arena before it is sent
//! ([`check`]).

pub mod check;
pub mod compile;
pub mod compiled;
pub mod convert;
