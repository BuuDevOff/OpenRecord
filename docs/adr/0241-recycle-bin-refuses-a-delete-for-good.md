# ADR-0241: The recycle bin refuses any delete for good

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** ADR-0228 (the recording library port and the recycle
  bin), whose decision 5 and its option "a progress sink" this ADR
  revises; ADR-0015 (the `unsafe` policy of FFI modules); `TASK.md`
  2.6c.2b and 8.7.
- **Code:** `crates/application/src/ports/recycle_bin.rs`
  (`RecycleError`), `crates/platform/src/recycle_bin/win32.rs`
  (`recycle`, `answer`), `recycle_bin/win32/volume.rs` (`probe`,
  `decide`), `recycle_bin/win32/sink.rs` (`guard`, `Verdicts`),
  `crates/platform/Cargo.toml` (two features of `windows`).

## Context

ADR-0228 sends the files the library deletes to the shell's
`IFileOperation` with `FOFX_RECYCLEONDELETE`, `FOF_NOCONFIRMATION`,
`FOF_SILENT`, `FOF_NOERRORUI` and `FOF_WANTNUKEWARNING`, with no owner
window, and trusts the shell to ask before a file that cannot be
recycled is destroyed. That call has never run. On a volume without a
Recycle Bin (a USB flash drive, a network share), on a bin set to
"Don't move files to the Recycle Bin", or for a file larger than the
bin's maximum size, the shell deletes for good; whether its question
appears without an owner window, under `FOF_SILENT` and
`FOF_NOCONFIRMATION`, is not verified. The answer was also read from the
file alone: a file gone from its place was reported as moved to the
Recycle Bin, even when it had been destroyed. A recording is the one
thing the user cannot make again.

## Decision

Open Record never asks for a delete for good, and never reports a
delete for good as a move to the Recycle Bin. Three guards stand in
front of the shell, the first two Open Record's own; only the first is
known to prevent a loss, the second is unproven until the check by hand
below has run:

