//! MP3 files, read whole by their decoder: it leaves out the samples the
//! encoder added, when the file says how many, and seeks to exact ones.

use std::fs::File;
use std::io::{self, Seek};

use super::super::media::Trouble;
use super::{mix, Runs, Stereo};

/// Whether `file` is one.
pub(super) fn is_one(mut file: &File) -> io::Result<bool> {
    // Its frames are found in anything long enough: files of the other
    // kinds are known by their first bytes.
    let mut head = [0; 12];
    let read = io::Read::read(&mut file, &mut head)?;
    file.rewind()?;
    let head = &head[..read];
    let mpeg = head.starts_with(b"ID3")
        || matches!(head, [0xFF, second, ..] if second & 0xE0 == 0xE0 && second & 6 != 0);
    let found = mpeg && nanomp3::detect_reader(file)?;
    file.rewind()?;
    Ok(found)
}

/// An open MP3 file.
pub(super) struct Mpeg {
    reader: nanomp3::Reader<io::BufReader<File>, f32>,
    rate: u32,
    channels: usize,
    next: u64,
}

impl Mpeg {
    /// `None` when it holds no sound.
    pub(super) fn open(file: File) -> Option<Self> {
        let reader = nanomp3::Reader::new(io::BufReader::new(file)).ok()?;
        let rate = reader.sample_rate();
        let channels = usize::from(reader.channels()?.num());
        (rate > 0).then_some(Self {
            reader,
            rate,
            channels,
            next: 0,
        })
    }
}

fn trouble(error: nanomp3::Error) -> Trouble {
    match error {
        nanomp3::Error::Io(error) => Trouble::Io(error),
        _ => Trouble::Damaged("changes its format"),
    }
}

impl Runs for Mpeg {
    fn rate(&self) -> u32 {
        self.rate
    }

    fn next(&mut self, out: &mut Vec<Stereo>) -> Result<Option<i64>, Trouble> {
        let Some(samples) = self.reader.read_frame().map_err(trouble)? else {
            return Ok(None);
        };
        mix::to_stereo(samples, self.channels, out);
        let starts = i64::try_from(self.next).unwrap_or(i64::MAX);
        self.next += out.len() as u64;
        Ok(Some(starts))
    }

    fn seek(&mut self, at: i64) -> Result<(), Trouble> {
        let at = u128::try_from(at).unwrap_or(0);
        let frame = (at * u128::from(self.rate) + 500_000_000) / 1_000_000_000;
        let frame = u64::try_from(frame).unwrap_or(u64::MAX);
        // Past the end there is nothing more, which the reader may refuse.
        let last = self.reader.total_samples().unwrap_or(u64::MAX);
        self.next = frame.min(last);
        self.reader.seek(self.next).map_err(trouble)
    }
}
