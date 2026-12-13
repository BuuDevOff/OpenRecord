//! Real-time thread promotion through the Multimedia Class Scheduler
//! Service (MMCSS).

use ::windows::core::{w, PCWSTR};
use ::windows::Win32::Foundation::HANDLE;
use ::windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW,
};
use openrecord_application::ports::audio::{RealtimeClass, RealtimeGuard, RealtimeThreads};

/// Joins the calling thread to an MMCSS task. Nothing is changed system
/// wide: the registration ends when the guard drops or the thread exits.
#[derive(Debug, Clone, Copy, Default)]
pub struct MmcssThreads;

/// Keeps the thread in its MMCSS task.
#[derive(Debug)]
struct MmcssGuard {
    // `HANDLE` is not `Send`: the guard stays on its thread, as MMCSS
    // requires.
    handle: HANDLE,
}

impl RealtimeGuard for MmcssGuard {}

impl Drop for MmcssGuard {
    fn drop(&mut self) {
        // SAFETY: the handle came from `AvSetMmThreadCharacteristicsW` on
        // this thread and is reverted once.
        let _ = unsafe { AvRevertMmThreadCharacteristics(self.handle) };
    }
}

impl RealtimeThreads for MmcssThreads {
    fn promote_current_thread(&self, class: RealtimeClass) -> Option<Box<dyn RealtimeGuard>> {
        let task: PCWSTR = match class {
            RealtimeClass::ProAudio => w!("Pro Audio"),
            RealtimeClass::Audio => w!("Audio"),
        };
        let mut index = 0_u32;
        // SAFETY: `task` is a static NUL-terminated wide string and
        // `index` a valid out pointer (0 asks for a new task index).
        let handle = unsafe { AvSetMmThreadCharacteristicsW(task, &raw mut index) }.ok()?;
        Some(Box::new(MmcssGuard { handle }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn promotes_and_reverts_a_thread() {
        // Joining an MMCSS task only affects the calling thread, and ends
        // with it. Some hosts disable the service: then `None` is fine.
        let promoted = std::thread::spawn(|| {
            let guard = MmcssThreads.promote_current_thread(RealtimeClass::ProAudio);
            let promoted = guard.is_some();
            drop(guard);
            promoted
        })
        .join()
        .unwrap();
        println!("MMCSS Pro Audio available: {promoted}");
    }
}
