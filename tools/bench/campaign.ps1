<#
.SYNOPSIS
  The whole comparison with OBS Studio, every scenario, by one command
  (docs/benchmarks/campaign/README.md).

.DESCRIPTION
  Runs tools\bench\compare\compare.py for the eleven scenarios of the
  campaign, then tools\bench\summarise.py, which writes the tables.
  Nothing is built, downloaded, installed or sent. A campaign that was
  stopped goes on where it was when the same command is given again.

  It waits by itself while a game or a compiler runs, while another Open
  Record or OBS Studio is open, and while the computer is busier than
  -Calm; leave the computer alone meanwhile, on mains power.

.EXAMPLE
  tools\bench\campaign.ps1 -OpenRecord C:\b\openrecord.exe -Obs C:\b\obs -Clip C:\b\clip.mkv -Display DISPLAY3 -Slots '-1080,-237/-1080,700' -Build 6f49e8a5

.EXAMPLE
  # One short pass of everything, to see that it works here (about 40 min).
  tools\bench\campaign.ps1 ... -Runs 1 -SoakSeconds 300 -Cycles 10
#>
[CmdletBinding()]
param(
    # A release build whose version has no -alpha or -beta part (ADR-0380).
    [Parameter(Mandatory)][string]$OpenRecord,
    # A copy of OBS Studio made for this, first-party plugins only.
    [Parameter(Mandatory)][string]$Obs,
    # The clip both capture, 1920x1080 at 60 fps.
    [Parameter(Mandatory)][string]$Clip,
    # The display the clip plays on and both capture.
    [string]$Display = 'DISPLAY1',
    # Corners of the two windows, off that display: 'X,Y/X,Y'.
    [string]$Slots = '0,0/0,900',
    # Where settings, logs and results go.
    [string]$Work,
    # What the build of Open Record is: its commit.
    [string]$Build,
    [ValidateRange(1, 99)][int]$Runs = 10,
    [ValidateRange(120, 86400)][int]$SoakSeconds = 7200,
    [ValidateRange(1, 20)][int]$SoakRuns = 1,
    [ValidateRange(4, 10000)][int]$Cycles = 100,
    [ValidateRange(1, 20)][int]$CycleRuns = 1,
    # Percent of the whole processor: a pass starts under -Calm and is
    # made again when the rest of the computer took more than -Busy.
    [double]$Calm = 6,
    [double]$Busy = 5,
    [int]$Port = 19351,
    [string[]]$Steps = @('campaign'),
    [switch]$KeepFiles
)

$ErrorActionPreference = 'Stop'
$Repository = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
if (-not $Work) { $Work = Join-Path $Repository 'bench-results\campaign' }
New-Item -ItemType Directory -Force $Work | Out-Null

$arguments = @(
    (Join-Path $PSScriptRoot 'compare\compare.py'), '--work', $Work,
    '--openrecord', $OpenRecord, '--obs', $Obs, '--clip', $Clip,
    '--display', $Display, "--slots=$Slots", '--runs', $Runs,
    '--soak-seconds', $SoakSeconds, '--soak-runs', $SoakRuns,
    '--cycles', $Cycles, '--cycle-runs', $CycleRuns,
    '--calm', $Calm, '--busy', $Busy, '--port', $Port)
if ($Build) { $arguments += @('--build', $Build) }
if ($KeepFiles) { $arguments += '--keep-files' }
& python @arguments @Steps
$measured = $LASTEXITCODE

# The tables are made even when a step stopped: they say what is there.
$results = Join-Path $Work 'results.jsonl'
if (Test-Path -LiteralPath $results) {
    $summary = Join-Path $Work 'summary.md'
    & python (Join-Path $PSScriptRoot 'summarise.py') $results --out $summary
    if ($LASTEXITCODE -ne 0) { throw "summarise.py ended with code $LASTEXITCODE" }
    Write-Host "Tables: $summary"
    Write-Host "Passes: $results"
}
if ($measured -ne 0) { throw "compare.py ended with code $measured" }
