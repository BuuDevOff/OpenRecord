# Pictures of the app with made-up scenes, channels and sounds (cfg and art),
# on a CI runner, for docs/assets/screenshots and the website. The app asks
# for its reports to open in an alpha, so the settings allow them and the
# project's server is put out of reach first: nothing of this is sent.
param([string]$Program, [string]$Pictures)
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'only a CI runner may run this: it opens windows' }
Add-Content "$env:SystemRoot\System32\drivers\etc\hosts" "`n127.0.0.1 api.openrecord.studio"
Clear-DnsClientCache
$reached = $true
try { $null = Invoke-WebRequest 'https://api.openrecord.studio/' -TimeoutSec 5 -SkipHttpErrorCheck } catch { $reached = $false }
if ($reached) { throw 'the server can still be reached' }
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class N {
 [StructLayout(LayoutKind.Sequential)] public struct R { public int L,T,Ri,B; }
 [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)] public struct DM {
  [MarshalAs(UnmanagedType.ByValTStr,SizeConst=32)] public string Name; public short Spec,Drv,Size,Extra; public int Fields,X,Y,Orient,Fixed;
  public short Color,Duplex,YRes,TT,Collate; [MarshalAs(UnmanagedType.ByValTStr,SizeConst=32)] public string Form; public short LogPix; public int Bpp,W,H,Flags,Freq,a,b,c,d,e,f,g,h; }
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern bool EnumDisplaySettingsW(string d,int i,ref DM m);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern int ChangeDisplaySettingsW(ref DM m,int f);
 [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr w,out R r);
 [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr w,IntPtr a,int x,int y,int cx,int cy,int f);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr w);
 [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr w,IntPtr dc,int f);
 [DllImport("user32.dll")] public static extern int GetDpiForWindow(IntPtr w);
 [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
 [DllImport("user32.dll")] public static extern void mouse_event(int f,int x,int y,int d,IntPtr e);
 [DllImport("user32.dll")] public static extern int GetDisplayConfigBufferSizes(int f,out int p,out int m);
 [DllImport("user32.dll")] public static extern int QueryDisplayConfig(int f,ref int p,byte[] pa,ref int m,byte[] ma,IntPtr t);
 [DllImport("user32.dll")] public static extern int DisplayConfigSetDeviceInfo(byte[] b);
 public static string Modes() { var s=""; var m=new DM(); m.Size=(short)Marshal.SizeOf(typeof(DM)); for(int i=0;EnumDisplaySettingsW(null,i,ref m);i++) s+=m.W+"x"+m.H+" "; return s; }
 public static string Biggest() { var m=new DM(); m.Size=(short)Marshal.SizeOf(typeof(DM)); var best=m; for(int i=0;EnumDisplaySettingsW(null,i,ref m);i++) if(m.W*m.H>best.W*best.H) best=m; return best.W+"x"+best.H+" -> "+ChangeDisplaySettingsW(ref best,0); }
 public static int Scale(int steps) { int p,m; GetDisplayConfigBufferSizes(2,out p,out m); var pa=new byte[p*72]; var ma=new byte[m*64]; int q=QueryDisplayConfig(2,ref p,pa,ref m,ma,IntPtr.Zero); if(q!=0) return 1000+q;
  var b=new byte[24]; BitConverter.GetBytes(-4).CopyTo(b,0); BitConverter.GetBytes(24).CopyTo(b,4); Array.Copy(pa,0,b,8,12); BitConverter.GetBytes(steps).CopyTo(b,20); return DisplayConfigSetDeviceInfo(b); }
}
'@
$null = [N]::SetProcessDpiAwarenessContext([IntPtr](-4))
Write-Host "modes: $([N]::Modes())"
Write-Host "mode: $([N]::Biggest())"
Write-Host "125 %: $([N]::Scale(1))"
New-Item -ItemType Directory -Force $Pictures | Out-Null
$art = (Resolve-Path "$PSScriptRoot\art").Path
function Take([string]$name) {
    $r = [N+R]::new(); $null = [N]::GetWindowRect($script:w, [ref]$r)
    $p = [Drawing.Bitmap]::new($r.Ri - $r.L, $r.B - $r.T); $g = [Drawing.Graphics]::FromImage($p)
    $dc = $g.GetHdc(); $null = [N]::PrintWindow($script:w, $dc, 2); $g.ReleaseHdc($dc)
    $p.Save("$Pictures\$name.png")
    $g.CopyFromScreen($r.L, $r.T, 0, 0, $p.Size); $p.Save("$Pictures\$name-screen.png")
    Write-Host "${name}: $($p.Size), dpi $([N]::GetDpiForWindow($script:w))"
}
function Open-App([int]$mixer = 180, [switch]$studio) {
    $cfg = Join-Path $env:RUNNER_TEMP "cfg-$(Get-Random)"; Copy-Item -Recurse "$PSScriptRoot\cfg" $cfg
    $f = "$cfg\scene-collections\collection-000001.json"
    [IO.File]::WriteAllText($f, [IO.File]::ReadAllText($f).Replace('@ART@', $art.Replace('\', '\\')))
    $env:OPENRECORD_CONFIG_DIR = $cfg; $env:OPENRECORD_RECORDINGS_DIR = "$cfg\rec"
    $f = "$cfg\workspace.json"
    [IO.File]::WriteAllText($f, [IO.File]::ReadAllText($f).Replace('"mixer": 180', "`"mixer`": $mixer"))
    if ($studio) {
        # "Starting soon" waits in the Preview, "Gameplay" is in the Program.
        $f = "$cfg\studio.json"
        [IO.File]::WriteAllText($f, [IO.File]::ReadAllText($f).Replace('"enabled": false', '"enabled": true').Replace('"preview": null', '"preview": 11'))
        $f = "$cfg\scene-collections\collection-000001.json"
        [IO.File]::WriteAllText($f, [IO.File]::ReadAllText($f).Replace('"active_scene": 10', '"active_scene": 11'))
    }
    $script:run = Start-Process $Program -PassThru -RedirectStandardOutput "$Pictures\app-$(Get-Random).log" -RedirectStandardError "$Pictures\err-$(Get-Random).log"
    $null = $run.Handle
    for ($i = 0; $i -lt 300 -and -not $run.MainWindowHandle; $i++) { Start-Sleep -Milliseconds 200; $run.Refresh() }
    Start-Sleep -Seconds 10; $run.Refresh()
    $script:w = $run.MainWindowHandle
    $r = [N+R]::new(); $ok = [N]::GetWindowRect($w, [ref]$r); Write-Host "window $w '$($run.MainWindowTitle)' $ok $($r.L),$($r.T) $($r.Ri),$($r.B)"
    $null = [N]::SetWindowPos($w, [IntPtr]::Zero, 0, 0, 2000, 1200, 0)
    $null = [N]::SetForegroundWindow($w); $null = [N]::SetCursorPos(1, 1); Start-Sleep -Seconds 12
}
function Click([int]$x, [int]$y) {
    $r = [N+R]::new(); $null = [N]::GetWindowRect($script:w, [ref]$r)
    $null = [N]::SetCursorPos($r.L + $x, $r.T + $y); Start-Sleep 1
    [N]::mouse_event(2, 0, 0, 0, 0); [N]::mouse_event(4, 0, 0, 0, 0); Start-Sleep 3
}
# Places in the window, 1942 x 1102.
Open-App
Take 'production'
Click 1355 100
Take 'transition'
Stop-Process -Id $run.Id -Force
Open-App -studio
Take 'studio-mode'
Stop-Process -Id $run.Id -Force
Open-App
# Above the taskbar.
$null = [N]::SetWindowPos($w, [IntPtr]::Zero, 0, -90, 0, 0, 5); Start-Sleep 2
Click 242 1035
Take 'delay'
Stop-Process -Id $run.Id -Force
Open-App -mixer 330
Take 'mixer'
Click 1522 35
Take 'settings'
Click 120 514
Click 1110 100
$null = [N]::SetCursorPos(900, 600)
foreach ($n in 1..5) { foreach ($t in 1..5) { [N]::mouse_event(0x800, 0, 0, -120, 0); Start-Sleep -Milliseconds 80 }; Start-Sleep 1; Take "audio-$n" }
Stop-Process -Id $run.Id -Force
