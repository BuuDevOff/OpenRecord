# Checks the signatures SignPath put on Windows programs (release workflow,
# ADR-0434): each file must verify against the certificates Windows trusts
# and be signed by SignPath Foundation, so nothing is called signed that is
# not.
#
# -Test accepts a certificate Windows does not trust, the one of a test
# signing request; a file changed after it was signed is refused all the same.
#
# Usage: check-signatures.ps1 [-Test] <file> ...
param(
    [switch]$Test,
    [Parameter(Mandatory, ValueFromRemainingArguments)][string[]]$Files
)
$ErrorActionPreference = 'Stop'

foreach ($file in $Files) {
    $name = Split-Path -Leaf $file
    $signature = Get-AuthenticodeSignature -LiteralPath $file
    if (-not $signature.SignerCertificate) { throw "$name carries no signature" }
    if ($signature.Status -eq 'HashMismatch') { throw "$name was changed after it was signed" }
    $signer = $signature.SignerCertificate.Subject
    if (-not $Test) {
        if ($signature.Status -ne 'Valid') { throw "the signature of $name does not verify: $($signature.Status)" }
        if ($signer -notmatch '(^|, )CN=SignPath Foundation(,|$)') { throw "$name is signed by $signer" }
    }
    "${name}: $($signature.Status), $signer"
}
