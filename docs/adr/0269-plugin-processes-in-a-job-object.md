# ADR-0269: Plugin processes in a job object, with their limits and only their pipes

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 12.3 (resource quotas, crash containment), 12.6
  (threat model); ADR-0064 (plugin isolation), ADR-0215 (the plugin host
  interface over standard input and output), ADR-0256 (the plugin
  runtime in the app); ADR-0015 (`unsafe` only in the platform crate's
  FFI modules).
- **Code:** `crates/application/src/ports/plugin_process.rs`;
  `crates/plugins/src/process.rs`, `supervisor.rs`, `lifecycle.rs`
  (`Fault::Limit`), `host.rs` (`HostConfig::launcher`),
  `tests/process_limits.rs`; `crates/platform/src/plugin_launcher.rs`,
  `plugin_launcher/win32.rs`, `src/bin/plugin_probe.rs`,
  `tests/plugin_launcher.rs`, `tests/plugin_launcher_handles.rs`;
  `apps/desktop/src/plugins.rs` (`host_config`).
- **Supersedes / superseded by:** none

## Context

ADR-0215 runs each plugin in a process of its own, started by the
standard library with a cleared environment. Three gaps were left
(`docs/security/threat-model.md` 5.7, `docs/architecture/plugins.md`
section 7 and the threat table):

1. **No memory or processor limit.** The manifest declares
   `memory_bytes` (64 MiB by default, 512 MiB at most), but nothing
   enforced it; a plugin could take the machine's memory or spin on
   every core during a recording.
2. **A plugin outlives a crash of Open Record.** Dropping a supervisor
   kills its process, but a crash runs no drop.
3. **Inherited handles.** On Windows, `std::process::Command` creates
   the process with every inheritable handle of Open Record; a handle a
   library marked inheritable would reach the plugin.

A Windows job object fixes all three, but needs `unsafe` calls, which
the plugin crate forbids (`#![forbid(unsafe_code)]`) and for which it
has no `windows` dependency. No new dependency may be added.

## Decision

**A port, an adapter, an injection.** The application crate gains the
port `ports::plugin_process`: a `PluginLauncher` starts a process from a
`PluginLaunch` (program, arguments, folder, `ProcessLimits { memory_bytes,
processor_percent }`) and returns `PluginPipes`: the host's ends of the
two pipes as boxed `Write` and `Read`, and a `PluginChild` that says,
without waiting, which limit the process went beyond (`LimitHit::Memory`)
and kills it with its children. Standard types only.

- `crates/plugins` keeps the standard library's launcher as
  `UnconfinedLauncher`, the default of `HostConfig` and `Supervisor`, for
  systems without one and for its tests. `HostConfig::with_launcher` and
  `Supervisor::with_launcher` take another.
