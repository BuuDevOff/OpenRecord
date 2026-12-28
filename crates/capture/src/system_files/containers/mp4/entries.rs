//! The sample descriptions of an MP4 or QuickTime file: how each track is
//! encoded (ISO/IEC 14496-12 8.5.2, 14496-15, 14496-14, 23003-5, the AV1
//! and Opus bindings, and the QuickTime File Format).

use openrecord_media_core::{Chromaticity, ContentLightLevel, MasteringDisplay};

use super::super::super::bits::Bytes;
use super::super::super::media::{Codec, Layout, Pcm, Track};
use super::boxes::{find, inside, Kind};

/// The first sample description of `stsd`, for a track whose handler is
/// `handler`.
pub(super) fn track(handler: Kind, stsd: &[u8]) -> Option<Track> {
    let (kind, entry) = inside(stsd.get(8..)?).next()?;
    match &handler {
        b"vide" => video(kind, entry),
        b"soun" => sound(kind, entry),
        _ => None,
    }
}

fn video(kind: Kind, entry: &[u8]) -> Option<Track> {
    let mut fields = Bytes(entry.get(24..)?);
    let size = (u32::from(fields.u16()?), u32::from(fields.u16()?));
    // The fixed part of a visual sample entry takes 78 bytes.
    let parts = entry.get(78..).unwrap_or(&[]);
    let nal = |codec, name: Kind| {
        let record = find(parts, name)?;
        // `lengthSizeMinusOne`.
        let at = if codec == Codec::H264 { 4 } else { 21 };
        let mut track = Track::new(codec);
        track.layout = Layout::Lengths((record.get(at)? & 3) + 1);
        track.setup = record.to_vec();
        Some(track)
    };
    let mut track = match &kind {
        b"avc1" | b"avc3" => nal(Codec::H264, *b"avcC")?,
        b"hvc1" | b"hev1" | b"dvh1" | b"dvhe" => nal(Codec::Hevc, *b"hvcC")?,
        b"av01" => {
            let mut track = Track::new(Codec::Av1);
            track.setup = find(parts, *b"av1C").unwrap_or(&[]).to_vec();
            track
        }
        b"vp08" => Track::new(Codec::OtherVideo(Some("VP8"))),
        b"vp09" => Track::new(Codec::OtherVideo(Some("VP9"))),
        b"mp4v" => {
            let object = find(parts, *b"esds").and_then(object_type);
            let name = match object {
                Some(0x60..=0x65) => "MPEG-2",
                Some(0x6A) => "MPEG-1",
                Some(0x6C) => "Motion JPEG",
                _ => "MPEG-4 Part 2",
            };
            Track::new(Codec::OtherVideo(Some(name)))
        }
        b"apcn" | b"apch" | b"apcs" | b"apco" | b"ap4h" | b"ap4x" => {
            Track::new(Codec::OtherVideo(Some("ProRes")))
        }
        b"jpeg" | b"mjpa" | b"mjpb" => Track::new(Codec::OtherVideo(Some("Motion JPEG"))),
        _ => Track::new(Codec::OtherVideo(None)),
    };
    track.size = size;
    colour(parts, &mut track);
    Some(track)
}

/// The `colr`, `mdcv` and `clli` boxes of a video.
fn colour(parts: &[u8], track: &mut Track) {
    if let Some(colr) = find(parts, *b"colr") {
        let mut fields = Bytes(colr);
        let kind = fields.array::<4>();
        if matches!(kind.as_ref(), Some(b"nclx" | b"nclc")) {
            let mut code = || fields.u16().and_then(|code| u8::try_from(code).ok());
            track.colour.primaries = code().unwrap_or(0);
            track.colour.transfer = code().unwrap_or(0);
            track.colour.matrix = code().unwrap_or(2);
            if kind == Some(*b"nclx") {
                track.colour.full = fields.u8().map(|flags| flags & 0x80 != 0);
            }
        }
    }
    track.hdr.mastering_display = find(parts, *b"mdcv").and_then(|mdcv| {
        let mut fields = Bytes(mdcv);
        let mut point = || {
            Some(Chromaticity {
                x: fields.u16()?,
                y: fields.u16()?,
            })
        };
        // Green, blue, red.
        let (green, blue, red, white) = (point()?, point()?, point()?, point()?);
        MasteringDisplay::new([red, green, blue], white, fields.u32()?, fields.u32()?).ok()
    });
    track.hdr.content_light = find(parts, *b"clli").and_then(|clli| {
        let mut fields = Bytes(clli);
        ContentLightLevel::new(fields.u16()?, fields.u16()?).ok()
    });
}

