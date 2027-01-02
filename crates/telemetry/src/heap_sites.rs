//! Which code holds the heap: an allocator that knows each block's call
//! site, for a build made to be measured (feature `heap-sites`, off in
//! every build that ships).
//!
//! [`SiteAllocator`] asks the system allocator for sixteen bytes more than
//! each block, or its alignment when that is larger, and keeps the block's
//! size and site there. A site is the return addresses of the call, found
//! by the system's own stack walk, so nothing is allocated while a block
//! is. Each site counts the bytes and blocks it holds now and the blocks
//! it ever made. [`write`] lists them with the program's modules, as
//! addresses: `tools/memory/heap_sites.py` names them from the symbols.
//! [`answer_requests`] writes a list each time a file asks for one, so a
//! script takes one at rest and one while recording.
//!
//! Windows only: elsewhere the blocks are counted under one site.

use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{
    AtomicBool, AtomicI64, AtomicPtr, AtomicU64, AtomicU8, AtomicUsize, Ordering,
};
use std::time::Duration;

/// Return addresses kept for a site, as the stack walk is asked for them.
const DEPTH_ASKED: u32 = 24;
/// Return addresses kept for a site.
const DEPTH: usize = DEPTH_ASKED as usize;
/// Sites the table holds: a power of two. The blocks of the sites that do
/// not fit are counted under the last one.
const SITES: usize = 1 << 16;
/// Bytes before each block: its size and its site.
const HEAD: usize = 16;

struct Site {
    /// The hash of the frames; zero while the slot is free.
    key: AtomicU64,
    /// Set once `frames` is written.
    ready: AtomicBool,
    frames: [AtomicUsize; DEPTH],
    live_bytes: AtomicI64,
    live_blocks: AtomicI64,
    made: AtomicU64,
}

static TABLE: AtomicPtr<Site> = AtomicPtr::new(std::ptr::null_mut());
/// 0: not made; 1: a thread makes it; 2: made; 3: the system had no memory
/// for it, and nothing is counted.
static TABLE_STATE: AtomicU8 = AtomicU8::new(0);

/// The table, made at the first block; `None` when the system had no
/// memory for it: the blocks are then not counted.
fn table() -> Option<&'static [Site]> {
    loop {
        match TABLE_STATE.load(Ordering::Acquire) {
            2 => break,
            3 => return None,
            // Another thread makes it, which takes one system call.
            1 => std::hint::spin_loop(),
            _ => {
                if TABLE_STATE
                    .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
                    .is_err()
                {
                    continue;
                }
                // The block is asked for with the layout of `Site`s, so it
                // is aligned for one.
                #[allow(clippy::cast_ptr_alignment)]
                let made = Layout::array::<Site>(SITES).ok().map_or(
                    std::ptr::null_mut(),
                    // SAFETY: the layout has a size above zero. Zeroed
                    // memory is a valid `Site`: every field is an atomic
                    // integer or boolean. The block is never freed.
                    |layout| unsafe { System.alloc_zeroed(layout) }.cast::<Site>(),
                );
                TABLE.store(made, Ordering::Release);
                TABLE_STATE.store(if made.is_null() { 3 } else { 2 }, Ordering::Release);
            }
        }
    }
    let at = TABLE.load(Ordering::Acquire);
    // SAFETY: `at` points to `SITES` zero-initialised `Site`s that live
    // for the rest of the process and are only reached through atomics.
    Some(unsafe { std::slice::from_raw_parts(at, SITES) })
}

/// The return addresses of the caller, past the allocator's own frames.
#[cfg(windows)]
fn frames() -> ([usize; DEPTH], usize) {
    use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;
    let mut raw = [std::ptr::null_mut::<core::ffi::c_void>(); DEPTH];
    // SAFETY: `raw` has room for `DEPTH` pointers, which is what is asked
    // for; the hash is not wanted. The call walks this thread's stack and
    // allocates nothing.
    let found =
        unsafe { RtlCaptureStackBackTrace(2, DEPTH_ASKED, raw.as_mut_ptr(), std::ptr::null_mut()) };
    let mut out = [0; DEPTH];
    for (to, from) in out.iter_mut().zip(raw) {
        *to = from as usize;
    }
    (out, usize::from(found))
}

