//! This program's own records in the Application log of Windows, which
//! any user may read. Events of other programs are read past and nothing
//! of them is kept: [`SystemRecord::read`] takes one only when the name
//! of the program's file and the process number are ours.

use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::System::EventLog::{EvtClose, EvtNext, EvtQuery, EvtRender, EVT_HANDLE};

use super::SystemRecord;

/// `EvtQueryChannelPath | EvtQueryReverseDirection`: the newest first.
const NEWEST_FIRST: u32 = 0x1 | 0x200;
/// `EvtRenderEventXml`.
const AS_XML: u32 = 1;
/// How many events are looked at, at most.
const MOST_EVENTS: usize = 256;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// The record of the process `pid` of the program whose file is named
/// `exe`, among those written since `started_ms`.
pub(super) fn record_of(exe: &str, pid: u32, started_ms: u64) -> Option<SystemRecord> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    let now_ms = u64::try_from(now.as_millis()).ok()?;
    let age = now_ms.saturating_sub(started_ms).saturating_add(60_000);
    let query = format!(
        "*[System[Provider[@Name='Application Error' or @Name='Application Hang'] \
         and (EventID=1000 or EventID=1002) and TimeCreated[timediff(@SystemTime) <= {age}]]]"
    );
    // SAFETY: both texts end with a NUL; the local computer's log.
    let found = unsafe {
        EvtQuery(
            0,
            wide("Application").as_ptr(),
            wide(&query).as_ptr(),
            NEWEST_FIRST,
        )
    };
    if found == 0 {
        return None;
    }
    let mut record = None;
    let mut seen = 0;
    while record.is_none() && seen < MOST_EVENTS {
        let mut events = [0 as EVT_HANDLE; 16];
        let mut count = 0_u32;
        // SAFETY: the array holds sixteen handles, as said.
        let more = unsafe { EvtNext(found, 16, events.as_mut_ptr(), 0, 0, &raw mut count) };
        if more == 0 || count == 0 {
            break;
        }
        for event in &events[..count as usize] {
            if record.is_none() {
                record = xml_of(*event).and_then(|xml| SystemRecord::read(&xml, exe, pid));
            }
            // SAFETY: a handle `EvtNext` gave, closed once.
            unsafe { EvtClose(*event) };
            seen += 1;
        }
    }
    // SAFETY: the handle of the query, closed once.
    unsafe { EvtClose(found) };
    record
}

/// The event as the XML the system gives of it.
fn xml_of(event: EVT_HANDLE) -> Option<String> {
    let mut text = vec![0_u16; 8 * 1024];
    for _ in 0..2 {
        let (mut used, mut values) = (0_u32, 0_u32);
        let bytes = u32::try_from(text.len() * 2).ok()?;
        // SAFETY: the buffer is `bytes` long.
        let done = unsafe {
            EvtRender(
                0,
                event,
                AS_XML,
                bytes,
                text.as_mut_ptr().cast(),
                &raw mut used,
                &raw mut values,
            )
        };
        if done != 0 {
            let units = (used as usize / 2).min(text.len());
            let end = text[..units].iter().position(|unit| *unit == 0);
            return Some(String::from_utf16_lossy(&text[..end.unwrap_or(units)]));
        }
        if used as usize <= text.len() * 2 {
            return None;
        }
        text.resize(used as usize / 2 + 1, 0);
    }
    None
}
