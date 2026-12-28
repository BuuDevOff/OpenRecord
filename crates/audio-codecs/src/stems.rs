//! The decoders of a stem export (ADR-0204, proposed), behind
//! [`StemDecoders`].
//!
//! - **PCM** is copied as it is: the WAV file keeps the track's sample
//!   format bit for bit; big-endian samples are turned little-endian.
//! - **AAC-LC** goes through the system's AAC decoder on Windows (Media
//!   Foundation) and macOS (AudioToolbox), the one that checks the
//!   recordings' encoder, and comes out as 32-bit floats. Elsewhere an
//!   AAC track is refused by name.
//! - **FLAC**, **Opus** and any other codec are refused by name: no
//!   decoder for them is in the workspace.

use openrecord_application::ports::remux::stems::{
    StemCodec, StemDecoder, StemDecoders, StemRefusal, StemSample,
};

/// The decoders of this host.
#[derive(Debug, Default, Clone, Copy)]
pub struct StemCodecs;

impl StemCodecs {
    /// The decoders.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl StemDecoders for StemCodecs {
    fn output(&self, codec: &StemCodec, channels: u16) -> Result<StemSample, StemRefusal> {
        if channels == 0 {
            return Err(StemRefusal::Unsupported {
                codec: codec.name().to_owned(),
                what: "it has no channel",
            });
        }
        match codec {
            StemCodec::Pcm { sample, .. } => Ok(*sample),
            StemCodec::Aac { config } => aac_output(config, channels),
            StemCodec::Flac | StemCodec::Opus | StemCodec::Other(_) => {
                Err(StemRefusal::NoDecoder {
                    codec: codec.name().to_owned(),
                })
            }
        }
    }

    fn open(
        &self,
        codec: &StemCodec,
        sample_rate: u32,
        channels: u16,
    ) -> Result<Box<dyn StemDecoder>, StemRefusal> {
        let sample = self.output(codec, channels)?;
        match codec {
            StemCodec::Pcm { big_endian, .. } => Ok(Box::new(PcmCopy {
                bytes: usize::from(sample.bytes()),
                big_endian: *big_endian,
            })),
            StemCodec::Aac { config } => open_aac(config, sample_rate, channels),
            StemCodec::Flac | StemCodec::Opus | StemCodec::Other(_) => {
                Err(StemRefusal::NoDecoder {
                    codec: codec.name().to_owned(),
                })
            }
        }
    }
}

