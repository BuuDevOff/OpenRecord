"""What a recording costs a game, without a game: a scene the graphics card
cannot draw fast enough, its pictures counted each second.

    python tools/bench/fps_impact.py --work DIR --label alone
    python tools/bench/fps_impact.py --work DIR --label open-record   # while it records
    python tools/bench/fps_impact.py --work DIR --label obs           # while it records
    python tools/bench/fps_impact.py --work DIR table

Windows only, standard library only, nothing downloaded: the scene is a page
drawn with WebGL by the Microsoft Edge that comes with Windows, started with
a profile of its own under --work. Each picture is a fractal of --load steps
a pixel, drawn as soon as the one before is done and read back, so that a
picture counted is a picture the card drew, whatever the rate of the
display (the window shows those the display has time for). The page writes its count in the title of its window, where
this reads it: nothing is sent anywhere.

Run it once alone, then once beside each application while that one records
the display the scene is on (start the recording by hand, or with
compare.py --keep-files in another window), the same --load, --size and
--seconds each time. `table` gives, for each label, the median of the
pictures a second, the lowest 1 % and what was lost against `alone`.

The scene must keep the card busy: if the GPU 3D use of `alone` is under
95 %, raise --load. A scene is not a
game: it has no processor load of its own, so it shows the cost on the
graphics card (composition, copy, encoder sharing the card) and not the
cost of sharing the processor. A real game, measured with PresentMon,
stays the owner's to run.
"""
import argparse
import ctypes as C
import ctypes.wintypes as W
import json
import os
import statistics
import subprocess
import sys
import time

PAGE = """<!doctype html><meta charset="utf-8"><title>OPENRECORD-FPS 0 0 0</title>
<style>html,body{margin:0;background:#000;overflow:hidden}canvas{width:100vw;height:100vh;display:block}</style>
<canvas id="c"></canvas><script>
const q=new URLSearchParams(location.search),load=+q.get('load')||200,w=+q.get('w')||1920,h=+q.get('h')||1080;
const c=document.getElementById('c');c.width=w;c.height=h;
const gl=c.getContext('webgl2',{antialias:false,powerPreference:'high-performance',desynchronized:true});
const sh=(t,s)=>{const o=gl.createShader(t);gl.shaderSource(o,s);gl.compileShader(o);return o};
const p=gl.createProgram();
gl.attachShader(p,sh(gl.VERTEX_SHADER,'#version 300 es\\nin vec2 a;void main(){gl_Position=vec4(a,0.,1.);}'));
gl.attachShader(p,sh(gl.FRAGMENT_SHADER,`#version 300 es
precision highp float;uniform float t;uniform vec2 r;out vec4 o;
void main(){vec2 z=vec2(0.),k=(gl_FragCoord.xy/r-.5)*vec2(3.5,2.)*(1.2+.8*sin(t*.3))+vec2(-.7436,.1318)*.5;float n=0.;
for(int i=0;i<${load};i++){z=vec2(z.x*z.x-z.y*z.y,2.*z.x*z.y)+k;n+=.5+.5*sin(dot(z,z)+t);}
o=vec4(.5+.5*cos(n*.02+vec3(0.,2.,4.)+t),1.);}`));
gl.linkProgram(p);gl.useProgram(p);
gl.bindBuffer(gl.ARRAY_BUFFER,gl.createBuffer());gl.bufferData(gl.ARRAY_BUFFER,new Float32Array([-1,-1,3,-1,-1,3]),gl.STATIC_DRAW);
gl.enableVertexAttribArray(0);gl.vertexAttribPointer(0,2,gl.FLOAT,false,0,0);gl.bindAttribLocation(p,0,'a');
const ut=gl.getUniformLocation(p,'t'),ur=gl.getUniformLocation(p,'r'),px=new Uint8Array(4);
let n=0,sec=0,last=performance.now(),prev=last,worst=0;
const ch=new MessageChannel();ch.port1.onmessage=()=>f(performance.now());
function f(now){gl.viewport(0,0,w,h);gl.uniform1f(ut,now/1000);gl.uniform2f(ur,w,h);gl.drawArrays(gl.TRIANGLES,0,3);
gl.readPixels(0,0,1,1,gl.RGBA,gl.UNSIGNED_BYTE,px);n++;worst=Math.max(worst,now-prev);prev=now;
if(now-last>=1000){sec++;document.title='OPENRECORD-FPS '+sec+' '+(n*1000/(now-last)).toFixed(2)+' '+worst.toFixed(2);n=0;worst=0;last=now;}
ch.port2.postMessage(0);}
ch.port2.postMessage(0);
</script>"""


def edge():
    for root in (os.environ.get("ProgramFiles(x86)"), os.environ.get("ProgramFiles")):
        path = os.path.join(root or "", "Microsoft", "Edge", "Application", "msedge.exe")
        if os.path.exists(path):
            return path
    sys.exit("Microsoft Edge is not where Windows puts it")


def titles():
    """The titles of every window: the scene's is the only one that starts with its word."""
    user = C.WinDLL("user32")
    found = []

    @C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    def each(window, _):
        text = C.create_unicode_buffer(256)
        user.GetWindowTextW(window, text, 256)
        found.append(text.value)
        return True

    user.EnumWindows(each, 0)
    return found


