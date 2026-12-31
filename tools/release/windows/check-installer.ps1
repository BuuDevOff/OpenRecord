# Checks the Windows installer (apps/setup, ADR-0371) on a machine that can
# be thrown away: the CI runner of the release workflow. Never run it on a
# computer with Open Record on it: it installs and uninstalls the program.
#
# 1. Install, install again over it, uninstall: every file, the shortcuts,
#    the entry in Windows' list of programs and the camera come and go as
#    asked, and the shortcut carries the app user model id Windows shows the
#    program's notifications by. The folder comes and goes on the machine's
#    PATH, whose other entries stay as they are, and a new process finds the
#    `or` command by its name. A running Open Record is left alone, and a
#    command line that is not one of the installer's is refused.
# 2. Update the installer in -Previous as Open Record does, with the very
#    command of crates/updates/src/installer.rs, while the old program still
#    runs: the installer waits for it, puts the new one in its place, takes
#    the old copy away, keeps the settings and opens the new program.
# 3. Go back: the installer in -Previous over the new version gives exactly
#    the files it gives alone, keeps the settings and opens, and the new one
#    then updates it again. Only from a version that installs in the same
#    folder (0.1.0-alpha.3 and later).
# 4. Another folder (ADR-0469): `/DIR=` installs in a folder only
#    administrators can change, with the permissions of Program Files; an
#    update stays there; another `/DIR=` moves the whole installation; the
#    uninstaller removes it from where Windows' list says it is. Folders an
#    account can change, links, Windows' own folders and a path written in
#    another way are refused by the window's side and by the step itself,
#    and nothing is installed.
#
# The runner's account is an administrator without prompts, so Windows'
# permission question itself is not seen here.
#
# Usage: check-installer.ps1 -Setup <setup.exe> -Files <folder it was made from>
#          -Previous <older setup.exe>
param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$Files,
    [Parameter(Mandatory)][string]$Previous
)
$ErrorActionPreference = 'Stop'

$id = '{76FCCBDD-5E3B-4559-A0E8-1D5934B2F15A}_is1'
$dir = Join-Path $env:ProgramFiles 'Open Record'
$link = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\Open Record.lnk'
$desktop = Join-Path $env:PUBLIC 'Desktop\Open Record.lnk'
$entry = "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$id"
$camera = Join-Path $env:ProgramFiles 'OpenRecord\VirtualCamera\openrecord_virtual_camera_source.dll'
# Where the installers up to 0.1.0-alpha.2 put it, for one person.
$ownDir = Join-Path $env:LOCALAPPDATA 'Programs\Open Record'
$ownLink = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Open Record.lnk'
$ownEntry = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$id"
$settings = Join-Path $env:LOCALAPPDATA 'OpenRecord\preferences.json'
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value

if (-not $env:CI) { throw 'only a CI runner may run this: it installs and removes Open Record' }
if ((Test-Path $dir) -or (Test-Path $ownDir)) { throw 'Open Record is already installed' }

# The machine's PATH as it is written, its %NAMES% not replaced.
function Get-MachinePath {
    $key = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SYSTEM\CurrentControlSet\Control\Session Manager\Environment')
    try { "$($key.GetValueKind('Path'))|$($key.GetValue('Path', '', 'DoNotExpandEnvironmentNames'))" } finally { $key.Close() }
}
$pathBefore = Get-MachinePath
if ($pathBefore -like "*$dir*") { throw 'the PATH already names the installation folder' }

function Assert([bool]$holds, [string]$what) { if (-not $holds) { throw $what } }

# Not Start-Process -Wait, which also waits for the programs it opens.
function Invoke-Program([string]$program, [string[]]$arguments, [int]$minutes = 3) {
    $run = Start-Process $program -PassThru -ArgumentList $arguments
    # Read now, or the exit code is lost.
    $null = $run.Handle
    Assert $run.WaitForExit($minutes * 60000) "$program $arguments did not end within $minutes minutes"
    $run.ExitCode
}

