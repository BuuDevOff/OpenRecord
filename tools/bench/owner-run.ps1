<#
.SYNOPSIS
  The benchmark runs only the owner of the machine can make, one command
  each (docs/benchmarks.md, "The owner's runs"; ADR-0326).

.DESCRIPTION
  Steps, in this order:

    build      Builds the app, the harness and its streaming part (release).
    harness    Runs every harness scenario, those on the hardware GPU and
               NVENC included, three times, and checks the budgets.
    clip       Makes the clip both applications capture: 30 s of motion at
               1080p60, made by ffmpeg from a formula.
    obs-setup  Unpacks the pinned OBS Studio beside the results, portable,
               with one profile per scenario. Your installed OBS and its
               settings are not touched.
    app        Starts Open Record with settings of its own and measures one
               run of one scenario while you use it.
    obs        The same for the unpacked OBS Studio.
    report     The runs side by side, as Markdown.
    quality    The quality of NVENC, rav1e and x264 on a clip of yours, at
               equal bitrates.

  Nothing is downloaded, installed or sent, and nothing outside -Out and
  the repository's target folder is written, apart from the recordings,
  which go where each application is set to put them. Run it with the
  machine otherwise idle: every other program closed, on mains power.

.EXAMPLE
  tools\bench\owner-run.ps1 build
  tools\bench\owner-run.ps1 harness
  tools\bench\owner-run.ps1 clip
  tools\bench\owner-run.ps1 obs-setup -ObsZip $HOME\Downloads\OBS-Studio-33.0.3-Windows-x64.zip
  tools\bench\owner-run.ps1 app -Scenario S-02 -Run 1
  tools\bench\owner-run.ps1 obs -Scenario S-02 -Run 1
  tools\bench\owner-run.ps1 report
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory, Position = 0)]
    [ValidateSet('build', 'harness', 'clip', 'obs-setup', 'app', 'obs', 'report', 'quality')]
    [string]$Step,

    [ValidateSet('S-00', 'S-01', 'S-02', 'S-03', 'S-04', 'S-05', 'S-06', 'S-07', 'S-10')]
    [string]$Scenario = 'S-02',

    [ValidateRange(1, 99)][int]$Run = 1,

    # Where every result goes; bench-results is ignored by Git.
    [string]$Out,

    # obs-setup: the archive of the pinned version, from its release page.
    [string]$ObsZip,

    # quality: a clip of real content without a scaled or cut copy of it
    # anywhere, 10 s or more. It is turned into raw frames in -Out.
    [string]$Clip,

    # Seconds measured, after the warm-up.
    [ValidateRange(1, 14400)][int]$Seconds = 300,
    [ValidateRange(0, 600)][int]$Warmup = 30
)

$ErrorActionPreference = 'Stop'
$Repository = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
if (-not $Out) { $Out = Join-Path $Repository 'bench-results\owner' }

# The pinned reference (ADR-0326). Moving it is a decision: every
# comparison is then made again.
$ObsVersion = '33.0.3'
$ObsSha256 = '18a68c325adbda6f6082d5281021a8d1e35a6432842800618e8690b71925c107'

# What each scenario of docs/benchmarks.md sets, the same in both.
$Scenarios = [ordered]@{
    'S-00' = @{ Size = '1920x1080'; Kbps = 12000; Do = 'Leave the application open with an empty scene.' }
    'S-01' = @{ Size = '1920x1080'; Kbps = 12000; Do = 'Show the display source in the preview. Do not record.' }
    'S-02' = @{ Size = '1920x1080'; Kbps = 12000; Do = 'Record.' }
    'S-03' = @{ Size = '1920x1080'; Kbps = 6000; Streams = 1; Do = 'Record, and stream to the first address.' }
    'S-04' = @{ Size = '1920x1080'; Kbps = 12000; Do = 'Record the PC and the Mobile canvas at once.' }
    'S-05' = @{ Size = '2560x1440'; Kbps = 24000; Do = 'Record.' }
    'S-06' = @{ Size = '3840x2160'; Kbps = 40000; Do = 'Record.' }
    'S-07' = @{ Size = '1920x1080'; Kbps = 6000; Streams = 3; Do = 'Stream to the three addresses. Do not record.' }
    'S-10' = @{ Size = '1080x1920'; Kbps = 12000; Do = 'Record the Mobile canvas only.' }
}

