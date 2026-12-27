//! The files the installer carries, as one gzip stream: for each file its
//! name's length (`u16`), its name, its size (`u64`) and its bytes, all
//! little-endian. The checksum of gzip covers the whole. Also compiled
//! into `build.rs`, which writes the pack.

use std::io::{self, Read, Write};

/// The most bytes one file may unpack to.
const FILE_LIMIT: u64 = 1024 * 1024 * 1024;

/// One file, by its name in the installation folder.
#[derive(Clone, PartialEq, Eq)]
pub struct File {
    /// A plain name ([`is_plain`]), without a folder.
    pub name: String,
    /// What it holds.
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for File {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("File")
            .field("name", &self.name)
            .field("size", &self.bytes.len())
            .finish()
    }
}

/// Whether `name` can only be a file of the installation folder: letters,
/// digits, `.`, `-` and `_`, and not one of the names the replacement of
/// files uses for itself.
#[must_use]
pub fn is_plain(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && !name.starts_with('.')
        && !name.ends_with('.')
        && ![".new", ".old"].iter().any(|end| name.ends_with(end))
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_owned())
}

/// Pack `files`.
///
/// # Errors
///
/// When a name is not plain.
pub fn write(files: &[File]) -> io::Result<Vec<u8>> {
    let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    for file in files {
        if !is_plain(&file.name) {
            return Err(invalid("a file name that is not plain"));
        }
        let length = u16::try_from(file.name.len()).map_err(|_| invalid("a long name"))?;
        out.write_all(&length.to_le_bytes())?;
        out.write_all(file.name.as_bytes())?;
        out.write_all(&(file.bytes.len() as u64).to_le_bytes())?;
        out.write_all(&file.bytes)?;
    }
    out.finish()
}

/// Unpack the files of `packed`; none when it is empty.
///
/// # Errors
///
/// When the pack is damaged or cut.
pub fn read(packed: &[u8]) -> io::Result<Vec<File>> {
    let mut files = Vec::new();
    if packed.is_empty() {
        return Ok(files);
    }
    let mut input = flate2::read::GzDecoder::new(packed);
    loop {
        let mut first = [0; 1];
        // The end of the stream is also where gzip checks its sum.
        if input.read(&mut first)? == 0 {
            return Ok(files);
        }
        let mut second = [0; 1];
        input.read_exact(&mut second)?;
        let length = u16::from_le_bytes([first[0], second[0]]);
        let mut name = vec![0; usize::from(length)];
        input.read_exact(&mut name)?;
        let name = String::from_utf8(name).map_err(|_| invalid("a name that is not text"))?;
        if !is_plain(&name) {
            return Err(invalid("a file name that is not plain"));
        }
        let mut size = [0; 8];
        input.read_exact(&mut size)?;
        let size = u64::from_le_bytes(size);
        if size > FILE_LIMIT {
            return Err(invalid("a file that is too large"));
        }
        let mut bytes = Vec::new();
        (&mut input).take(size).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != size {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        files.push(File { name, bytes });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> Vec<File> {
        vec![
            File {
                name: "LICENSE".into(),
                bytes: b"MIT".to_vec(),
            },
            File {
                name: "openrecord.exe".into(),
                bytes: vec![7; 100_000],
            },
            File {
                name: "empty.txt".into(),
                bytes: Vec::new(),
            },
        ]
    }

    #[test]
    fn what_is_packed_comes_back() {
        assert_eq!(read(&write(&files()).unwrap()).unwrap(), files());
        assert_eq!(read(&[]).unwrap(), Vec::new());
    }

    #[test]
    fn a_damaged_or_cut_pack_is_refused() {
        let packed = write(&files()).unwrap();
        for cut in [1, 10, packed.len() / 2, packed.len() - 1] {
            assert!(read(&packed[..cut]).is_err(), "cut at {cut}");
        }
        let mut damaged = packed.clone();
        let middle = damaged.len() / 2;
        damaged[middle] ^= 0xff;
        assert!(read(&damaged).is_err());
    }

    #[test]
    fn a_name_never_leaves_the_folder() {
        for name in [
            "", ".", "..", "../a", "a/b", "a\\b", "C:a", "a.new", "a.old", "a b", "a.",
        ] {
            assert!(!is_plain(name), "{name:?}");
            let file = File {
                name: name.into(),
                bytes: Vec::new(),
            };
            assert!(write(&[file]).is_err(), "{name:?}");
        }
        assert!(is_plain("THIRD-PARTY-NOTICES.html"));
        assert!(is_plain("openrecord_virtual_camera_source.dll"));
    }
}
