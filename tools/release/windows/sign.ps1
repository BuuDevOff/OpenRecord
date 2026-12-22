# Signs Windows programs with the certificate in the environment, or says
# that there is none and signs nothing (release workflow, ADR-0325).
#
#   WINDOWS_CERTIFICATE           the .pfx file, in base64
#   WINDOWS_CERTIFICATE_PASSWORD  its password
#
# Each signature is timestamped and then checked against the certificates
# Windows trusts: a file that does not verify fails the build, so nothing is
# called signed that is not. -Trial signs with a certificate Windows does
# not trust, without a timestamp, to try this script.
#
# Usage: sign.ps1 [-Trial] <file> ...
# Prints `signed=true` or `signed=false` last, for $GITHUB_OUTPUT.
param(
    [switch]$Trial,
    [Parameter(Mandatory, ValueFromRemainingArguments)][string[]]$Files
)
$ErrorActionPreference = 'Stop'

if (-not $env:WINDOWS_CERTIFICATE) {
    Write-Host '::notice::No code signing certificate: the Windows files stay unsigned.'
    'signed=false'
    exit 0
}

$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $signtool) { throw 'signtool.exe is not on this machine' }

$pfx = Join-Path ([IO.Path]::GetTempPath()) "$([guid]::NewGuid()).pfx"
try {
    [IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:WINDOWS_CERTIFICATE))
    $options = @('sign', '/q', '/fd', 'SHA256', '/f', $pfx, '/p', $env:WINDOWS_CERTIFICATE_PASSWORD, '/d', 'Open Record')
    if (-not $Trial) { $options += '/tr', 'http://timestamp.digicert.com', '/td', 'SHA256' }
    foreach ($file in $Files) {
        & $signtool.FullName @options $file | Out-Host
        if ($LASTEXITCODE -ne 0) { throw "signtool failed on $(Split-Path -Leaf $file)" }
        $signature = Get-AuthenticodeSignature $file
        if (-not $signature.SignerCertificate) { throw "$(Split-Path -Leaf $file) carries no signature" }
        if (-not $Trial -and $signature.Status -ne 'Valid') {
            throw "the signature of $(Split-Path -Leaf $file) does not verify: $($signature.Status)"
        }
        Write-Host "$(Split-Path -Leaf $file): $($signature.Status)"
    }
}
finally {
    Remove-Item -Force -ErrorAction SilentlyContinue $pfx
}
'signed=true'