/// What an AAC track becomes, or why it is refused: AAC-LC with one to
/// eight channels, on Windows and macOS.
fn aac_output(config: &[u8], channels: u16) -> Result<StemSample, StemRefusal> {
    let unsupported = |what| StemRefusal::Unsupported {
        codec: "AAC".to_owned(),
        what,
    };
    let parsed =
        crate::asc::parse(config).map_err(|_| unsupported("its configuration is damaged"))?;
    if parsed.object_type != crate::asc::AAC_LC {
        return Err(unsupported("only AAC-LC is decoded"));
    }
    if channels > 8 {
        return Err(unsupported("it has more than eight channels"));
    }
    if cfg!(any(windows, target_os = "macos")) {
        Ok(StemSample::F32)
    } else {
        Err(StemRefusal::NeedsWindows {
            codec: "AAC".to_owned(),
        })
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn open_aac(
    config: &[u8],
    sample_rate: u32,
    channels: u16,
) -> Result<Box<dyn StemDecoder>, StemRefusal> {
    let channels = u8::try_from(channels).map_err(|_| StemRefusal::Unsupported {
        codec: "AAC".to_owned(),
        what: "it has more than eight channels",
    })?;
    let decoder = crate::AacDecoder::new(sample_rate, channels, config).map_err(|error| {
        tracing::warn!(%error, "the AAC decoder could not be opened");
        StemRefusal::Unsupported {
            codec: "AAC".to_owned(),
            what: "the system's AAC decoder refused it",
        }
    })?;
    Ok(Box::new(AacDecoder {
        decoder,
        floats: Vec::new(),
    }))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn open_aac(
    _config: &[u8],
    _sample_rate: u32,
    _channels: u16,
) -> Result<Box<dyn StemDecoder>, StemRefusal> {
    Err(StemRefusal::NeedsWindows {
        codec: "AAC".to_owned(),
    })
}

/// PCM packets copied into the WAV data; big-endian samples swapped.
#[derive(Debug)]
struct PcmCopy {
    bytes: usize,
    big_endian: bool,
}

impl StemDecoder for PcmCopy {
    fn decode(&mut self, packet: &[u8], out: &mut Vec<u8>) -> Result<(), String> {
        if !packet.len().is_multiple_of(self.bytes) {
            return Err(format!(
                "a PCM packet of {} bytes is not whole {}-byte samples",
                packet.len(),
                self.bytes
            ));
        }
        let start = out.len();
        out.extend_from_slice(packet);
        if self.big_endian && self.bytes > 1 {
            for sample in out[start..].chunks_exact_mut(self.bytes) {
                sample.reverse();
            }
        }
        Ok(())
    }

    fn finish(&mut self, _out: &mut Vec<u8>) -> Result<(), String> {
        Ok(())
    }
}

/// AAC through the system's decoder, as little-endian 32-bit floats.
#[cfg(any(windows, target_os = "macos"))]
struct AacDecoder {
    decoder: crate::AacDecoder,
    floats: Vec<f32>,
}

#[cfg(any(windows, target_os = "macos"))]
impl AacDecoder {
    fn emit(&mut self, out: &mut Vec<u8>) {
        out.reserve(self.floats.len() * 4);
        for sample in self.floats.drain(..) {
            out.extend_from_slice(&sample.to_le_bytes());
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
impl StemDecoder for AacDecoder {
    fn decode(&mut self, packet: &[u8], out: &mut Vec<u8>) -> Result<(), String> {
        self.decoder
            .decode(packet, &mut self.floats)
            .map_err(|error| error.to_string())?;
        self.emit(out);
        Ok(())
    }

    fn finish(&mut self, out: &mut Vec<u8>) -> Result<(), String> {
        self.decoder
            .finish(&mut self.floats)
            .map_err(|error| error.to_string())?;
        self.emit(out);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcm(sample: StemSample, big_endian: bool) -> StemCodec {
        StemCodec::Pcm { sample, big_endian }
    }

    #[test]
    fn pcm_is_copied_bit_for_bit_and_big_endian_samples_are_swapped() {
        let codecs = StemCodecs::new();
        let mut out = Vec::new();
        let mut copy = codecs
            .open(&pcm(StemSample::I24, false), 48_000, 2)
            .unwrap();
        copy.decode(&[1, 2, 3, 4, 5, 6], &mut out).unwrap();
        copy.finish(&mut out).unwrap();
        assert_eq!(out, [1, 2, 3, 4, 5, 6]);

        out.clear();
        let mut swap = codecs.open(&pcm(StemSample::I16, true), 48_000, 1).unwrap();
        swap.decode(&[0x12, 0x34, 0xAB, 0xCD], &mut out).unwrap();
        assert_eq!(out, [0x34, 0x12, 0xCD, 0xAB]);

        out.clear();
        let mut bytes = codecs.open(&pcm(StemSample::U8, true), 8_000, 1).unwrap();
        bytes.decode(&[0x80, 0x7F], &mut out).unwrap();
        assert_eq!(out, [0x80, 0x7F], "one byte has no order");

        assert!(
            copy.decode(&[1, 2], &mut out).is_err(),
            "a broken sample is an error"
        );
        assert_eq!(
            codecs.output(&pcm(StemSample::F64, false), 6),
            Ok(StemSample::F64)
        );
    }

    #[test]
    fn codecs_without_a_decoder_are_refused_by_name() {
        let codecs = StemCodecs::new();
        for (codec, name) in [
            (StemCodec::Flac, "FLAC"),
            (StemCodec::Opus, "Opus"),
            (StemCodec::Other("A_VORBIS".into()), "A_VORBIS"),
        ] {
            let refusal = StemRefusal::NoDecoder {
                codec: name.to_owned(),
            };
            assert_eq!(codecs.output(&codec, 2), Err(refusal.clone()));
            assert_eq!(codecs.open(&codec, 48_000, 2).err(), Some(refusal));
        }
        assert!(matches!(
            codecs.output(&pcm(StemSample::I16, false), 0),
            Err(StemRefusal::Unsupported { .. })
        ));
    }

    #[test]
    fn only_aac_lc_is_taken_and_only_where_the_system_decodes_it() {
        let codecs = StemCodecs::new();
        let lc = StemCodec::Aac {
            config: crate::asc::aac_lc(48_000, 2).unwrap().to_vec(),
        };
        let he = StemCodec::Aac {
            // Object type 5 (SBR), 48 kHz, stereo.
            config: vec![0x29, 0x90],
        };
        assert!(matches!(
            codecs.output(&he, 2),
            Err(StemRefusal::Unsupported { .. })
        ));
        assert!(matches!(
            codecs.output(&StemCodec::Aac { config: vec![] }, 2),
            Err(StemRefusal::Unsupported { .. })
        ));
        if cfg!(any(windows, target_os = "macos")) {
            assert_eq!(codecs.output(&lc, 2), Ok(StemSample::F32));
        } else {
            let refusal = StemRefusal::NeedsWindows {
                codec: "AAC".into(),
            };
            assert_eq!(codecs.output(&lc, 2), Err(refusal.clone()));
            assert_eq!(codecs.open(&lc, 48_000, 2).err(), Some(refusal));
        }
    }
}
