//! Who may map the frame ring, as an SDDL security descriptor.
//!
//! The media source creates the ring with this descriptor:
//!
//! ```text
//! D:P(A;;0xF001F;;;SY)(A;;0xF001F;;;LS)(A;;0x6;;;<allowed SID>)...S:(ML;;NWNR;;;ME)
//! ```
//!
//! SYSTEM and LOCAL SERVICE (the accounts of FrameServerMonitor and
//! FrameServer) get full section access; each allowed user gets
//! `FILE_MAP_READ | FILE_MAP_WRITE` (0x6); the protected DACL ignores
//! inheritance; the medium mandatory label stops low-integrity and
//! AppContainer processes from reading or writing. There is no owner or
//! group, so the creator's token supplies them. The allowed SIDs come from
//! the registry and are validated by a strict parser before they reach the
//! SDDL string, so a value such as `)(A;;GA;;;WD)` cannot add an entry.

use std::fmt;

/// Longest SID string accepted (Windows' documented maximum is 184).
const MAX_SID_LEN: usize = 184;
/// Most sub-authorities a SID may have.
const MAX_SUB_AUTHORITIES: usize = 15;
/// Largest identifier authority (48 bits).
const MAX_AUTHORITY: u64 = (1 << 48) - 1;

/// A SID in string form (`S-1-5-21-...`), validated.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Sid(String);

impl Sid {
    /// Parse a SID string strictly: revision 1, a decimal authority,
    /// 1 to 15 decimal 32-bit sub-authorities, no leading zeros, no
    /// whitespace. The hexadecimal authority form is not accepted.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        if text.len() > MAX_SID_LEN {
            return None;
        }
        let rest = text.strip_prefix("S-1-")?;
        let mut parts = rest.split('-');
        let authority = decimal(parts.next()?)?;
        if authority > MAX_AUTHORITY {
            return None;
        }
        let mut count = 0usize;
        for part in parts {
            let value = decimal(part)?;
            if value > u64::from(u32::MAX) {
                return None;
            }
            count = count.checked_add(1)?;
        }
        if count == 0 || count > MAX_SUB_AUTHORITIES {
            return None;
        }
        Some(Self(text.to_owned()))
    }

    /// The SID string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Sid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A canonical unsigned decimal number: digits only, no leading zero.
fn decimal(text: &str) -> Option<u64> {
    let canonical = !text.is_empty()
        && text.len() <= 20
        && text.bytes().all(|b| b.is_ascii_digit())
        && (text == "0" || !text.starts_with('0'));
    if canonical {
        text.parse().ok()
    } else {
        None
    }
}

/// Why no security descriptor could be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecurityError {
    /// The allow-list is empty, so nobody could write: fail closed.
    NoAllowedUsers,
    /// An entry of the allow-list is not a valid SID.
    InvalidSid(String),
}

impl fmt::Display for SecurityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAllowedUsers => f.write_str("no user is allowed to write the frame ring"),
            Self::InvalidSid(_) => f.write_str("the allow-list holds an invalid SID"),
        }
    }
}

impl std::error::Error for SecurityError {}

/// Parse every entry of `allowed`, failing on the first invalid one.
/// Duplicates are removed and the order is kept.
pub fn parse_allow_list<S: AsRef<str>>(allowed: &[S]) -> Result<Vec<Sid>, SecurityError> {
    let mut sids: Vec<Sid> = Vec::new();
    for entry in allowed {
        let entry = entry.as_ref();
        let sid = Sid::parse(entry).ok_or_else(|| SecurityError::InvalidSid(entry.to_owned()))?;
        if !sids.contains(&sid) {
            sids.push(sid);
        }
    }
    if sids.is_empty() {
        return Err(SecurityError::NoAllowedUsers);
    }
    Ok(sids)
}

/// The ring's SDDL security descriptor for the `allowed` users.
pub fn ring_sddl<S: AsRef<str>>(allowed: &[S]) -> Result<String, SecurityError> {
    let sids = parse_allow_list(allowed)?;
    let mut sddl = String::from("D:P(A;;0xF001F;;;SY)(A;;0xF001F;;;LS)");
    for sid in &sids {
        sddl.push_str("(A;;0x6;;;");
        sddl.push_str(sid.as_str());
        sddl.push(')');
    }
    sddl.push_str("S:(ML;;NWNR;;;ME)");
    Ok(sddl)
}

/// Split `REG_MULTI_SZ` data (UTF-16, NUL-separated, double-NUL
/// terminated) into strings, skipping empty and invalid entries.
#[must_use]
pub fn split_multi_sz(data: &[u16]) -> Vec<String> {
    data.split(|&unit| unit == 0)
        .filter(|entry| !entry.is_empty())
        .filter_map(|entry| String::from_utf16(entry).ok())
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const USER: &str = "S-1-5-21-1004336348-1177238915-682003330-1001";

    #[test]
    fn valid_sids_parse() {
        for sid in [
            USER,
            "S-1-5-18",
            "S-1-5-19",
            "S-1-0-0",
            "S-1-281474976710655-1",
        ] {
            assert_eq!(Sid::parse(sid).unwrap().as_str(), sid);
        }
    }

    #[test]
    fn malformed_and_injected_sids_are_rejected() {
        for sid in [
            "",
            "S-1-5",
            "S-1-5-",
            "S-2-5-18",
            "s-1-5-18",
            " S-1-5-18",
            "S-1-5-18 ",
            "S-1-5-018",
            "S-1-0x5-18",
            "S-1-5-+18",
            "S-1-5-4294967296",
            "S-1-281474976710656-1",
            "S-1-5-1-2-3-4-5-6-7-8-9-10-11-12-13-14-15-16",
            "S-1-5-18)(A;;GA;;;WD)",
            ")(A;;GA;;;WD)",
            "S-1-5-18;S-1-5-19",
            "WD",
            "BA",
        ] {
            assert!(Sid::parse(sid).is_none(), "{sid:?}");
        }
        assert!(Sid::parse(&format!("S-1-5-{}", "1".repeat(190))).is_none());
    }

    #[test]
    fn the_sddl_string_is_exact() {
        assert_eq!(
            ring_sddl(&[USER, "S-1-5-21-1-2-3-500", USER]).unwrap(),
            format!(
                "D:P(A;;0xF001F;;;SY)(A;;0xF001F;;;LS)(A;;0x6;;;{USER})\
                 (A;;0x6;;;S-1-5-21-1-2-3-500)S:(ML;;NWNR;;;ME)"
            )
        );
    }

    #[test]
    fn the_sddl_fails_closed() {
        assert_eq!(
            ring_sddl::<&str>(&[]).unwrap_err(),
            SecurityError::NoAllowedUsers
        );
        assert_eq!(
            ring_sddl(&[USER, ")(A;;GA;;;WD)"]).unwrap_err(),
            SecurityError::InvalidSid(")(A;;GA;;;WD)".into())
        );
    }

    #[test]
    fn multi_sz_data_is_split() {
        let mut data: Vec<u16> = Vec::new();
        for entry in [USER, "S-1-5-18"] {
            data.extend(entry.encode_utf16());
            data.push(0);
        }
        data.push(0);
        assert_eq!(split_multi_sz(&data), vec![USER, "S-1-5-18"]);
        assert_eq!(split_multi_sz(&[0, 0]), Vec::<String>::new());
        assert_eq!(split_multi_sz(&[0xD800, 0, 0x41, 0]), vec!["A"]);
    }
}
