//! Speaker layouts and sample formats between the server and the port.
//!
//! The port orders channels as `WAVEFORMATEXTENSIBLE` does, by the bit of
//! their speaker; ALSA and the server order 5.1 as front, rear, centre,
//! low frequency. A stream is therefore asked in the port's order and the
//! server moves the channels, which it does by name.

use openrecord_application::ports::audio::{DeviceFormat, SampleEncoding};
use pulseaudio::protocol::{ChannelMap, ChannelPosition, SampleFormat, SampleSpec};

/// The speakers with a bit of their own, in the order of the bits
/// (`SPEAKER_FRONT_LEFT` is bit 0).
const SPEAKERS: [ChannelPosition; 18] = [
    ChannelPosition::FrontLeft,
    ChannelPosition::FrontRight,
    ChannelPosition::FrontCenter,
    ChannelPosition::Lfe,
    ChannelPosition::RearLeft,
    ChannelPosition::RearRight,
    ChannelPosition::FrontLeftOfCenter,
    ChannelPosition::FrontRightOfCenter,
    ChannelPosition::RearCenter,
    ChannelPosition::SideLeft,
    ChannelPosition::SideRight,
    ChannelPosition::TopCenter,
    ChannelPosition::TopFrontLeft,
    ChannelPosition::TopFrontCenter,
    ChannelPosition::TopFrontRight,
    ChannelPosition::TopRearLeft,
    ChannelPosition::TopRearCenter,
    ChannelPosition::TopRearRight,
];

/// `SPEAKER_FRONT_CENTER`, what a mono endpoint reports.
const MONO_MASK: u32 = 4;

/// The speaker mask of `map`, or 0 when a channel has no speaker (the
/// numbered channels of a sound card) or two share one.
pub(super) fn mask_of(map: &ChannelMap) -> u32 {
    if map.num_channels() == 1 && map.into_iter().eq([ChannelPosition::Mono]) {
        return MONO_MASK;
    }
    let mut mask = 0;
    for position in map {
        match SPEAKERS.iter().position(|speaker| *speaker == position) {
            Some(bit) if mask & (1 << bit) == 0 => mask |= 1 << bit,
            _ => return 0,
        }
    }
    mask
}

/// The layout to ask for a stream of an endpoint laid out as `map`: the
/// same speakers in the port's order, or `map` itself when it has no
/// mask.
pub(super) fn ordered(map: &ChannelMap) -> ChannelMap {
    if map.num_channels() == 1 {
        return *map;
    }
    match mask_of(map) {
        0 => *map,
        mask => of_mask(mask),
    }
}

fn of_mask(mask: u32) -> ChannelMap {
    ChannelMap::new(
        SPEAKERS
            .into_iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1 << bit) != 0)
            .map(|(_, speaker)| speaker),
    )
}

/// The layout of a playback of `channels` channels on the speakers
/// `mask`, `None` when they do not match.
pub(super) fn for_playback(channels: u8, mask: u32) -> Option<ChannelMap> {
    if channels == 1 {
        return Some(ChannelMap::mono());
    }
    let map = of_mask(mask);
    (map.num_channels() == channels && mask_of(&map) == mask).then_some(map)
}

/// How the device stores samples. The formats the port has no name for
/// (8 bits, telephony) reach a stream as floats, like the others.
fn encoding_of(format: SampleFormat) -> SampleEncoding {
    match format {
        SampleFormat::S16Le | SampleFormat::S16Be => SampleEncoding::Int16,
        SampleFormat::S24Le | SampleFormat::S24Be => SampleEncoding::Int24,
        SampleFormat::S24In32Le | SampleFormat::S24In32Be => SampleEncoding::Int24In32,
        SampleFormat::S32Le | SampleFormat::S32Be => SampleEncoding::Int32,
        _ => SampleEncoding::Float32,
    }
}

/// The format of an endpoint, `None` when the server gives none.
pub(super) fn device_format(spec: SampleSpec, map: &ChannelMap) -> Option<DeviceFormat> {
    (spec.sample_rate > 0 && spec.channels > 0).then(|| DeviceFormat {
        sample_rate: spec.sample_rate,
        channels: u16::from(spec.channels),
        channel_mask: mask_of(map),
        encoding: encoding_of(spec.format),
    })
}

/// The samples every stream exchanges with the server.
pub(super) fn float_spec(sample_rate: u32, channels: u8) -> SampleSpec {
    SampleSpec {
        format: SampleFormat::Float32Le,
        channels,
        sample_rate,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surround_is_asked_in_the_order_of_the_port() {
        let alsa = ChannelMap::new([
            ChannelPosition::FrontLeft,
            ChannelPosition::FrontRight,
            ChannelPosition::RearLeft,
            ChannelPosition::RearRight,
            ChannelPosition::FrontCenter,
            ChannelPosition::Lfe,
        ]);
        assert_eq!(mask_of(&alsa), 0x3F);
        let asked: Vec<_> = (&ordered(&alsa)).into_iter().collect();
        assert_eq!(asked, SPEAKERS[..6]);
        assert_eq!(for_playback(6, 0x3F), Some(ordered(&alsa)));
    }

    #[test]
    fn stereo_and_mono_keep_their_layout() {
        assert_eq!(mask_of(&ChannelMap::stereo()), 3);
        assert_eq!(ordered(&ChannelMap::stereo()), ChannelMap::stereo());
        assert_eq!(mask_of(&ChannelMap::mono()), MONO_MASK);
        assert_eq!(ordered(&ChannelMap::mono()), ChannelMap::mono());
    }

    #[test]
    fn numbered_channels_have_no_mask_and_stay_as_they_are() {
        let card = ChannelMap::new([ChannelPosition::Aux0, ChannelPosition::Aux1]);
        assert_eq!(mask_of(&card), 0);
        assert_eq!(ordered(&card), card);
        let twice = ChannelMap::new([ChannelPosition::Mono, ChannelPosition::Mono]);
        assert_eq!(mask_of(&twice), 0);
    }

    #[test]
    fn a_mask_that_does_not_fit_the_channels_is_no_layout() {
        assert_eq!(for_playback(2, 0x3F), None);
        assert_eq!(for_playback(1, 0), Some(ChannelMap::mono()));
    }
}
