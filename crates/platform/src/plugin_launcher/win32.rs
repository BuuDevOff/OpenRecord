//! The plugin launcher's Windows calls. This module may use `unsafe`;
//! each block states why it is sound (ADR-0269).
//!
//! Sources: job objects,
//! <https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects>;
//! `JOBOBJECT_EXTENDED_LIMIT_INFORMATION`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-jobobject_extended_limit_information>;
//! `JOBOBJECT_CPU_RATE_CONTROL_INFORMATION`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-jobobject_cpu_rate_control_information>;
//! `JOBOBJECT_ASSOCIATE_COMPLETION_PORT` and its messages,
//! <https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-jobobject_associate_completion_port>;
//! `UpdateProcThreadAttribute` and `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute>;
//! `CreateProcessAsUserW`, which needs no privilege for a restricted copy
//! of the caller's own token,
//! <https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-createprocessasuserw>.
//! It returns before the process has started: one that cannot start ends
//! with the reason as its exit code.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::marker::PhantomData;
use std::mem::{size_of, size_of_val};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;

use ::windows::core::{PCWSTR, PWSTR};
use ::windows::Win32::Foundation::{
    SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use ::windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectAssociateCompletionPortInformation,
    JobObjectCpuRateControlInformation, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject, JOBOBJECTINFOCLASS, JOBOBJECT_ASSOCIATE_COMPLETION_PORT,
    JOBOBJECT_CPU_RATE_CONTROL_INFORMATION, JOBOBJECT_CPU_RATE_CONTROL_INFORMATION_0,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_CPU_RATE_CONTROL_ENABLE,
    JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    JOB_OBJECT_LIMIT_JOB_MEMORY, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_LIMIT_PROCESS_MEMORY,
};
use ::windows::Win32::System::Pipes::CreatePipe;
use ::windows::Win32::System::SystemServices::{
    JOB_OBJECT_MSG_JOB_MEMORY_LIMIT, JOB_OBJECT_MSG_PROCESS_MEMORY_LIMIT,
};
use ::windows::Win32::System::Threading::{
    CreateProcessAsUserW, DeleteProcThreadAttributeList, GetExitCodeProcess,
    InitializeProcThreadAttributeList, ResumeThread, TerminateProcess, UpdateProcThreadAttribute,
    WaitForSingleObject, ABOVE_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, CREATE_SUSPENDED,
    CREATE_UNICODE_ENVIRONMENT, EXTENDED_STARTUPINFO_PRESENT, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW,
};
use ::windows::Win32::System::IO::{CreateIoCompletionPort, GetQueuedCompletionStatus, OVERLAPPED};
use openrecord_application::ports::plugin_process::{
    LimitHit, PluginChild, PluginLaunch, PluginPipes, ProcessLimits,
};

use super::rights::{lowered_token, writable_when_lowered};
use super::{command_line, wide_path};

/// How long a kill waits for the process to end.
const KILL_WAIT_MS: u32 = 5_000;

/// The exit code of a plugin ended by the host.
const KILLED: u32 = 1;

/// Start `launch` in a job object of its own, with its limits and the
/// least rights.
pub(super) fn launch(launch: &PluginLaunch<'_>) -> io::Result<PluginPipes> {
    // Without it the plugin does not start: never with the user's rights.
    launch_as(launch, &lowered_token()?)
}

