//! What the decode checks of several test files share.

/// The options `ffmpeg` reads a file with, before `-i`, so that its
/// decoders alone judge every packet: with Opus, without the parser its
/// demuxer runs over the packets first.
///
/// That parser is no judge of a file. ffmpeg 8.0's prints "Error parsing
/// Opus packet header." once for each Opus track, however many equal and
/// valid packets the track has, where ffmpeg 9's prints nothing for the
/// same bytes. And a packet that is truly broken gets the same line and is
/// dropped before the decoder, so that ffmpeg still succeeds under
/// `-xerror`. Without the parser the decoder gets the packet, and fails.
pub fn read_options(holds_opus: bool) -> &'static [&'static str] {
    if holds_opus {
        &["-fflags", "+noparse+nofillin"]
    } else {
        &[]
    }
}
