"""Open Record and OBS Studio, measured the same way from outside both.

Windows only. Needs Python with psutil and numpy, and ffmpeg,
ffplay and ffprobe on the PATH. It starts both applications with settings
of their own under --work, plays a clip full screen on one display, drives
both with system-wide shortcuts (Ctrl+Shift+F20 to F24) and never reads
or writes the settings of an installed copy. No microphone, no camera, no
sound device; nothing is sent anywhere: the stream of `stream` goes to a
receiver on this computer, which counts it and throws it away.

An alpha or a beta of Open Record opens only when its statistics are allowed
(ADR-0380), and this refuses them: measure a build whose version in Cargo.toml
has no "-alpha" or "-beta" part, made for this and not published.

  python compare.py --work DIR --openrecord openrecord.exe --obs OBSDIR
      --clip CLIP --display DISPLAY3 --slots=X,Y/X,Y --build COMMIT campaign
  python compare.py --work DIR --openrecord NEW.exe --against OLD.exe
      --clip CLIP --display DISPLAY3 --slots=X,Y/X,Y video solo
  python compare.py --work DIR table
  python compare.py --work DIR verify

`campaign` is every step below in turn; each can be asked for alone.

  still      at rest, nothing moving: the first picture of the clip covers
             the display, shown once, so a wallpaper that moves is not captured
  video      at rest, the clip playing
  solo       recording at 1920x1080, 12000 kb/s
  qhd        recording at 2560x1440, 24000 kb/s
  uhd        recording at 3840x2160, 40000 kb/s
  stream     a stream to the receiver and a recording of it at once,
             one encoder for both, 6000 kb/s
  canvases   the PC and the Mobile canvas recorded at once (Open Record
             only: OBS Studio has one canvas)
  clips      the last 30 s kept ready, nothing recorded, then one clip saved
  launch     launch to window shown and answering, a 5 s recording, stop
             key to file readable and let go
  cycles     --cycles (100) recordings of 3 s in one session: every file
             read back, memory and handles after each
  soak       one recording of --soak-seconds (7200): the growth of memory,
             handles and threads an hour

Also: minimised (at rest, window minimised), both (the two recording at
once), start (launch alone), and cold (one `launch` of each, to run first
thing after a restart of the computer: the only cold start there is).

--runs (10) passes of each step are measured after a pass 0 that is
written and left out of every table. `soak` and `cycles` are made
--soak-runs and --cycle-runs times (1), with no pass 0: their own first
minutes and cycles are left out of the growth instead.

--against measures two builds of Open Record in turn instead of Open Record
and OBS: the second column of the table is then the old build. A pass waits
until no compiler and no game runs, no other Open Record or OBS Studio is
open and the computer is calm (--calm, percent of the whole processor), and
one during which the rest of the computer took more than --busy percent is
written with "busy" and made again, twice at most; so is one whose window
was not in front at its place at the start or at the end of what was
measured ("covered"): a covered window stops drawing and reads too low. The gate of each pass is
written with it ("gate"). The clip plays only while a pass runs, so that
another measurement waiting on this computer sees it calm in between.

Every process started here is tied to this one and ends with it, however
it ends; a run refuses to start while one of an earlier run still lives.
No picture of the screen is ever taken by this tool: the applications
capture the display of the clip, which the player covers, and their
recordings are deleted once read back.

OBSDIR is a copy of OBS Studio made for this: its config folder is
rewritten. --slots are the corners, in pixels, of the places the windows
of Open Record and of OBS take, off the display of the clip. Third-party
OBS plugins are to be taken out of the copy. Results are added to
DIR/results.jsonl; tools/bench/summarise.py makes the tables. Recordings are
deleted once read back (--keep-files keeps them). See
docs/benchmarks/campaign/README.md.
"""
import argparse, traceback
import ctypes as C, ctypes.wintypes as W, glob, json, os, re, shutil, statistics as st, subprocess, sys, threading, time, uuid
from concurrent.futures import ThreadPoolExecutor
import numpy as np, psutil
_p=argparse.ArgumentParser(description=__doc__,formatter_class=argparse.RawDescriptionHelpFormatter)
_p.add_argument('--work',required=True); _p.add_argument('--openrecord'); _p.add_argument('--obs'); _p.add_argument('--clip')
_p.add_argument('--display',default='DISPLAY1'); _p.add_argument('--slots',default='0,0/0,900')
_p.add_argument('--against'); _p.add_argument('--calm',type=float,default=6); _p.add_argument('--busy',type=float,default=5)
_p.add_argument('--runs',type=int,default=10)
_p.add_argument('--soak-seconds',type=int,default=7200); _p.add_argument('--soak-runs',type=int,default=1)
_p.add_argument('--cycles',type=int,default=100); _p.add_argument('--cycle-runs',type=int,default=1)
_p.add_argument('--keep-files',action='store_true'); _p.add_argument('--port',type=int,default=19351); _p.add_argument('--build'); _p.add_argument('--obs-build')
CAMPAIGN=['still','video','solo','qhd','uhd','stream','canvases','clips','launch','cycles','soak']
_p.add_argument('steps',nargs='+',choices=CAMPAIGN+['minimised','both','start','cold','campaign','table','verify'])
ARGS=_p.parse_args()
HERE=os.path.dirname(os.path.abspath(__file__)).replace('\\','/')
S=os.path.abspath(ARGS.work).replace('\\','/'); os.makedirs(S,exist_ok=True)
OBS=os.path.abspath(ARGS.obs or '.').replace('\\','/'); OR_EXE=os.path.abspath(ARGS.openrecord or '.')
SLOTS=[tuple(int(n) for n in x.split(',')) for x in ARGS.slots.split('/')]
U=C.WinDLL('user32',use_last_error=True); K=C.WinDLL('kernel32',use_last_error=True); P=C.WinDLL('pdh')
U.SetProcessDpiAwarenessContext(C.c_void_p(-4))
C.WinDLL('winmm').timeBeginPeriod(1)
APPS={
 'or':dict(name='Open Record',vk=0x87,clip=0x85,rec=S+'/rec-or',slot=SLOTS[0],build=ARGS.build,
   cmd=[OR_EXE],cwd=S),
 'obs':dict(name='OBS Studio',vk=0x86,clip=0x83,live=0x84,rec=S+'/rec-obs',slot=SLOTS[1],build=ARGS.obs_build,
   cmd=[OBS+'/bin/64bit/obs64.exe','--portable','--multi','--disable-updater','--disable-missing-files-check','--profile','Bench','--collection','Bench'],cwd=OBS+'/bin/64bit')}
if ARGS.against:
    was=dict(APPS['or'],name='Open Record before',cmd=[os.path.abspath(ARGS.against)])
    APPS={'or':APPS['or'],'was':was,'obs':APPS['obs']} if ARGS.obs else {'or':APPS['or'],'was':was}
OTHER=[a for a in APPS if a!='or'][0]
SIZE=(1080,900)
now=time.perf_counter
# --- windows
ENUM=C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
U.SendMessageTimeoutW.argtypes=[W.HWND,W.UINT,W.WPARAM,W.LPARAM,W.UINT,W.UINT,C.c_void_p]
def windows(pid):
    out=[]
    def cb(h,_):
        p=W.DWORD(); U.GetWindowThreadProcessId(h,C.byref(p))
        if p.value==pid and U.IsWindowVisible(h) and not U.GetWindow(h,4):
            r=W.RECT(); U.GetWindowRect(h,C.byref(r))
            if r.right-r.left>600 and r.bottom-r.top>400: out.append((h,(r.left,r.top,r.right,r.bottom)))
        return True
    U.EnumWindows(ENUM(cb),0); return out
