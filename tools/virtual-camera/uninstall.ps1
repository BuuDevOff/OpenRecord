#Requires -Version 5.1
#Requires -RunAsAdministrator
<#
.SYNOPSIS
Removes the Open Record virtual camera component (ADR-0016).

.DESCRIPTION
Deletes the registration written by install.ps1 and the installed DLL:

  HKLM\SOFTWARE\Classes\CLSID\{36B988F6-2197-4FB4-A70F-292EBA0CE1CE}
  HKLM\SOFTWARE\OpenRecord\VirtualCamera
  %ProgramFiles%\OpenRecord\VirtualCamera\openrecord_virtual_camera_source.dll

The registration is removed first, so no new camera can load the DLL. A
DLL still loaded by Frame Server cannot be deleted: stop the camera in
Open Record, close the applications using it and run the script again,
or restart Windows first. Only the DLL in the installation folder is
deleted, never a path read from the registry.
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
$DllName = 'openrecord_virtual_camera_source.dll'

if ([System.Environment]::Is64BitOperatingSystem -and -not [System.Environment]::Is64BitProcess) {
    Write-Host 'uninstall: run this script from a 64-bit PowerShell.' -ForegroundColor Red
    exit 1
}

$machineKey = [Microsoft.Win32.RegistryKey]::OpenBaseKey(
    [Microsoft.Win32.RegistryHive]::LocalMachine,
    [Microsoft.Win32.RegistryView]::Registry64)

$machineKey.DeleteSubKeyTree($ClassKey, $false)
Write-Host "Unregistered $Clsid"

$machineKey.DeleteSubKeyTree($SettingsKey, $false)
$parent = $machineKey.OpenSubKey('SOFTWARE\OpenRecord')
if ($parent) {
    $empty = $parent.SubKeyCount -eq 0 -and $parent.ValueCount -eq 0
    $parent.Dispose()
    if ($empty) { $machineKey.DeleteSubKey('SOFTWARE\OpenRecord', $false) }
}
$machineKey.Dispose()
Write-Host "Removed HKLM\$SettingsKey"

$programFiles = [System.Environment]::GetFolderPath([System.Environment+SpecialFolder]::ProgramFiles)
$installDir = Join-Path $programFiles 'OpenRecord\VirtualCamera'
$target = Join-Path $installDir $DllName
$status = 0
if (Test-Path -LiteralPath $target) {
    try {
        Remove-Item -LiteralPath $target -Force
        Write-Host "Deleted $target"
    }
    catch {
        Write-Host ("uninstall: '$target' is in use, probably by Frame Server. Close the applications " +
            'using a camera, or restart Windows, then run this script again.') -ForegroundColor Yellow
        $status = 1
    }
}
foreach ($dir in @($installDir, (Split-Path $installDir -Parent))) {
    if ((Test-Path -LiteralPath $dir) -and -not (Get-ChildItem -LiteralPath $dir -Force)) {
        Remove-Item -LiteralPath $dir -Force
    }
}
exit $status
