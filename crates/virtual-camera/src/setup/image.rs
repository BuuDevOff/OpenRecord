//! Checks on the camera component's bytes before they are installed, the
//! same ones the former install script made: a Windows DLL for this PC's
//! processor, exporting the two COM entry points, and not needing a
//! Visual C++ runtime that is missing.
//!
//! The bytes are read once and these checks run on them; the same bytes
//! are then written, so the file cannot change between the check and the
//! copy.

/// `IMAGE_FILE_MACHINE_AMD64`.
pub const MACHINE_X64: u16 = 0x8664;
/// `IMAGE_FILE_MACHINE_ARM64`.
pub const MACHINE_ARM64: u16 = 0xAA64;

/// Offset of `e_lfanew`, the PE header's offset, in the DOS header.
const PE_OFFSET_AT: usize = 0x3C;

/// Why a component was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComponentError {
    /// Not a Windows DLL.
    NotADll,
    /// Built for another processor than this PC's.
    WrongMachine {
        /// The DLL's machine type.
        found: u16,
    },
    /// The COM exports are missing: not the camera source.
    NotTheCameraSource,
    /// Needs the Visual C++ runtime, which is not installed.
    NeedsVcRuntime,
}

/// The PE machine type of `bytes`, if they start with a DOS header that
/// points at a PE header.
#[must_use]
pub fn pe_machine(bytes: &[u8]) -> Option<u16> {
    if bytes.get(..2)? != b"MZ" {
        return None;
    }
    let offset = bytes.get(PE_OFFSET_AT..PE_OFFSET_AT + 4)?;
    let offset = i32::from_le_bytes(offset.try_into().ok()?);
    let offset = usize::try_from(offset).ok()?;
    let header = bytes.get(offset..offset.checked_add(6)?)?;
    let (signature, machine) = header.split_at(4);
    if signature != b"PE\0\0" {
        return None;
    }
    Some(u16::from_le_bytes(machine.try_into().ok()?))
}

/// Check `bytes` as a camera component for a PC whose processor is
/// `native` (a PE machine type).
pub fn check_component(
    bytes: &[u8],
    native: u16,
    vc_runtime_installed: bool,
) -> Result<(), ComponentError> {
    let found = pe_machine(bytes).ok_or(ComponentError::NotADll)?;
    if found != native {
        return Err(ComponentError::WrongMachine { found });
    }
    if !contains(bytes, b"DllGetClassObject") || !contains(bytes, b"DllCanUnloadNow") {
        return Err(ComponentError::NotTheCameraSource);
    }
    if contains(bytes, b"VCRUNTIME140") && !vc_runtime_installed {
        return Err(ComponentError::NeedsVcRuntime);
    }
    Ok(())
}

/// Whether `needle` occurs in `haystack`, ASCII case ignored, as the
/// script's `-match` did.
fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}