def answers(h,ms=20): 
    r=C.c_size_t(); return bool(U.SendMessageTimeoutW(h,0,0,0,2,ms,C.byref(r)))
def place(h,slot): U.SetWindowPos(h,0,slot[0],slot[1],SIZE[0],SIZE[1],0x0010|0x0004)
# --- keys
class KI(C.Structure): _fields_=[('vk',W.WORD),('sc',W.WORD),('fl',W.DWORD),('t',W.DWORD),('x',C.c_size_t)]
class IN(C.Structure): 
    class _U(C.Union): _fields_=[('ki',KI),('pad',C.c_byte*32)]
    _fields_=[('type',W.DWORD),('u',_U)]
def key(vk,up): 
    i=IN(); i.type=1; i.u.ki=KI(vk,0,2 if up else 0,0,0); U.SendInput(1,C.byref(i),C.sizeof(IN))
def chord(*vks):
    key(0x11,0); key(0x10,0); t=now()
    for v in vks: key(v,0)
    def up():
        time.sleep(.1)
        for v in vks: key(v,1)
        key(0x10,1); key(0x11,1)
    threading.Thread(target=up).start(); return t
# --- counters
class ITEM(C.Structure): _fields_=[('n',W.LPWSTR),('st',W.DWORD),('v',C.c_double)]
class Pdh:
    def __init__(s):
        s.q=C.c_void_p(); P.PdhOpenQueryW(None,0,C.byref(s.q)); s.c={}
        for k,p in dict(eng=r'\GPU Engine(*)\Utilization Percentage',ded=r'\GPU Process Memory(*)\Dedicated Usage',sha=r'\GPU Process Memory(*)\Shared Usage',cpu=r'\Process(dwm*)\% Processor Time').items():
            h=C.c_void_p(); e=P.PdhAddEnglishCounterW(s.q,p,0,C.byref(h)); assert e==0,(k,hex(e&0xffffffff)); s.c[k]=h
        P.PdhCollectQueryData(s.q)
    def read(s):
        P.PdhCollectQueryData(s.q); out={}
        for k,h in s.c.items():
            n,c=W.DWORD(0),W.DWORD(0); P.PdhGetFormattedCounterArrayW(h,0x200,C.byref(n),C.byref(c),None)
            b=(C.c_byte*(n.value+65536))(); n=W.DWORD(len(b)); e=P.PdhGetFormattedCounterArrayW(h,0x200,C.byref(n),C.byref(c),b)
            out[k]=[(x.n,x.v) for x in C.cast(b,C.POINTER(ITEM*c.value)).contents if x.st in(0,1)] if e==0 else []
        return out
def tree(p):
    try: return [p]+p.children(recursive=True)
    except psutil.Error: return [p]
def gpu(r,pids):
    e={}
    for n,v in r['eng']:
        if int(n.split('_')[1]) in pids:
            t=n.split('engtype_')[1]; k=n.split('_phys_')[1].split('_engtype')[0]+n.split('luid_')[1][:21]; e.setdefault(t,{}); e[t][k]=e[t].get(k,0)+v
    m=lambda k:sum(v for n,v in r[k] if int(n.split('_')[1]) in pids)/2**20
    g={t:max(x.values()) for t,x in e.items()}
    return dict(gpu_3d=g.get('3D',0),gpu_encode=g.get('VideoEncode',0),gpu_copy=g.get('Copy',0),gpu_compute=max([v for t,v in g.items() if 'ompute' in t] or [0]),vram=m('ded'),gpu_shared=m('sha'))
def ticks():
    """How fast the counter behind the cycle times runs: this thread's own while it does nothing but work."""
    K.QueryThreadCycleTime.argtypes=[W.HANDLE,C.POINTER(C.c_ulonglong)]; K.GetCurrentThread.restype=W.HANDLE; best=0
    for _ in range(5):
        a,b=C.c_ulonglong(),C.c_ulonglong(); t=now(); K.QueryThreadCycleTime(K.GetCurrentThread(),C.byref(a))
        while now()-t<0.05: pass
        K.QueryThreadCycleTime(K.GetCurrentThread(),C.byref(b)); best=max(best,(b.value-a.value)/(now()-t))
    return best
def cycles(pid):
    """Processor cycles a process used. Its times in Windows are counted in whole 15.6 ms ticks, which miss or double small loads."""
    K.OpenProcess.restype=W.HANDLE; K.QueryProcessCycleTime.argtypes=[W.HANDLE,C.POINTER(C.c_ulonglong)]; K.CloseHandle.argtypes=[W.HANDLE]
    h=K.OpenProcess(0x1000,False,pid); n=C.c_ulonglong()
    if not h: return None
    ok=K.QueryProcessCycleTime(h,C.byref(n)); K.CloseHandle(h); return n.value if ok else None
def threads(p):
    """Processor cycles of each thread of a process."""
    K.OpenThread.restype=W.HANDLE; K.QueryThreadCycleTime.argtypes=[W.HANDLE,C.POINTER(C.c_ulonglong)]; K.CloseHandle.argtypes=[W.HANDLE]; out={}
    try: ids=[t.id for t in p.threads()]
    except psutil.Error: return out
    for i in ids:
        h=K.OpenThread(0x0800,False,i); n=C.c_ulonglong()
        if h:
            if K.QueryThreadCycleTime(h,C.byref(n)): out[i]=n.value
            K.CloseHandle(h)
    return out
def switches(p):
    """How many times the threads of a process were given a processor."""
    try: return sum(x.num_ctx_switches().voluntary for x in tree(p))
    except psutil.Error: return 0
def playing():
    """What the player of the clip and the receiver of the stream took of the whole processor since the last call, in percent."""
    n=0.0
    for p in HELPERS:
        try: n+=p.cpu_percent()/psutil.cpu_count()
        except psutil.Error: pass
    return n
HELPERS=[]
SERIES=('cpu','ws','private','vram','gpu_shared','handles','threads')
def growth(points,x,skip):
    """The slope of each figure over `x`, by least squares, the first `skip` of x left out: what is still being set up is not growth."""
    pts=[p for p in points if p[x]-points[0][x]>=skip]
    if len(pts)<3: return {}
    return {f:round(float(np.polyfit([p[x] for p in pts],[p[f] for p in pts],1)[0]),4) for f in SERIES if f!='cpu'}
