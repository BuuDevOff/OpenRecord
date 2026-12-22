//! PKCE values, the state and the authorization URL (RFC 7636, RFC 6749
//! section 4.1.1).

use crate::ports::destinations::Secret;
use crate::ports::oauth::{OAuthEntropy, OAuthError, OAuthProviderConfig};

/// Random bytes behind a verifier or a state: 32 bytes give the 43
/// characters RFC 7636 section 4.1 recommends, and 256 bits of entropy.
const RANDOM_BYTES: usize = 32;

/// A PKCE verifier and its `S256` challenge.
#[derive(Debug)]
pub(crate) struct Pkce {
    pub(crate) verifier: Secret,
    pub(crate) challenge: String,
}

impl Pkce {
    /// A fresh verifier from `entropy`.
    pub(crate) fn generate(entropy: &dyn OAuthEntropy) -> Result<Self, OAuthError> {
        let verifier = random_token(entropy)?;
        let challenge = challenge_of(entropy, &verifier);
        Ok(Self {
            verifier,
            challenge,
        })
    }
}

/// `BASE64URL(SHA256(ASCII(verifier)))` (RFC 7636 section 4.2).
pub(crate) fn challenge_of(entropy: &dyn OAuthEntropy, verifier: &Secret) -> String {
    base64url(&entropy.sha256(verifier.expose().as_bytes()))
}

/// 32 random bytes as base64url: a verifier or a state.
pub(crate) fn random_token(entropy: &dyn OAuthEntropy) -> Result<Secret, OAuthError> {
    let mut bytes = [0u8; RANDOM_BYTES];
    entropy.fill(&mut bytes)?;
    let token = Secret::new(base64url(&bytes));
    bytes.fill(0);
    Ok(token)
}

/// Base64 with the URL and file name safe alphabet and no padding
/// (RFC 4648 section 5, RFC 7636 appendix A).
pub(crate) fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        let take = chunk.len() + 1;
        for i in 0..take {
            let index = (triple >> (18 - 6 * i)) & 0x3F;
            out.push(char::from(ALPHABET[index as usize]));
        }
    }
    out
}

/// Percent-encode everything but RFC 3986's unreserved characters.
pub(crate) fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0F)]));
        }
    }
    out
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

/// The URL the browser opens: the authorization endpoint with the
/// request's parameters (RFC 6749 section 4.1.1, RFC 7636 section 4.3).
/// It holds the state, so it is a [`Secret`].
pub(crate) fn authorization_url(
    provider: &OAuthProviderConfig,
    redirect_uri: &str,
    state: &Secret,
    challenge: &str,
) -> Secret {
    let mut url = provider.authorization_endpoint.clone();
    url.push(if url.contains('?') { '&' } else { '?' });
    let scope = provider.scopes.join(" ");
    let mut parameters: Vec<(&str, &str)> = vec![
        ("response_type", "code"),
        ("client_id", &provider.client_id),
        ("redirect_uri", redirect_uri),
    ];
    if !scope.is_empty() {
        parameters.push(("scope", &scope));
    }
    parameters.push(("state", state.expose()));
    parameters.push(("code_challenge", challenge));
    parameters.push(("code_challenge_method", "S256"));
    for (name, value) in &provider.extra_authorization_parameters {
        parameters.push((name, value));
    }
    for (i, (name, value)) in parameters.iter().enumerate() {
        if i > 0 {
            url.push('&');
        }
        url.push_str(&percent_encode(name));
        url.push('=');
        url.push_str(&percent_encode(value));
    }
    Secret::new(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_follows_rfc_4648_test_vectors_without_padding() {
        // RFC 4648 section 10, padding removed.
        for (input, expected) in [
            ("", ""),
            ("f", "Zg"),
            ("fo", "Zm8"),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg"),
            ("fooba", "Zm9vYmE"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64url(input.as_bytes()), expected);
        }
        // The URL-safe alphabet: 0xFB 0xFF encodes to "-_8" rather than "+/8".
        assert_eq!(base64url(&[0xFB, 0xFF]), "-_8");
    }

    #[test]
    fn the_rfc_7636_verifier_bytes_encode_to_its_verifier() {
        // RFC 7636 appendix B: the 32 octets and the verifier they give.
        let octets = [
            116, 24, 223, 180, 151, 153, 224, 37, 79, 250, 96, 125, 216, 173, 187, 186, 22, 212,
            37, 77, 105, 214, 191, 240, 91, 88, 5, 88, 83, 132, 141, 121,
        ];
        assert_eq!(
            base64url(&octets),
            "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"
        );
    }

    /// Hands out the SHA-256 of RFC 7636 appendix B's verifier (computed
    /// with `openssl dgst -sha256`), so the test pins the encoding step.
    struct AppendixB;

    impl OAuthEntropy for AppendixB {
        fn fill(&self, _: &mut [u8]) -> Result<(), OAuthError> {
            Err(OAuthError::Entropy)
        }

        fn sha256(&self, data: &[u8]) -> [u8; 32] {
            assert_eq!(data, b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
            [
                19, 211, 30, 150, 26, 26, 216, 236, 47, 22, 177, 12, 76, 152, 46, 8, 118, 168, 120,
                173, 109, 241, 68, 86, 110, 225, 137, 74, 203, 112, 249, 195,
            ]
        }
    }

    #[test]
    fn the_challenge_of_the_rfc_7636_verifier_is_its_challenge() {
        let verifier = Secret::new("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
        assert_eq!(
            challenge_of(&AppendixB, &verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn a_failed_random_source_gives_no_verifier() {
        assert_eq!(Pkce::generate(&AppendixB).unwrap_err(), OAuthError::Entropy);
    }

    #[test]
    fn only_unreserved_characters_stay_as_they_are() {
        assert_eq!(percent_encode("aZ09-._~"), "aZ09-._~");
        assert_eq!(
            percent_encode("http://127.0.0.1:5/cb a&b=c"),
            "http%3A%2F%2F127.0.0.1%3A5%2Fcb%20a%26b%3Dc"
        );
        assert_eq!(percent_encode("é"), "%C3%A9");
    }
}
