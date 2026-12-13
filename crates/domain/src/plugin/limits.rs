//! Limits of a plugin manifest (ADR-0064).
//!
//! The identifier length and the memory figures are ADR-0064's. The text
//! lengths, the smallest memory limit, the largest call budget and the
//! largest storage quota are not fixed by the ADR: they are chosen here so
//! that every field has a bound, and can change with manifest format 1
//! before any plugin ships.

/// Longest plugin identifier, in bytes.
pub const MAX_ID_BYTES: usize = 128;

/// Longest plugin name, in characters.
pub const MAX_NAME_CHARS: usize = 64;

/// Longest publisher name, in characters.
pub const MAX_PUBLISHER_CHARS: usize = 64;

/// Longest licence expression, in bytes.
pub const MAX_LICENSE_BYTES: usize = 128;

/// Memory a component gets when its manifest asks for nothing else:
/// 64 MiB.
pub const DEFAULT_MEMORY_BYTES: u64 = 64 * 1024 * 1024;

/// Smallest memory limit: one WebAssembly page, 64 KiB.
pub const MIN_MEMORY_BYTES: u64 = 64 * 1024;

/// Largest memory limit: 512 MiB.
pub const MAX_MEMORY_BYTES: u64 = 512 * 1024 * 1024;

/// Time one call into a component may take by default, in milliseconds.
pub const DEFAULT_CALL_BUDGET_MS: u32 = 50;

/// Largest call budget, in milliseconds.
pub const MAX_CALL_BUDGET_MS: u32 = 1_000;

/// Largest storage quota a manifest may ask for: 1 GiB.
pub const MAX_STORAGE_QUOTA_BYTES: u64 = 1024 * 1024 * 1024;