def sample(procs,seconds,keep=0):
    """procs: {key: psutil.Process}. Means over `seconds`, one sample a second. With `keep`, the means of every `keep` seconds are kept as a series."""
    q=Pdh(); dwm=[p.pid for p in psutil.process_iter(['name']) if p.info['name']=='dwm.exe']
    hz=ticks(); last={}; rows={k:[] for k in procs}; sysr=[]
    psutil.cpu_percent(); playing(); t0=now(); t_last=t0
    def cpu(ps): 
        d={}
        for p in ps:
            c=cycles(p.pid)
            if c is not None: d[p.pid]=c/hz
        return d
    for k,p in procs.items(): last[k]=cpu(tree(p))
    before={k:(threads(p),switches(p)) for k,p in procs.items()}
    for i in range(seconds):
        time.sleep(max(0,t0+i+1-now())); r=q.read(); t=now(); dt=t-t_last; t_last=t
        for k,p in procs.items():
            ps=tree(p); c=cpu(ps); d=sum(v-last[k].get(x,v) for x,v in c.items()); last[k]=c
            row=dict(cpu=100*d/dt,ws=0,private=0,threads=0,handles=0,procs=len(ps))
            for x in ps:
                try: m=x.memory_info(); row['ws']+=m.rss/2**20; row['private']+=m.private/2**20; row['threads']+=x.num_threads(); row['handles']+=x.num_handles()
                except psutil.Error: pass
            row.update(gpu(r,{x.pid for x in ps})); rows[k].append(row)
        sysr.append(dict(cpu=psutil.cpu_percent(),player=playing(),dwm_cpu=sum(v for _,v in r['cpu']),dwm_3d=gpu(r,set(dwm))['gpu_3d']))
    mean=lambda rs:{f:round(float(np.mean([x[f] for x in rs])),2) for f in rs[0]}
    out={k:dict(mean(v),ws_max=round(max(x['ws'] for x in v),1),private_max=round(max(x['private'] for x in v),1)) for k,v in rows.items()}
    span=now()-t0
    for k,p in procs.items():
        was,woken=before[k]; most=max((v-was.get(i,v) for i,v in threads(p).items()),default=0)
        out[k].update(busiest=round(100*most/hz/span,2),switches=round((switches(p)-woken)/span,1),vram_min=round(min(x['vram'] for x in rows[k]),1),vram_max=round(max(x['vram'] for x in rows[k]),1))
    if keep:
        for k,v in rows.items(): out[k]['series']=[dict({f:round(float(np.mean([x[f] for x in v[i:i+keep]])),2) for f in SERIES},t=i+keep) for i in range(0,len(v)-keep+1,keep)]
    out['system']=mean(sysr); return out
def snap(p,q):
    """The memory, handles and threads of a process now."""
    ps=tree(p); row=dict(ws=0,private=0,threads=0,handles=0)
    for x in ps:
        try: m=x.memory_info(); row['ws']+=m.rss/2**20; row['private']+=m.private/2**20; row['threads']+=x.num_threads(); row['handles']+=x.num_handles()
        except psutil.Error: pass
    g=gpu(q.read(),{x.pid for x in ps}); row.update(vram=g['vram'],gpu_shared=g['gpu_shared'])
    return {k:round(v,2) for k,v in row.items()}
def version(exe):
    """The version a program file says it is."""
    V=C.WinDLL('version'); n=V.GetFileVersionInfoSizeW(exe,None)
    if not n: return None
    b=C.create_string_buffer(n); p=C.c_void_p(); l=W.UINT()
    if not V.GetFileVersionInfoW(exe,0,n,b) or not V.VerQueryValueW(b,'\\',C.byref(p),C.byref(l)): return None
    f=C.cast(p,C.POINTER(W.DWORD*13)).contents; return '%d.%d.%d'%(f[2]>>16,f[2]&0xffff,f[3]>>16)
# --- launch
PIDS=S+'/pids.jsonl'
class JOB(C.Structure): _fields_=[('a',C.c_int64*2),('limit',W.DWORD),('b',C.c_size_t*2),('c',W.DWORD),('d',C.c_size_t),('e',W.DWORD*2),('io',C.c_uint64*6),('m',C.c_size_t*4)]
def job():
    """A job of Windows that ends every process put in it when its last handle closes: when this ends, by itself, by Ctrl+C or killed, nothing it started stays open."""
    K.CreateJobObjectW.restype=W.HANDLE; K.SetInformationJobObject.argtypes=[W.HANDLE,C.c_int,C.c_void_p,W.DWORD]; K.AssignProcessToJobObject.argtypes=[W.HANDLE,W.HANDLE]
    h=K.CreateJobObjectW(None,None); i=JOB(); i.limit=0x2000  # kill on job close
    if not h or not K.SetInformationJobObject(h,9,C.byref(i),C.sizeof(i)): sys.exit('no job for the processes started here: nothing is started without one')
    return h
HELD=None
def note(q,what):
    """Every process started here is put in the job and written down: only those are ever stopped."""
    global HELD
    HELD=HELD or job()
    if not K.AssignProcessToJobObject(HELD,int(q._handle)): q.kill(); raise RuntimeError(f'{what} could not be tied to this process')
    try: open(PIDS,'a').write(json.dumps(dict(pid=q.pid,what=what,made=psutil.Process(q.pid).create_time()))+'\n')
    except psutil.Error: pass
def leftovers():
    """What an earlier run of this started and left open: nothing is measured, and nothing is stopped behind anyone's back, while one lives."""
    if not os.path.exists(PIDS): return
    alive=[]
    for l in open(PIDS):
        j=json.loads(l)
        try:
            if abs(psutil.Process(j['pid']).create_time()-j['made'])<0.01: alive.append(f"{j.get('what','process')} {j['pid']}")
        except psutil.Error: pass
    if alive: sys.exit('an earlier run left these open, stop them first: '+', '.join(alive))
    os.remove(PIDS)
def first(exe):
    """Whether this file has not been started by this since the computer did: the only start that is cold."""
    f=S+'/launched.json'; j=json.load(open(f)) if os.path.exists(f) else {}; boot=round(psutil.boot_time())
    was=abs(j.get(exe,0)-boot)>5; j[exe]=boot; json.dump(j,open(f,'w')); return was
def launch(a):
    x=APPS[a]; env=dict(os.environ,OPENRECORD_CONFIG_DIR=(S+'/or-config').replace('/','\\'),NO_COLOR='1',RUST_LOG='info')
    x['log']=S+f'/logs/{a}-{time.strftime("%H%M%S")}.log'; os.makedirs(S+'/logs',exist_ok=True)
    if others(): raise Taken('another Open Record or OBS Studio was opened meanwhile')
    si=subprocess.STARTUPINFO(); cold=first(os.path.normcase(os.path.abspath(x['cmd'][0])))
    t=now(); q=subprocess.Popen(x['cmd']+x.get('extra',[]),cwd=x['cwd'],env=env,stdout=open(x['log'],'w'),stderr=subprocess.STDOUT,startupinfo=si)
    p=psutil.Process(q.pid); x['p']=p; x['q']=q; r={}; h=None; note(q,x['name'])
    while now()-t<9:
        if not h:
            w=windows(p.pid)
            if w: h=w[0][0]; r['window_ms']=round(1000*(now()-t)); r['rect']=w[0][1]
        elif 'answers_ms' not in r and answers(h): r['answers_ms']=round(1000*(now()-t))
        time.sleep(.004)
    x['h']=h
    if cold: r['first_since_boot']=1
    if not h: raise RuntimeError('no window')
    # the shortcuts are the computer's: with another one open, a key would reach it too
    if others(): raise Taken('another Open Record or OBS Studio was opened meanwhile')
    return r
# --- record
def files(a): return set(glob.glob(APPS[a]['rec']+'/**/*.mp4',recursive=True))
def free(f):
    h=K.CreateFileW(f,0x80000000,0,None,3,0,None)
    if h in(-1,0xffffffff,None): return False
    K.CloseHandle(h); return True