fn sound(kind: Kind, entry: &[u8]) -> Option<Track> {
    let mut fields = Bytes(entry.get(8..)?);
    let version = fields.u16()?;
    fields.take(6)?;
    let mut channels = fields.u16()?;
    let bits = fields.u16()?;
    fields.take(4)?;
    let mut rate = fields.u32()? >> 16;
    // QuickTime's versions 1 and 2 add 16 and 36 bytes. An MP4 file may
    // say 1 without them (ISO/IEC 14496-12 12.2.3): what follows is then a
    // box already.
    let mut linear = None;
    let mut parts = entry.get(28..).unwrap_or(&[]);
    match version {
        1 if parts.len() >= 16 && !starts_a_box(parts) => parts = &parts[16..],
        2 => {
            fields.take(4)?;
            // The rate as a float, then the count of channels.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let exact = f64::from_bits(fields.u64()?).clamp(0.0, 1e7) as u32;
            rate = exact;
            channels = u16::try_from(fields.u32()?).ok()?;
            fields.take(4)?;
            linear = Some((fields.u32()?, fields.u32()?));
            parts = entry.get(64..).unwrap_or(&[]);
        }
        _ => {}
    }
    // QuickTime keeps the codec's own boxes in a `wave` box.
    let wave = find(parts, *b"wave").unwrap_or(&[]);
    let part = |name| find(parts, name).or_else(|| find(wave, name));
    let little = part(*b"enda").is_some_and(|enda| enda.ends_with(&[1]));
    let mut track = match &kind {
        b"mp4a" => match part(*b"esds").map(|esds| (object_type(esds), esds)) {
            Some((Some(0x40 | 0x66..=0x68), esds)) => {
                let mut track = Track::new(Codec::Aac);
                track.setup = specific(esds)?.to_vec();
                track
            }
            Some((Some(0x69 | 0x6B), _)) => Track::new(Codec::Mp3),
            _ => Track::new(Codec::OtherSound),
        },
        b".mp3" | [b'm', b's', 0, 0x55] => Track::new(Codec::Mp3),
        b"Opus" => {
            let mut track = Track::new(Codec::Opus);
            track.setup = opus_head(part(*b"dOps")?)?;
            rate = 48_000;
            track
        }
        b"fLaC" => {
            let mut track = Track::new(Codec::Flac);
            track.setup = [b"fLaC", part(*b"dfLa")?.get(4..)?].concat();
            track
        }
        b"sowt" => Track::new(Codec::Pcm(Pcm::Whole(2, true))),
        b"twos" => Track::new(Codec::Pcm(Pcm::Whole(2, false))),
        b"raw " => Track::new(Codec::Pcm(Pcm::Whole(1, true))),
        b"in24" => Track::new(Codec::Pcm(Pcm::Whole(3, little))),
        b"in32" => Track::new(Codec::Pcm(Pcm::Whole(4, little))),
        b"fl32" => Track::new(Codec::Pcm(Pcm::Float(4, little))),
        b"fl64" => Track::new(Codec::Pcm(Pcm::Float(8, little))),
        b"lpcm" => Track::new(linear.map_or(Codec::OtherSound, |(bits, flags)| {
            linear_pcm(bits, flags & 1 != 0, flags & 2 == 0)
        })),
        b"ipcm" | b"fpcm" => {
            let setup = part(*b"pcmC")?;
            let (&flags, &bits) = (setup.get(4)?, setup.get(5)?);
            let float = &kind == b"fpcm";
            Track::new(linear_pcm(u32::from(bits), float, flags & 1 != 0))
        }
        _ => Track::new(Codec::OtherSound),
    };
    // Their 8 bits have a sign, which nothing here reads.
    if matches!(&kind, b"twos" | b"sowt") && bits != 16 {
        track.codec = Codec::OtherSound;
    }
    track.rate = rate;
    track.channels = channels;
    Some(track)
}

