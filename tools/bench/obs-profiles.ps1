# The OBS Studio profiles of the baseline (ADR-0326): one per scenario,
# from the templates in obs-profile, in a portable OBS folder only.

function New-ObsProfiles {
    param(
        # A folder holding an unpacked OBS Studio.
        [Parameter(Mandatory)][string]$Obs,
        # Where its recordings go.
        [Parameter(Mandatory)][string]$Recordings,
        # Name of each scenario, with its Size ("1920x1080") and Kbps.
        [Parameter(Mandatory)][System.Collections.IDictionary]$Scenarios
    )
    if (-not (Test-Path -LiteralPath (Join-Path $Obs 'bin\64bit\obs64.exe'))) {
        throw "$Obs holds no OBS Studio"
    }
    New-Item -ItemType Directory -Force $Recordings | Out-Null
    # OBS keeps its settings beside itself when this file is there.
    New-Item -ItemType File -Force (Join-Path $Obs 'portable_mode.txt') | Out-Null
    $templates = Join-Path $PSScriptRoot 'obs-profile'
    foreach ($name in $Scenarios.Keys) {
        $width, $height = $Scenarios[$name].Size -split 'x'
        $profileName = "OpenRecord-$name"
        $folder = Join-Path $Obs "config\obs-studio\basic\profiles\$profileName"
        New-Item -ItemType Directory -Force $folder | Out-Null
        foreach ($template in Get-ChildItem -LiteralPath $templates -File) {
            $text = [IO.File]::ReadAllText($template.FullName)
            $text = $text.Replace('@NAME@', $profileName).Replace('@WIDTH@', $width).Replace('@HEIGHT@', $height)
            $text = $text.Replace('@KBPS@', "$($Scenarios[$name].Kbps)")
            # An INI value takes forward slashes, so no backslash is read as
            # an escape.
            $text = $text.Replace('@RECORDINGS@', $Recordings.Replace('\', '/'))
            [IO.File]::WriteAllText((Join-Path $folder $template.Name), $text)
        }
    }
}
