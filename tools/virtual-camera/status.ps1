#Requires -Version 5.1
<#
.SYNOPSIS
Reports the state of the Open Record virtual camera component (ADR-0016,
ADR-0033).

.DESCRIPTION
Read-only: no administrator rights needed, nothing is changed. Prints the
Windows build, the COM registration, the installed DLL, the allow-list,
the Frame Server services and whether a camera source currently holds the
frame ring. Exits with 0 when the installation is complete and this
account may use the camera, 1 otherwise.

Open Record installs the component itself the first time Virtual camera
is clicked, and removes it from Settings > Virtual camera. This script
only reads.
#>
[CmdletBinding()]
param()

Set-StrictMode -Version 3
$ErrorActionPreference = 'Stop'

# Must match crates/virtual-camera/src/shared/ids.rs (checked by
# crates/virtual-camera/tests/scripts.rs).
$Clsid = '{36B988F6-2197-4FB4-A70F-292EBA0CE1CE}'
$ClassKey = "SOFTWARE\Classes\CLSID\$Clsid"
$SettingsKey = 'SOFTWARE\OpenRecord\VirtualCamera'
$ProtocolVersion = 1
$RingName = 'Global\OpenRecord.VirtualCamera.v1'
$DllName = 'openrecord_virtual_camera_source.dll'
$MinBuild = 22000

$problems = New-Object System.Collections.Generic.List[string]
function Report([string] $Name, [string] $Value) { Write-Host ('{0,-22} {1}' -f $Name, $Value) }

$build = [System.Environment]::OSVersion.Version.Build
Report 'Windows build' $build
if ($build -lt $MinBuild) { $problems.Add("Windows 11 (build $MinBuild) is required.") }
Report 'Architecture' ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture)
Report '64-bit PowerShell' ([System.Environment]::Is64BitProcess)

$machineKey = [Microsoft.Win32.RegistryKey]::OpenBaseKey(
    [Microsoft.Win32.RegistryHive]::LocalMachine,
    [Microsoft.Win32.RegistryView]::Registry64)

# COM registration.
$server = $machineKey.OpenSubKey("$ClassKey\InprocServer32")
if ($server) {
    $path = [string] $server.GetValue('')
    $threading = [string] $server.GetValue('ThreadingModel')
    $server.Dispose()
    Report 'Registered DLL' $path
    Report 'ThreadingModel' $threading
    if ($path -and (Split-Path -Leaf $path) -ne $DllName) { $problems.Add("The registered DLL is not $DllName.") }
    if ($threading -ne 'Both') { $problems.Add("ThreadingModel is '$threading', expected 'Both'.") }
    if ($path -and (Test-Path -LiteralPath $path -PathType Leaf)) {
        $file = Get-Item -LiteralPath $path
        Report 'DLL size' "$($file.Length) bytes, modified $($file.LastWriteTime.ToString('s'))"
        Report 'DLL SHA-256' (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
        $text = [System.Text.Encoding]::ASCII.GetString([System.IO.File]::ReadAllBytes($path))
        $sharedRuntime = $text -match 'VCRUNTIME140'
        Report 'Shared C++ runtime' $sharedRuntime
        if ($sharedRuntime -and -not (Test-Path -LiteralPath (Join-Path ([System.Environment]::SystemDirectory) 'vcruntime140.dll'))) {
            $problems.Add('The DLL needs vcruntime140.dll, which is not installed.')
        }
    }
    else {
        $problems.Add("The registered DLL '$path' does not exist.")
    }
}
else {
    Report 'Registered DLL' '(not registered)'
    $problems.Add('The camera source is not registered: click Virtual camera in Open Record to install it.')
}

# Allow-list.
$me = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$settings = $machineKey.OpenSubKey($SettingsKey)
if ($settings) {
    $allowed = $settings.GetValue('AllowedUsers')
    $version = $settings.GetValue('ProtocolVersion')
    $kinds = @{}
    foreach ($name in $settings.GetValueNames()) { $kinds[$name] = $settings.GetValueKind($name) }
    $settings.Dispose()
    Report 'ProtocolVersion' $version
    if ($version -ne $ProtocolVersion) { $problems.Add("ProtocolVersion is '$version', this build speaks $ProtocolVersion.") }
    if ($kinds['AllowedUsers'] -ne [Microsoft.Win32.RegistryValueKind]::MultiString) {
        $problems.Add('AllowedUsers is missing or not a REG_MULTI_SZ: the source will refuse to create its frame ring.')
        $allowed = @()
    }
    foreach ($sid in @($allowed)) {
        try {
            $account = (New-Object System.Security.Principal.SecurityIdentifier($sid)).Translate([System.Security.Principal.NTAccount]).Value
        }
        catch {
            $account = '(unknown account)'
        }
        Report 'Allowed user' "$sid $account"
    }
    if (@($allowed) -notcontains $me) {
        $problems.Add("This account ($me) is not in AllowedUsers: click Virtual camera in Open Record while signed in with this account.")
    }
}
else {
    Report 'Settings' '(missing)'
    if ($machineKey.OpenSubKey($ClassKey)) { $problems.Add("HKLM\$SettingsKey is missing: install the camera again from Open Record.") }
}
$machineKey.Dispose()

# Services (informational: both start on demand).
foreach ($name in 'FrameServer', 'FrameServerMonitor') {
    $service = Get-Service -Name $name -ErrorAction SilentlyContinue
    if ($service) { Report $name "$($service.Status) ($($service.StartType))" } else { Report $name '(not present)' }
}

# The frame ring exists while a camera source runs (opened read-only and
# closed at once).
try {
    Add-Type -Namespace OpenRecord -Name Native -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("kernel32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode, SetLastError = true)]
public static extern System.IntPtr OpenFileMappingW(uint access, bool inherit, string name);
[System.Runtime.InteropServices.DllImport("kernel32.dll")]
public static extern bool CloseHandle(System.IntPtr handle);
'@ -ErrorAction SilentlyContinue
    $handle = [OpenRecord.Native]::OpenFileMappingW(0x4, $false, $RingName)
    $lastError = [System.Runtime.InteropServices.Marshal]::GetLastWin32Error()
    if ($handle -ne [System.IntPtr]::Zero) {
        [void] [OpenRecord.Native]::CloseHandle($handle)
        Report 'Frame ring' 'present (a camera source is running and this account may open it)'
    }
    elseif ($lastError -eq 2) {
        Report 'Frame ring' 'absent (no camera source is running)'
    }
    elseif ($lastError -eq 5) {
        Report 'Frame ring' 'present, access denied to this account'
    }
    else {
        Report 'Frame ring' "unknown (error $lastError)"
    }
}
catch {
    Report 'Frame ring' "not checked ($($_.Exception.Message))"
}

if ($problems.Count -eq 0) {
    Write-Host 'Status: installed, and this account may use the virtual camera.'
    exit 0
}
foreach ($problem in $problems) { Write-Host "Problem: $problem" -ForegroundColor Yellow }
exit 1
