//! CPU, memory and GPU measurements (`TASK.md` section 13, ADR-0015).
//!
//! Only the platform-independent arithmetic exists so far, checked by its
//! unit tests; the OS backends that use it follow.

#[cfg(test)]
mod cpu;
#[cfg(test)]
mod gpu_engines;
#[cfg(test)]
mod memory;
#[cfg(test)]
mod procfs;
