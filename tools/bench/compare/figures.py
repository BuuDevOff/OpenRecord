"""What a reading of the performance counters says of a set of processes.

Apart from compare.py, which only runs on Windows, so that the sums are
tested on every system: python -m unittest discover -s tools/bench.

A reading is what Pdh.read gives: for each counter, the instances with
their values. An instance of a GPU counter is named after its process
("pid_1234_luid_..._phys_0_eng_3_engtype_3D").
"""


def gpu(reading, pids):
    """The GPU engines and memory of the processes `pids`.

    An engine type's share is that of its busiest engine: two engines of
    one type are two queues of the card, not two halves of one.
    """
    engines = {}
    for name, value in reading["eng"]:
        if int(name.split("_")[1]) in pids:
            kind = name.split("engtype_")[1]
            engine = name.split("_phys_")[1].split("_engtype")[0] + name.split("luid_")[1][:21]
            engines.setdefault(kind, {})
            engines[kind][engine] = engines[kind].get(engine, 0) + value
    def memory(counter):
        return sum(value for name, value in reading[counter] if int(name.split("_")[1]) in pids) / 2**20
    share = {kind: max(by_engine.values()) for kind, by_engine in engines.items()}
    return dict(gpu_3d=share.get("3D", 0), gpu_encode=share.get("VideoEncode", 0), gpu_copy=share.get("Copy", 0),
                gpu_compute=max([v for kind, v in share.items() if "ompute" in kind] or [0]),
                vram=memory("ded"), gpu_shared=memory("sha"))


def beside(reading, dwm):
    """What the desktop's compositor (dwm.exe, processes `dwm`) takes meanwhile.

    A preview presented beneath the window from the card is composed by
    dwm.exe: what leaves the application must not come back here. Its
    processor share is in percent of one core, every dwm.exe added.
    """
    of_dwm = gpu(reading, set(dwm))
    return dict(dwm_cpu=sum(value for _, value in reading["cpu"]), dwm_3d=of_dwm["gpu_3d"],
                dwm_copy=of_dwm["gpu_copy"], dwm_vram=of_dwm["vram"], dwm_shared=of_dwm["gpu_shared"])
