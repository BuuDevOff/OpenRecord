//! Ed25519 signatures of plugin manifests and of the registry index, and
//! SHA-256 digests (ADR-0064, ADR-0233), through `ring`.
//!
//! A signature file holds exactly 96 bytes: the 64-byte Ed25519 signature
//! (RFC 8032), then the 32-byte public key it claims. What is signed is a
//! context text, a zero byte, then the exact bytes of the document, so a
//! signature over a manifest cannot be replayed as one over an index, or
//! the other way round.
//!
//! The key a signature claims is only a claim: whether it is trusted is
//! for the [`crate::trust::TrustStore`] or the registry index to say.

use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use ring::digest::{Context, SHA256};
use ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use thiserror::Error;

/// Bytes of a signature file.
pub const SIGNATURE_FILE_BYTES: usize = 96;

/// What a signature is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Signed {
    /// A package's `openrecord-plugin.json`.
    Manifest,
    /// The registry's `index.json`.
    Index,
}

impl Signed {
    /// The context text written before the zero byte and the document.
    #[must_use]
    pub const fn context(self) -> &'static [u8] {
        match self {
            Self::Manifest => b"openrecord-plugin-manifest-v1",
            Self::Index => b"openrecord-plugin-index-v1",
        }
    }

    /// The bytes a signature of `document` covers.
    fn message(self, document: &[u8]) -> Vec<u8> {
        let context = self.context();
        let mut message = Vec::with_capacity(context.len() + 1 + document.len());
        message.extend_from_slice(context);
        message.push(0);
        message.extend_from_slice(document);
        message
    }
}

/// An Ed25519 public key.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PublicKey([u8; 32]);

impl PublicKey {
    /// The key of 32 bytes.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The key written as 64 lower-case hexadecimal digits.
    #[must_use]
    pub fn from_hex(text: &str) -> Option<Self> {
        crate::manifest::digest(text).map(Self)
    }

    /// The key's 32 bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// The key as 64 lower-case hexadecimal digits.
    #[must_use]
    pub fn to_hex(&self) -> String {
        hex(&self.0)
    }
}

impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PublicKey({})", self.to_hex())
    }
}

/// A signature file: a signature and the key it claims.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Signature {
    signature: [u8; 64],
    key: PublicKey,
}

impl fmt::Debug for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Signature")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

/// Why a signature file or a signature is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum SignatureError {
    /// The file is not exactly 96 bytes.
    #[error("a signature file holds exactly 96 bytes")]
    WrongSize,
    /// The signature does not match the document and the key.
    #[error("the signature does not match")]
    Mismatch,
}

impl Signature {
    /// Read a signature file.
    pub fn decode(bytes: &[u8]) -> Result<Self, SignatureError> {
        let bytes: &[u8; SIGNATURE_FILE_BYTES] =
            bytes.try_into().map_err(|_| SignatureError::WrongSize)?;
        let (signature, key) = bytes.split_at(64);
        let mut out = Self {
            signature: [0; 64],
            key: PublicKey([0; 32]),
        };
        out.signature.copy_from_slice(signature);
        out.key.0.copy_from_slice(key);
        Ok(out)
    }

    /// The signature file's bytes.
    #[must_use]
    pub fn encode(&self) -> [u8; SIGNATURE_FILE_BYTES] {
        let mut out = [0; SIGNATURE_FILE_BYTES];
        out[..64].copy_from_slice(&self.signature);
        out[64..].copy_from_slice(&self.key.0);
        out
    }

    /// The key the signature claims, trusted or not.
    #[must_use]
    pub const fn key(&self) -> PublicKey {
        self.key
    }

    /// Whether this is the claimed key's signature of `document` as
    /// `what`.
    pub fn verify(&self, what: Signed, document: &[u8]) -> Result<(), SignatureError> {
        UnparsedPublicKey::new(&ED25519, self.key.0)
            .verify(&what.message(document), &self.signature)
            .map_err(|_| SignatureError::Mismatch)
    }
}

/// The SHA-256 of the file at `path`, read a part at a time; `None` when it
/// cannot be read or does not hold exactly `size` bytes.
#[must_use]
pub fn sha256_of_file(path: &Path, size: u64) -> Option<[u8; 32]> {
    let mut file = File::open(path).ok()?.take(size.saturating_add(1));
    let mut context = Context::new(&SHA256);
    let mut part = vec![0; 64 * 1024];
    let mut read = 0_u64;
    loop {
        match file.read(&mut part).ok()? {
            0 => break,
            count => {
                read += count as u64;
                context.update(&part[..count]);
            }
        }
    }
    let mut digest = [0; 32];
    digest.copy_from_slice(context.finish().as_ref());
    (read == size).then_some(digest)
}

/// An Ed25519 signing key, for publishers' packaging tools and for tests.
/// Open Record itself never signs.
pub struct SigningKey(Ed25519KeyPair);

impl fmt::Debug for SigningKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SigningKey")
            .field("public", &self.public_key())
            .finish_non_exhaustive()
    }
}

impl SigningKey {
    /// The key of the 32-byte RFC 8032 secret `seed`. Keep the seed
    /// secret: whoever holds it signs as the publisher.
    #[must_use]
    pub fn from_seed(seed: &[u8; 32]) -> Self {
        // A 32-byte seed is always a valid Ed25519 secret key.
        match Ed25519KeyPair::from_seed_unchecked(seed) {
            Ok(pair) => Self(pair),
            Err(_) => unreachable!("every 32-byte seed is an Ed25519 key"),
        }
    }

