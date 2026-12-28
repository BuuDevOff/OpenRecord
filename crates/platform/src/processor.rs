//! The processor's name, for the benchmark figures the user allows
//! (ADR-0368): what the processor says of itself on x86-64, macOS on
//! Apple silicon (ADR-0398), and nothing elsewhere.

/// The processor's name, such as "Intel(R) Core(TM) i9-14900K"; `None`
/// where it does not say.
#[must_use]
pub fn processor_name() -> Option<String> {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::__cpuid;

        // The three leaves of the name, when the highest one is there.
        if __cpuid(0x8000_0000).eax < 0x8000_0004 {
            return None;
        }
        let bytes: Vec<u8> = (0x8000_0002..=0x8000_0004_u32)
            .map(__cpuid)
            .flat_map(|leaf| [leaf.eax, leaf.ebx, leaf.ecx, leaf.edx])
            .flat_map(u32::to_le_bytes)
            .collect();
        read(&bytes)
    }
    #[cfg(all(target_os = "macos", not(target_arch = "x86_64")))]
    {
        read(&crate::computer::processor_name()?)
    }
    #[cfg(not(any(target_arch = "x86_64", target_os = "macos")))]
    {
        None
    }
}

/// The text of a name padded with zeros and spaces.
#[cfg_attr(
    not(any(target_arch = "x86_64", target_os = "macos")),
    allow(dead_code)
)]
fn read(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let name = text
        .split('\0')
        .next()?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_loses_its_padding() {
        assert_eq!(
            read(b"  AMD Ryzen 7   5800X3D \0\0\0").as_deref(),
            Some("AMD Ryzen 7 5800X3D")
        );
        assert_eq!(read(b"\0\0"), None);
        assert_eq!(read(b"    "), None);
    }

    #[cfg(any(target_arch = "x86_64", target_os = "macos"))]
    #[test]
    fn this_processor_says_its_name() {
        assert!(processor_name().is_some_and(|name| name.len() > 3));
    }
}