/// Start `launch` in a job object of its own, with its limits and the
/// rights of `token`, a primary token made from this process's own.
pub(super) fn launch_as(launch: &PluginLaunch<'_>, token: &OwnedHandle) -> io::Result<PluginPipes> {
    let mut line = command_line(launch.program, launch.args)?;
    let program = wide_path(launch.program)?;
    let folder = wide_path(launch.working_dir)?;
    let job = Job::new(launch.limits)?;
    writable_when_lowered(&folder)?;

    let (child_input, host_input) = pipe()?;
    let (host_output, child_output) = pipe()?;
    // The child's ends become inheritable only now, just before the
    // process is created, and are closed right after.
    inheritable(&child_input)?;
    inheritable(&child_output)?;
    let handles = [raw(&child_input), raw(&child_output)];
    let attributes = Attributes::with_handles(&handles)?;
    let startup = STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW {
            cb: byte_size::<STARTUPINFOEXW>()?,
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: handles[0],
            hStdOutput: handles[1],
            // Standard error is dropped: no handle at all.
            hStdError: HANDLE::default(),
            ..STARTUPINFOW::default()
        },
        lpAttributeList: attributes.list(),
    };
    // An empty environment block: two NULs.
    let environment: [u16; 2] = [0, 0];
    // Its share of the processor is capped by the job all the same.
    let priority = if launch.in_time {
        ABOVE_NORMAL_PRIORITY_CLASS
    } else {
        PROCESS_CREATION_FLAGS::default()
    };
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: every pointer is valid for the call: the NUL-ended program,
    // command line (mutable, as the call may write to it) and folder
    // live to the end of this function; `startup` is a whole
    // `STARTUPINFOEXW` whose `cb` says so, as
    // `EXTENDED_STARTUPINFO_PRESENT` requires, and its attribute list
    // names the two handles above, inheritable and open; the environment
    // block is two NULs, as `CREATE_UNICODE_ENVIRONMENT` reads it; `info`
    // is written by the call; the token is open, a primary one made from
    // this process's own.
    unsafe {
        CreateProcessAsUserW(
            Some(raw(token)),
            PCWSTR(program.as_ptr()),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            EXTENDED_STARTUPINFO_PRESENT
                | CREATE_SUSPENDED
                | CREATE_NO_WINDOW
                | CREATE_UNICODE_ENVIRONMENT
                | priority,
            Some(environment.as_ptr().cast::<c_void>()),
            PCWSTR(folder.as_ptr()),
            &raw const startup.StartupInfo,
            &raw mut info,
        )
    }?;
    // SAFETY: the call succeeded, so both handles are open and ours to
    // close, each owned once from here.
    let (process, thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(info.hProcess.0),
            OwnedHandle::from_raw_handle(info.hThread.0),
        )
    };
    drop(attributes);
    drop(child_input);
    drop(child_output);

    // SAFETY: both handles are open; the process has not run yet.
    if let Err(error) = unsafe { AssignProcessToJobObject(raw(&job.job), raw(&process)) } {
        // SAFETY: the process handle is open; it was never resumed.
        let _ = unsafe { TerminateProcess(raw(&process), KILLED) };
        return Err(error.into());
    }
    // SAFETY: the thread handle is open; the thread is suspended once.
    if unsafe { ResumeThread(raw(&thread)) } == u32::MAX {
        let error = io::Error::last_os_error();
        // SAFETY: the job handle is open.
        let _ = unsafe { TerminateJobObject(raw(&job.job), KILLED) };
        return Err(error);
    }
    Ok(PluginPipes {
        input: Box::new(File::from(host_input)),
        output: Box::new(File::from(host_output)),
        child: Box::new(JobChild {
            job,
            process,
            hit: None,
            killed: false,
        }),
    })
}

pub(super) fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

/// An anonymous pipe, its (read, write) ends, neither inheritable.
fn pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
    let mut read = HANDLE::default();
    let mut write = HANDLE::default();
    // SAFETY: both out-pointers are valid; no security attributes, so
    // neither end is inheritable.
    unsafe { CreatePipe(&raw mut read, &raw mut write, None, 0) }?;
    // SAFETY: the call succeeded: both handles are open and ours.
    Ok(unsafe {
        (
            OwnedHandle::from_raw_handle(read.0),
            OwnedHandle::from_raw_handle(write.0),
        )
    })
}

/// Mark `handle` inheritable, as a handle list requires.
fn inheritable(handle: &OwnedHandle) -> io::Result<()> {
    // SAFETY: the handle is open.
    unsafe { SetHandleInformation(raw(handle), HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }?;
    Ok(())
}

/// A process attribute list naming the only handles a child inherits.
struct Attributes<'a> {
    /// The list's memory, in words so it is aligned.
    buffer: Vec<usize>,
    /// The handles the list points to.
    handles: PhantomData<&'a [HANDLE]>,
}

impl<'a> Attributes<'a> {
    fn with_handles(handles: &'a [HANDLE]) -> io::Result<Self> {
        let mut size = 0usize;
        // SAFETY: no list: the call only writes the size it needs, and
        // fails with "insufficient buffer", as documented.
        let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &raw mut size) };
        let mut buffer = vec![0usize; size.div_ceil(size_of::<usize>()).max(1)];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(buffer.as_mut_ptr().cast::<c_void>());
        // SAFETY: `buffer` holds at least `size` bytes, aligned.
        unsafe { InitializeProcThreadAttributeList(Some(list), 1, None, &raw mut size) }?;
        let attributes = Self {
            buffer,
            handles: PhantomData,
        };
        // SAFETY: the list was initialized for one attribute; the handles
        // outlive it (`'a`), and the size is the slice's in bytes.
        unsafe {
            UpdateProcThreadAttribute(
                attributes.list(),
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                Some(handles.as_ptr().cast::<c_void>()),
                size_of_val(handles),
                None,
                None,
            )
        }?;
        Ok(attributes)
    }

    fn list(&self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.buffer.as_ptr().cast_mut().cast::<c_void>())
    }
}

