# thread_cost.py EXE [--threads] [--ms N] [--starting] [--runs N]: EXE is the test build of apps/desktop; each run is one headless
# recording (many_recordings, one run). Context switches and processor cycles of each named thread over 12 s of it, as a share of one core (the counter is timed on this thread, as tools/bench does).
import ctypes, ctypes.wintypes as w, subprocess, sys, time, os, psutil, json, re, statistics
GAMES=('fivem','gta5','valorant','cs2')
def games():
    return [p.info['name'] for p in psutil.process_iter(['name']) if any(g in (p.info['name'] or '').lower() for g in GAMES)]
nt=ctypes.WinDLL('ntdll'); k=ctypes.WinDLL('kernel32')
k.OpenThread.restype=w.HANDLE; k.OpenThread.argtypes=[w.DWORD,w.BOOL,w.DWORD]
k.GetThreadDescription.argtypes=[w.HANDLE,ctypes.POINTER(ctypes.c_wchar_p)]; k.GetThreadDescription.restype=ctypes.c_long
k.CloseHandle.argtypes=[w.HANDLE]
k.QueryThreadCycleTime.argtypes=[w.HANDLE,ctypes.POINTER(ctypes.c_uint64)]
nt.NtQueryInformationThread.argtypes=[w.HANDLE,ctypes.c_ulong,ctypes.c_void_p,ctypes.c_ulong,ctypes.c_void_p]
def counter_rate():
    """How fast the counter behind the cycle times runs: this thread's own while it does nothing but work (as tools/bench does)."""
    k.GetCurrentThread.restype=w.HANDLE; best=0
    for _ in range(5):
        a,b=ctypes.c_uint64(),ctypes.c_uint64(); t=time.perf_counter(); k.QueryThreadCycleTime(k.GetCurrentThread(),ctypes.byref(a))
        while time.perf_counter()-t<0.05: pass
        k.QueryThreadCycleTime(k.GetCurrentThread(),ctypes.byref(b)); best=max(best,(b.value-a.value)/(time.perf_counter()-t))
    return best
HZ=counter_rate()
HANDLES={}
def handle(tid):
    if tid not in HANDLES: HANDLES[tid]=k.OpenThread(0x0040,False,tid)
    return HANDLES[tid]
def threads(pid):
    size=ctypes.c_ulong(1<<22)
    while True:
        buf=ctypes.create_string_buffer(size.value); need=ctypes.c_ulong()
        if nt.NtQuerySystemInformation(5,buf,size,ctypes.byref(need))==0: break
        size=ctypes.c_ulong(need.value+(1<<16))
    raw=buf.raw; off=0; out={}
    while True:
        nxt=int.from_bytes(raw[off:off+4],'little'); n=int.from_bytes(raw[off+4:off+8],'little')
        if int.from_bytes(raw[off+0x50:off+0x58],'little')==pid:
            for i in range(n):
                t=off+256+80*i
                tid=int.from_bytes(raw[t+48:t+56],'little'); cs=int.from_bytes(raw[t+64:t+68],'little')
                c=ctypes.c_uint64(); h=handle(tid)
                if h and k.QueryThreadCycleTime(h,ctypes.byref(c)): out[tid]=(cs,c.value)
            return out
        if not nxt: return out
        off+=nxt
MODS=[]
def mod(a):
    best='?'
    for base,nm in MODS:
        if base<=a: best=nm
        else: break
    return best
def name(tid):
    h=handle(tid)
    if not h: return '?'
    p=ctypes.c_wchar_p(); k.GetThreadDescription(h,ctypes.byref(p))
    a=ctypes.c_uint64(); nt.NtQueryInformationThread(h,9,ctypes.byref(a),8,None)
    return re.sub(r'program-\d+','program-N',p.value) if p.value else '('+mod(a.value)+')'
def arg(flag,default):
    return sys.argv[sys.argv.index(flag)+1] if flag in sys.argv else default
def run():
    if games(): sys.exit('a game runs: '+str(games()))
    env=dict(os.environ, OPENRECORD_STOP_RUNS='1', OPENRECORD_STOP_RECORDS_MS=arg('--ms','20000'))
    if '--starting' in sys.argv: env['OPENRECORD_STOP_ROUTING']='starting'
    p=subprocess.Popen([sys.argv[1],'--ignored','--nocapture','--test-threads=1','many_recordings'],stdout=subprocess.PIPE,stderr=subprocess.STDOUT,env=env)
    time.sleep(6.0)
    a=threads(p.pid); ta=time.perf_counter()
    time.sleep(12.0)
    MODS[:]=sorted((int(m.addr,16),m.path.split('\\')[-1]) for m in psutil.Process(p.pid).memory_maps(grouped=False) if m.path.lower().endswith(('.dll','.exe')))
    b=threads(p.pid); tb=time.perf_counter(); i=psutil.Process(p.pid).memory_info()
    names={t:name(t) for t in b}
    for h in HANDLES.values():
        if h: k.CloseHandle(h)
    HANDLES.clear()
    span=tb-ta; per={}
    for t in b:
        if t in a:
            d=per.setdefault(names[t],[0,0,0]); d[0]+=(b[t][0]-a[t][0]) & 0xFFFFFFFF; d[1]+=b[t][1]-a[t][1]; d[2]+=1
    out,_=p.communicate(timeout=180)
    return dict(ok=b'test result: ok' in out, games=games(), private=i.private/2**20, ws=i.rss/2**20,
                per={n:(v[0]/span,100*v[1]/span/HZ,v[2]) for n,v in per.items()})
runs=[run() for _ in range(int(arg('--runs','1')))]
keys=sorted({n for r in runs for n in r['per']})
med=lambda xs: statistics.median(xs)
rows=[(n,med([r['per'].get(n,(0,0,0))[0] for r in runs]),med([r['per'].get(n,(0,0,0))[1] for r in runs]),max(r['per'].get(n,(0,0,0))[2] for r in runs)) for n in keys]
PRODUCT=lambda n: n.startswith('openrecord-') and 'program-N-track' not in n or 'track' in n
if '--threads' in sys.argv:
    for n,c,pc,cnt in sorted(rows,key=lambda x:-x[2]): print(f'{c:7.1f} /s {pc:6.3f} %  {cnt:2} x {n[:60]}')
tot=[sum(v[1] for v in r['per'].values()) for r in runs]; sw=[sum(v[0] for v in r['per'].values()) for r in runs]
ours=[sum(v[1] for n,v in r['per'].items() if n.startswith('openrecord-')) for r in runs]
oursw=[sum(v[0] for n,v in r['per'].items() if n.startswith('openrecord-')) for r in runs]
print(json.dumps(dict(runs=len(runs), ok=all(r['ok'] for r in runs), games=any(r['games'] for r in runs),
    all_pct=round(med(tot),3), all_switches=round(med(sw)), named_pct=round(med(ours),3), named_pct_runs=[round(x,3) for x in ours], named_switches=round(med(oursw)),
    private=round(med([r['private'] for r in runs]),2), ws=round(med([r['ws'] for r in runs]),2))))