- `crates/platform` provides `SystemPluginLauncher` on Windows, in the
  FFI module `plugin_launcher/win32.rs` (ADR-0015's policy), with new
  features of the `windows` crate it already uses: `Win32_Security`,
  `Win32_System_IO`, `Win32_System_JobObjects`, `Win32_System_Pipes`.
- `apps/desktop` gives the host the system's launcher where it opens the
  plugin host (`host_config` in `apps/desktop/src/plugins.rs`, on
  Windows); a test checks the app's configuration names it.

**The job.** For each launch, a job object with no name and no
inheritable handle:

- `JOB_OBJECT_LIMIT_PROCESS_MEMORY` and `JOB_OBJECT_LIMIT_JOB_MEMORY` at
  the manifest's `memory_bytes`: the plugin and every process it starts
  may not commit more;
- a hard processor cap (`JOB_OBJECT_CPU_RATE_CONTROL_ENABLE |
  HARD_CAP`) of `PROCESSOR_PERCENT`, 50 % of the whole machine: a
  spinning plugin is made to wait, it is not stopped;
- `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`: Open Record holds the only
  handle; when its process ends, crash included, the system closes it
  and ends the plugin and its children;
- `JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION`: no error report dialog;
- a completion port associated with the job, which receives
  `JOB_OBJECT_MSG_PROCESS_MEMORY_LIMIT` and `JOB_MEMORY_LIMIT` when an
  allocation is refused.

The process is created suspended, assigned to the job, then resumed, so
it never runs outside it. If the job cannot be made or the process
cannot be assigned, the launch fails, and the plugin faults with
`Fault::Spawn`: it never runs unconfined under this launcher.

**Only its pipes.** `CreateProcessW` gets an explicit handle list
(`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`) holding the child's ends of its two
pipes, created non-inheritable and made inheritable just before the
call, closed right after. Standard error is no handle at all. The
environment block is empty, the folder is the plugin's data folder,
`CREATE_NO_WINDOW` as before.

**A limit hit is a crash with its reason.** A memory limit does not kill:
the allocation fails, and a plugin may live on or abort. The supervisor
asks the child at every poll; a hit stops the plugin with
`Fault::Limit(LimitHit::Memory)`. After any other fault (the pipe
closed, a broken frame...) the process is killed and waited for, then
asked once more: a plugin that aborted on a refused allocation is
reported over its limit, not as exited. The lifecycle's restarts,
back-off and quarantine apply as to any fault; the reason is logged with
the plugin's identifier only.

## Consequences

- The manifest's memory limit is enforced on Windows, a plugin cannot
  starve the machine's processor, it ends with Open Record, and it holds
  no handle of Open Record but its pipes.
- Not enforced elsewhere: Linux and macOS use the unconfined launcher
  (no plugin is offered there yet).
- A short window remains in which the two child ends are inheritable: a
  process started at that instant elsewhere in Open Record by the
  standard library would inherit them, and the plugin's pipe would close
  only when that process ends: a delay in seeing the plugin stop, not a
  leak of Open Record's handles.
- **Amended 2026-12-22: less than the user's rights.** The process is
  started with a restricted copy of Open Record's token
  (`plugin_launcher/rights.rs`): every privilege taken out but the one to
  pass through folders, the Administrators group kept only to be denied,
  and the low integrity level. Windows then refuses it every write to the
  user's files and settings, and every way into the user's other
  programs. The launch labels the plugin's own data folder, and what is
  made in it from then on, so that the plugin can write there; nothing
  already inside is walked, so a link left there leads nowhere. If the
  token or the label cannot be made, the plugin does not start.
- **Amended 2026-12-22: the plugin's own objects.** What a process makes,
  its process and thread included, is open to those the default access
  list of its token names. The token of an administrator who runs Open
  Record with full rights names the Administrators group and the system,
  and the lowered copy kept that list while holding the group only to be
  denied: the plugin was refused its own objects and ended before it ran,
  with `0xC0000142` (`STATUS_DLL_INIT_FAILED`) and nothing written. The
  lowered token now gets a list of its own, the same whoever starts Open
  Record: full access for the user and the system, nobody else; and the
  user owns what the plugin makes. The privileges, the denied group, the
  low integrity level, the job and the two pipes are unchanged. The
  default list of a user without full rights also let the logon session
  read; it no longer does.
- `PluginChild::exit_code` gives the code a plugin ended with, which the
  supervisor logs, as it does the launcher's error: a process that could
  not finish starting says why nowhere else.
- The plugin can still read what the user can read. Taking that away
  needs an AppContainer, which remains ADR-0064's later step.
- The processor cap is fixed at half the machine; a manifest field may
  later let a media plugin ask for more.

## Tests

- `crates/platform/tests/plugin_launcher.rs`, with the stand-in plugin
  `openrecord-plugin-probe` (not shipped): the probe reads its own job's
  limits (memory, flags, processor rate), its empty environment and its
  folder; a probe refused memory past 64 MiB lives on, is reported over
  its limit and stopped by the host; a probe that aborts is reported
  once it ended; a probe under 64 KiB, the least a manifest may ask,
  cannot start, ends at once and is reported over its limit; a probe
  started by a harness process ends when that process is killed, with no
  drop run.
  The probe also writes a file in its folder, is refused one in a folder
  beside it, and counts one privilege.
- `crates/platform/src/plugin_launcher/rights/tests.rs`: the lowered
  token's access list read back, also when it is made from a token with an
  administrator's list; one privilege, the Administrators group denied
  and the low level; and a program that ends with `0xC0000142` under an
  administrator's list and runs under the plugin's own. None needs an
  administrator.
- `crates/platform/tests/plugin_launcher_handles.rs`: an inheritable
  pipe end reaches a process the standard library starts (the control)
  and not one the launcher starts.
- `crates/plugins/tests/process_limits.rs`, with the example plugin
  process: the supervisor launches under the manifest's memory and the
  processor share, stops a running plugin over its limit as
  `Fault::Limit`, and reports a plugin that ended over its limit as
  `Fault::Limit`, not `Fault::Exited`.
- Two mutations were run by hand: without kill-on-close the harness
  test fails, and without the handle list the handle test fails.

Not tested together: the example plugin process under the system's
launcher. The example binaries belong to `crates/plugins` and the job
object to `crates/platform`, and neither may depend on the other; the
supervisor is tested with a scripted launcher, the launcher with the
probe.