    /// The public key to put in a trust store or a registry index.
    #[must_use]
    pub fn public_key(&self) -> PublicKey {
        let mut bytes = [0; 32];
        bytes.copy_from_slice(self.0.public_key().as_ref());
        PublicKey(bytes)
    }

    /// Sign `document` as `what`.
    #[must_use]
    pub fn sign(&self, what: Signed, document: &[u8]) -> Signature {
        let mut signature = [0; 64];
        signature.copy_from_slice(self.0.sign(&what.message(document)).as_ref());
        Signature {
            signature,
            key: self.public_key(),
        }
    }
}

/// The SHA-256 of `bytes`.
#[must_use]
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finish()
}

/// A SHA-256 computed piece by piece.
pub struct Sha256(Context);

impl fmt::Debug for Sha256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Sha256")
    }
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    /// A digest of nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self(Context::new(&SHA256))
    }

    /// Add `bytes`.
    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    /// The digest of everything added.
    #[must_use]
    pub fn finish(self) -> [u8; 32] {
        let mut out = [0; 32];
        out.copy_from_slice(self.0.finish().as_ref());
        out
    }
}

/// `bytes` as lower-case hexadecimal digits.
#[must_use]
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
            .collect()
    }

    /// FIPS 180-4 examples (NIST CSRC), and the empty input.
    #[test]
    fn sha256_matches_the_standards_examples() {
        assert_eq!(
            hex(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(&sha256(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        let mut pieces = Sha256::new();
        for _ in 0..1_000 {
            pieces.update(&[b'a'; 1_000]);
        }
        assert_eq!(
            hex(&pieces.finish()),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    /// RFC 8032 section 7.1, test 2: one message byte, 0x72.
    #[test]
    fn ed25519_matches_rfc_8032() {
        let seed: [u8; 32] =
            unhex("4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb")
                .try_into()
                .unwrap();
        let key = SigningKey::from_seed(&seed);
        assert_eq!(
            key.public_key().to_hex(),
            "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c"
        );
        let expected = unhex(
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da\
             085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
        );
        // Raw RFC 8032 signatures are over the message alone; this module
        // always adds a context, so check the raw primitive through ring.
        let pair = Ed25519KeyPair::from_seed_unchecked(&seed).unwrap();
        assert_eq!(pair.sign(&[0x72]).as_ref(), expected.as_slice());
        UnparsedPublicKey::new(&ED25519, key.public_key().as_bytes())
            .verify(&[0x72], &expected)
            .unwrap();
    }

    #[test]
    fn a_signature_verifies_only_its_document_and_context() {
        let key = SigningKey::from_seed(&[7; 32]);
        let signature = key.sign(Signed::Manifest, b"{\"a\":1}");
        assert_eq!(signature.verify(Signed::Manifest, b"{\"a\":1}"), Ok(()));
        assert_eq!(
            signature.verify(Signed::Manifest, b"{\"a\":2}"),
            Err(SignatureError::Mismatch)
        );
        // The same bytes signed as a manifest are not an index.
        assert_eq!(
            signature.verify(Signed::Index, b"{\"a\":1}"),
            Err(SignatureError::Mismatch)
        );
        // A raw signature of the document without the context is refused.
        let pair = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let mut raw = [0_u8; 96];
        raw[..64].copy_from_slice(pair.sign(b"{\"a\":1}").as_ref());
        raw[64..].copy_from_slice(key.public_key().as_bytes());
        let raw = Signature::decode(&raw).unwrap();
        assert_eq!(
            raw.verify(Signed::Manifest, b"{\"a\":1}"),
            Err(SignatureError::Mismatch)
        );
    }

    #[test]
    fn a_signature_file_round_trips_and_has_one_size() {
        let key = SigningKey::from_seed(&[9; 32]);
        let signature = key.sign(Signed::Index, b"index");
        let bytes = signature.encode();
        assert_eq!(Signature::decode(&bytes), Ok(signature));
        assert_eq!(signature.key(), key.public_key());
        assert_eq!(
            Signature::decode(&bytes[..95]),
            Err(SignatureError::WrongSize)
        );
        let mut long = bytes.to_vec();
        long.push(0);
        assert_eq!(Signature::decode(&long), Err(SignatureError::WrongSize));
        // Another key claimed: the signature no longer matches.
        let mut swapped = bytes;
        swapped[64..].copy_from_slice(SigningKey::from_seed(&[1; 32]).public_key().as_bytes());
        assert_eq!(
            Signature::decode(&swapped)
                .unwrap()
                .verify(Signed::Index, b"index"),
            Err(SignatureError::Mismatch)
        );
    }

    #[test]
    fn keys_read_and_write_as_hex() {
        let key = SigningKey::from_seed(&[3; 32]).public_key();
        assert_eq!(PublicKey::from_hex(&key.to_hex()), Some(key));
        assert_eq!(PublicKey::from_hex("00"), None);
        assert_eq!(PublicKey::from_hex(&key.to_hex().to_uppercase()), None);
        assert_eq!(hex(&[0x00, 0x0f, 0xa0, 0xff]), "000fa0ff");
    }
}