K.CreateFileW.restype=C.c_ssize_t; K.CloseHandle.argtypes=[C.c_ssize_t]
def start(apps):
    before={a:files(a) for a in apps}; t=chord(*[APPS[a]['vk'] for a in apps]); r={a:{} for a in apps}
    while now()-t<10 and any('data_ms' not in r[a] for a in apps):
        for a in apps:
            if 'data_ms' in r[a]: continue
            if 'file' not in r[a] and 'again' not in r[a] and now()-t>4:
                r[a]['again']=chord(APPS[a]['vk'])  # the press was missed: its times do not count
            n=files(a)-before[a]
            if n:
                f=min(n,key=len); r[a].setdefault('created_ms',round(1000*(now()-t))); r[a]['file']=f
                try:
                    with open(f,'rb') as fh: fh.seek(0,2); size=fh.tell()
                    if size>20000: r[a]['data_ms']=round(1000*(now()-t))
                except OSError: pass
        time.sleep(.003)
    for a in apps:
        r[a]['t']=r[a].pop('again',t)
        if r[a]['t']!=t: r[a]['missed']=1; r[a].pop('created_ms',None); r[a].pop('data_ms',None)
    if any('file' not in r[a] for a in apps): raise RuntimeError('no recording started: '+', '.join(a for a in apps if 'file' not in r[a]))
    return r
def stop(apps,r):
    t=chord(*[APPS[a]['vk'] for a in apps]); left=set(apps); at={a:t for a in apps}
    while left and now()-t<20:
        for a in list(left):
            if free(r[a]['file']):
                left.discard(a)
                if at[a]==t: r[a]['stop_ms']=round(1000*(now()-t))
            elif at[a]==t and now()-t>8: at[a]=chord(APPS[a]['vk']); r[a]['missed']=1
        time.sleep(.003)
    for a in apps: r[a]['wall_s']=round(at[a]-r[a].pop('t'),3)
    if left: raise RuntimeError('the file was not let go: '+', '.join(left))
def also(a,before,r):
    """The files of the other canvases of a recording, once they are let go."""
    t=now(); more=[]
    while now()-t<10:
        more=sorted(files(a)-before-{r['file']})
        if more and all(free(f) for f in more): break
        time.sleep(.02)
    if not more: raise RuntimeError('one file only for two canvases')
    return [dict(file=f,canvas=2,stop_all_ms=r.get('stop_ms',0)+round(1000*(now()-t))) for f in more]
def check(f):
    """Whether a file reads back, and what is in it."""
    try:
        j=json.loads(subprocess.run(['ffprobe','-v','error','-count_packets','-show_streams','-show_format','-of','json',f],capture_output=True,text=True).stdout)
        v=[s for s in j['streams'] if s['codec_type']=='video'][0]
        return dict(readable=True,codec=v['codec_name'],profile=v.get('profile'),size=f"{v['width']}x{v['height']}",fps=v['avg_frame_rate'],b=v['has_b_frames'],frames=int(v['nb_read_packets']),seconds=float(v['duration']) if 'duration' in v else float(j['format']['duration']),mbps=round(int(j['format']['bit_rate'])/1e6,2),audio=[s['codec_name'] for s in j['streams'] if s['codec_type']=='audio'])
    except (KeyError,IndexError,ValueError): return dict(readable=False)
def pictures(f,fps=60):
    """Pictures missing in a file, from the gaps between its time stamps, and pictures equal to the one before, by decoding it."""
    q=subprocess.run(['ffprobe','-v','error','-select_streams','v:0','-show_entries','packet=pts_time','-of','csv=p=0',f],capture_output=True,text=True)
    t=sorted(float(x.split(',')[0]) for x in q.stdout.split() if x[:1].isdigit())
    lost=sum(round((b-a)*fps)-1 for a,b in zip(t,t[1:]) if (b-a)*fps>1.5)
    q=subprocess.run(['ffmpeg','-hide_banner','-hwaccel','auto','-i',f,'-an','-vf','scale=480:270,format=gray,tblend=all_mode=difference,signalstats,metadata=print:key=lavfi.signalstats.YAVG:file=-','-f','null','-'],capture_output=True,text=True)
    v=[float(y) for y in re.findall(r'YAVG=([\d.]+)',q.stdout)]  # one for each picture but the first
    return dict(lost_frames=lost,dup_frames=sum(y<0.02 for y in v),decoded=len(v)+1,decode_errors=len(re.findall(r'error|corrupt|invalid',q.stderr,re.I)))
def counts(a):
    """What the application counted by itself, from its own log: told, not measured here."""
    out={}; num=lambda v:float(v) if re.fullmatch(r'-?\d+(\.\d+)?',v) else v.strip('"')
    try:
        if 'live' in APPS[a]:
            t=open(max(glob.glob(OBS+'/config/obs-studio/logs/*.txt'),key=os.path.getmtime),encoding='utf-8',errors='replace').read()
            out['outputs']=[dict(output=n,frames=int(v)) for n,v in re.findall(r"Output '([^']+)': Total frames output: (\d+)",t)]
            # OBS writes these two lines only when the count is not zero
            for k,pat in(('drawn',r'Total drawn frames: (\d+)'),('lagged',r'lagged frames due to rendering lag/stalls: (\d+)'),('skipped',r'skipped frames due to encoding lag: (\d+)'),('dropped',r'dropped frames due to insufficient bandwidth/connection stalls: (\d+)')):
                out[k]=sum(int(v) for v in re.findall(pat,t))
            work,_,between=t.partition('== Profiler Time Between Calls')
            for k,part,name in(('render_ms',work,'obs_graphics_thread'),('encode_submit_ms',work,'gpu_encode_frame')):
                m=re.search(re.escape(name)+r'[^\n]*?: min=([\d.,]+)\s*ms, median=([\d.,]+)\s*ms, max=([\d.,]+)\s*ms, 99th percentile=([\d.,]+)\s*ms',part)
                # the log is written as the computer writes numbers: a space that does not break, a comma
                if m: out[k]=dict(zip(('min','median','max','p99'),(float(v.replace(',','.')) for v in m.groups())))
            # between two pictures its profiler gives no percentile: the share of them within 2 % of a sixtieth of a second
            m=re.search(r'obs_graphics_thread[^\n]*?: min=([\d.,]+)\s*ms, median=([\d.,]+)\s*ms, max=([\d.,]+)\s*ms, ([\d.,]+)% within',between)
            if m: out['frame_interval_ms']=dict(zip(('min','median','max','within_2_pct'),(float(v.replace(',','.')) for v in m.groups())))
        else:
            t=open(APPS[a]['log'],encoding='utf-8',errors='replace').read()
            for name,k,must in(('program pipeline stopped','program','encoded'),('recording pipeline counts','recording','encoded'),('stream destination counts','stream','video_frames_sent'),('stream stopped','stream_end','frames_lost'),('replay saved','replay','bytes')):
                rows=[{f:num(v) for f,v in re.findall(r'(\w+)=("[^"]*"|\S+)',l.split(name,1)[1])} for l in t.splitlines() if name in l]
                rows=[r for r in rows if must in r]
                if rows: out[k]=rows
    except (OSError,ValueError): pass
    return out
def close(a):
    x=APPS[a]; t=now(); U.PostMessageW(x['h'],0x10,0,0)
    try: x['q'].wait(20); return round(1000*(now()-t))
    except subprocess.TimeoutExpired: return None