def tie(process):
    """Put a process in a job of Windows that ends it, and what it starts, when this ends, however it ends."""
    kernel = C.WinDLL("kernel32")
    kernel.CreateJobObjectW.restype = W.HANDLE
    kernel.SetInformationJobObject.argtypes = [W.HANDLE, C.c_int, C.c_void_p, W.DWORD]
    kernel.AssignProcessToJobObject.argtypes = [W.HANDLE, W.HANDLE]
    limits = (C.c_uint64 * 18)()  # JOBOBJECT_EXTENDED_LIMIT_INFORMATION, 144 bytes
    C.cast(limits, C.POINTER(W.DWORD))[4] = 0x2000  # LimitFlags: kill on job close
    job = kernel.CreateJobObjectW(None, None)
    if not job or not kernel.SetInformationJobObject(job, 9, limits, C.sizeof(limits)) \
            or not kernel.AssignProcessToJobObject(job, int(process._handle)):
        process.kill()
        sys.exit("the scene could not be tied to this process: nothing is left running without it")
    return job


def measure(options):
    os.makedirs(options.work, exist_ok=True)
    page = os.path.join(options.work, "fps-scene.html")
    with open(page, "w", encoding="utf-8") as file:
        file.write(PAGE)
    width, height = (int(n) for n in options.size.split("x"))
    url = "file:///" + os.path.abspath(page).replace("\\", "/") + f"?load={options.load}&w={width}&h={height}"
    left, top = (int(n) for n in options.at.split(","))
    started = subprocess.Popen([
        edge(), f"--user-data-dir={os.path.join(os.path.abspath(options.work), 'fps-edge-profile')}", "--no-first-run",
        "--no-default-browser-check", "--disable-sync", "--disable-extensions", "--disable-gpu-vsync",
        "--disable-frame-rate-limit", "--disable-background-timer-throttling", "--disable-renderer-backgrounding",
        f"--window-position={left},{top}", f"--window-size={width},{height}", f"--app={url}"])
    held = tie(started)  # kept until the end: closing it ends the scene
    seen, rates, worst = 0, [], []
    try:
        until = time.time() + options.warmup + options.seconds + 20
        while len(rates) < options.warmup + options.seconds and time.time() < until:
            time.sleep(0.25)
            for title in titles():
                parts = title.split()
                if len(parts) >= 4 and parts[0] == "OPENRECORD-FPS" and parts[1].isdigit() and int(parts[1]) > seen:
                    seen = int(parts[1])
                    rates.append(float(parts[2]))
                    worst.append(float(parts[3]))
    finally:
        # only what was started here: Edge of the owner, with another profile, is another tree
        subprocess.run(["taskkill", "/PID", str(started.pid), "/T", "/F"], capture_output=True)
        C.WinDLL("kernel32").CloseHandle(W.HANDLE(held))
    rates, worst = rates[options.warmup:], worst[options.warmup:]
    if len(rates) < max(3, options.seconds // 2):
        sys.exit(f"the scene gave {len(rates)} seconds of figures: is Edge allowed to start, and WebGL 2 on?")
    run = {"tag": "fps", "label": options.label, "load": options.load, "size": options.size, "seconds": len(rates),
           "fps": rates, "worst_frame_ms": worst}
    with open(os.path.join(options.work, "fps.jsonl"), "a", encoding="utf-8") as file:
        file.write(json.dumps(run) + "\n")
    print(f"{options.label}: median {statistics.median(rates):.1f} pictures a second over {len(rates)} s, "
          f"lowest second {min(rates):.1f}, longest picture {max(worst):.1f} ms")


def low(values):
    """The mean of the lowest hundredth of the seconds, one at least."""
    ordered = sorted(values)
    return statistics.mean(ordered[:max(1, len(ordered) // 100)])


def table(options):
    path = os.path.join(options.work, "fps.jsonl")
    runs = [json.loads(line) for line in open(path, encoding="utf-8")]
    by = {}
    for run in runs:
        by.setdefault((run["label"], run["load"], run["size"]), []).extend(run["fps"])
    print("| Scene | Label | Seconds | Median, pictures a second | Lowest 1 % | Against alone |")
    print("|---|---|---|---|---|---|")
    for (label, load, size), rates in by.items():
        alone = by.get(("alone", load, size))
        median = statistics.median(rates)
        against = f"{100 * (median / statistics.median(alone) - 1):+.1f} %" if alone and label != "alone" else "–"
        print(f"| {size}, {load} steps | {label} | {len(rates)} | {median:.1f} | {low(rates):.1f} | {against} |")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", nargs="?", default="measure", choices=["measure", "table"])
    parser.add_argument("--work", required=True)
    parser.add_argument("--label", default="alone", help="alone, or the application recording meanwhile")
    parser.add_argument("--seconds", type=int, default=60)
    parser.add_argument("--warmup", type=int, default=10)
    parser.add_argument("--load", type=int, default=200, help="steps of the fractal a pixel: raise it until the card is busy")
    parser.add_argument("--size", default="1920x1080")
    parser.add_argument("--at", default="0,0", help="corner of the window, in pixels: put it on the captured display")
    options = parser.parse_args()
    table(options) if options.what == "table" else measure(options)


if __name__ == "__main__":
    main()
