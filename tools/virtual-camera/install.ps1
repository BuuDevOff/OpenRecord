#Requires -Version 5.1
#Requires -RunAsAdministrator
<#
.SYNOPSIS
Installs the Open Record virtual camera component on Windows 11 (ADR-0016).

.DESCRIPTION
Copies the camera media source DLL to Program Files and registers it so
that the Windows Camera Frame Server can load it when Open Record starts
its virtual camera:

  HKLM\SOFTWARE\Classes\CLSID\{36B988F6-2197-4FB4-A70F-292EBA0CE1CE}
      (default)        = Open Record virtual camera source
      InprocServer32   (default) = <install path>, ThreadingModel = Both
  HKLM\SOFTWARE\OpenRecord\VirtualCamera
      AllowedUsers     REG_MULTI_SZ, the SIDs that may feed the camera
      ProtocolVersion  REG_DWORD, the shared frame ring version (1)

Why administrator rights are needed: Frame Server runs as LOCAL SERVICE
and FrameServerMonitor as SYSTEM. They only see machine-wide COM
registrations (HKLM), and they must load the DLL from a folder that
standard users cannot write to, or any user could replace code running
as a service. The allow-list is machine-wide for the same reason.

The script does not run regsvr32 (the DLL has no self-registration),
does not restart services and does not create a camera: Open Record
creates a session camera, which Windows removes when Open Record stops.

.PARAMETER Dll
The DLL to install. Defaults to the release build described in
tools\virtual-camera\README.md.

.PARAMETER User
Windows user accounts allowed to feed the camera, as DOMAIN\name, name or
SID. Defaults to the account running this script. Run the script again
with -User to add another account.

.PARAMETER ResetUsers
Replace the allow-list instead of adding to it.

.EXAMPLE
.\install.ps1

.EXAMPLE
.\install.ps1 -User "$env:COMPUTERNAME\alice" -ResetUsers
#>
[CmdletBinding()]
param(
    [string] $Dll = (Join-Path $PSScriptRoot '..\..\target\camera-source\release\openrecord_virtual_camera_source.dll'),
    [string[]] $User = @(),
    [switch] $ResetUsers
)

Set-StrictMode -Version 3
$ErrorActionPreference = 'Stop'

# Must match crates/virtual-camera/src/shared/ids.rs (checked by
# crates/virtual-camera/tests/scripts.rs).
$Clsid = '{36B988F6-2197-4FB4-A70F-292EBA0CE1CE}'
$ClassKey = "SOFTWARE\Classes\CLSID\$Clsid"
$SettingsKey = 'SOFTWARE\OpenRecord\VirtualCamera'
$ProtocolVersion = 1
$DllName = 'openrecord_virtual_camera_source.dll'
$Description = 'Open Record virtual camera source'
$MinBuild = 22000

function Fail([string] $Message) {
    Write-Host "install: $Message" -ForegroundColor Red
    exit 1
}

# The PE machine type of a DLL (0x8664 x64, 0xAA64 ARM64), or $null.
function Get-PeMachine([string] $Path) {
    $stream = [System.IO.File]::OpenRead($Path)
    try {
        $reader = New-Object System.IO.BinaryReader($stream)
        if ($reader.ReadUInt16() -ne 0x5A4D) { return $null }
        $stream.Position = 0x3C
        $stream.Position = $reader.ReadInt32()
        if ($reader.ReadUInt32() -ne 0x00004550) { return $null }
        return [int] $reader.ReadUInt16()
    }
    finally {
        $stream.Dispose()
    }
}

function Resolve-UserSid([string] $Name) {
    try {
        if ($Name -match '^S-1-') {
            $sid = New-Object System.Security.Principal.SecurityIdentifier($Name)
        }
        else {
            $account = New-Object System.Security.Principal.NTAccount($Name)
            $sid = $account.Translate([System.Security.Principal.SecurityIdentifier])
        }
    }
    catch {
        Fail "the account '$Name' cannot be resolved: $($_.Exception.Message)"
    }
    $text = $sid.Value
    # Only user accounts: local or domain (S-1-5-21-...) and Microsoft
    # Entra ID (S-1-12-1-...). Well-known groups such as Everyone, Users
    # or Authenticated Users would give every member write access to the
    # frame ring.
    if ($text -notmatch '^S-1-5-21-\d+-\d+-\d+-\d+$' -and $text -notmatch '^S-1-12-1-\d+-\d+-\d+-\d+$') {
        Fail "'$Name' ($text) is not a user account: pass a user, not a group or a built-in identity."
    }
    $group = Get-CimInstance -ClassName Win32_Group -Filter "LocalAccount = TRUE AND SID = '$text'" -ErrorAction SilentlyContinue
    if ($group) {
        Fail "'$Name' ($text) is a local group: pass a user account."
    }
    return $text
}

# --- Checks -----------------------------------------------------------------