def finish(a,out):
    """Read the files of a pass back, count their pictures and take what the application says of itself."""
    for f in out.get('files',[])+out.get('clips',[]):
        f.update(check(f['file']))
        if 'wall_s' in f and 'seconds' in f: f['lost_ms']=round(1000*(f['wall_s']-f['seconds']))
    if out.get('files') and out['files'][0].get('readable'): out['files'][0].update(pictures(out['files'][0]['file']))
    out['counts']=counts(a)
    if not ARGS.keep_files:
        for f in out.get('files',[])+out.get('clips',[]):
            try: os.remove(f['file'])
            except OSError: pass

class DD(C.Structure): _fields_=[('cb',W.DWORD),('n',W.WCHAR*32),('s',W.WCHAR*128),('f',W.DWORD),('id',W.WCHAR*128),('k',W.WCHAR*128)]
class DM(C.Structure): _fields_=[('n',W.WCHAR*32),('a',W.WORD*4),('fi',W.DWORD),('x',W.LONG),('y',W.LONG),('rest',C.c_byte*160)]
def display():
    """The identifier OBS knows the display by, and its corner."""
    name='\\\\.\\'+ARGS.display; e=DD(); e.cb=C.sizeof(e)
    if not U.EnumDisplayDevicesW(name,0,C.byref(e),1): sys.exit(f'no display {ARGS.display}')
    m=DM(); m.a[2]=220; U.EnumDisplaySettingsW(name,-1,C.byref(m)); return e.id,m.x,m.y
URL=f'rtmp://127.0.0.1:{ARGS.port}/live'
def setup(W_,H,Kb,what=''):
    fill={'@RECORDINGS@':(S+'/rec-or').replace('/','\\\\'),'"@KBPS@"':str(Kb),'@DISPLAY@':ARGS.display}
    c=S+'/or-config'
    for d in(c,S+'/rec-or',S+'/rec-obs'): os.makedirs(d,exist_ok=True)
    shutil.rmtree(c+'/scene-collections',ignore_errors=True)
    for n in('preferences','scenes','audio-routing'):
        t=open(f'{HERE}/openrecord/{n}.json',encoding='utf-8').read()
        for a,b in fill.items(): t=t.replace(a,b)
        j=json.loads(t)
        if n=='scenes': j['collection']['scenes'][0]['items'][0]['transform']['bounds'].update(width=float(W_),height=float(H))
        if n=='preferences' and (W_,H)!=(1920,1080):
            col={"primaries":"bt709","transfer":"bt709","matrix":"bt709","range":"limited"}
            one=lambda i,name,mode,w,h:{"id":i,"name":name,"mode":mode,"width":w,"height":h,"frame_rate":{"num":60,"den":1},"color":col,"enabled":True}
            j['canvases']={"next_id":3,"canvases":[one(1,"PC","pc",W_,H),one(2,"Mobile","mobile",1080,1920)]}
        if n=='preferences' and what=='canvases': j['recording_selection']['canvases']='both'
        # one encoder for the stream and its recording, as OBS is set below (ADR-0435)
        # and the interface in English, whatever the computer speaks: its buttons are pressed by name
        if n=='preferences' and what=='stream': j['recording_codec']='usual'; j['language']='en'
        if n=='preferences' and what=='clips':
            # the scene is what is kept, not the window that fills a display: that would be the player of the clip
            j.update(clipping=True,replay_buffer={"seconds":30,"max_mib":256},clips={"canvases":"program","tracks":None,"lengths":[15,30,60],"game":False,"notice":False,"sound":False,"with_games":False,"game_folders":False,"in_background":False,"on_disk":False,"max_gib":None})
            j['hotkeys']['production::SaveClip']='ctrl-shift-f22'; j['background_hotkeys'].append('production::SaveClip')
        json.dump(j,open(f'{c}/{n}.json','w',encoding='utf-8'))
    if what=='stream':
        # a destination of one's own needs no account and no key kept by Windows: the key is the end of the address
        json.dump({"format":"openrecord.destinations","version":2,"profile":"0be9c40be9c40be9","destinations":[{"id":1,"platform":"custom","channel":"bench","protocol":"rtmp","ingest_url":URL+'/bench',"enabled":True,
          "stream":{"canvas":1,"codec":"h264","video_kbps":None,"frame_rate":None,"audio_kbps":160,"audio_channels":2}}]},open(c+'/destinations.json','w'))
    elif os.path.exists(c+'/destinations.json'): os.remove(c+'/destinations.json')
    # The first steps seen, and every statistic and report refused.
    open(c+'/welcome.json','w').write('{ "format": "openrecord.welcome", "version": 1, "seen": true }\n')
    for n in('telemetry','performance','usage'): open(f'{c}/{n}-consent.txt','w').write('off\n')
    if 'obs' not in APPS: return
    o=OBS+'/config/obs-studio'; T=HERE+'/../obs-profile'
    f=o+'/basic/profiles/Bench'; os.makedirs(f,exist_ok=True); os.makedirs(o+'/basic/scenes',exist_ok=True)
    for n in os.listdir(T):
        t=open(T+'/'+n,encoding='utf-8').read()
        # "none" is OBS's name for "the encoder of the stream"
        for a,b in {'@NAME@':'Bench','@WIDTH@':W_,'@HEIGHT@':H,'@KBPS@':Kb,'@RECORD_ENCODER@':'none' if what=='stream' else 'obs_nvenc_h264_tex','@RECORDINGS@':S+'/rec-obs'}.items(): t=t.replace(a,str(b))
        if n=='basic.ini':
            b=lambda k:'{"bindings":[{"control":true,"shift":true,"key":"OBS_KEY_%s"}]}'%k
            t+='\nTrack1Bitrate=160\nRecRB=%s\nRecRBTime=30\nRecRBSize=256\n\n[Hotkeys]\nOBSBasic.StartRecording=%s\nOBSBasic.StopRecording=%s\n'%('true' if what=='clips' else 'false',b('F23'),b('F23'))
            if what=='stream': t+='OBSBasic.StartStreaming=%s\nOBSBasic.StopStreaming=%s\n'%(b('F21'),b('F21'))
            if what=='clips': t+='ReplayBuffer={"ReplayBuffer.Save":[{"control":true,"shift":true,"key":"OBS_KEY_F20"}]}\n'
        open(f+'/'+n,'w',encoding='utf-8').write(t)
    if what=='stream': json.dump({"type":"rtmp_custom","settings":{"server":URL,"key":"bench","use_auth":False,"bwtest":False}},open(f+'/service.json','w'))
    elif os.path.exists(f+'/service.json'): os.remove(f+'/service.json')
    APPS['obs']['extra']=['--startreplaybuffer'] if what=='clips' else []
    def src(name,id_,st,u): return {"prev_ver":537001986,"name":name,"uuid":u,"id":id_,"versioned_id":id_,"settings":st,"mixers":0,"sync":0,"flags":0,"volume":1.0,"balance":0.5,"enabled":True,"muted":False,"hotkeys":{},"private_settings":{}}
    a,b=str(uuid.uuid4()),str(uuid.uuid4()); v=lambda x,y:{"x":float(x),"y":float(y)}
    it={"name":"Display","source_uuid":a,"visible":True,"locked":False,"rot":0.0,"align":5,"bounds_type":2,"bounds_align":0,"bounds_crop":False,"crop_left":0,"crop_top":0,"crop_right":0,"crop_bottom":0,"id":1,"group_item_backup":False,"pos":v(0,0),"scale":v(1,1),"bounds":v(W_,H),"scale_filter":"disable","blend_method":"default","blend_type":"normal","private_settings":{}}
    json.dump({"name":"Bench","current_scene":"Scene","current_program_scene":"Scene","scene_order":[{"name":"Scene"}],"groups":[],"transitions":[],"quick_transitions":[],
     "sources":[src("Display","monitor_capture",{"monitor_id":display()[0],"capture_cursor":True},a),src("Scene","scene",{"id_counter":1,"custom_size":False,"items":[it]},b)]},open(o+'/basic/scenes/Bench.json','w'))
    if not os.path.exists(o+'/user.ini'):
        open(o+'/global.ini','w').write('[General]\nMaxLogs=50\nEnableAutoUpdates=false\nLastVersion=537001986\n')
        open(o+'/user.ini','w').write('[General]\nFirstRun=true\nConfirmOnExit=false\nEnableAutoUpdates=false\nPre19Defaults=false\nPre21Defaults=false\nPre23Defaults=false\nPre24.1Defaults=false\nLastVersion=537001986\n\n[Basic]\nProfile=Bench\nProfileDir=Bench\nSceneCollection=Bench\nSceneCollectionFile=Bench\n')
    open(OBS+'/portable_mode.txt','w').close()
