//! Application services — thin orchestrators that compose ports and apply
//! domain rules. Each submodule owns one use-case family.

pub mod canvas_loop;
pub mod destinations;
pub mod encode_loop;
pub mod mux_loop;
pub mod recording;
pub mod recovery;
pub mod scene;
pub mod streaming;