fn starts_a_box(bytes: &[u8]) -> bool {
    let mut fields = Bytes(bytes);
    let size = fields.u32().unwrap_or(0);
    let name = fields.array::<4>().unwrap_or_default();
    size >= 8
        && size as usize <= bytes.len()
        && name
            .iter()
            .all(|byte| byte.is_ascii_graphic() || *byte == b' ')
}

const fn linear_pcm(bits: u32, float: bool, little: bool) -> Codec {
    match (bits, float) {
        (16, false) => Codec::Pcm(Pcm::Whole(2, little)),
        (24, false) => Codec::Pcm(Pcm::Whole(3, little)),
        (32, false) => Codec::Pcm(Pcm::Whole(4, little)),
        (32, true) => Codec::Pcm(Pcm::Float(4, little)),
        (64, true) => Codec::Pcm(Pcm::Float(8, little)),
        _ => Codec::OtherSound,
    }
}

/// The `OpusHead` a `dOps` box stands for: the same fields, big-endian.
fn opus_head(dops: &[u8]) -> Option<Vec<u8>> {
    let mut fields = Bytes(dops);
    fields.u8()?;
    let channels = fields.u8()?;
    let skip = fields.u16()?;
    let rate = fields.u32()?;
    let gain = fields.u16()?;
    let mut head = b"OpusHead\x01".to_vec();
    head.push(channels);
    head.extend_from_slice(&skip.to_le_bytes());
    head.extend_from_slice(&rate.to_le_bytes());
    head.extend_from_slice(&gain.to_le_bytes());
    head.extend_from_slice(fields.0);
    Some(head)
}

/// The descriptor of tag `wanted` at the start of `bytes`: what it holds,
/// and what follows it.
fn descriptor(bytes: &[u8], wanted: u8) -> Option<(&[u8], &[u8])> {
    let mut fields = Bytes(bytes);
    if fields.u8()? != wanted {
        return None;
    }
    let mut size = 0_usize;
    for _ in 0..4 {
        let byte = fields.u8()?;
        size = size << 7 | usize::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            break;
        }
    }
    let held = fields.0.get(..size.min(fields.0.len()))?;
    Some((held, &fields.0[held.len()..]))
}

/// The decoder configuration of an `esds` box.
fn decoder_config(esds: &[u8]) -> Option<&[u8]> {
    let (es, _) = descriptor(esds.get(4..)?, 3)?;
    let mut fields = Bytes(es);
    fields.u16()?;
    let flags = fields.u8()?;
    if flags & 0x80 != 0 {
        fields.u16()?;
    }
    if flags & 0x40 != 0 {
        let length = fields.u8()?;
        fields.take(usize::from(length))?;
    }
    if flags & 0x20 != 0 {
        fields.u16()?;
    }
    descriptor(fields.0, 4).map(|(held, _)| held)
}

fn object_type(esds: &[u8]) -> Option<u8> {
    decoder_config(esds)?.first().copied()
}

/// The codec's own configuration in an `esds` box.
fn specific(esds: &[u8]) -> Option<&[u8]> {
    descriptor(decoder_config(esds)?.get(13..)?, 5).map(|(held, _)| held)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptors_take_one_or_four_bytes_of_length() {
        assert_eq!(
            descriptor(&[5, 2, 7, 8, 9], 5),
            Some((&[7, 8][..], &[9][..]))
        );
        assert_eq!(
            descriptor(&[5, 0x80, 0x80, 0x80, 1, 7, 9], 5),
            Some((&[7][..], &[9][..]))
        );
        assert_eq!(descriptor(&[4, 1, 7], 5), None);
        assert_eq!(descriptor(&[5, 0x80], 5), None);
    }

    #[test]
    fn an_opus_box_becomes_the_header_of_the_codec() {
        let head = opus_head(&[0, 2, 1, 0x38, 0, 0, 0xBB, 0x80, 0, 0, 0]).unwrap();
        assert_eq!(
            head,
            b"OpusHead\x01\x02\x38\x01\x80\xBB\x00\x00\x00\x00\x00"
        );
    }
}