function Find-Built([string]$Name) {
    # Where Cargo puts what it builds, CARGO_TARGET_DIR included.
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Repository 'target' }
    $path = Join-Path $target "release\$Name"
    if (-not (Test-Path -LiteralPath $path)) { throw "$Name is not built: run the step 'build' first" }
    $path
}

function Invoke-Checked([string]$Program, [string[]]$Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$(Split-Path $Program -Leaf) ended with code $LASTEXITCODE" }
}

function Invoke-Bench([string[]]$Arguments) {
    Invoke-Checked (Find-Built 'examples\bench.exe') $Arguments
}

function Start-Receivers([int]$Count) {
    # One listener per destination, on this computer only: it counts the
    # stream and throws it away.
    for ($index = 1; $index -le $Count; $index++) {
        Start-Process ffmpeg -WindowStyle Hidden -PassThru -ArgumentList @(
            '-hide_banner', '-loglevel', 'error', '-listen', '1',
            '-i', "rtmp://127.0.0.1:1935$index/live/bench", '-c', 'copy', '-f', 'null', '-')
        Write-Host "  Address ${index}: server rtmp://127.0.0.1:1935$index/live, key bench"
    }
}

# The two blocks see this function's variables before those of the step that
# wrote them, and names ignore case: no parameter is named as one of those.
function Measure-Application([string]$Application, [scriptblock]$Start, [scriptblock]$FindLog) {
    $settings = $Scenarios[$Scenario]
    $runs = Join-Path $Out 'runs'
    New-Item -ItemType Directory -Force $runs | Out-Null
    Write-Host "$Scenario, $Application, run $Run"
    Write-Host "  Canvas and output $($settings.Size), 60 fps, NVENC H.264 P4, low latency, CBR $($settings.Kbps) kb/s, 2 s keyframes, no B-frames, fragmented MP4."
    Write-Host '  Source: display capture of the clip of the step ''clip'', full screen, looping.'
    Write-Host '  Audio: none in either. In OBS, Settings > Audio: Desktop Audio and Mic/Aux on Disabled.'
    $receivers = @()
    if ($settings.Streams) { $receivers = @(Start-Receivers $settings.Streams) }
    $process = & $Start
    try {
        Write-Host "  $($settings.Do)"
        Read-Host 'Press Enter here once it runs, then leave the machine alone' | Out-Null
        $file = Invoke-Bench @(
            'watch', '--pid', "$($process.Id)", '--application', $Application,
            '--scenario', $Scenario, '--run', "$Run", '--out', $runs,
            '--seconds', "$Seconds", '--warmup', "$Warmup") | Select-Object -Last 1
        Read-Host 'Measured. Stop the recording and the streams, close the application, then press Enter' | Out-Null
        if (-not $process.WaitForExit(60000)) { throw 'the application is still open' }
    }
    finally {
        $receivers | Where-Object { -not $_.HasExited } | Stop-Process
    }
    if ($Scenario -in 'S-00', 'S-01') {
        Write-Host "Kept $file (nothing was encoded, so no log is read)."
        return
    }
    Invoke-Bench @('attach-log', $file, (& $FindLog))
}

