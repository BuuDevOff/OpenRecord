"""Open Record and OBS Studio, measured the same way from outside both.

Windows only. Needs Python with psutil and numpy, and ffmpeg,
ffplay and ffprobe on the PATH. It starts both applications with settings
of their own under --work, plays a clip full screen on one display, drives
both with a system-wide shortcut (Ctrl+Shift+F24 and F23) and never reads
or writes the settings of an installed copy. No microphone, no camera, no
sound device; nothing is sent anywhere.

An alpha or a beta of Open Record opens only when its statistics are allowed
(ADR-0380), and this refuses them: measure a build whose version in Cargo.toml
has no "-alpha" part, made for this and not published.

  python compare.py --work DIR --openrecord openrecord.exe --obs OBSDIR
      --clip CLIP --display DISPLAY3 --slots=X,Y/X,Y
      still video minimised solo qhd uhd both start
  python compare.py --work DIR --openrecord NEW.exe --against OLD.exe
      --clip CLIP --display DISPLAY3 --slots=X,Y/X,Y video solo
  python compare.py --work DIR table
  python compare.py --work DIR verify

still, video and minimised measure both at rest: nothing moving on the display
(the first picture of the clip covers it, shown once, so a wallpaper that
moves is not captured), the clip playing, and the window minimised while it
plays. solo, qhd and uhd
record at 1080p, 1440p and 2160p, both records with both at once, and start
times the launch. The default is 10 runs of each.

--against measures two builds of Open Record in turn instead of Open Record
and OBS: the second column of the table is then the old build. A run waits
until no compiler and no game runs and the computer is calm (--calm, percent
of the whole processor, the player of the clip left out), and one during which the rest of the computer took
more than --busy percent is written with "busy" and made again, twice at
most. Another Open Record, started from another file, is left alone and
counted in "others".

OBSDIR is a copy of OBS Studio made for this: its config folder is
rewritten. --slots are the corners, in pixels, of the places the windows
of Open Record and of OBS take, off the display of the clip. Third-party
OBS plugins are to be taken out of the copy. Results are added to
DIR/results.jsonl. See docs/benchmarks/obs-2026-12-24/README.md.
"""
import argparse
import ctypes as C, ctypes.wintypes as W, glob, json, os, re, shutil, statistics as st, subprocess, sys, threading, time, uuid
from concurrent.futures import ThreadPoolExecutor
import numpy as np, psutil
_p=argparse.ArgumentParser(description=__doc__,formatter_class=argparse.RawDescriptionHelpFormatter)
_p.add_argument('--work',required=True); _p.add_argument('--openrecord'); _p.add_argument('--obs'); _p.add_argument('--clip')
_p.add_argument('--display',default='DISPLAY1'); _p.add_argument('--slots',default='0,0/0,900')
_p.add_argument('--against'); _p.add_argument('--calm',type=float,default=6); _p.add_argument('--busy',type=float,default=5)
_p.add_argument('--runs',type=int,default=10); _p.add_argument('steps',nargs='+',choices=['still','video','minimised','solo','qhd','uhd','both','start','table','verify'])
ARGS=_p.parse_args()
HERE=os.path.dirname(os.path.abspath(__file__)).replace('\\','/')
S=os.path.abspath(ARGS.work).replace('\\','/'); os.makedirs(S,exist_ok=True)
OBS=os.path.abspath(ARGS.obs or '.').replace('\\','/'); OR_EXE=os.path.abspath(ARGS.openrecord or '.')
SLOTS=[tuple(int(n) for n in x.split(',')) for x in ARGS.slots.split('/')]
U=C.WinDLL('user32',use_last_error=True); K=C.WinDLL('kernel32',use_last_error=True); P=C.WinDLL('pdh')
U.SetProcessDpiAwarenessContext(C.c_void_p(-4))
C.WinDLL('winmm').timeBeginPeriod(1)
APPS={
 'or':dict(name='Open Record',vk=0x87,rec=S+'/rec-or',slot=SLOTS[0],
   cmd=[OR_EXE],cwd=S),
 'obs':dict(name='OBS Studio',vk=0x86,rec=S+'/rec-obs',slot=SLOTS[1],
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
    """What the player of the clip took of the whole processor since the last call, in percent."""
    try: return PLAYER.cpu_percent()/psutil.cpu_count() if PLAYER else 0.0
    except psutil.Error: return 0.0
PLAYER=None
def sample(procs,seconds):
    """procs: {key: psutil.Process}. Means over `seconds`, one sample a second."""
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
    out['system']=mean(sysr); return out
# --- launch
def launch(a):
    x=APPS[a]; env=dict(os.environ,OPENRECORD_CONFIG_DIR=(S+'/or-config').replace('/','\\'),NO_COLOR='1',RUST_LOG='info')
    x['log']=S+f'/logs/{a}-{time.strftime("%H%M%S")}.log'; os.makedirs(S+'/logs',exist_ok=True)
    si=subprocess.STARTUPINFO()
    t=now(); q=subprocess.Popen(x['cmd'],cwd=x['cwd'],env=env,stdout=open(x['log'],'w'),stderr=subprocess.STDOUT,startupinfo=si)
    p=psutil.Process(q.pid); x['p']=p; x['q']=q; r={}; h=None
    while now()-t<9:
        if not h:
            w=windows(p.pid)
            if w: h=w[0][0]; r['window_ms']=round(1000*(now()-t)); r['rect']=w[0][1]
        elif 'answers_ms' not in r and answers(h): r['answers_ms']=round(1000*(now()-t))
        time.sleep(.004)
    x['h']=h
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
                f=n.pop(); r[a].setdefault('created_ms',round(1000*(now()-t))); r[a]['file']=f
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
def check(f):
    j=json.loads(subprocess.run(['ffprobe','-v','error','-count_packets','-show_streams','-show_format','-of','json',f],capture_output=True,text=True).stdout)
    v=[s for s in j['streams'] if s['codec_type']=='video'][0]
    return dict(codec=v['codec_name'],profile=v.get('profile'),size=f"{v['width']}x{v['height']}",fps=v['avg_frame_rate'],b=v['has_b_frames'],frames=int(v['nb_read_packets']),seconds=float(v['duration']) if 'duration' in v else float(j['format']['duration']),mbps=round(int(j['format']['bit_rate'])/1e6,2),audio=[s['codec_name'] for s in j['streams'] if s['codec_type']=='audio'])
def close(a):
    x=APPS[a]; t=now(); U.PostMessageW(x['h'],0x10,0,0)
    try: x['q'].wait(20); return round(1000*(now()-t))
    except subprocess.TimeoutExpired: return None

class DD(C.Structure): _fields_=[('cb',W.DWORD),('n',W.WCHAR*32),('s',W.WCHAR*128),('f',W.DWORD),('id',W.WCHAR*128),('k',W.WCHAR*128)]
class DM(C.Structure): _fields_=[('n',W.WCHAR*32),('a',W.WORD*4),('fi',W.DWORD),('x',W.LONG),('y',W.LONG),('rest',C.c_byte*160)]
def display():
    """The identifier OBS knows the display by, and its corner."""
    name='\\\\.\\'+ARGS.display; e=DD(); e.cb=C.sizeof(e)
    if not U.EnumDisplayDevicesW(name,0,C.byref(e),1): sys.exit(f'no display {ARGS.display}')
    m=DM(); m.a[2]=220; U.EnumDisplaySettingsW(name,-1,C.byref(m)); return e.id,m.x,m.y
def setup(W_,H,Kb):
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
        json.dump(j,open(f'{c}/{n}.json','w',encoding='utf-8'))
    # The first steps seen, and every statistic and report refused.
    open(c+'/welcome.json','w').write('{ "format": "openrecord.welcome", "version": 1, "seen": true }\n')
    for n in('telemetry','performance','usage'): open(f'{c}/{n}-consent.txt','w').write('off\n')
    if 'obs' not in APPS: return
    o=OBS+'/config/obs-studio'; T=HERE+'/../obs-profile'
    f=o+'/basic/profiles/Bench'; os.makedirs(f,exist_ok=True); os.makedirs(o+'/basic/scenes',exist_ok=True)
    for n in os.listdir(T):
        t=open(T+'/'+n,encoding='utf-8').read()
        for a,b in {'@NAME@':'Bench','@WIDTH@':W_,'@HEIGHT@':H,'@KBPS@':Kb,'@RECORD_ENCODER@':'obs_nvenc_h264_tex','@RECORDINGS@':S+'/rec-obs'}.items(): t=t.replace(a,str(b))
        if n=='basic.ini':
            b='{"bindings":[{"control":true,"shift":true,"key":"OBS_KEY_F23"}]}'
            t+='\nTrack1Bitrate=160\nRecRB=false\n\n[Hotkeys]\nOBSBasic.StartRecording=%s\nOBSBasic.StopRecording=%s\n'%(b,b)
        open(f+'/'+n,'w',encoding='utf-8').write(t)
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
def put(**k):
    k['others']=len(others()); busy=outside(k)
    if busy>ARGS.busy: k['busy']=busy
    open(R,'a').write(json.dumps(k)+'\n'); print(json.dumps(k)[:260],flush=True)
    if busy>ARGS.busy: raise Busy(f'{busy} % of the computer was busy elsewhere')
class Busy(Exception): pass
def mine(): return {os.path.normcase(os.path.abspath(x['cmd'][0])) for x in APPS.values()}
def others():
    """Open Record or OBS started from another file than the ones measured: not ours to close."""
    out=[]
    for p in psutil.process_iter(['name','exe']):
        if p.info['name'] in('openrecord.exe','obs64.exe') and os.path.normcase(p.info['exe'] or '') not in mine(): out.append(p.info['name'])
    return out
def outside(k):
    """The most of the whole processor, in percent, that something else than the measured application and the player of the clip took in a part of a run."""
    n=psutil.cpu_count(); return round(max([k[p+'_sys']['cpu']-k[p+'_sys'].get('player',0)-k[p]['cpu']/n for p in('idle','rec','after') if p in k and p+'_sys' in k] or [0]),1)
def calm():
    """Wait until nothing that would falsify a run is going on: a game, a compiler, a busy processor."""
    said=0
    while True:
        names={p.info['name'].lower() for p in psutil.process_iter(['name']) if p.info['name']}
        why=sorted(n for n in names if re.match(r'(fivem|gta5|valorant|cs2|rustc|link|cl)(\.exe)?$',n) or n.startswith('fivem'))
        if not why and others(): why=['another Open Record or OBS Studio']
        if not why:
            psutil.cpu_percent(); playing(); time.sleep(3); c=round(psutil.cpu_percent()-playing(),1)
            if c<=ARGS.calm: return
            why=[f'{c} % of the processor']
        if now()-said>300: print('waiting:',', '.join(why),flush=True); said=now()
        time.sleep(15)
def top(a,on=True):
    U.SetWindowPos.argtypes=[W.HWND,C.c_ssize_t,C.c_int,C.c_int,C.c_int,C.c_int,W.UINT]
    x=APPS[a]; U.SetWindowPos(x['h'],-1 if on else -2,x['slot'][0],x['slot'][1],SIZE[0],SIZE[1],0x10)
def take(apps,tag,n,idle,rec,short):
    out={a:{} for a in apps}
    for a in apps: out[a]['launch']=launch(a); top(a)
    time.sleep(8); procs={a:APPS[a]['p'] for a in apps}
    if idle: m=sample(procs,idle); [out[a].update(idle=m[a],idle_sys=m['system']) for a in apps]
    r=start(apps); time.sleep(8); m=sample(procs,rec); stop(apps,r)
    for a in apps: out[a].update(rec=m[a],rec_sys=m['system'],files=[r[a]])
    time.sleep(3)
    for _ in range(short):
        r=start(apps); time.sleep(5); stop(apps,r); [out[a]['files'].append(r[a]) for a in apps]; time.sleep(2)
    m=sample(procs,8)
    for a in apps:
        out[a]['after']=m[a]; out[a]['close_ms']=close(a)
        for f in out[a]['files']: f.update(check(f['file'])); f['lost_ms']=round(1000*(f['wall_s']-f['seconds']))
        put(tag=tag,app=a,run=n,log=APPS[a]['log'],**out[a])
    time.sleep(3)
def rest(a,tag,n):
    """One application open, nothing recorded."""
    out=dict(launch=launch(a))
    if tag=='minimised': U.ShowWindow(APPS[a]['h'],6)
    else: top(a)
    time.sleep(12); m=sample({a:APPS[a]['p']},30); out.update(idle=m[a],idle_sys=m['system'],close_ms=close(a))
    put(tag=tag,app=a,run=n,log=APPS[a]['log'],**out); time.sleep(3)
def clean():
    """After a run that failed: nothing left open, nothing counted."""
    for x in APPS.values():
        if 'q' in x and x['q'].poll() is None: x['q'].kill(); x['q'].wait(10)
    time.sleep(3)
def verify():
    """Decode the long recordings and count the pictures equal to the one before."""
    def one(r):
        q=subprocess.run(['ffmpeg','-hide_banner','-hwaccel','auto','-i',r['files'][0]['file'],'-an','-vf','scale=480:270,format=gray,tblend=all_mode=difference,signalstats,metadata=print:key=lavfi.signalstats.YAVG:file=-','-f','null','-'],capture_output=True,text=True)
        v=[float(y) for y in re.findall(r'YAVG=([\d.]+)',q.stdout)][30:]
        return r['tag'],r['app'],len(v),sum(y<0.02 for y in v),len(re.findall(r'error|corrupt|invalid',q.stderr,re.I))
    jobs=[r for r in map(json.loads,open(R)) if r.get('files')]
    with ThreadPoolExecutor(4) as e:
        for x in e.map(one,jobs): print('%s %s: %d pictures, %d repeated, %d decode errors'%x)
def table():
    rows=[json.loads(l) for l in open(R)]
    s=lambda v:f"{st.median(v):.1f} ({min(v):.1f}-{max(v):.1f})" if v else '-'
    for tag in dict.fromkeys(r['tag'] for r in rows):
        X={a:[r for r in rows if r['tag']==tag and r['app']==a and r['run']>0 and 'busy' not in r] for a in dict.fromkeys(['or']+[r['app'] for r in rows if r['app']!='or'])}
        print(f'\n{tag}: median (lowest-highest) of',', '.join(f'{len(v)} runs of {a}' for a,v in X.items()))
        def line(n,f):
            c=[[y for r in X[a] for y in f(r) if y is not None] for a in X]
            if any(c): print(f'{n:22}',*[f'{s(v):>26}' for v in c])
        for k in('window_ms','answers_ms'): line(k,lambda r:[r['launch'].get(k)])
        line('close_ms',lambda r:[r['close_ms']])
        for p in('idle','rec','after'):
            for k in('cpu','busiest','switches','ws','private','vram','gpu_shared','gpu_3d','gpu_encode'): line(p+' '+k,lambda r:[r[p].get(k)] if p in r else [])
        for k in('created_ms','stop_ms','lost_ms','mbps'): line(k,lambda r:[f.get(k) for f in r.get('files',[])])
def shown():
    """A recording without the clip on the display says nothing."""
    _,x,y=display(); on=[r for _,r in windows(player.pid) if r[0]<=x+90<r[2] and r[1]<=y+90<r[3]]
    if not on: sys.exit('the clip is not on the display any more: run this again')
def campaign(what):
    keys=list(APPS); order=lambda n:keys[n%len(keys):]+keys[:n%len(keys)]
    TAG={'solo':'1080p','qhd':'1440p','uhd':'2160p'}.get(what,what)
    # a campaign that was stopped goes on where it was: what is in the results is not measured again
    done={(r['app'],r['run']) for r in map(json.loads,open(R))} if os.path.exists(R) else set()
    done={(a,n) for a,n in done if any(r['tag']==TAG and r['app']==a and r['run']==n and 'busy' not in r for r in map(json.loads,open(R)))}
    size={'uhd':(3840,2160,40000),'qhd':(2560,1440,20000)}.get(what,(1920,1080,12000)); setup(*size)
    def one(a,n):
        if what in('still','video','minimised'): rest(a,what,n)
        elif what=='start': r=launch(a); time.sleep(1); put(tag='start',app=a,run=n,launch=r,close_ms=close(a)); time.sleep(2)
        elif what=='solo': take([a],'1080p',n,0,40,2)
        elif what=='qhd': take([a],'1440p',n,0,30,0)
        elif what=='uhd': take([a],'2160p',n,0,30,0)
        else: take(['or',OTHER],'both',n,20,35,2)
    # run 0 of the starts fills the caches and is left out of the table
    for n in range(0 if what=='start' else 1,ARGS.runs+1):
        for a in (('or',) if what=='both' else order(n)):
            if (a,n) in done: continue
            for left in(2,1,0):
                calm()
                try: one(a,n); break
                except Busy as e: print(f'{what} {a} run {n}: {e}',flush=True); clean()
                except (RuntimeError,KeyError,psutil.Error) as e:
                    print(f'{what} {a} run {n} failed: {e}',flush=True); clean()
                    if not left: put(tag='failed',app=a,run=0,what=what,why=str(e),launch={},close_ms=None)
            if what!='start': shown()
def play(still=False):
    """Start the clip, over everything on its display; `still`: its first picture alone, shown once, which covers a wallpaper that moves."""
    _,x,y=display()
    global PLAYER
    what=ARGS.clip
    if still:
        what=S+'/still.png'
        subprocess.run(['ffmpeg','-hide_banner','-loglevel','error','-y','-i',ARGS.clip,'-frames:v','1',what],check=True)
    p=subprocess.Popen(['ffplay','-hide_banner','-loglevel','error','-an','-fs','-noborder','-alwaysontop','-left',str(x+90),'-top',str(y+90)]+([] if still else ['-loop','0'])+[what],env={**os.environ,'SDL_VIDEO_MINIMIZE_ON_FOCUS_LOSS':'0'}); time.sleep(4); PLAYER=psutil.Process(p.pid); return p
if __name__=='__main__':
    runs=[x for x in ARGS.steps if x not in('table','verify')]; player=None; was_still=False
    if runs:
        if not(ARGS.openrecord and (ARGS.obs or ARGS.against) and ARGS.clip): sys.exit('give --openrecord, --obs or --against, and --clip')
        if any(p.info['name'] in('openrecord.exe','obs64.exe') and os.path.normcase(p.info['exe'] or '') in mine() for p in psutil.process_iter(['name','exe'])): sys.exit('close Open Record and OBS first')
        if 'obs64.exe' in others() and 'obs' in APPS: sys.exit('close the other OBS Studio first: it holds the shortcut')
    try:
        for x in runs:
            if (x=='still')!=was_still and player: player.kill(); player=None; time.sleep(3)
            was_still=x=='still'
            if not player: player=play(was_still); shown()
            campaign(x)
    finally:
        if player: player.kill()
    if 'table' in ARGS.steps: table()
    if 'verify' in ARGS.steps: verify()
