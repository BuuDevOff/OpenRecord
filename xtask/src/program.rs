//! What a released Windows program needs to start (`TASK.md` 14.6,
//! ADR-0325): the libraries it loads and the rights it asks for, read from
//! the file itself without running it.
//!
//! A program is refused when it loads the Visual C++ runtime, which a
//! clean Windows does not have, or when its manifest asks for more than
//! the rights of the user who starts it.

use std::path::Path;

/// Libraries a clean Windows 10 or 11 does not have, by the start of
/// their names: the Visual C++ runtime. (`ucrtbase.dll` and
/// `api-ms-win-crt-*` are part of Windows 10.)
const NOT_IN_WINDOWS: [&str; 5] = ["vcruntime", "msvcp", "msvcr", "concrt", "vcomp"];

/// The resource type of an application manifest, `RT_MANIFEST`.
const RT_MANIFEST: u32 = 24;

/// What the file says about itself.
#[derive(Debug, PartialEq, Eq)]
pub struct Needs {
    /// The libraries it loads, in lowercase, sorted, once each.
    pub libraries: Vec<String>,
    /// The application manifest, when it carries one.
    pub manifest: Option<String>,
}

impl Needs {
    /// Why the program cannot be shipped, one line each.
    pub fn problems(&self) -> Vec<String> {
        let mut problems: Vec<String> = self
            .libraries
            .iter()
            .filter(|name| NOT_IN_WINDOWS.iter().any(|start| name.starts_with(start)))
            .map(|name| format!("loads {name}, which a clean Windows does not have"))
            .collect();
        if let Some(manifest) = &self.manifest {
            for asked in ["requireAdministrator", "highestAvailable"] {
                if manifest.contains(asked) {
                    problems.push(format!("asks for more rights than the user's ({asked})"));
                }
            }
            if manifest.contains("uiAccess=\"true\"") || manifest.contains("uiAccess='true'") {
                problems.push("asks to drive the windows of other programs (uiAccess)".into());
            }
        }
        problems
    }
}

/// Read the program at `path`.
pub fn read(path: &Path) -> Result<Needs, String> {
    let bytes =
        std::fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    needs(&bytes).ok_or_else(|| format!("{} is not a whole 64-bit Windows program", path.display()))
}

/// A 64-bit portable executable image, read by offset.
struct Image<'a> {
    bytes: &'a [u8],
    /// Virtual address, size in memory, file offset of each section.
    sections: Vec<(u32, u32, u32)>,
    /// File offset of the data directories, and how many there are.
    directories: (usize, u32),
}

impl<'a> Image<'a> {
    fn open(bytes: &'a [u8]) -> Option<Self> {
        let read = Self {
            bytes,
            sections: Vec::new(),
            directories: (0, 0),
        };
        let pe = usize::try_from(read.u32(0x3c)?).ok()?;
        if bytes.get(..2)? != b"MZ" || bytes.get(pe..pe.checked_add(4)?)? != b"PE\0\0" {
            return None;
        }
        let count = usize::from(read.u16(pe + 6)?);
        let optional = pe + 24;
        // 0x20b: PE32+, the 64-bit form.
        if read.u16(optional)? != 0x20b {
            return None;
        }
        let table = optional + usize::from(read.u16(pe + 20)?);
        let mut sections = Vec::with_capacity(count);
        for index in 0..count {
            let at = table + index * 40;
            let size = read.u32(at + 8)?.max(read.u32(at + 16)?);
            sections.push((read.u32(at + 12)?, size, read.u32(at + 20)?));
        }
        let directories = (optional + 112, read.u32(optional + 108)?);
        Some(Self {
            bytes,
            sections,
            directories,
        })
    }

    fn u16(&self, at: usize) -> Option<u16> {
        let bytes = self.bytes.get(at..at.checked_add(2)?)?;
        Some(u16::from_le_bytes(bytes.try_into().ok()?))
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let bytes = self.bytes.get(at..at.checked_add(4)?)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    }

    /// The file offset of the virtual address `rva`.
    fn offset(&self, rva: u32) -> Option<usize> {
        self.sections
            .iter()
            .find(|(start, size, _)| rva >= *start && rva - *start < *size)
            .and_then(|(start, _, file)| usize::try_from(file.checked_add(rva - *start)?).ok())
    }

    /// The virtual address of data directory `index`, `None` when empty.
    fn directory(&self, index: u32) -> Option<u32> {
        (index < self.directories.1)
            .then(|| self.u32(self.directories.0 + usize::try_from(index).ok()? * 8))
            .flatten()
            .filter(|rva| *rva != 0)
    }