switch ($Step) {
    'build' {
        Push-Location $Repository
        try {
            Invoke-Checked cargo @('build', '--release', '--locked', '-p', 'openrecord-desktop')
            Invoke-Checked cargo @('build', '--release', '--locked', '-p', 'openrecord-tests', '--example', 'bench')
            Invoke-Checked cargo @('build', '--release', '--locked', '-p', 'openrecord-streaming', '--example', 'bench_live')
        }
        finally { Pop-Location }
    }

    'harness' {
        $results = Join-Path $Out 'harness'
        # The commit and the state of the tree are recorded beside each result.
        Push-Location $Repository
        try {
            Invoke-Bench @('run', '--hardware', '--trials', '3', '--seconds', '60', '--warmup', '10', '--out', $results)
            Invoke-Bench @('check', $results)
        }
        finally { Pop-Location }
    }

    'clip' {
        New-Item -ItemType Directory -Force $Out | Out-Null
        $file = Join-Path $Out 'motion-1080p60.mkv'
        # A zoom into the Mandelbrot set and back out, so that it loops
        # without a cut; close to lossless, and light enough to play.
        Invoke-Checked ffmpeg @('-hide_banner', '-loglevel', 'error', '-y', '-f', 'lavfi', '-i',
            'mandelbrot=size=1920x1080:rate=60:start_scale=0.3:end_scale=0.0008:end_pts=900:inner=mincol',
            '-vf', 'trim=end_frame=900,format=yuv420p,split[a][b];[b]reverse[c];[a][c]concat',
            '-c:v', 'libx264', '-preset', 'fast', '-crf', '12', $file)
        Write-Host "SHA-256 $((Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()): keep it with the results."
        Write-Host "Play it on the display you capture:  ffplay -hide_banner -an -fs -loop 0 `"$file`""
    }

    'obs-setup' {
        if (-not $ObsZip) { throw "give -ObsZip: OBS-Studio-$ObsVersion-Windows-x64.zip from https://github.com/obsproject/obs-studio/releases/tag/$ObsVersion" }
        $found = (Get-FileHash -LiteralPath $ObsZip -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($found -ne $ObsSha256) { throw "this is not the pinned archive: SHA-256 $found, expected $ObsSha256" }
        $obs = Join-Path $Out 'obs'
        if (Test-Path -LiteralPath $obs) { throw "$obs is already there" }
        Expand-Archive -LiteralPath $ObsZip -DestinationPath $obs
        . (Join-Path $PSScriptRoot 'obs-profiles.ps1')
        New-ObsProfiles -Obs $obs -Recordings (Join-Path $Out 'obs-recordings') -Scenarios $Scenarios
        Write-Host "OBS Studio $ObsVersion is ready in $obs. The first time it opens, cancel its setup assistant and add one Display Capture source."
    }

    'app' {
        $log = Join-Path $Out "app-$Scenario-run$Run.log"
        Measure-Application 'Open Record' {
            New-Item -ItemType Directory -Force (Join-Path $Out 'app-settings') | Out-Null
            # Settings of its own, as OBS has a fresh profile, and its log in
            # a file: a release build has no console.
            $env:OPENRECORD_CONFIG_DIR = Join-Path $Out 'app-settings'
            $env:NO_COLOR = '1'
            $env:RUST_LOG = 'info'
            Start-Process (Find-Built 'openrecord.exe') -PassThru -RedirectStandardOutput $log
        } { $log }
    }

    'obs' {
        $bin = Join-Path $Out 'obs\bin\64bit'
        if (-not (Test-Path -LiteralPath (Join-Path $bin 'obs64.exe'))) { throw "OBS is not there: run the step 'obs-setup' first" }
        Measure-Application "OBS Studio $ObsVersion" {
            Start-Process (Join-Path $bin 'obs64.exe') -PassThru -WorkingDirectory $bin -ArgumentList @(
                '--portable', '--multi', '--disable-updater', '--profile', "OpenRecord-$Scenario")
        } {
            Get-ChildItem (Join-Path $Out 'obs\config\obs-studio\logs') -Filter *.txt |
                Sort-Object LastWriteTime | Select-Object -Last 1 -ExpandProperty FullName
        }
    }

    'report' { Invoke-Bench @('report', (Join-Path $Out 'runs')) }

    'quality' {
        if (-not $Clip) { throw 'give -Clip: a video of real content' }
        $folder = Join-Path $Out 'quality'
        New-Item -ItemType Directory -Force $folder | Out-Null
        $raw = Join-Path $folder 'clip.y4m'
        Invoke-Checked ffmpeg @('-hide_banner', '-loglevel', 'error', '-y', '-i', $Clip, '-t', '10',
            '-vf', 'scale=1920:1080:flags=lanczos,fps=60,format=yuv420p', '-f', 'yuv4mpegpipe', $raw)
        Invoke-Bench @('quality-matrix', '--reference', $raw, '--kbps', '6000,12000', '--out', $folder,
            '--encoders', 'nvenc-h264,nvenc-hevc,rav1e,x264')
        # Two gigabytes of raw frames.
        Remove-Item -LiteralPath $raw
    }
}
