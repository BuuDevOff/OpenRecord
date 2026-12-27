# Pictures of windows opened on a CI runner, for a person to look at.
if (-not $env:CI) { throw 'only a CI runner may run this: it opens windows' }

Add-Type -AssemblyName System.Windows.Forms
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

# Opens $program, waits for its window, presses $keys in it, keeps its picture
# as $name.png and ends it. Gives its exit code when $closes, which asks the
# window to close instead.
function Save-Window(
    [string]$program, [string]$name, [string]$pictures,
    [string[]]$arguments = @(), [string]$keys = '', [switch]$closes
) {
    $start = @{ FilePath = $program; PassThru = $true }
    if ($arguments) { $start.ArgumentList = $arguments }
    $run = Start-Process @start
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
    if ($keys) {
        [Windows.Forms.SendKeys]::SendWait($keys)
        Start-Sleep -Seconds 3
    }
    $rect = [OpenRecord.Window+Rect]::new()
    $null = [OpenRecord.Window]::GetWindowRect($run.MainWindowHandle, [ref]$rect)
    $size = [Drawing.Size]::new($rect.Right - $rect.Left, $rect.Bottom - $rect.Top)
    $picture = [Drawing.Bitmap]::new($size.Width, $size.Height)
    $canvas = [Drawing.Graphics]::FromImage($picture)
    $canvas.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $size)
    $picture.Save((Join-Path $pictures "$name.png"))
    $canvas.Dispose()
    $picture.Dispose()
    Write-Host "${name}: '$($run.MainWindowTitle)', $($size.Width) x $($size.Height)"
    if (-not $closes) {
        Stop-Process -Id $run.Id -Force
        return
    }
    $null = $run.CloseMainWindow()
    if (-not $run.WaitForExit(20000)) { throw "$name did not close" }
    $run.ExitCode
}
