# ADR-0469: Choosing where Open Record is installed

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0371 (an installer of our own), ADR-0033 (the camera
  installs itself), ADR-0036 (updates), ADR-0325 (what a release proves).
- **Code:** `apps/setup/src/place.rs`, `access.rs`, `windows_place.rs`,
  `step.rs`, `start.rs`, `arguments.rs`, `windows.rs`;
  `crates/ui/src/views/setup/place.rs`;
  `crates/application/src/ports/program_setup.rs`;
  `tools/release/windows/check-installer.ps1`.
- **Supersedes / superseded by:** what ADR-0371 says of one fixed folder
  and of a step that takes no path. The rest of it stands.

## Context

The installer of ADR-0371 puts Open Record in `Program Files\Open Record`
and nowhere else. People asked to choose the folder, most often another
disk.

The folder matters for more than room on a disk. The step that installs
runs with administrator rights, and so does the camera's own step, which
takes the camera's library from next to `openrecord.exe` (ADR-0033). A
program that runs with these rights from a folder is only as safe as the
folder: whoever can write in it, rename it, or rename a folder above it,
chooses what runs as an administrator. `Program Files` is safe because
Windows gives it to administrators only. A folder a person chooses is safe
only if the installer makes it so and checks it.

**The name of the folder.** The request said the chosen folder ends with
`OpenRecord`. The published versions install in `Program Files\Open
Record`, with a space, and `apps/setup` names that folder in one constant.
This decision keeps `Open Record`: with two names, an update of a
published version would move the program, or two rules would be needed.
(`Program Files\OpenRecord`, without a space, is the camera's own folder,
ADR-0033.) The owner can change the constant `place::FOLDER`; nothing else
names it.

## Decision

### What a person sees

The page of choices has a part **Install in**: a field with the folder, a
**Browse** button that opens Windows' own folder window, the folder the
program will be in, and the room it takes with the room that is free on
that disk. It is on the page of choices, which comes after the terms.

The folder always ends with `Open Record`. Who writes or picks `D:\Apps`
installs in `D:\Apps\Open Record`, and the page says so before anything is
installed. A folder that is refused is said under the field with what to
choose instead, and **Install** is off until the folder is taken. So is it
when the disk is known to have too little room.

The window checks with the rights of the person, to say early what the
step would refuse. It decides nothing.

### How the folder reaches the step

As one more word on the step's command line: `in=` and the bytes of the
folder's name in hexadecimal. Without it the command line is the one of
ADR-0371, word for word.

Why an argument and not a file or a registry value: the step must not read
what an account's programs can write and change while it reads. A word of
the command line is given once, by the program the person saw Windows ask
about, and cannot change afterwards. It gives a program of the account
nothing: that program can already ask Windows to start the step with any
words, and the person still has to accept. So the step trusts no word. It
takes a folder only after all the checks below, made by itself.

Why hexadecimal: the launcher of the step refuses any word with a space or
a quote, so that Windows never splits or joins words on the way (ADR-0033).
A folder may have both. The step takes the word only if writing its folder
again gives the same word, so there is one way to write each folder.

### What the step checks, by itself

First the text (`place::check`, `place::reserved`):

- a whole path on a lettered disk, `D:\...`. Refused: network paths
  (`\\server\share`), `\\?\` and device paths, a path from the current
  folder (`C:foo`, `foo`), `.` and `..`, two `\` in a row or one at the
  end;
- at most 150 UTF-16 units, so that every file of an installation stays
  under Windows' 260;
- every name as Windows keeps it: no `< > : " / | ? *` or control
  character (`:` would name another stream of a file), no space at the
  start, no space or dot at the end, no device name (`CON`, `PRN`, `AUX`,
  `NUL`, `COM0` to `COM9`, `LPT0` to `LPT9`, `CONIN$`, `CONOUT$`, with any
  extension);
- the last name exactly `Open Record`;
- not in a folder of Windows where a program for every account makes no
  sense. The list: Windows' own folder (`C:\Windows`) and all it holds;
  the folder of the accounts (`C:\Users`) and all it holds, which covers
  every account's desktop, documents, downloads, pictures, music, videos
  and application data, and the public folders; `$Recycle.Bin` and `System
  Volume Information` at the top of any disk.

Then the disk (`windows_place::hold`). The step goes down from the top of
the disk, one folder at a time, and for each one:

- opens the folder itself, never what a link there leads to, and refuses
  it when it is a link of any kind (junction, symbolic link, mounted
  volume);
- asks Windows for the folder's real name through the open folder, and
  refuses a name that differs: a short name (`PROGRA~1`), a substituted
  drive (`subst`), or a last folder not named exactly `Open Record`. The
  case of the folders above does not count;
- reads who may change it, through the open folder. Every folder above
  must belong to the system, the administrators or Windows' installer, and
  must give no other account the right to delete or rename it, to delete
  or rename what it holds, or to change its permissions. The top of a disk
  may let accounts add folders, as Windows sets data disks up; it must not
  let them delete or rename folders they did not make.

The disk must be fixed in the computer (not network, removable or
substituted) and in NTFS: FAT and exFAT keep no permissions, and the page
says to choose a disk in NTFS.

A folder that is missing is made by the step with its permissions in the
same call, so it never exists with others: the system and the
administrators everything, the accounts read and run, for the folder and
all it will hold, nothing inherited from above, owner the administrators.
These are the permissions of `Program Files`. The step reads them back and
refuses the folder when they are not exactly these.

