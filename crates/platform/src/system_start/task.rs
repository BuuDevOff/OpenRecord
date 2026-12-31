//! The start with Windows of a packaged copy (ADR-0472): the task its
//! manifest declares, which Windows alone switches. Its calls are WinRT
//! methods the `windows` crate makes safe.

use openrecord_application::ports::system_start::{SystemStart, SystemStartError, SystemStarts};
use windows::core::h;
use windows::ApplicationModel::{StartupTask, StartupTaskState};

/// The task `OpenRecordStart` of `tools/release/windows/store/AppxManifest.xml`.
#[derive(Debug)]
pub(super) struct PackageTask;

fn unavailable(_: windows::core::Error) -> SystemStartError {
    SystemStartError::Unavailable
}

fn task() -> Result<StartupTask, SystemStartError> {
    StartupTask::GetAsync(h!("OpenRecordStart"))
        .and_then(|found| found.join())
        .map_err(unavailable)
}

/// What the state of the task means.
fn meaning(state: StartupTaskState) -> SystemStart {
    match state {
        StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy => SystemStart::On,
        StartupTaskState::DisabledByUser | StartupTaskState::DisabledByPolicy => {
            SystemStart::Refused
        }
        _ => SystemStart::Off,
    }
}

impl SystemStarts for PackageTask {
    fn state(&self) -> Result<SystemStart, SystemStartError> {
        task()?.State().map(meaning).map_err(unavailable)
    }

    fn set(&self, on: bool) -> Result<(), SystemStartError> {
        let task = task()?;
        if !on {
            return task.Disable().map_err(unavailable);
        }
        // Windows leaves a task the user turned off as it is.
        let state = task
            .RequestEnableAsync()
            .and_then(|asked| asked.join())
            .map_err(unavailable)?;
        match meaning(state) {
            SystemStart::Off => Err(SystemStartError::Denied),
            SystemStart::On | SystemStart::Refused => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_users_own_switch_comes_first() {
        for (state, means) in [
            (StartupTaskState::Disabled, SystemStart::Off),
            (StartupTaskState::DisabledByUser, SystemStart::Refused),
            (StartupTaskState::DisabledByPolicy, SystemStart::Refused),
            (StartupTaskState::Enabled, SystemStart::On),
            (StartupTaskState::EnabledByPolicy, SystemStart::On),
        ] {
            assert_eq!(meaning(state), means, "{state:?}");
        }
    }
}
