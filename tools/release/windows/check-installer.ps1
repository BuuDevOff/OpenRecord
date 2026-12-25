# Checks the Windows installer on a machine that can be thrown away: the
# CI runner of the release workflow (ADR-0035, ADR-0325). Never run it on a
# computer with Open Record on it: it installs and uninstalls the program.
#
# 1. Clean install, then uninstall: every file, the shortcut and the entry
#    in Windows' list of programs come and go, and the shortcut carries the
#    app user model id Windows shows the program's notifications by.
# 2. With an older installer in -Previous: install it, upgrade to -Setup,
#    roll back by running the older one again, upgrade again, uninstall.
#    After each step the program is the one of the installer that ran last
#    and the settings are untouched.
# 3. Update as Open Record does (crates/updates/src/installer.rs): the older
#    program is installed, -Setup runs with the same arguments, and the new
#    program must then be running, opened by the installer.
#
# Usage: check-installer.ps1 -Setup <setup.exe> -Stage <staged files>
#          [-Previous <older setup.exe>]
param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$Stage,
    [string]$Previous
)
$ErrorActionPreference = 'Stop'

$dir = Join-Path $env:LOCALAPPDATA 'Programs\Open Record'
$link = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Open Record.lnk'
# The AppId of openrecord.iss, with the suffix Inno Setup gives it.
$entry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{76FCCBDD-5E3B-4559-A0E8-1D5934B2F15A}_is1'
$settings = Join-Path $env:LOCALAPPDATA 'OpenRecord\preferences.json'
$files = 'openrecord.exe', 'openrecord_virtual_camera_source.dll', 'LICENSE', 'NOTICE', 'THIRD-PARTY-NOTICES.html'

if (-not $env:CI) { throw 'only a CI runner may run this: it installs and removes Open Record' }
if (Test-Path $dir) { throw "Open Record is already installed in $dir" }

function Get-Digest([string]$path) { (Get-FileHash -Algorithm SHA256 $path).Hash }

function Install-Setup([string]$installer) {
    $log = Join-Path $env:RUNNER_TEMP 'setup.log'
    $run = Start-Process $installer -Wait -PassThru -ArgumentList `
        '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/CURRENTUSER', "/LOG=$log"
    if ($run.ExitCode -ne 0) { Get-Content $log; throw "setup exited with $($run.ExitCode)" }
    foreach ($path in @($files | ForEach-Object { Join-Path $dir $_ }) + $link, $entry) {
        if (-not (Test-Path $path)) { Get-Content $log; throw "missing after install: $path" }
    }
    [pscustomobject]@{
        Version = (Get-ItemProperty $entry).DisplayVersion
        Digest  = Get-Digest "$dir\openrecord.exe"
    }
}

function Uninstall-Program {
    # The uninstaller starts a copy of itself and returns at once.
    Start-Process "$dir\unins000.exe" -Wait -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
    $deadline = (Get-Date).AddMinutes(2)
    while ((Test-Path $dir) -or (Test-Path $link) -or (Test-Path $entry)) {
        if ((Get-Date) -gt $deadline) {
            Get-ChildItem $dir -ErrorAction SilentlyContinue | Out-String | Write-Host
            throw 'the uninstaller left something behind'
        }
        Start-Sleep -Seconds 1
    }
}

# The id Windows knows the program by: the one it takes at its start
# (ADR-0247).
function Assert-AppId {
    $folder = (New-Object -ComObject Shell.Application).Namespace((Split-Path $link))
    $id = $folder.ParseName((Split-Path $link -Leaf)).ExtendedProperty('System.AppUserModel.ID')
    if ($id -ne 'BuuDevOff.OpenRecord') { throw "the Start menu shortcut carries the app id '$id'" }
}

function Assert-Settings([string]$when) {
    if ([IO.File]::ReadAllText($settings) -ne $script:kept) { throw "the settings changed $when" }
}

$built = Get-Digest (Join-Path $Stage 'openrecord.exe')

$new = Install-Setup $Setup
if ($new.Digest -ne $built) { throw 'the installed program is not the one that was built' }
Assert-AppId
Get-ChildItem $dir | Format-Table Name, Length | Out-String | Write-Host
Uninstall-Program
"Clean install of $($new.Version), then uninstall: passed."

if ($Previous) {
    # Settings of a user, which no installer may touch.
    $script:kept = '{"kept":"by every installer"}'
    New-Item -ItemType Directory -Force (Split-Path $settings) | Out-Null
    [IO.File]::WriteAllText($settings, $script:kept)

    $old = Install-Setup $Previous
    if ($old.Digest -eq $built) { throw 'the older installer holds the same program: nothing to compare' }
    Assert-Settings 'on the first install'

    $now = Install-Setup $Setup
    if ($now.Digest -ne $built) { throw 'the upgrade kept the old program' }
    if ($now.Version -ne $new.Version) { throw "the upgrade left version $($now.Version)" }
    Assert-Settings 'on the upgrade'
    # The older installer may have made the shortcut without the id.
    Assert-AppId

    $back = Install-Setup $Previous
    if ($back.Digest -ne $old.Digest) { throw 'the rollback did not bring the old program back' }
    if ($back.Version -ne $old.Version) { throw "the rollback left version $($back.Version)" }
    Assert-Settings 'on the rollback'

    $again = Install-Setup $Setup
    if ($again.Digest -ne $built) { throw 'the upgrade after a rollback kept the old program' }
    Uninstall-Program
    Assert-Settings 'on the uninstall'
    Remove-Item -Recurse -Force (Split-Path $settings)
    "Upgrade from $($old.Version) to $($new.Version), rollback, upgrade and uninstall: passed, settings kept."

    Install-Setup $Previous | Out-Null
    $update = Start-Process $Setup -PassThru -ArgumentList `
        '/SILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/RELAUNCH=1'
    # Read now, or the exit code is lost. Not -Wait, which would also wait
    # for the program the installer opens.
    $null = $update.Handle
    if (-not $update.WaitForExit(180000)) { throw 'the update did not end within three minutes' }
    if ($update.ExitCode -ne 0) { throw "the update exited with $($update.ExitCode)" }
    if ((Get-Digest "$dir\openrecord.exe") -ne $built) { throw 'the update kept the old program' }
    $deadline = (Get-Date).AddMinutes(1)
    do {
        $open = Get-Process openrecord -ErrorAction SilentlyContinue |
            Where-Object Path -eq "$dir\openrecord.exe"
        if (-not $open) {
            if ((Get-Date) -gt $deadline) { throw 'the update did not open Open Record again' }
            Start-Sleep -Milliseconds 100
        }
    } until ($open)
    $open | Stop-Process -Force
    $open | Wait-Process -Timeout 30 -ErrorAction SilentlyContinue
    Uninstall-Program
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue (Split-Path $settings)
    "Update from $($old.Version) to $($new.Version) with the arguments of the app: passed, opened again."
}