function Get-Digest([string]$path) { (Get-FileHash -Algorithm SHA256 $path).Hash }

function Assert-Installed([bool]$withCamera, [bool]$onDesktop) {
    foreach ($file in Get-ChildItem $Files -File) {
        $there = Join-Path $dir $file.Name
        Assert (Test-Path $there) "missing: $there"
        Assert ((Get-Digest $there) -eq (Get-Digest $file.FullName)) "not the file that was built: $there"
    }
    Assert (-not (Get-ChildItem $dir | Where-Object Name -match '\.(new|old)$')) 'files of the replacement are left'
    Assert (Test-Path $link) 'no Start menu shortcut'
    Assert ((Test-Path $desktop) -eq $onDesktop) "desktop shortcut: wanted $onDesktop"
    Assert ((Test-Path $camera) -eq $withCamera) "camera: wanted $withCamera"
    $path = Get-MachinePath
    Assert ($path -ceq "$($pathBefore.TrimEnd(';'));$dir") "the PATH is '$path', it was '$pathBefore'"
    # As a terminal opened from now on: only what the registry gives it.
    $start = [Diagnostics.ProcessStartInfo]::new("$env:SystemRoot\System32\cmd.exe", '/D /C where or && or --version')
    $start.Environment['PATH'] = [Environment]::GetEnvironmentVariable('Path', 'Machine')
    $start.RedirectStandardOutput = $true
    $start.UseShellExecute = $false
    $run = [Diagnostics.Process]::Start($start)
    $said = $run.StandardOutput.ReadToEnd()
    $run.WaitForExit()
    Assert ($run.ExitCode -eq 0 -and $said -like "$dir\or.exe*or *(Open Record)*") "the or command answered '$said'"
    $listed = Get-ItemProperty $entry
    Assert ($listed.DisplayName -eq 'Open Record' -and $listed.DisplayVersion) 'not in the list of programs'
    Assert ($listed.UninstallString -eq "`"$dir\unins000.exe`"") "uninstalls with $($listed.UninstallString)"
    $folder = (New-Object -ComObject Shell.Application).Namespace((Split-Path $link))
    $item = $folder.ParseName((Split-Path $link -Leaf))
    $appId = $item.ExtendedProperty('System.AppUserModel.ID')
    Assert ($appId -eq 'BuuDevOff.OpenRecord') "the Start menu shortcut carries the app id '$appId'"
    Assert ($item.GetLink.Path -eq "$dir\openrecord.exe") "the shortcut opens $($item.GetLink.Path)"
}

function Uninstall-Program {
    $code = Invoke-Program "$dir\unins000.exe" '/VERYSILENT'
    Assert ($code -eq 0) "the uninstaller exited with $code"
    foreach ($path in $dir, $link, $desktop, $entry, $camera) {
        $inside = if (Test-Path $path -PathType Container) { " with '$((Get-ChildItem $path -Force -ErrorAction SilentlyContinue).Name -join ', ')'" }
        Assert (-not (Test-Path $path)) "left after uninstall: $path$inside"
    }
    $path = Get-MachinePath
    Assert ($path.TrimEnd(';') -ceq $pathBefore.TrimEnd(';')) "the PATH is '$path' after the uninstall, it was '$pathBefore'"
}

function Install-With([string]$withCamera, [string]$onDesktop) {
    Invoke-Program $Setup '--setup-install', $sid, $withCamera, $onDesktop
}

# --- 1 ----------------------------------------------------------------------

$code = Invoke-Program $Setup '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
Assert ($code -eq 0) "setup exited with $code"
Assert-Installed $false $false
Get-ChildItem $dir | Format-Table Name, Length | Out-String | Write-Host
'Silent install: passed.'

$code = Install-With 'on' 'on'
Assert ($code -eq 0) "with the camera, the step exited with $code"
Assert-Installed $true $true
$code = Invoke-Program $Setup '/VERYSILENT'
Assert ($code -eq 0) "over itself, setup exited with $code"
Assert-Installed $true $true
$code = Install-With 'off' 'off'
Assert ($code -eq 0) "without the camera, the step exited with $code"
Assert-Installed $false $false
'Camera and desktop shortcut on, kept by an install over it, off: passed.'

$refusals = @('--setup-install'), @('--setup-uninstall', 'C:\Windows'), @('--setup-install', 'Everyone', 'on', 'on'),
    # A folder is never taken as it is written, only as the installer writes it (ADR-0469).
    @('--setup-install', $sid, 'on', 'on', 'C:\Windows'), @('--setup-install', $sid, 'on', 'on', 'in=zz'),
    @('--setup-uninstall', 'in=433a5c78')
foreach ($refused in $refusals) {
    $code = Invoke-Program $Setup $refused
    Assert ($code -eq 61) "'$refused' exited with $code"
}
Assert-Installed $false $false
'Command lines that are not its own: refused.'

$open = Start-Process "$dir\openrecord.exe" -PassThru
Start-Sleep -Seconds 3
Assert (-not $open.HasExited) 'Open Record did not stay open'
$code = Install-With 'keep' 'keep'
Assert ($code -eq 62) "with Open Record open, the step exited with $code"
Assert (-not $open.HasExited) 'the installer closed Open Record'
Stop-Process -Id $open.Id -Force
$open.WaitForExit()
'A running Open Record is left alone: passed.'

$code = Install-With 'on' 'on'
Assert ($code -eq 0) "before the uninstall, the step exited with $code"
Uninstall-Program
'Uninstall, camera included: passed.'

# --- 2 ----------------------------------------------------------------------

# Settings of a user, which no installer may touch.
Remove-Item -Recurse -Force -ErrorAction SilentlyContinue (Split-Path $settings)
$kept = '{"kept":"by every installer"}'
New-Item -ItemType Directory -Force (Split-Path $settings) | Out-Null
[IO.File]::WriteAllText($settings, $kept)
function Assert-Settings([string]$when) {
    Assert ([IO.File]::ReadAllText($settings) -ceq $kept) "the settings changed $when"
}

function Install-Previous {
    $code = Invoke-Program $Previous '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/CURRENTUSER', '/TASKS=desktopicon'
    Assert ($code -eq 0) "the older setup exited with $code"
    @($ownDir, $dir) | Where-Object { Test-Path "$_\openrecord.exe" } | Select-Object -First 1
}
function Assert-OwnCopyGone {
    foreach ($path in "$ownDir\openrecord.exe", "$ownDir\unins000.exe", $ownLink, $ownEntry) {
        Assert (-not (Test-Path $path)) "left of the older copy: $path"
    }
}

$old = Install-Previous
Assert ([bool]$old) 'the older setup installed nothing'
$own = $old -eq $ownDir
$code = Invoke-Program $Setup '/SILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
Assert ($code -eq 0) "the update exited with $code"
# The older copy's desktop shortcut becomes the new one's.
Assert-Installed $false $own
Assert-OwnCopyGone
Assert-Settings 'on the update'
Uninstall-Program
Assert-Settings 'on the uninstall'
"Update over the older copy in $old, then uninstall: passed, settings kept."

# --- 3 ----------------------------------------------------------------------

function Get-Installed {
    $found = [ordered]@{ version = (Get-ItemProperty $entry).DisplayVersion }
    foreach ($file in Get-ChildItem $dir -File | Sort-Object Name) { $found[$file.Name] = Get-Digest $file.FullName }
    $found | ConvertTo-Json -Compress
}

$old = Install-Previous
if ($old -eq $ownDir) {
    'Going back: NOT CHECKED, the older setup installs in another folder.'
} else {
    $alone = Get-Installed
    $code = Invoke-Program $Setup '/SILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
    Assert ($code -eq 0) "before going back, the update exited with $code"
    Assert-Installed $false $false
    Assert ((Get-Installed) -cne $alone) 'the two setups install the same thing'
    $old = Install-Previous
    Assert ($old -eq $dir) "going back installed in '$old'"
    $back = Get-Installed
    Assert ($back -ceq $alone) "going back left $back instead of $alone"
    Assert-Settings 'on the way back'
    $open = Start-Process "$dir\openrecord.exe" -PassThru
    Start-Sleep -Seconds 3
    Assert (-not $open.HasExited) 'the older Open Record did not stay open after going back'
    Stop-Process -Id $open.Id -Force
    $open.WaitForExit()
    [IO.File]::WriteAllText($settings, $kept)
    $code = Invoke-Program $Setup '/SILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
    Assert ($code -eq 0) "after going back, the update exited with $code"
    Assert-Installed $false $false
    Assert-Settings 'on the update after going back'
    Uninstall-Program
    'Back to the older version, then updated again: passed, settings kept.'
}

# --- 2, as Open Record does it ----------------------------------------------

# As crates/updates/src/installer.rs does it, from the older program.
$old = Install-Previous
$program = "$old\openrecord.exe"
$own = $old -eq $ownDir
$before = Get-Digest $program
$running = Start-Process $program -PassThru
Start-Sleep -Seconds 3
Assert (-not $running.HasExited) 'the older Open Record did not stay open'
$copy = Join-Path $env:RUNNER_TEMP 'OpenRecord-update-setup.exe'
Copy-Item $Setup $copy
$start = [Diagnostics.ProcessStartInfo]::new("$env:SystemRoot\System32\cmd.exe")
$start.Arguments = '/D /S /C ""%OPENRECORD_SETUP%" /SILENT /SUPPRESSMSGBOXES /NORESTART /RELAUNCH=1 ' +
    '|| start "" /B "%OPENRECORD_PROGRAM%" & del /Q "%OPENRECORD_SETUP%""'
$start.Environment['OPENRECORD_SETUP'] = $copy
$start.Environment['OPENRECORD_PROGRAM'] = $program
$start.WorkingDirectory = $old
$start.CreateNoWindow = $true
$start.UseShellExecute = $false
$update = [Diagnostics.Process]::Start($start)
Start-Sleep -Seconds 5
Assert (-not $update.HasExited) 'the update ended while Open Record was open'
# From 0.1.0-alpha.3 on, the older copy is in the same folder and list of programs.
Assert ((Get-Digest $program) -eq $before) 'the update replaced Open Record while it was open'
Assert ((Test-Path "$dir\openrecord.exe") -ne $own) 'the update installed while Open Record was open'
# Said, not asserted: without a window the update goes on all the same.
$window = Get-Process | Where-Object Path -eq $copy | Select-Object -ExpandProperty MainWindowTitle
"The window of the update: '$window'."
Stop-Process -Id $running.Id -Force
Assert $update.WaitForExit(180000) 'the update did not end within three minutes'
Assert-Installed $false $own
Assert-OwnCopyGone
Assert (-not (Test-Path $copy)) 'the downloaded setup is still there'
$deadline = (Get-Date).AddMinutes(1)
while (-not ($open = Get-Process openrecord -ErrorAction SilentlyContinue | Where-Object Path -eq "$dir\openrecord.exe")) {
    Assert ((Get-Date) -lt $deadline) 'the update did not open Open Record again'
    Start-Sleep -Milliseconds 100
}
$open | Stop-Process -Force
$open | Wait-Process -Timeout 30 -ErrorAction SilentlyContinue
Uninstall-Program
'Update with the command of the app, while it ran: passed, opened again.'

# --- 4 ----------------------------------------------------------------------

$default = $dir
# A folder only administrators can change, as an administrator would set one up.
$top = Join-Path $env:SystemDrive 'or-check'
Assert (-not (Test-Path $top)) "$top is already there"
# A folder that belongs to the administrators, whoever this account is.
function New-Folder([string]$path) {
    New-Item -ItemType Directory $path | Out-Null
    $null = icacls $path /setowner '*S-1-5-32-544'
    Assert ($LASTEXITCODE -eq 0) "icacls could not give $path to the administrators"
}
New-Folder $top
$null = icacls $top /inheritance:r /grant:r '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' '*S-1-5-32-545:(OI)(CI)RX'
Assert ($LASTEXITCODE -eq 0) "icacls could not set $top up"
$chosen = Join-Path $top 'Open Record'
$atTop = Join-Path "$env:SystemDrive\" 'Open Record'
Assert (-not (Test-Path $atTop)) "$atTop is already there"

# The folder as the installer writes it for its step: the bytes of its name.
function Get-Word([string]$folder) {
    'in=' + (([Text.Encoding]::UTF8.GetBytes($folder) | ForEach-Object { $_.ToString('x2') }) -join '')
}
function Assert-NothingInstalled([string]$when) {
    foreach ($path in $default, $chosen, $atTop, $link, $entry) {
        Assert (-not (Test-Path $path)) "$when, there is $path"
    }
    $path = Get-MachinePath
    Assert ($path.TrimEnd(';') -ceq $pathBefore.TrimEnd(';')) "$when, the PATH is '$path'"
}

# What an account can change, what is a link, and what is Windows' own.
$open = Join-Path $top 'open'
New-Folder $open
$null = icacls $open /grant '*S-1-5-32-545:(OI)(CI)M'
$real = Join-Path $top 'real'
New-Folder $real
$junction = Join-Path $top 'link'
New-Item -ItemType Junction -Path $junction -Target $real | Out-Null
$taken = Join-Path $top 'taken'
New-Folder $taken
New-Folder (Join-Path $taken 'Open Record')
[IO.File]::WriteAllText((Join-Path $taken 'Open Record\kept.txt'), 'not ours')
$short = (New-Object -ComObject Scripting.FileSystemObject).GetFolder($env:ProgramFiles).ShortPath
$wrong = [ordered]@{
    "$open"                         = 76
    "$junction"                     = 75
    "$taken"                        = 77
    "$env:SystemRoot\Installed"     = 74
    "$env:PUBLIC"                   = 74
    "\\localhost\c`$\or-check"      = 70
    "\\?\$top"                      = 70
    'or-check'                      = 70
    "$($env:SystemDrive)or-check"   = 70
    "$top\nul"                      = 70
    "$top\a."                       = 70
    "$top\a:b"                      = 70
    "$top\$('a' * 200)"             = 71
}
# A short name is a name of the folder only where the disk keeps them.
if ($short -ne $env:ProgramFiles) { $wrong[(Join-Path $short 'or-check')] = 75 }
foreach ($folder in $wrong.Keys) {
    $code = Invoke-Program $Setup '/VERYSILENT', '/SUPPRESSMSGBOXES', "/DIR=`"$folder`""
    Assert ($code -eq $wrong[$folder]) "/DIR=$folder exited with $code, not $($wrong[$folder])"
    Assert-NothingInstalled "after /DIR=$folder"
}
# The step with administrator rights, asked without the window's own check.
foreach ($folder in $open, $junction, $taken, "$env:SystemRoot\Installed") {
    $asked = Join-Path $folder 'Open Record'
    $code = Invoke-Program $Setup '--setup-install', $sid, 'keep', 'keep', (Get-Word $asked)
    Assert ($code -eq $wrong[$folder]) "the step asked for $asked exited with $code, not $($wrong[$folder])"
    Assert-NothingInstalled "after the step asked for $asked"
}
# A folder that does not end with the program's own is not one of its words.
$code = Invoke-Program $Setup '--setup-install', $sid, 'keep', 'keep', (Get-Word $top)
Assert ($code -eq 61) "the step asked for $top exited with $code"
Assert ((Get-Content (Join-Path $taken 'Open Record\kept.txt')) -eq 'not ours') 'a file of another folder changed'
Assert (-not (Get-ChildItem $real)) 'something went through the link'
'Folders that are refused: nothing installed.'

function Assert-Place {
    Assert ((Get-ItemProperty $entry).InstallLocation -eq "$dir\") "listed in $((Get-ItemProperty $entry).InstallLocation)"
    $sddl = (Get-Acl $dir).Sddl
    # Windows writes AI, "inherited by the current rules", or leaves it out.
    Assert ($sddl -match '^O:BAG:[\w-]+D:P(AI)?\(A;OICI;FA;;;SY\)\(A;OICI;FA;;;BA\)\(A;OICI;0x1200a9;;;BU\)$') "the folder's permissions are $sddl"
    foreach ($file in Get-ChildItem $dir -File) {
        $rules = (Get-Acl $file.FullName).Access
        Assert ((Get-Acl $file.FullName).Owner -match 'Administrat|SYSTEM|S-1-5-32-544|S-1-5-18') "$($file.Name) belongs to $((Get-Acl $file.FullName).Owner)"
        $writers = $rules | Where-Object {
            $_.AccessControlType -eq 'Allow' -and
            $_.IdentityReference.Translate([Security.Principal.SecurityIdentifier]).Value -notin 'S-1-5-18', 'S-1-5-32-544' -and
            ($_.FileSystemRights -band [Security.AccessControl.FileSystemRights]'Write, Delete, ChangePermissions, TakeOwnership')
        }
        Assert (-not $writers) "$($file.Name) can be changed by $($writers.IdentityReference)"
    }
}

$dir = $chosen
$code = Invoke-Program $Setup '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/DIR=`"$top`""
Assert ($code -eq 0) "with /DIR=$top, setup exited with $code"
Assert-Installed $false $false
Assert-Place
Assert (-not (Test-Path $default)) 'it is in Program Files too'
"Installed in $dir with the permissions of Program Files: passed."

# An update names no folder, and stays.
$code = Invoke-Program $Setup '/SILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
Assert ($code -eq 0) "the update in $dir exited with $code"
Assert-Installed $false $false
Assert-Place
Assert (-not (Test-Path $default)) 'the update put it in Program Files'
$code = Install-With 'on' 'on'
Assert ($code -eq 0) "in $dir with the camera, the step exited with $code"
Assert-Installed $true $true
'An update stays where it is: passed.'

# Another folder moves all of it: here the top of the disk, which is made.
$dir = $atTop
$code = Invoke-Program $Setup '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/DIR=$env:SystemDrive\"
Assert ($code -eq 0) "moving to $dir, setup exited with $code"
Assert-Installed $true $true
Assert-Place
Assert (-not (Test-Path $chosen)) "the old folder $chosen is left"
# And back to Program Files, whose permissions are Windows' own.
$dir = $default
$code = Invoke-Program $Setup '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/DIR=`"$env:ProgramFiles`""
Assert ($code -eq 0) "moving to $dir, setup exited with $code"
Assert-Installed $true $true
Assert (-not (Test-Path $atTop)) "the old folder $atTop is left"
'Moved to the top of the disk, then to Program Files: passed.'

# Uninstalled from where the list says it is.
$dir = $chosen
$code = Invoke-Program $Setup '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/DIR=`"$chosen`""
Assert ($code -eq 0) "moving back to $dir, setup exited with $code"
Assert-Installed $true $true
Assert (-not (Test-Path $default)) "the old folder $default is left"
[IO.File]::WriteAllText((Join-Path $top 'beside.txt'), 'not ours')
Uninstall-Program
Assert (Test-Path (Join-Path $top 'beside.txt')) 'the uninstaller removed a file beside its folder'
Assert (-not (Test-Path $default)) 'the uninstaller left something in Program Files'
cmd /D /C rmdir "$junction"
Remove-Item -Recurse -Force $top
Remove-Item -Recurse -Force -ErrorAction SilentlyContinue (Split-Path $settings)
'Uninstalled from the folder it was moved to: passed.'