$build = [System.Environment]::OSVersion.Version.Build
if ($build -lt $MinBuild) {
    Fail "Windows 11 (build $MinBuild or later) is required; this is build $build."
}
if ([System.Environment]::Is64BitOperatingSystem -and -not [System.Environment]::Is64BitProcess) {
    Fail 'run this script from a 64-bit PowerShell.'
}

$osArchitecture = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
switch ($osArchitecture) {
    'X64' { $expectedMachine = 0x8664 }
    'Arm64' { $expectedMachine = 0xAA64 }
    default { Fail "unsupported Windows architecture $osArchitecture." }
}

if (-not (Test-Path -LiteralPath $Dll -PathType Leaf)) {
    Fail "the DLL '$Dll' does not exist. Build it first (see tools\virtual-camera\README.md) or pass -Dll."
}
$Dll = (Resolve-Path -LiteralPath $Dll).ProviderPath
$machine = Get-PeMachine $Dll
if ($null -eq $machine) {
    Fail "'$Dll' is not a Windows DLL."
}
if ($machine -ne $expectedMachine) {
    Fail ("'$Dll' is built for machine 0x{0:X4}; Frame Server on this {1} Windows needs 0x{2:X4}." -f $machine, $osArchitecture, $expectedMachine)
}
$text = [System.Text.Encoding]::ASCII.GetString([System.IO.File]::ReadAllBytes($Dll))
if ($text -notmatch 'DllGetClassObject' -or $text -notmatch 'DllCanUnloadNow') {
    Fail "'$Dll' is not the Open Record camera source (COM exports missing)."
}
if ($text -match 'VCRUNTIME140') {
    $runtime = Join-Path ([System.Environment]::SystemDirectory) 'vcruntime140.dll'
    if (-not (Test-Path -LiteralPath $runtime)) {
        Fail ("'$Dll' needs the Visual C++ runtime, which is not installed. Build it with " +
            "the static runtime (see tools\virtual-camera\README.md).")
    }
    Write-Warning 'the DLL uses the shared Visual C++ runtime; the static build from the README avoids that dependency.'
}

# --- Allowed accounts -------------------------------------------------------

$machineKey = [Microsoft.Win32.RegistryKey]::OpenBaseKey(
    [Microsoft.Win32.RegistryHive]::LocalMachine,
    [Microsoft.Win32.RegistryView]::Registry64)

if ($User.Count -eq 0) {
    $sids = @([System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value)
    Write-Host "Allowing the account running this script: $([System.Security.Principal.WindowsIdentity]::GetCurrent().Name)"
}
else {
    $sids = @($User | ForEach-Object { Resolve-UserSid $_ })
}
if (-not $ResetUsers) {
    $existing = $machineKey.OpenSubKey($SettingsKey)
    if ($existing) {
        $previous = $existing.GetValue('AllowedUsers')
        $existing.Dispose()
        if ($previous -is [string[]]) {
            $sids = @($previous) + $sids
        }
    }
}
$sids = @($sids | Where-Object { $_ } | Select-Object -Unique)

# --- Install ----------------------------------------------------------------

$programFiles = [System.Environment]::GetFolderPath([System.Environment+SpecialFolder]::ProgramFiles)
$installDir = Join-Path $programFiles 'OpenRecord\VirtualCamera'
$target = Join-Path $installDir $DllName

New-Item -ItemType Directory -Path $installDir -Force | Out-Null
if ($Dll -ne $target) {
    try {
        Copy-Item -LiteralPath $Dll -Destination $target -Force
    }
    catch [System.IO.IOException] {
        Fail ("'$target' is in use, probably by Frame Server. Stop the camera in Open Record, " +
            "close every application using a camera and try again, or restart Windows.")
    }
}

# Settings first: the source refuses to create its frame ring without an
# allow-list, so a half-finished install never exposes the ring.
$settings = $machineKey.CreateSubKey($SettingsKey)
$settings.SetValue('AllowedUsers', [string[]] $sids, [Microsoft.Win32.RegistryValueKind]::MultiString)
$settings.SetValue('ProtocolVersion', $ProtocolVersion, [Microsoft.Win32.RegistryValueKind]::DWord)
$settings.Dispose()

$class = $machineKey.CreateSubKey($ClassKey)
$class.SetValue('', $Description, [Microsoft.Win32.RegistryValueKind]::String)
$server = $class.CreateSubKey('InprocServer32')
$server.SetValue('', $target, [Microsoft.Win32.RegistryValueKind]::String)
$server.SetValue('ThreadingModel', 'Both', [Microsoft.Win32.RegistryValueKind]::String)
$server.Dispose()
$class.Dispose()
$machineKey.Dispose()

Write-Host "Installed $target"
Write-Host "Registered $Clsid (ThreadingModel Both)"
Write-Host ("Allowed accounts: " + ($sids -join ', '))
Write-Host 'Start Open Record and turn on the virtual camera; run status.ps1 to check the installation.'
