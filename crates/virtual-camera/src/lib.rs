//! Open Record — virtual camera adapters (ADR-0016).
//!
//! Implements [`openrecord_application::ports::virtual_camera`]: other
//! applications open the program output as a webcam.
//!
//! - [`shared`] is the frame ring protocol, compiled into this crate and
//!   into the Windows camera media source.
//! - [`convert`] fits program frames into the negotiated format and
//!   [`worker`] delivers them off the caller's thread.

#![deny(unsafe_code)]
#![deny(missing_docs)]

pub mod convert;
pub mod shared;
pub mod worker;