impl Drop for Attributes<'_> {
    fn drop(&mut self) {
        // SAFETY: the list was initialized; it is deleted once, before its
        // memory is freed.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

/// A job object and the completion port it posts its notices to.
#[derive(Debug)]
struct Job {
    job: OwnedHandle,
    port: OwnedHandle,
}

impl Job {
    fn new(limits: ProcessLimits) -> io::Result<Self> {
        // SAFETY: no security attributes (the handle is not inheritable)
        // and no name.
        let job = unsafe { CreateJobObjectW(None, PCWSTR::null()) }?;
        // SAFETY: the call succeeded: the handle is open and ours.
        let job = unsafe { OwnedHandle::from_raw_handle(job.0) };

        let memory = usize::try_from(limits.memory_bytes).unwrap_or(usize::MAX);
        let mut extended = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        extended.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | JOB_OBJECT_LIMIT_PROCESS_MEMORY
            | JOB_OBJECT_LIMIT_JOB_MEMORY
            | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
        extended.ProcessMemoryLimit = memory;
        extended.JobMemoryLimit = memory;
        set(&job, JobObjectExtendedLimitInformation, &extended)?;

        let rate = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
            ControlFlags: JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
            Anonymous: JOBOBJECT_CPU_RATE_CONTROL_INFORMATION_0 {
                // Hundredths of a percent of the whole machine.
                CpuRate: u32::from(limits.processor_percent.clamp(1, 100)) * 100,
            },
        };
        set(&job, JobObjectCpuRateControlInformation, &rate)?;

        // SAFETY: a new port, tied to no file.
        let port = unsafe { CreateIoCompletionPort(INVALID_HANDLE_VALUE, None, 0, 1) }?;
        // SAFETY: the call succeeded: the handle is open and ours.
        let port = unsafe { OwnedHandle::from_raw_handle(port.0) };
        let associate = JOBOBJECT_ASSOCIATE_COMPLETION_PORT {
            CompletionKey: ptr::null_mut(),
            CompletionPort: raw(&port),
        };
        set(
            &job,
            JobObjectAssociateCompletionPortInformation,
            &associate,
        )?;
        Ok(Self { job, port })
    }
}

fn set<T>(job: &OwnedHandle, class: JOBOBJECTINFOCLASS, value: &T) -> io::Result<()> {
    // SAFETY: the job is open and `value` is the structure `class` names,
    // read for its whole size.
    unsafe {
        SetInformationJobObject(
            raw(job),
            class,
            ptr::from_ref(value).cast::<c_void>(),
            byte_size::<T>()?,
        )
    }?;
    Ok(())
}

/// The size of a `T`, as the calls take it.
pub(super) fn byte_size<T>() -> io::Result<u32> {
    u32::try_from(size_of::<T>()).map_err(|_| io::Error::other("a structure too large"))
}

/// A plugin process in its job.
#[derive(Debug)]
struct JobChild {
    job: Job,
    process: OwnedHandle,
    hit: Option<LimitHit>,
    killed: bool,
}

impl JobChild {
    /// Read every notice the job posted, without waiting.
    fn drain(&mut self) {
        loop {
            let mut message = 0u32;
            let mut key = 0usize;
            let mut overlapped: *mut OVERLAPPED = ptr::null_mut();
            // SAFETY: the port is open and every out-pointer is valid; a
            // zero wait returns at once when nothing is queued.
            let got = unsafe {
                GetQueuedCompletionStatus(
                    raw(&self.job.port),
                    &raw mut message,
                    &raw mut key,
                    &raw mut overlapped,
                    0,
                )
            };
            if got.is_err() {
                break;
            }
            if matches!(
                message,
                JOB_OBJECT_MSG_PROCESS_MEMORY_LIMIT | JOB_OBJECT_MSG_JOB_MEMORY_LIMIT
            ) {
                self.hit = Some(LimitHit::Memory);
            }
        }
    }
}

impl PluginChild for JobChild {
    fn limit_hit(&mut self) -> Option<LimitHit> {
        if self.hit.is_none() {
            self.drain();
        }
        self.hit
    }

    fn exit_code(&mut self) -> Option<u32> {
        let mut code = 0;
        // SAFETY: the process handle is open and the out-pointer valid; a
        // zero wait returns at once. The code is read once it has ended.
        unsafe {
            if WaitForSingleObject(raw(&self.process), 0) != WAIT_OBJECT_0 {
                return None;
            }
            GetExitCodeProcess(raw(&self.process), &raw mut code)
        }
        .ok()
        .map(|()| code)
    }

    fn kill(&mut self) {
        if self.killed {
            return;
        }
        self.killed = true;
        // SAFETY: the job and process handles are open.
        unsafe {
            let _ = TerminateJobObject(raw(&self.job.job), KILLED);
            let _ = WaitForSingleObject(raw(&self.process), KILL_WAIT_MS);
        }
    }
}

impl Drop for JobChild {
    fn drop(&mut self) {
        self.kill();
    }
}
