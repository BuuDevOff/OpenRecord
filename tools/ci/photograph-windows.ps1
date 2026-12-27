# Pictures of the windows people see first, in English and in French: every
# stage of the installer (ADR-0371), every page of the first steps
# (ADR-0373), and some pages of the app. They come from apps/setup/examples/pictures.rs, which installs
# nothing.
#
# Usage: photograph-windows.ps1 -Program <pictures.exe> -Pictures <folder>
param(
    [Parameter(Mandatory)][string]$Program,
    [Parameter(Mandatory)][string]$Pictures
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'window-picture.ps1')
New-Item -ItemType Directory -Force $Pictures | Out-Null

foreach ($language in 'en', 'fr') {
    Save-Window $Program "setup-0-$language" $Pictures -arguments 'setup', $language
    Save-Window $Program "setup-1-$language" $Pictures -arguments 'setup', $language -keys '{ENTER}'
    Save-Window $Program "setup-2-$language" $Pictures -arguments 'working', $language -keys '{ENTER}{ENTER}'
    Save-Window $Program "setup-3-$language" $Pictures -arguments 'installed', $language -keys '{ENTER}{ENTER}'
    Save-Window $Program "uninstall-$language" $Pictures -arguments 'uninstall', $language
    Save-Window $Program "update-$language" $Pictures -arguments 'update', $language
    foreach ($page in 0..6) {
        $env:OPENRECORD_UI_START = "welcome/$page"
        Save-Window $Program "welcome-$page-$language" $Pictures -arguments 'app', $language, 'dark'
    }
    $env:OPENRECORD_UI_START = 'welcome/0'
    Save-Window $Program "alpha-asks-$language" $Pictures -arguments 'alpha', $language, 'dark'
    $env:OPENRECORD_UI_START = $null
    Save-Window $Program "alpha-closed-$language" $Pictures -arguments 'alpha', $language, 'dark'
    $env:OPENRECORD_UI_START = 'welcome/1'
    Save-Window $Program "welcome-1-light-$language" $Pictures -arguments 'app', $language, 'light'
    foreach ($page in 'general', 'recording', 'recovery', 'privacy', 'updates') {
        $env:OPENRECORD_UI_START = "settings/$page"
        Save-Window $Program "settings-$page-$language" $Pictures -arguments 'app', $language, 'dark'
    }
    $env:OPENRECORD_UI_START = $null
}
Save-Window $Program 'library-en' $Pictures -arguments 'app', 'en', 'dark' -keys '^+l'
Save-Window $Program 'app-en' $Pictures -arguments 'app', 'en', 'dark'