#[cfg(not(windows))]
fn frames() -> ([usize; DEPTH], usize) {
    ([0; DEPTH], 0)
}

fn hash(frames: &[usize]) -> u64 {
    // FNV-1a over the addresses; never zero, which marks a free slot.
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for frame in frames {
        hash = (hash ^ *frame as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash | 1
}

/// The slot of the caller's site, claimed when it is new.
fn site() -> Option<u32> {
    let table = table()?;
    let (frames, found) = frames();
    let key = hash(&frames[..found]);
    let mask = SITES - 1;
    #[allow(clippy::cast_possible_truncation)]
    let mut slot = key as usize & mask;
    for _ in 0..64 {
        let site = &table[slot];
        match site
            .key
            .compare_exchange(0, key, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) => {
                for (to, from) in site.frames.iter().zip(frames) {
                    to.store(from, Ordering::Relaxed);
                }
                site.ready.store(true, Ordering::Release);
                return u32::try_from(slot).ok();
            }
            Err(other) if other == key => return u32::try_from(slot).ok(),
            Err(_) => slot = (slot + 1) & mask,
        }
    }
    // Full around here: everything else goes under the last slot.
    u32::try_from(mask).ok()
}

/// How far a block starts after what the system gave: the header, or the
/// alignment when it is larger.
fn lead(layout: Layout) -> usize {
    layout.align().max(HEAD)
}

fn outer(layout: Layout) -> Option<Layout> {
    let lead = lead(layout);
    Layout::from_size_align(layout.size().checked_add(lead)?, layout.align().max(8)).ok()
}

/// Count a block of `bytes` at `block` under the caller's site.
///
/// # Safety
///
/// `block` is `lead` bytes into a live block of the system allocator.
unsafe fn note(block: *mut u8, bytes: usize) {
    let slot = site();
    if let (Some(table), Some(slot)) = (table(), slot) {
        if let Some(site) = usize::try_from(slot).ok().and_then(|slot| table.get(slot)) {
            site.live_bytes
                .fetch_add(i64::try_from(bytes).unwrap_or(i64::MAX), Ordering::Relaxed);
            site.live_blocks.fetch_add(1, Ordering::Relaxed);
            site.made.fetch_add(1, Ordering::Relaxed);
        }
    }
    // SAFETY: the sixteen bytes before `block` belong to the block, as the
    // caller says; they are written whatever their alignment.
    unsafe {
        block.sub(16).cast::<u64>().write_unaligned(bytes as u64);
        block
            .sub(8)
            .cast::<u64>()
            .write_unaligned(slot.map_or(u64::MAX, u64::from));
    }
}

/// Take the block at `block` off its site.
///
/// # Safety
///
/// `block` was given to [`note`] and not to this since.
unsafe fn forget(block: *mut u8) {
    // SAFETY: `note` wrote both words before the block was handed out.
    let (bytes, slot) = unsafe {
        (
            block.sub(16).cast::<u64>().read_unaligned(),
            block.sub(8).cast::<u64>().read_unaligned(),
        )
    };
    if let (Some(table), Ok(slot)) = (table(), usize::try_from(slot)) {
        if let Some(site) = table.get(slot) {
            site.live_bytes
                .fetch_sub(i64::try_from(bytes).unwrap_or(i64::MAX), Ordering::Relaxed);
            site.live_blocks.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// The system allocator, each block counted under the code that asked.
#[derive(Debug, Clone, Copy, Default)]
pub struct SiteAllocator;

// SAFETY: every block comes from the system allocator with a layout that
// holds the caller's block after `lead` bytes, `lead` being a multiple of
// the caller's alignment, and goes back to it with the same layout.
unsafe impl GlobalAlloc for SiteAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let Some(outer) = outer(layout) else {
            return std::ptr::null_mut();
        };
        // SAFETY: `outer` has a size above zero.
        let raw = unsafe { System.alloc(outer) };
        if raw.is_null() {
            return raw;
        }
        // SAFETY: `raw` is `outer.size()` bytes, which is `lead` more than
        // the caller's block.
        unsafe {
            let block = raw.add(lead(layout));
            note(block, layout.size());
            block
        }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let Some(outer) = outer(layout) else {
            return std::ptr::null_mut();
        };
        // SAFETY: as in `alloc`.
        let raw = unsafe { System.alloc_zeroed(outer) };
        if raw.is_null() {
            return raw;
        }
        // SAFETY: as in `alloc`.
        unsafe {
            let block = raw.add(lead(layout));
            note(block, layout.size());
            block
        }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: `block` came from `alloc` with this layout, so `outer`
        // succeeds as it did then and the block starts `lead` bytes in.
        unsafe {
            forget(block);
            if let Some(outer) = outer(layout) {
                System.dealloc(block.sub(lead(layout)), outer);
            }
        }
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let Ok(new) = Layout::from_size_align(new_size, layout.align()) else {
            return std::ptr::null_mut();
        };
        // SAFETY: a new block of the same alignment, the old bytes copied
        // up to the smaller size, the old block freed: what the default
        // does, each block counted under the site that asked for it.
        unsafe {
            let grown = self.alloc(new);
            if !grown.is_null() {
                std::ptr::copy_nonoverlapping(block, grown, layout.size().min(new_size));
                self.dealloc(block, layout);
            }
            grown
        }
    }
}

/// One site, as [`sites`] reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteCount {
    /// Bytes its blocks hold now, as they were asked for.
    pub live_bytes: i64,
    /// Blocks it holds now.
    pub live_blocks: i64,
    /// Blocks it ever made.
    pub made: u64,
    /// The return addresses, the nearest caller first.
    pub frames: Vec<usize>,
}

/// Every site that made a block, the heaviest first. The counters are read
/// one by one while the program runs: a list is near, not exact.
#[must_use]
pub fn sites() -> Vec<SiteCount> {
    let Some(table) = table() else {
        return Vec::new();
    };
    let mut out: Vec<SiteCount> = table
        .iter()
        .filter(|site| site.ready.load(Ordering::Acquire))
        .map(|site| SiteCount {
            live_bytes: site.live_bytes.load(Ordering::Relaxed),
            live_blocks: site.live_blocks.load(Ordering::Relaxed),
            made: site.made.load(Ordering::Relaxed),
            frames: site
                .frames
                .iter()
                .map(|frame| frame.load(Ordering::Relaxed))
                .take_while(|frame| *frame != 0)
                .collect(),
        })
        .collect();
    out.sort_by_key(|site| std::cmp::Reverse(site.live_bytes));
    out
}

/// Where the program itself is loaded, to tell its addresses from those of
/// the libraries.
#[cfg(windows)]
fn program_base() -> usize {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    // SAFETY: a null name asks for the program's own module, which is
    // loaded for as long as the process runs.
    unsafe { GetModuleHandleW(std::ptr::null()) as usize }
}

#[cfg(not(windows))]
fn program_base() -> usize {
    0
}

/// The most regions and large blocks of the process heap [`ProcessHeap`]
/// lists.
const REGIONS: usize = 512;
/// From this size on the system gives a block an allocation of its own,
/// outside the regions of the heap.
const LARGE: u64 = 508 * 1024;

/// The heap of the process as the system counts it, every user of it
/// together: this allocator's blocks, and those of the libraries that
/// allocate there.
#[derive(Debug, Clone, Copy)]
pub struct ProcessHeap {
    /// Bytes its regions hold committed. The large blocks are not in
    /// them.
    pub committed: u64,
    /// Bytes of the blocks in use too large for a region, which the
    /// system gives an allocation of their own; counted in `busy` too.
    pub large: u64,
    /// Bytes its regions hold reserved and not committed.
    pub uncommitted: u64,
    /// Bytes of the blocks in use, as they were asked for.
    pub busy: u64,
    /// Blocks in use.
    pub busy_blocks: u64,
    /// Bytes the heap adds to the blocks in use.
    pub overhead: u64,
    /// Bytes of the blocks that are free.
    pub free: u64,
    /// Where each region and each large block starts, and what it holds
    /// committed; the first `regions` are set.
    pub region: [(usize, u64); REGIONS],
    /// Regions listed in `region`.
    pub regions: usize,
}

/// Walk the heap of the process, which nothing else allocates in
/// meanwhile. `None` where the system has no such walk, or refuses it.
#[cfg(windows)]
#[must_use]
pub fn process_heap() -> Option<ProcessHeap> {
    use windows_sys::Win32::System::Memory::{
        GetProcessHeap, HeapLock, HeapUnlock, HeapWalk, PROCESS_HEAP_ENTRY,
    };
    // The flags of an entry, as the system's headers give them.
    const PROCESS_HEAP_REGION: u32 = 0x1;
    const PROCESS_HEAP_UNCOMMITTED_RANGE: u32 = 0x2;
    const PROCESS_HEAP_ENTRY_BUSY: u32 = 0x4;
    let mut out = ProcessHeap {
        committed: 0,
        large: 0,
        uncommitted: 0,
        busy: 0,
        busy_blocks: 0,
        overhead: 0,
        free: 0,
        region: [(0, 0); REGIONS],
        regions: 0,
    };
    // SAFETY: the process heap lives as long as the process. It is locked
    // for the walk, as the walk asks, and unlocked after it; nothing is
    // allocated in between: the totals are plain values on this stack.
    // An all-zero entry is what begins a walk, and the entry is only read
    // after a call that filled it. The region part of the union is read
    // only for an entry the flags say is a region.
    unsafe {
        let heap = GetProcessHeap();
        if heap.is_null() || HeapLock(heap) == 0 {
            return None;
        }
        let mut entry: PROCESS_HEAP_ENTRY = std::mem::zeroed();
        while HeapWalk(heap, &raw mut entry) != 0 {
            let flags = u32::from(entry.wFlags);
            if flags & PROCESS_HEAP_REGION != 0 {
                let committed = u64::from(entry.Anonymous.Region.dwCommittedSize);
                out.committed += committed;
                if out.regions < REGIONS {
                    out.region[out.regions] = (entry.lpData as usize, committed);
                    out.regions += 1;
                }
            } else if flags & PROCESS_HEAP_UNCOMMITTED_RANGE != 0 {
                out.uncommitted += u64::from(entry.cbData);
            } else if flags & PROCESS_HEAP_ENTRY_BUSY != 0 {
                let size = u64::from(entry.cbData);
                out.busy += size;
                out.overhead += u64::from(entry.cbOverhead);
                out.busy_blocks += 1;
                if size >= LARGE {
                    out.large += size;
                    if out.regions < REGIONS {
                        out.region[out.regions] = (entry.lpData as usize, size);
                        out.regions += 1;
                    }
                }
            } else {
                out.free += u64::from(entry.cbData);
            }
        }
        HeapUnlock(heap);
    }
    Some(out)
}

/// No such walk here.
#[cfg(not(windows))]
#[must_use]
pub fn process_heap() -> Option<ProcessHeap> {
    None
}

/// Write the sites to `path`: a line with the base the program is loaded
/// at; where the system walks the process heap, a `heap` line with its
/// totals and a `region` line for each of its regions; then one line a
/// site, `live_bytes live_blocks made` and the frames in hexadecimal.
///
/// # Errors
///
/// The file could not be written.
pub fn write(path: &Path) -> std::io::Result<()> {
    let sites = sites();
    let heap = process_heap();
    let mut text = format!("base {:x}\n", program_base());
    if let Some(heap) = heap {
        let _ = writeln!(
            text,
            "heap committed {} large {} uncommitted {} busy {} busy_blocks {} overhead {} free {}",
            heap.committed,
            heap.large,
            heap.uncommitted,
            heap.busy,
            heap.busy_blocks,
            heap.overhead,
            heap.free
        );
        for (base, committed) in &heap.region[..heap.regions] {
            let _ = writeln!(text, "region {base:x} {committed}");
        }
    }
    for site in &sites {
        let _ = write!(
            text,
            "{} {} {}",
            site.live_bytes, site.live_blocks, site.made
        );
        for frame in &site.frames {
            let _ = write!(text, " {frame:x}");
        }
        text.push('\n');
    }
    std::fs::write(path, text)
}

/// Write a list each time `prefix` + `.ask` holds a name: the list goes to
/// `prefix.NAME.txt` and the asking file is removed. On a thread of its
/// own, for the life of the process.
pub fn answer_requests(prefix: PathBuf) {
    let _ = std::thread::Builder::new()
        .name("openrecord-heap-sites".into())
        .spawn(move || {
            let ask = PathBuf::from(format!("{}.ask", prefix.display()));
            loop {
                std::thread::sleep(Duration::from_millis(100));
                let Ok(name) = std::fs::read_to_string(&ask) else {
                    continue;
                };
                let name: String = name
                    .trim()
                    .chars()
                    .filter(char::is_ascii_alphanumeric)
                    .collect();
                let to = PathBuf::from(format!("{}.{name}.txt", prefix.display()));
                let _ = write(&to);
                let _ = std::fs::remove_file(&ask);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    static HEAP: SiteAllocator = SiteAllocator;

    /// The site that holds `bytes` more than `before` said, if one does.
    fn grown_by(before: &[SiteCount], bytes: i64) -> Option<SiteCount> {
        sites().into_iter().find(|site| {
            let was = before
                .iter()
                .find(|was| was.frames == site.frames)
                .map_or(0, |was| was.live_bytes);
            site.live_bytes - was == bytes
        })
    }

    #[inline(never)]
    fn make(layout: Layout) -> *mut u8 {
        // SAFETY: the layout has a size above zero.
        unsafe { HEAP.alloc(layout) }
    }

    #[test]
    fn a_block_is_counted_under_its_site_until_it_is_freed() {
        let layout = Layout::from_size_align(123_457, 8).unwrap();
        let before = sites();
        let block = make(layout);
        assert!(!block.is_null());
        // SAFETY: the block is `layout.size()` bytes.
        unsafe { block.write_bytes(0xAB, layout.size()) };
        let held = grown_by(&before, 123_457).expect("a site holds the block");
        assert_eq!(held.live_blocks, 1);
        if cfg!(windows) {
            assert!(held.frames.len() > 2, "the stack was walked");
        }
        // SAFETY: the block came from `HEAP` with this layout.
        unsafe { HEAP.dealloc(block, layout) };
        let after = sites();
        let site = after
            .iter()
            .find(|site| site.frames == held.frames)
            .unwrap();
        assert_eq!(site.live_bytes, held.live_bytes - 123_457);
        assert!(site.made >= 1);
    }

    #[test]
    fn a_block_keeps_its_alignment_and_its_bytes_when_it_grows() {
        for align in [1, 8, 16, 64, 4096] {
            let layout = Layout::from_size_align(100, align).unwrap();
            // SAFETY: the layout has a size above zero.
            let block = unsafe { HEAP.alloc_zeroed(layout) };
            assert_eq!(block as usize % align, 0);
            // SAFETY: the block is 100 zeroed bytes; it is grown with the
            // layout it was made with, and freed with the grown one.
            unsafe {
                assert!(std::slice::from_raw_parts(block, 100)
                    .iter()
                    .all(|b| *b == 0));
                block.write_bytes(7, 100);
                let grown = HEAP.realloc(block, layout, 5000);
                assert_eq!(grown as usize % align, 0);
                assert!(std::slice::from_raw_parts(grown, 100)
                    .iter()
                    .all(|b| *b == 7));
                HEAP.dealloc(grown, Layout::from_size_align(5000, align).unwrap());
            }
        }
    }

    #[test]
    fn the_list_is_written_with_the_base_and_the_frames() {
        let layout = Layout::from_size_align(77_777, 8).unwrap();
        let block = make(layout);
        let path = std::env::temp_dir().join(format!("heap-sites-{}.txt", std::process::id()));
        write(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        // SAFETY: the block came from `HEAP` with this layout.
        unsafe { HEAP.dealloc(block, layout) };
        assert!(text.starts_with("base "));
        if cfg!(windows) {
            let heap = process_heap().expect("the process heap is walked");
            assert!(heap.busy_blocks > 0 && heap.regions > 0);
            assert!(heap.committed + heap.large >= heap.busy);
            assert!(text.lines().any(|line| line.starts_with("heap committed ")));
            assert!(text.lines().any(|line| line.starts_with("region ")));
        }
        assert!(
            text.lines().any(|line| line.starts_with("77777 1 ")),
            "{}",
            text.lines().take(6).collect::<Vec<_>>().join(" / ")
        );
    }
}
