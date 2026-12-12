//! Memory unit conversions shared by the backends. Pure, so unit-tested
//! on every platform.

/// KiB (the "kB" of `/proc` and of `GetPhysicallyInstalledSystemMemory`)
/// to bytes. `None` on overflow.
#[cfg(any(windows, target_os = "linux", test))]
pub(crate) fn kib_to_bytes(kib: u64) -> Option<u64> {
    kib.checked_mul(1024)
}

/// Physical memory in use on macOS, in bytes, as the sum Activity
/// Monitor shows as "Memory Used": app memory (anonymous pages that are
/// not purgeable), wired memory and the pages the compressor occupies.
///
/// This is a documented choice of formula over `vm_statistics64`, not an
/// Apple API definition (ADR-0015). `None` on overflow or when purgeable
/// exceeds internal (inconsistent counters).
#[cfg(any(target_os = "macos", test))]
pub(crate) fn apple_used_bytes(
    internal_pages: u64,
    purgeable_pages: u64,
    wired_pages: u64,
    compressor_pages: u64,
    page_size: u64,
) -> Option<u64> {
    internal_pages
        .checked_sub(purgeable_pages)?
        .checked_add(wired_pages)?
        .checked_add(compressor_pages)?
        .checked_mul(page_size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kib_convert_with_overflow_check() {
        assert_eq!(kib_to_bytes(0), Some(0));
        assert_eq!(kib_to_bytes(33_554_432), Some(34_359_738_368)); // 32 GiB
        assert_eq!(kib_to_bytes(u64::MAX / 1024 + 1), None);
    }

    #[test]
    fn apple_used_memory_formula() {
        // 16 KiB pages: (1000 - 100 + 200 + 50) pages.
        assert_eq!(
            apple_used_bytes(1000, 100, 200, 50, 16_384),
            Some(1150 * 16_384)
        );
        assert_eq!(apple_used_bytes(10, 20, 0, 0, 4096), None);
        assert_eq!(apple_used_bytes(u64::MAX, 0, 1, 0, 1), None);
        assert_eq!(apple_used_bytes(u64::MAX, 0, 0, 0, 2), None);
    }
}