R=S+'/results.jsonl'
GATE={}
def put(**k):
    a=APPS.get(k.get('app'),{})
    if a.get('build'): k['build']=a['build']
    k['gate']=dict(GATE); k['others']=len(others()); busy=outside(k)
    if busy>ARGS.busy: k['busy']=busy
    open(R,'a').write(json.dumps(k)+'\n'); print(json.dumps(k)[:260],flush=True)
    if busy>ARGS.busy: raise Busy(f'{busy} % of the computer was busy elsewhere')
class Busy(Exception): pass
class Covered(Busy): pass
class Taken(Busy): pass
def mine(): return {os.path.normcase(os.path.abspath(x['cmd'][0])) for x in APPS.values()}
def others():
    """Open Record or OBS started from another file than the ones measured: not ours to close."""
    out=[]
    for p in psutil.process_iter(['name','exe']):
        if p.info['name'] in('openrecord.exe','obs64.exe') and os.path.normcase(p.info['exe'] or '') not in mine(): out.append(p.info['name'])
    return out
def outside(k):
    """The most of the whole processor, in percent, that something else than the measured application, the player of the clip and the receiver of the stream took in a part of a run."""
    n=psutil.cpu_count(); return round(max([k[p+'_sys']['cpu']-k[p+'_sys'].get('player',0)-k[p]['cpu']/n for p in('idle','rec','after') if p in k and p+'_sys' in k] or [0]),1)
def calm():
    """Wait until nothing that would falsify a run is going on: a game, a compiler, another Open Record or OBS Studio, a busy processor."""
    said=0
    while True:
        names={p.info['name'].lower() for p in psutil.process_iter(['name']) if p.info['name']}
        why=sorted(n for n in names if re.match(r'(fivem|gta5|valorant|cs2|rustc|link|cl)(\.exe)?$',n) or n.startswith('fivem'))
        if not why and others(): why=['another Open Record or OBS Studio']
        if not why:
            psutil.cpu_percent(); playing(); time.sleep(3); c=round(psutil.cpu_percent()-playing(),1)
            if c<=ARGS.calm: GATE.update(calm=ARGS.calm,busy=ARGS.busy,seen=c); return
            why=[f'{c} % of the processor']
        if now()-said>300: print('waiting:',', '.join(why),flush=True); said=now()
        time.sleep(15)
def top(a,on=True):
    U.SetWindowPos.argtypes=[W.HWND,C.c_ssize_t,C.c_int,C.c_int,C.c_int,C.c_int,W.UINT]
    x=APPS[a]; U.SetWindowPos(x['h'],-1 if on else -2,x['slot'][0],x['slot'][1],SIZE[0],SIZE[1],0x10)
U.WindowFromPoint.argtypes=[W.POINT]; U.WindowFromPoint.restype=W.HWND; U.GetAncestor.restype=W.HWND
def front(a):
    """Whether the window is the one seen at nine points of its place: a covered window stops drawing its previews, and what it then takes says nothing."""
    x=APPS[a]; r=W.RECT(); U.GetWindowRect(x['h'],C.byref(r))
    for fx in(.1,.5,.9):
        for fy in(.1,.5,.9):
            h=U.WindowFromPoint(W.POINT(int(r.left+fx*(r.right-r.left)),int(r.top+fy*(r.bottom-r.top)))); p=W.DWORD()
            U.GetWindowThreadProcessId(U.GetAncestor(h,2) or h,C.byref(p))
            if p.value!=x['p'].pid: return f"{x['name']} at {int(100*fx)},{int(100*fy)} % of its window by {name_of(p.value)}"
    return ''
def name_of(pid):
    try: return psutil.Process(pid).name()
    except psutil.Error: return 'a process that is gone'
def clip_front():
    """Whether the player is what is seen on the display of the clip: another measurement's player over it would be captured instead."""
    if not PLAYER: return ''
    _,x,y=display(); h=U.WindowFromPoint(W.POINT(x+300,y+300)); p=W.DWORD(); U.GetWindowThreadProcessId(U.GetAncestor(h,2) or h,C.byref(p))
    return '' if p.value==PLAYER.pid else f'the clip by {name_of(p.value)}' 
def seen(procs,seconds,keep=0):
    """sample(), refused when a window was not in front at its start or at its end."""
    was=[front(a) for a in procs]+[clip_front()]; m=sample({a:APPS[a]['p'] for a in procs},seconds,keep); was+=[front(a) for a in procs]+[clip_front()]
    if any(was): raise Covered('covered: '+'; '.join(dict.fromkeys(w for w in was if w)))
    return m
