//! Reading `SHA256SUMS.txt`: one `<64 hex digits>  <file name>` line per
//! file, as `sha256sum` writes it (ADR-0035).

/// The SHA-256 of `name` in `sums`, as 32 bytes, or why it is not there.
pub(crate) fn sha256_of(sums: &str, name: &str) -> Result<[u8; 32], String> {
    for line in sums.lines() {
        let Some((digest, file)) = line.split_once(' ') else {
            continue;
        };
        // `sha256sum` marks binary mode with `*` before the name.
        let file = file.trim_start_matches(' ').trim_start_matches('*');
        if file != name {
            continue;
        }
        return decode(digest).ok_or_else(|| format!("the SHA-256 of {name} is malformed"));
    }
    Err(format!("SHA256SUMS.txt has no line for {name}"))
}

fn decode(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 {
        return None;
    }
    let mut bytes = [0_u8; 32];
    for (byte, pair) in bytes.iter_mut().zip(hex.as_bytes().chunks(2)) {
        let pair = std::str::from_utf8(pair).ok()?;
        *byte = u8::from_str_radix(pair, 16).ok()?;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUMS: &str = "\
5f862c3518d766b04c3697e7588b76616cce4bcf2719a52665001e32d9229554  OpenRecord-0.2.0-windows-x64-setup.exe
c5cf3dca0bff5b4877f11172a1e2f0cd38a12cab77b5fbb5be846f21e2e71231 *OpenRecord-0.2.0-linux-x64.AppImage
";

    #[test]
    fn the_line_of_a_file_gives_its_digest() {
        let digest = sha256_of(SUMS, "OpenRecord-0.2.0-windows-x64-setup.exe").unwrap();
        assert_eq!(digest[0], 0x5f);
        assert_eq!(digest[31], 0x54);
        let digest = sha256_of(SUMS, "OpenRecord-0.2.0-linux-x64.AppImage").unwrap();
        assert_eq!(digest[0], 0xc5);
    }

    /// `SHA256SUMS.txt` as the release workflow wrote it in run
    /// 49133207770 on `c214048`, by hand: its label `0.0.0-c214048`
    /// stands where a release has its version.
    const WORKFLOW_SUMS: &str = "\
deaa13eb7d11c31d0bcc7419c3caa074e80b891e74531494fe6e0cd2e56b484b  OpenRecord-0.0.0-c214048-linux-x64.AppImage
302a6b69f0e9bb01ce829a19396dd4af671bfde681f2a184a2a1447613592dd1  OpenRecord-0.0.0-c214048-linux-x64.tar.gz
b070090f4950ac0adbda0c1680e6a29dc5c101ee7468cdba9e02c1287b68c000  OpenRecord-0.0.0-c214048-macos-arm64.dmg
58ca03b1cbe3c6cc503549ab65e805a24e47665a3443cb8380c2fb5851da1b37  OpenRecord-0.0.0-c214048-windows-x64-setup.exe
9f63f75eea3dfa899eaef829abadaf0ac76b6043fdd6e02ddc3d34d8b8da0ab4  OpenRecord-0.0.0-c214048-windows-x64.zip
";

    #[test]
    fn the_workflow_s_checksums_hold_the_installer_the_app_looks_for() {
        use openrecord_application::services::updates::{UpdatePlatform, CHECKSUMS_FILE};
        use openrecord_domain::version::Version;

        let label: Version = "0.0.0-c214048".parse().unwrap();
        let name = UpdatePlatform::WindowsX64.installer_name(&label).unwrap();
        let digest = sha256_of(WORKFLOW_SUMS, &name).unwrap();
        assert_eq!((digest[0], digest[31]), (0x58, 0x37));
        // The workflow writes `cd dist && sha256sum -- * > SHA256SUMS.txt`.
        assert_eq!(CHECKSUMS_FILE, "SHA256SUMS.txt");
    }

    #[test]
    fn a_missing_or_malformed_line_is_an_error() {
        assert!(sha256_of(SUMS, "OpenRecord-0.2.0-windows-x64.zip")
            .unwrap_err()
            .contains("no line"));
        assert!(sha256_of(SUMS, "setup.exe").is_err());
        assert!(sha256_of("abc  a.exe\n", "a.exe")
            .unwrap_err()
            .contains("malformed"));
        let not_hex = format!("{}  a.exe", "zz".repeat(32));
        assert!(sha256_of(&not_hex, "a.exe").is_err());
        assert!(sha256_of("", "a.exe").is_err());
    }
}