    /// The library names of a table of `entry`-byte descriptors, the name
    /// at `name` bytes into each, ended by one without a name.
    fn libraries(&self, table: u32, entry: usize, name: usize) -> Option<Vec<String>> {
        let table = self.offset(table)?;
        let mut names = Vec::new();
        for index in 0.. {
            let rva = self.u32(table + index * entry + name)?;
            if rva == 0 {
                break;
            }
            let rest = self.bytes.get(self.offset(rva)?..)?;
            let end = rest.iter().position(|byte| *byte == 0)?;
            names.push(String::from_utf8_lossy(&rest[..end]).to_ascii_lowercase());
        }
        Some(names)
    }

    /// The first application manifest of the resource tree at `root`.
    fn manifest(&self, root: u32) -> Option<String> {
        let base = self.offset(root)?;
        // Type, then name, then language: three tables down to the data.
        let wanted = |at: usize| -> Option<usize> {
            let named = usize::from(self.u16(at + 12)?);
            let by_id = usize::from(self.u16(at + 14)?);
            (0..by_id)
                .map(|index| at + 16 + (named + index) * 8)
                .find(|entry| self.u32(*entry) == Some(RT_MANIFEST))
        };
        let down = |entry: usize| -> Option<usize> {
            let offset = self.u32(entry + 4)? & 0x7fff_ffff;
            Some(base + usize::try_from(offset).ok()?)
        };
        let names = down(wanted(base)?)?;
        let languages = down(names + 16)?;
        let data = down(languages + 16)?;
        let start = self.offset(self.u32(data)?)?;
        let length = usize::try_from(self.u32(data + 4)?).ok()?;
        let text = self.bytes.get(start..start.checked_add(length)?)?;
        Some(String::from_utf8_lossy(text).into_owned())
    }
}

/// What the program in `bytes` needs, `None` when it is cut or not a
/// 64-bit Windows program.
fn needs(bytes: &[u8]) -> Option<Needs> {
    let image = Image::open(bytes)?;
    let mut libraries = Vec::new();
    // 1: imports; 13: imports loaded at the first call.
    if let Some(table) = image.directory(1) {
        libraries.extend(image.libraries(table, 20, 12)?);
    }
    if let Some(table) = image.directory(13) {
        libraries.extend(image.libraries(table, 32, 4)?);
    }
    libraries.sort();
    libraries.dedup();
    let manifest = image.directory(2).and_then(|root| image.manifest(root));
    Some(Needs {
        libraries,
        manifest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asking(libraries: &[&str], manifest: Option<&str>) -> Needs {
        Needs {
            libraries: libraries.iter().map(|&name| name.to_owned()).collect(),
            manifest: manifest.map(str::to_owned),
        }
    }

    #[test]
    fn a_program_on_the_libraries_of_windows_passes() {
        let own = asking(
            &["api-ms-win-crt-heap-l1-1-0.dll", "kernel32.dll"],
            Some("<requestedExecutionLevel level=\"asInvoker\" uiAccess=\"false\"/>"),
        );
        assert_eq!(own.problems(), Vec::<String>::new());
        assert_eq!(
            asking(&["kernel32.dll"], None).problems(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn the_visual_c_runtime_and_more_rights_are_refused() {
        let needy = asking(
            &["kernel32.dll", "msvcp140.dll", "vcruntime140_1.dll"],
            Some("<requestedExecutionLevel level='requireAdministrator' uiAccess='true'/>"),
        );
        let problems = needy.problems();
        assert_eq!(problems.len(), 4, "{problems:?}");
        assert!(problems[0].contains("msvcp140.dll"), "{problems:?}");
        assert!(problems[2].contains("requireAdministrator"), "{problems:?}");
    }

    #[test]
    fn a_file_that_is_not_a_program_is_refused() {
        assert_eq!(needs(b""), None);
        assert_eq!(needs(b"MZ"), None);
        assert_eq!(needs(&[0; 4096]), None);
    }

    /// This test's own program: every Rust program on Windows loads
    /// `kernel32.dll`. Cut anywhere, it is refused or read in part, never
    /// a panic.
    #[cfg(windows)]
    #[test]
    fn reads_the_libraries_of_a_real_program() {
        let bytes = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let found = needs(&bytes).expect("a whole program");
        assert!(
            found.libraries.iter().any(|name| name == "kernel32.dll"),
            "{found:?}"
        );
        for cut in (0..bytes.len()).step_by(bytes.len() / 200) {
            let _ = needs(&bytes[..cut]);
        }
    }

    /// A program of Windows that carries a manifest.
    #[cfg(windows)]
    #[test]
    fn reads_the_manifest_of_a_real_program() {
        let windows = std::env::var_os("SystemRoot").expect("a Windows folder");
        let program = Path::new(&windows).join("System32").join("taskmgr.exe");
        // A Windows without the Task Manager has nothing to read.
        if program.is_file() {
            let found = read(&program).unwrap();
            let manifest = found.manifest.expect("the Task Manager has a manifest");
            assert!(
                manifest.contains("requestedExecutionLevel"),
                "{} bytes",
                manifest.len()
            );
        }
    }
}
