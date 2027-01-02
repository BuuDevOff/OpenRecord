"""The handles of a process, counted by type, read from outside.

  python handles.py PID                 one count by type
  python handles.py PID --watch S [N]   a count every S seconds (N times, or
                                        until the process ends), then for each
                                        type the lowest count of each fifth of
                                        the readings: a type whose floor rises
                                        is one that is not given back
  python handles.py PID --names TYPE    the names of the handles of one type
                                        (never ask for File: a pipe can hold
                                        the question for ever); for Thread,
                                        whether each thread still runs

Windows only. Each handle is copied into this process for the time of the
question and closed; nothing is changed in the process read.
"""
import collections
import ctypes
import ctypes.wintypes as w
import sys
import time

k32 = ctypes.WinDLL("kernel32", use_last_error=True)
nt = ctypes.WinDLL("ntdll")
k32.OpenProcess.restype = w.HANDLE
k32.OpenProcess.argtypes = [w.DWORD, w.BOOL, w.DWORD]
k32.GetCurrentProcess.restype = w.HANDLE
k32.DuplicateHandle.argtypes = [w.HANDLE, w.HANDLE, w.HANDLE, ctypes.POINTER(w.HANDLE), w.DWORD, w.BOOL, w.DWORD]
k32.CloseHandle.argtypes = [w.HANDLE]
k32.GetProcessHandleCount.argtypes = [w.HANDLE, ctypes.POINTER(w.DWORD)]
k32.GetExitCodeProcess.argtypes = [w.HANDLE, ctypes.POINTER(w.DWORD)]
k32.GetThreadDescription.argtypes = [w.HANDLE, ctypes.POINTER(ctypes.c_wchar_p)]
k32.WaitForSingleObject.argtypes = [w.HANDLE, w.DWORD]
nt.NtQueryObject.argtypes = [w.HANDLE, ctypes.c_ulong, ctypes.c_void_p, ctypes.c_ulong, ctypes.POINTER(ctypes.c_ulong)]
nt.NtQueryInformationProcess.argtypes = [w.HANDLE, ctypes.c_ulong, ctypes.c_void_p, ctypes.c_ulong, ctypes.POINTER(ctypes.c_ulong)]

DUP_HANDLE, QUERY = 0x0040, 0x0400
SAME_ACCESS = 2
HANDLES = 51  # ProcessHandleInformation: a count, then forty bytes a handle


def text(buffer):
    """The UNICODE_STRING at the head of `buffer`."""
    length = int.from_bytes(buffer[0:2], "little")
    pointer = int.from_bytes(buffer[8:16], "little")
    return ctypes.wstring_at(pointer, length // 2) if pointer and length else ""


def values(process):
    """The handle values of `process`."""
    size = 0x10000
    while True:
        table = ctypes.create_string_buffer(size)
        needed = ctypes.c_ulong()
        status = nt.NtQueryInformationProcess(process, HANDLES, table, size, ctypes.byref(needed))
        if status == 0:
            count = int.from_bytes(table.raw[0:8], "little")
            return [int.from_bytes(table.raw[16 + 40 * n : 24 + 40 * n], "little") for n in range(count)]
        if needed.value <= size:
            raise OSError(f"the handles of the process cannot be listed: status {status & 0xFFFFFFFF:#x}")
        size = needed.value + 0x1000


def read(pid, names_of=None):
    """`(count by type, names of the type asked for)`, or None once the process has ended."""
    process = k32.OpenProcess(DUP_HANDLE | QUERY, False, pid)
    if not process:
        return None
    code = w.DWORD()
    if k32.GetExitCodeProcess(process, ctypes.byref(code)) and code.value != 259:
        k32.CloseHandle(process)
        return None
    counts, names = collections.Counter(), []
    me = k32.GetCurrentProcess()
    buffer = ctypes.create_string_buffer(0x2000)
    for value in values(process):
        copy = w.HANDLE()
        if not k32.DuplicateHandle(process, value, me, ctypes.byref(copy), 0, False, SAME_ACCESS):
            counts["(not readable)"] += 1
            continue
        kind = text(buffer.raw) if nt.NtQueryObject(copy, 2, buffer, len(buffer), None) == 0 else "?"
        counts[kind] += 1
        if names_of == kind == "Thread":
            # A handle on a thread that has ended is one somebody forgot.
            described = ctypes.c_wchar_p()
            k32.GetThreadDescription(copy, ctypes.byref(described))
            ended = k32.WaitForSingleObject(copy, 0) == 0
            names.append(f"{'ended' if ended else 'runs '}  {described.value or '(no name)'}")
        elif names_of == kind and kind != "File":
            if nt.NtQueryObject(copy, 1, buffer, len(buffer), None) == 0:
                names.append(text(buffer.raw) or "(no name)")
        k32.CloseHandle(copy)
    k32.CloseHandle(process)
    return counts, names


def main():
    pid = int(sys.argv[1])
    if "--names" in sys.argv:
        kind = sys.argv[sys.argv.index("--names") + 1]
        _, names = read(pid, kind)
        for name, count in collections.Counter(names).most_common():
            print(f"{count:5}  {name}")
        return
    if "--watch" not in sys.argv:
        for kind, count in sorted(read(pid)[0].items(), key=lambda item: -item[1]):
            print(f"{count:5}  {kind}")
        return
    at = sys.argv.index("--watch")
    every = float(sys.argv[at + 1])
    most = int(sys.argv[at + 2]) if len(sys.argv) > at + 2 else 10**9
    readings = []
    while len(readings) < most:
        got = read(pid)
        if got is None:
            break
        readings.append(got[0])
        time.sleep(every)
    fifth = max(1, len(readings) // 5)
    kinds = sorted({kind for reading in readings for kind in reading})
    print(f"{len(readings)} readings; the lowest count of each fifth")
    for kind in kinds:
        floors = [min(r[kind] for r in readings[i * fifth : (i + 1) * fifth] or readings[-1:]) for i in range(5)]
        mark = "  <- rises" if floors[-1] > floors[1] else ""
        print(f"{kind:28} " + " ".join(f"{f:5}" for f in floors) + mark)
    total = [sum(r.values()) for r in readings]
    print(f"{'all':28} " + " ".join(f"{min(total[i * fifth : (i + 1) * fifth] or total[-1:]):5}" for i in range(5)))


if __name__ == "__main__":
    main()