1. **The volume is checked first.** For each file, `GetVolumePathNameW`
   gives the root of its volume (a drive, a mounted folder or a share),
   `GetDriveTypeW` its kind and `SHQueryRecycleBinW` whether that root
   has a Recycle Bin. The bin's settings are read, never written: the
   `NoRecycleFiles` policy (current user and machine), and the volume's
   `NukeOnDelete` and `MaxCapacity` under
   `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{volume GUID}`
   (the GUID from `GetVolumeNameForVolumeMountPointW`). A pure function
   decides: only a fixed drive whose bin answered passes; a bin that
   removes at once is refused; files whose total size exceeds the
   capacity (read as 10^6 bytes per megabyte, so it is never larger than
   the shell's) are refused, and a capacity of zero holds nothing. An
   unknown capacity passes, else Delete would fail on every volume whose
   bin was never opened in its properties; the next two guards stay
   behind it, unproven as said. A root the system cannot give is an
   unknown drive and is refused. Each file is probed in its folder with
   links and junctions followed, so a recordings folder linked to a
   removable drive is probed on that drive.

2. **A progress sink refuses a delete that does not ask for the bin.**
   The operation is advised with an `IFileOperationProgressSink` whose
   `PreDeleteItem` answers `E_ABORT` to an item whose flags lack
   `TSF_DELETE_RECYCLE_IF_POSSIBLE`, which per the documentation cancels
   that delete and every one after it, and notes the refusal. The flag's
   name ("recycle if possible") leaves open whether the shell clears it
   for an item it cannot recycle or only echoes the request; if it only
   echoes it, this guard never fires and the volume check is the one
   that prevents a loss.
   `PostDeleteItem` notes a successful delete whose `psiNewlyCreated` is
   NULL, which the documentation gives for an item "fully deleted". The
   COM object is written by hand over the `IFileOperationProgressSink_Vtbl`
   the `windows` crate publishes (a `#[repr(C)]` object, an atomic
   reference count, `QueryInterface` for `IUnknown` and the sink only):
   the crate's `#[implement]` macro expands to `::windows_core` paths,
   which would need `windows-core` as a direct dependency. The sink also
   counts the items it is asked about, the flags of the last one and the
   items it is told are in the bin, for the log (numbers only).

3. **`FOF_WANTNUKEWARNING` stays.** If the shell were to destroy a file
   the first two guards missed, its own question comes before.

A delete for good is never reported as a success. The answer puts it
first: whenever the sink saw one, the port answers `DeletedForGood`,
whatever the HRESULT and the file say. A
delete the sink stopped is `NotRecyclable` while the recording is still
there; when the recording went to the bin and only a companion was
stopped, the move succeeded. Otherwise ADR-0228's reading stands.

`RecycleError` gains five variants, all additive (nothing matches the
enum exhaustively, and the UI shows the sentence the error displays):
`NoRecycleBin` ("This drive has no Recycle Bin, so Open Record will not
delete the file. Delete it in File Explorer if you want it gone."),
`RecycleBinOff`, `TooLargeForRecycleBin`, `NotRecyclable` (each ending
with the same advice) and `DeletedForGood`. The platform crate turns on
two more features of the `windows` crate it already uses,
`Win32_Storage_FileSystem` and `Win32_System_Registry`; no dependency is
added.

## Consequences

- Delete is refused on removable drives, network shares, optical and RAM
  disks, even where a redirected folder on a share would have a Recycle
  Bin. The user deletes those files in File Explorer, which asks its own
  question. A refusal is never a loss; a wrong success would be.
- The registry layout of the bin's settings is not documented by
  Microsoft. It was read on Windows 11 (each volume's key holds
  `MaxCapacity` and `NukeOnDelete`). It is only used to refuse; a layout
  that changes makes the check fall back on the sink and the shell.
- If the shell were to clear `TSF_DELETE_RECYCLE_IF_POSSIBLE` even for
  items it recycles, every Delete would be refused with `NotRecyclable`:
  safe, but the feature would not work. If it were to set the flag for
  an item it then destroys, the sink's `PostDeleteItem` turns the answer
  into `DeletedForGood`; the file is lost then, which is why the volume
  check comes first.
- If the shell were to pass a NULL `psiNewlyCreated` for an item it did
  recycle, every Delete would answer `DeletedForGood` although the file
  is in the bin: a false alarm, never a false success.
- `DeletedForGood` is the one error after which a file is gone: the
  port's `# Errors` says so. The library reloads its list after every
  Delete, so the row goes; its message reads "Could not delete {name}:"
  followed by the sentence, which the UI's `RecordingFiles::delete`
  documents as "why the file is still there" (to be reworded by the UI's
  owner).
- The sentences are English only, as every `RecycleError` before them;
  their French versions wait for the error to reach the UI as a key.

## Options considered

- **Trust the shell's own question (ADR-0228):** without an owner window
  and with `FOF_SILENT` and `FOF_NOCONFIRMATION` its appearance is not
  verified, and a "Yes" destroys the recording.
- **`#[implement]` for the sink:** shorter and generated, but needs
  `windows-core` as a direct dependency of the platform crate, which this
  round may not add. The hand-written object is tested through the
  interface without the shell.
- **The pre-check alone, or the sink alone:** the pre-check reads
  undocumented settings and cannot see every case (a policy on bin size,
  a filter driver); the sink only acts once the shell decided. Together
  they refuse before and while the shell works, and the answer is
  checked after.
- **Allow network shares:** redirected known folders on a share have a
  Recycle Bin, but a share in general does not, and `GetDriveTypeW`
  cannot tell them apart; refusing is the safe side.

## Verification

- `volume::decide`, `Drive::from_code` and `volume_key`: every case as a
  pure function (`recycle_bin/win32/volume.rs`, tests).
- The sink, through its interface without the shell: a recycling delete
  passes, a delete without the flag is answered `E_ABORT` and noted, a
  delete with no item in the bin is noted, a failed one is not,
  `QueryInterface` answers for `IUnknown` and the sink only, and the
  object is freed with its last reference (`recycle_bin/win32/sink.rs`).
- `answer`: a delete for good is never a success, for every HRESULT,
  abort flag, file state and refusal (`recycle_bin/win32.rs`).
- The sentences: `ports/recycle_bin.rs`, tests.
- The live operation: `live_recycle_of_a_file_named_by_hand`,
  `#[ignore]`, recycles the file `OPENRECORD_RECYCLE_CHECK` names and
  logs the answer and the sink's numbers (`last_flags` 128 is the
  recycle flag); never run by the suite or in this round.
- Read-only probe, run by hand and `#[ignore]` in the suite
  (`probe_of_the_temporary_folder`): on the development machine the
  temporary folder's volume is fixed, has a bin, does not remove at once
  and holds 97,383 MB, and is allowed.
- Not verified: no test sends a file to the real Recycle Bin (it would
  touch the user's bin). The whole operation, the shell's flags in
  `PreDeleteItem`, the NULL item of `PostDeleteItem` for a delete for
  good and the restore from the bin need a check by hand: a recording
  deleted on the system drive (restorable from the bin), one on a USB
  flash drive (refused, file stays), one on a network share (refused),
  one larger than a bin made small in its properties (refused), and one
  on a fixed drive whose bin is set to remove files at once (refused).
