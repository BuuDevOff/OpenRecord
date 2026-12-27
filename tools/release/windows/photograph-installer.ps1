# Opens the window of the installer and of the uninstaller of a release
# (ADR-0371) on the CI runner, keeps a picture of each and closes it again:
# nothing is installed. The other pages, and French, are photographed by
# tools/ci/photograph-windows.ps1.
#
# Usage: photograph-installer.ps1 -Setup <setup.exe> -Uninstaller <unins000.exe>
#          -Pictures <folder>
param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$Uninstaller,
    [Parameter(Mandatory)][string]$Pictures
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '..\..\ci\window-picture.ps1')
New-Item -ItemType Directory -Force $Pictures | Out-Null

foreach ($window in @{ install = $Setup; uninstall = $Uninstaller }.GetEnumerator()) {
    $code = Save-Window $window.Value $window.Key $Pictures -closes
    # Closed without a choice, it changes nothing and says so.
    if ($code -ne 65) { throw "$($window.Key), closed, exited with $code" }
}
if (Test-Path (Join-Path $env:ProgramFiles 'Open Record')) { throw 'opening the window installed something' }
