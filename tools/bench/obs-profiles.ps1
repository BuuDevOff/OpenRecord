# The OBS Studio profiles of the baseline (ADR-0326): one per scenario,
# from the templates in obs-profile, in a portable OBS folder only.

function New-ObsProfiles {
    param(
        # A folder holding an unpacked OBS Studio.
        [Parameter(Mandatory)][string]$Obs,
        # Where its recordings go.
        [Parameter(Mandatory)][string]$Recordings,
        # Name of each scenario, with its Size ("1920x1080"), Kbps and,
        # when it streams, its number of Streams.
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
        # Open Record encodes once for a recording and a stream (ADR-0072).
        # "none" is OBS's name for "use the stream's encoder".
        $recordEncoder = if ($Scenarios[$name].Streams) { 'none' } else { 'obs_nvenc_h264_tex' }
        $folder = Join-Path $Obs "config\obs-studio\basic\profiles\$profileName"
        New-Item -ItemType Directory -Force $folder | Out-Null
        foreach ($template in Get-ChildItem -LiteralPath $templates -File) {
            $text = [IO.File]::ReadAllText($template.FullName)
            $text = $text.Replace('@NAME@', $profileName).Replace('@WIDTH@', $width).Replace('@HEIGHT@', $height)
            $text = $text.Replace('@KBPS@', "$($Scenarios[$name].Kbps)").Replace('@RECORD_ENCODER@', $recordEncoder)
            # An INI value takes forward slashes, so no backslash is read as
            # an escape.
            $text = $text.Replace('@RECORDINGS@', $Recordings.Replace('\', '/'))
            [IO.File]::WriteAllText((Join-Path $folder $template.Name), $text)
        }
    }
}
