# Opens the installer's and the uninstaller's window (ADR-0371) on the CI
# runner, in English and in French, keeps a picture of each and closes it
# again: nothing is installed. Someone then looks at the pictures.
#
# Usage: photograph-installer.ps1 -Setup <setup.exe> -Uninstaller <unins000.exe>
#          -Pictures <folder>
param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$Uninstaller,
    [Parameter(Mandatory)][string]$Pictures
)
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'only a CI runner may run this: it opens windows' }

Add-Type -AssemblyName System.Drawing
Add-Type -Namespace OpenRecord -Name Window -MemberDefinition @'
[System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind.Sequential)]
public struct Rect { public int Left, Top, Right, Bottom; }
[System.Runtime.InteropServices.DllImport("user32.dll")]
public static extern bool GetWindowRect(System.IntPtr window, out Rect rect);
[System.Runtime.InteropServices.DllImport("user32.dll")]
public static extern bool SetForegroundWindow(System.IntPtr window);
[System.Runtime.InteropServices.DllImport("user32.dll")]
public static extern bool SetProcessDPIAware();
'@
$null = [OpenRecord.Window]::SetProcessDPIAware()
New-Item -ItemType Directory -Force $Pictures | Out-Null

function Save-Window([string]$program, [string]$name) {
    $run = Start-Process $program -PassThru
    $null = $run.Handle
    $deadline = (Get-Date).AddSeconds(30)
    while (-not $run.MainWindowHandle) {
        if ($run.HasExited) { throw "$name ended without a window: $($run.ExitCode)" }
        if ((Get-Date) -gt $deadline) { throw "$name opened no window" }
        Start-Sleep -Milliseconds 200
        $run.Refresh()
    }
    $null = [OpenRecord.Window]::SetForegroundWindow($run.MainWindowHandle)
    Start-Sleep -Seconds 2
    $rect = [OpenRecord.Window+Rect]::new()
    $null = [OpenRecord.Window]::GetWindowRect($run.MainWindowHandle, [ref]$rect)
    $size = [Drawing.Size]::new($rect.Right - $rect.Left, $rect.Bottom - $rect.Top)
    $picture = [Drawing.Bitmap]::new($size.Width, $size.Height)
    $canvas = [Drawing.Graphics]::FromImage($picture)
    $canvas.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $size)
    $picture.Save((Join-Path $Pictures "$name.png"))
    $canvas.Dispose()
    $picture.Dispose()
    "${name}: '$($run.MainWindowTitle)', $($size.Width) x $($size.Height)"
    # Closed without a choice, it changes nothing and says so.
    $null = $run.CloseMainWindow()
    if (-not $run.WaitForExit(20000)) { throw "$name did not close" }
    if ($run.ExitCode -ne 65) { throw "$name, closed, exited with $($run.ExitCode)" }
}

$languages = 'HKCU:\Control Panel\Desktop'
foreach ($language in 'en-US', 'fr-FR') {
    # The languages of this account, as the program asks Windows for them.
    Set-ItemProperty $languages PreferredUILanguages @($language) -Type MultiString
    Save-Window $Setup "install-$language"
    Save-Window $Uninstaller "uninstall-$language"
}
Remove-ItemProperty $languages PreferredUILanguages
if (Test-Path (Join-Path $env:ProgramFiles 'Open Record')) { throw 'opening the window installed something' }
