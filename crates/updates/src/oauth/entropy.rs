//! Random bytes and SHA-256 from *ring*.

use std::fmt;

use openrecord_application::ports::oauth::{OAuthEntropy, OAuthError};
use ring::digest::{digest, SHA256};
use ring::rand::{SecureRandom, SystemRandom};

/// [`OAuthEntropy`] on the operating system's random source
/// (`BCryptGenRandom` on Windows, `getrandom` on Linux,
/// `SecRandomCopyBytes` on macOS, through *ring*).
pub struct RingOAuthEntropy {
    random: SystemRandom,
}

impl RingOAuthEntropy {
    /// The system's random source.
    #[must_use]
    pub fn new() -> Self {
        Self {
            random: SystemRandom::new(),
        }
    }
}

impl Default for RingOAuthEntropy {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for RingOAuthEntropy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RingOAuthEntropy")
    }
}

impl OAuthEntropy for RingOAuthEntropy {
    fn fill(&self, out: &mut [u8]) -> Result<(), OAuthError> {
        self.random.fill(out).map_err(|_| OAuthError::Entropy)
    }

    fn sha256(&self, data: &[u8]) -> [u8; 32] {
        let mut out = [0u8; 32];
        out.copy_from_slice(digest(&SHA256, data).as_ref());
        out
    }
}