A folder that is there is taken only when it already gives no other
account any right to write, and either holds nothing or holds an
installation of ours: `unins000.exe` with the list `installed-files.txt`.
A folder an account made is refused even with these two files in it, as it
belongs to that account.

After the files are written, the step reads the permissions of each. One
that an account could change, or that does not belong to the system or
the administrators, undoes the installation. So that the second never
depends on the account that was given the rights, the step first has what
it makes belong to the administrators: without this, from the built-in
Administrator account or where Windows asks no permission, a file would
belong to the account.

### Why the folder cannot be swapped

Every folder of the path stays open from its check until the step ends,
opened so that nothing can rename or delete it meanwhile. Windows refuses
both while such an opening exists. So the path the files are written by
leads, for the whole step, to the folders that were checked. A test holds
a folder and fails to rename it.

Before the step holds a folder, a program of the account could put its own
folder under the chosen name, where it may write. That folder belongs to
the account, so it is refused. The installation fails; nothing runs.

### Where the place is remembered

In the entry of Windows' list of programs for every account (`HKLM`),
value `InstallLocation`, which the step writes and only administrators can
change. The update, the uninstaller, "open the program", the shortcuts and
the PATH of the `or` command take the folder from there. Nothing reads it
from an account's own registry or from a command line, but the word above.

The value is not proof. Each time, the folder it names is checked again as
above, as one that holds an installation. When the check fails (the disk
is gone, the folder was replaced), the folder is not used: the program is
installed in `Program Files`, as before this decision, and an uninstall
removes from there. The folder that was listed is then taken off the PATH,
so that no command is looked for in a folder that is no longer trusted;
its files are left as they are.

An uninstall that finds nothing in `Program Files` either removes nothing:
it would take the shortcuts and the entry of Windows' list away, leave
every file where it is and call that done. It ends with the reason the
listed folder is refused, and the entry stays, so that the removal can be
started again once only administrators can change that folder.

`Program Files\Open Record` itself is checked as before this decision,
plus the refusal of links: Windows keeps that folder for administrators,
and the folder made there inherits its permissions. Nothing changes for
the published versions.

### Updating, moving, removing

An update names no folder: it stays where the list says the program is. A
published version updates in `Program Files`.

Setup run again with another folder moves the installation. The new one
is written whole, checked and listed first, the shortcuts and the PATH
then point to it, and only then the files of the old one are removed, by
its list. A failure before the listing leaves the old installation as it
was and no new folder.

The uninstaller removes the files its list names from the folder Windows'
list names, then that folder if it is empty. Folders above it stay.

### Without a window

The switches of the published versions work as before. `/DIR="..."` is
added, as Inno Setup has it, and goes through the same checks. Unlike Inno
Setup, the program's own folder is added when the last name is not `Open
Record`, as in the window. Without `/DIR=` nothing moves. Windows reads
`\"` as a quote inside a word, so the top of a disk is written without
quotes, `/DIR=D:\`, or `"D:\"` must be the last word.

The step answers a refused folder with a code of its own, 70 to 77, one
per reason.

### The camera

It stays in `Program Files\OpenRecord\VirtualCamera` (ADR-0033). Its
elevated step never names `Program Files\Open Record`: it takes the
library from next to the program that runs. In a chosen folder that
program and its library can be changed by administrators only, as in
`Program Files`, so the step trusts them for the same reason. No change
there.

## Consequences

- `D:\Open Record` works on a data disk as Windows formats it. `D:\Apps`
  made by an account in the usual way is refused, since that account can
  rename or delete it: the page says to choose the top of a disk or a
  folder kept for administrators. This is the price of running nothing
  from a folder an account controls. It can be relaxed only by having the
  step take such folders over, which this decision does not do.
- When `D:\Apps` is missing, the step makes it too, with the same
  permissions: afterwards only an administrator can add to it.
- Windows says of some USB disks that they are fixed. Such a disk passes
  the check of the disk; the checks of the folders are the same.
- An installer older than this decision, run over an installation in a
  chosen folder, installs in `Program Files` and lists itself there. The
  files in the chosen folder and its place on the PATH stay until they are
  removed by hand. They can still be changed by administrators only.
- A disk in FAT or exFAT cannot be chosen.
- Without a window, a folder the step refuses is refused after Windows
  asked for permission, as only the step can read it fully.
- The window is taller, for the new part.
- The port `ProgramSetup` has one more method, `look`, and the choices
  carry the folder.

## Verification

Tests, with nothing installed and no administrator rights: the table of
paths (`place.rs`), the permissions (`access.rs`), the step over a
computer in memory (`step/tests/place.rs`: remembered, update stays, move
whole and back, a move that fails, a listed folder that is no longer ours,
every refusal), real folders in the temporary folder with the account of
the tests as the one trusted (`windows_place_tests.rs`: made and locked, a
held folder cannot be renamed, junction, short name, case, a folder that
holds something else, a folder of an account refused by the real rule,
`Program Files` read with the real rule), and the page drawn headless in
both languages (`crates/ui/src/views/setup/place_tests.rs`).

Not run by a development session: the step with administrator rights on a
real computer. So these have never run: a folder made with the
administrators as owner and read back, a process that gives what it makes
to the administrators (the test gives it to its own account), and the
check of files written by an elevated process. The case of the built-in
Administrator account and of a computer without the permission prompt is
in the owner's checks. The tests on real folders
trust the account that runs them, and do not judge the permissions of the
folders above the temporary one. `tools/release/windows/check-installer.ps1`,
part 4, runs the step on the release runner; it was written and parsed,
not run. `docs/owner-checks.md` has the same by hand.