def take(apps,tag,n,idle,rec,short,keep=0):
    out={a:{} for a in apps}
    for a in apps: out[a]['launch']=launch(a); top(a)
    time.sleep(8); procs={a:APPS[a]['p'] for a in apps}
    if idle: m=seen(apps,idle); [out[a].update(idle=m[a],idle_sys=m['system']) for a in apps]
    before={a:files(a) for a in apps}
    r=start(apps); time.sleep(8); m=seen(apps,rec,keep); stop(apps,r)
    for a in apps:
        out[a].update(rec=m[a],rec_sys=m['system'],files=[r[a]]+(also(a,before[a],r[a]) if tag=='canvases' else []))
        if keep:
            skip=max(60,rec//10); s=out[a]['rec'].pop('series'); g=growth(s,'t',skip)
            out[a].update(series=s,growth=dict(per='hour',skipped_s=skip,**{k:round(3600*v,2) for k,v in g.items()}))
    time.sleep(3)
    for _ in range(short):
        r=start(apps); time.sleep(5); stop(apps,r); [out[a]['files'].append(r[a]) for a in apps]; time.sleep(2)
    m=sample(procs,8)
    for a in apps: out[a]['after']=m[a]; out[a]['close_ms']=close(a)
    for a in apps: finish(a,out[a]); put(tag=tag,app=a,run=n,log=APPS[a]['log'],**out[a])
    time.sleep(3)
def rest(a,tag,n):
    """One application open, nothing recorded. With `clips`, the last moments are kept ready meanwhile and one clip is saved at the end."""
    out=dict(launch=launch(a))
    if tag=='minimised': U.ShowWindow(APPS[a]['h'],6)
    else: top(a)
    time.sleep(12); m=(sample({a:APPS[a]['p']},30) if tag=='minimised' else seen([a],30)); out.update(idle=m[a],idle_sys=m['system'])
    if tag=='clips':
        before=files(a); t=chord(APPS[a]['clip']); f=None
        while now()-t<15 and not f: f=next((x for x in sorted(files(a)-before) if free(x)),None); time.sleep(.01)
        if not f: raise RuntimeError('no clip was saved')
        out['clips']=[dict(file=f,save_ms=round(1000*(now()-t)))]; time.sleep(1)
    out['close_ms']=close(a); finish(a,out)
    put(tag=tag,app=a,run=n,log=APPS[a]['log'],**out); time.sleep(3)
# --- stream
def press(a,name,inside=None):
    """Press a button of Open Record by its name, as a screen reader does: going live has no key (its window must not be minimised). `inside`: the dialog that holds it."""
    find="$c=New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::NameProperty,'%s');$r=$r.FindFirst([Windows.Automation.TreeScope]::Descendants,$c);if(-not $r){exit 3};"
    ps=("Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes;$r=[Windows.Automation.AutomationElement]::FromHandle([IntPtr]%d);"%APPS[a]['h']
        +(find%inside if inside else '')+find%name+"$r.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()")
    q=subprocess.run(['powershell','-NoProfile','-NonInteractive','-Command',ps],capture_output=True,text=True,encoding='utf-8',errors='replace')
    if q.returncode: raise RuntimeError(f'the button "{name}" could not be pressed: {(q.stderr or "").strip()[:120] or "not found"}')
def go(a,on=True):
    """Start or end the stream. Open Record asks before it ends one: the answer is pressed too."""
    if 'live' in APPS[a]: chord(APPS[a]['live'])
    elif on: press(a,'Go Live')
    else: press(a,'End Live'); time.sleep(.5); press(a,'End Live',inside='End the stream?')
SINKS=[]
def receive():
    """The receiver of the stream, on this computer only: it counts what comes and throws it away. One stream each."""
    f=S+'/logs/sink-%s.txt'%time.strftime('%H%M%S')
    q=subprocess.Popen(['ffmpeg','-hide_banner','-nostdin','-loglevel','error','-progress','pipe:1','-stats_period','0.5','-listen','1','-timeout','120','-i',URL+'/bench','-c','copy','-f','null','-'],stdout=open(f,'w'),stderr=subprocess.STDOUT)
    note(q,'receiver'); q.file=f; SINKS.append(q); HELPERS.append(psutil.Process(q.pid)); time.sleep(1)
    if q.poll() is not None: raise RuntimeError(f'the receiver did not start: is port {ARGS.port} taken?')
    return q
def received(q):
    t=open(q.file).read(); n=re.findall(r'^frame=\s*(\d+)',t,re.M); s=re.findall(r'^out_time_us=(\d+)',t,re.M)
    return dict(frames=int(n[-1]) if n else 0,seconds=round(int(s[-1])/1e6,2) if s else 0.0)
def hang_up(q):
    try: q.wait(10)
    except subprocess.TimeoutExpired: q.kill(); q.wait(10)
    HELPERS[:]=[p for p in HELPERS if p.pid!=q.pid]
    if q in SINKS: SINKS.remove(q)
    return received(q)
def live(a,tag,n):
    """A stream to the receiver, and a recording of it while it runs."""
    q=receive(); out={}
    try:
        out['launch']=launch(a); top(a); time.sleep(8); t=now(); go(a)
        while received(q)['frames']<60:
            if now()-t>25: raise RuntimeError('the stream did not reach the receiver')
            time.sleep(.2)
        out['live_ms']=round(1000*(now()-t)); r=start([a]); time.sleep(8); m=seen([a],40); stop([a],r)
        out.update(rec=m[a],rec_sys=m['system'],files=[r[a]]); time.sleep(2); was=received(q)
        # a stream that does not end by its button ends with the window: the pass is kept, and says so
        try: go(a,False)
        except RuntimeError as e: out['end_failed']=str(e)
        time.sleep(4); out['ended']=q.poll() is not None
        out['close_ms']=close(a)
    finally: out['stream']=hang_up(q)
    out['stream']['before_end']=was; finish(a,out)
    put(tag=tag,app=a,run=n,log=APPS[a]['log'],**out); time.sleep(3)
def cycles_(a,tag,n):
    """Recordings of 3 s one after the other in one session, the memory and the handles read after each."""
    out=dict(launch=launch(a)); top(a); time.sleep(8); p=APPS[a]['p']; q=Pdh(); time.sleep(1); fs=[]; pts=[dict(snap(p,q),cycle=0)]; was=front(a)
    for i in range(1,ARGS.cycles+1):
        r=start([a]); time.sleep(3); stop([a],r); time.sleep(1.5); fs.append(r[a]); pts.append(dict(snap(p,q),cycle=i))
    was=was or front(a)
    if was: raise Covered('covered: '+was)
    skip=min(5,ARGS.cycles//4); out.update(files=fs,series=pts,close_ms=close(a)); finish(a,out)
    grown={f:round(pts[-1][f]-pts[skip][f],2) for f in SERIES if f!='cpu'}
    out.update(unreadable=sum(not f.get('readable') for f in fs),growth=dict(per='cycle',skipped=skip,total=grown,**growth(pts,'cycle',skip)))
    put(tag=tag,app=a,run=n,log=APPS[a]['log'],**out); time.sleep(3)
def lap(a,tag,n):
    """Launch, a recording of 5 s, and the time from the stop key to a file that is let go and reads back."""
    out=dict(launch=launch(a)); top(a); time.sleep(2)
    if tag=='launch-cold': out['since_boot_s']=round(time.time()-psutil.boot_time())
    r=start([a]); time.sleep(5); stop([a],r); time.sleep(1); out.update(files=[r[a]],close_ms=close(a)); finish(a,out)
    put(tag=tag,app=a,run=n,log=APPS[a]['log'],**out); time.sleep(3)
def clean():
    """After a run that failed: nothing left open, nothing counted."""
    for x in list(APPS.values())+[dict(q=q) for q in SINKS]:
        if 'q' in x and x['q'].poll() is None: x['q'].kill(); x['q'].wait(10)
    SINKS.clear(); time.sleep(3)
    if not ARGS.keep_files:
        # what a thrown-away pass recorded is a capture of a display: it is not kept
        for a in APPS:
            for f in files(a):
                try: os.remove(f)
                except OSError: pass
def verify():
    """Decode the long recordings and count the pictures equal to the one before."""
    def one(r):
        q=subprocess.run(['ffmpeg','-hide_banner','-hwaccel','auto','-i',r['files'][0]['file'],'-an','-vf','scale=480:270,format=gray,tblend=all_mode=difference,signalstats,metadata=print:key=lavfi.signalstats.YAVG:file=-','-f','null','-'],capture_output=True,text=True)
        v=[float(y) for y in re.findall(r'YAVG=([\d.]+)',q.stdout)][30:]
        return r['tag'],r['app'],len(v),sum(y<0.02 for y in v),len(re.findall(r'error|corrupt|invalid',q.stderr,re.I))
    jobs=[r for r in map(json.loads,open(R)) if r.get('files') and 'covered' not in r and os.path.exists(r['files'][0]['file'])]
    with ThreadPoolExecutor(4) as e:
        for x in e.map(one,jobs): print('%s %s: %d pictures, %d repeated, %d decode errors'%x)
def table():
    rows=[json.loads(l) for l in open(R)]
    s=lambda v:f"{st.median(v):.1f} ({min(v):.1f}-{max(v):.1f})" if v else '-'
    for tag in dict.fromkeys(r['tag'] for r in rows):
        X={a:[r for r in rows if r['tag']==tag and r['app']==a and r['run']>0 and 'busy' not in r and 'covered' not in r] for a in dict.fromkeys(['or']+[r['app'] for r in rows if r['app']!='or'])}
        print(f'\n{tag}: median (lowest-highest) of',', '.join(f'{len(v)} runs of {a}' for a,v in X.items()))
        def line(n,f):
            c=[[y for r in X[a] for y in f(r) if y is not None] for a in X]
            if any(c): print(f'{n:22}',*[f'{s(v):>26}' for v in c])
        for k in('window_ms','answers_ms'): line(k,lambda r:[r['launch'].get(k)])
        line('close_ms',lambda r:[r['close_ms']])
        for p in('idle','rec','after'):
            for k in('cpu','busiest','switches','ws','private','vram','gpu_shared','gpu_3d','gpu_copy','gpu_encode'): line(p+' '+k,lambda r:[r[p].get(k)] if p in r else [])
        for k in('created_ms','stop_ms','lost_ms','mbps','lost_frames','dup_frames'): line(k,lambda r:[f.get(k) for f in r.get('files',[])])
PLAYER=None
def shown():
    """A recording without the clip on the display says nothing."""
    _,x,y=display(); on=[r for _,r in windows(PLAYER.pid) if r[0]<=x+90<r[2] and r[1]<=y+90<r[3]]
    if not on: raise RuntimeError('the clip is not on the display')
def play(still=False):
    """Start the clip, over everything on its display; `still`: its first picture alone, shown once, which covers a wallpaper that moves (asked to loop one picture, ffplay took 64 % of a core here)."""
    _,x,y=display()
    global PLAYER
    what=ARGS.clip
    if still:
        what=S+'/still.png'
        subprocess.run(['ffmpeg','-hide_banner','-loglevel','error','-y','-i',ARGS.clip,'-frames:v','1',what],check=True)
    q=subprocess.Popen(['ffplay','-hide_banner','-loglevel','error','-an','-fs','-noborder','-alwaysontop','-left',str(x+90),'-top',str(y+90)]+([] if still else ['-loop','0'])+[what],env={**os.environ,'SDL_VIDEO_MINIMIZE_ON_FOCUS_LOSS':'0'})
    note(q,'player'); time.sleep(4); PLAYER=psutil.Process(q.pid); PLAYER.q=q; HELPERS.append(PLAYER); shown()
def hide():
    global PLAYER
    if PLAYER:
        PLAYER.q.kill(); PLAYER.q.wait(10); HELPERS[:]=[p for p in HELPERS if p.pid!=PLAYER.pid]; PLAYER=None; time.sleep(1)
def campaign(what):
    keys=list(APPS); order=lambda n:keys[n%len(keys):]+keys[:n%len(keys)]
    TAG={'solo':'1080p','qhd':'1440p','uhd':'2160p','cold':'launch-cold'}.get(what,what)
    rows=[json.loads(l) for l in open(R)] if os.path.exists(R) else []
    # a campaign that was stopped goes on where it was: what is in the results is not measured again
    done={(r['app'],r['run']) for r in rows if r['tag']==TAG and 'busy' not in r and 'covered' not in r}
    size={'uhd':(3840,2160,40000),'qhd':(2560,1440,24000),'stream':(1920,1080,6000)}.get(what,(1920,1080,12000)); setup(*size,what)
    def one(a,n):
        if what in('still','video','minimised','clips'): rest(a,what,n)
        elif what=='start': r=launch(a); time.sleep(1); put(tag='start',app=a,run=n,launch=r,close_ms=close(a)); time.sleep(2)
        elif what=='solo': take([a],'1080p',n,0,40,2)
        elif what=='qhd': take([a],'1440p',n,0,30,0)
        elif what=='uhd': take([a],'2160p',n,0,30,0)
        elif what=='canvases': take([a],'canvases',n,0,30,0)
        elif what=='soak': take([a],'soak',n,0,ARGS.soak_seconds,0,keep=10)
        elif what=='stream': live(a,'stream',n)
        elif what=='cycles': cycles_(a,'cycles',n)
        elif what in('launch','cold'): lap(a,TAG,n)
        else: take(['or',OTHER],'both',n,20,35,2)
    # pass 0 fills the caches and is left out of the tables; the long ones leave their own beginning out instead
    if what=='cold': done=set(); passes=[1+max([r['run'] for r in rows if r['tag']==TAG] or [0])]
    else: passes=range(1,1+{'soak':ARGS.soak_runs,'cycles':ARGS.cycle_runs}[what]) if what in('soak','cycles') else range(0,ARGS.runs+1)
    for n in passes:
        # OBS Studio has one canvas: a second one takes a plugin that is not its own
        for a in (('or',) if what=='both' else [k for k in order(n) if not(what=='canvases' and 'live' in APPS[k])]):
            if (a,n) in done: continue
            left=3; met=0
            while left:
                calm()
                try: play(still=what=='still'); one(a,n); break
                except Taken as e:
                    # another measurement took its turn at the same moment: not a try, but not for ever
                    print(f'{what} {a} run {n}: {e}',flush=True); clean(); met+=1; time.sleep(20+10*(met%4))
                    if met>20: left=0; put(tag='failed',app=a,run=0,what=what,why=str(e),launch={},close_ms=None)
                except Busy as e:
                    print(f'{what} {a} run {n}: {e}',flush=True); clean(); left-=1
                    if isinstance(e,Covered): open(R,'a').write(json.dumps(dict(tag=TAG,app=a,run=n,covered=str(e),gate=dict(GATE)))+'\n')
                except Exception as e:
                    print(f'{what} {a} run {n} failed: {e!r}',flush=True); traceback.print_exc(); clean(); left-=1
                    if not left: put(tag='failed',app=a,run=0,what=what,why=repr(e),launch={},close_ms=None)
                finally: hide()
if __name__=='__main__':
    steps=[y for x in ARGS.steps for y in(CAMPAIGN if x=='campaign' else [x])]; runs=[x for x in steps if x not in('table','verify')]
    if runs:
        if not(ARGS.openrecord and (ARGS.obs or ARGS.against) and ARGS.clip): sys.exit('give --openrecord, --obs or --against, and --clip')
        leftovers()
        if any(p.info['name'] in('openrecord.exe','obs64.exe') and os.path.normcase(p.info['exe'] or '') in mine() for p in psutil.process_iter(['name','exe'])): sys.exit('close Open Record and OBS first')
        for a,x in APPS.items(): x['build']=x['build'] or version(x['cmd'][0])
    try:
        for x in runs: campaign(x)
    finally:
        hide(); clean() if runs else None
    if 'table' in steps: table()
    if 'verify' in steps: verify()
