<#
.SYNOPSIS
  The colours a user really sees in the app's window: with what lies behind translucent areas (Mica), and also
  when other windows cover it. WebDriver screenshots show only the page and leave those areas empty.
.EXAMPLE
  powershell -NoProfile -File window-pixels.ps1 -Exe C:\App\target\debug\app.exe -Points 100,400,700,700
  prints one "r g b" per point (pixels from the window's upper left corner)
#>
param([Parameter(Mandatory)] [string] $Exe, [Parameter(Mandatory)] [string] $Points)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Pixels {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
'@
[Pixels]::SetProcessDPIAware() | Out-Null
$window = Get-Process | Where-Object { $_.Path -eq $Exe -and $_.MainWindowHandle -ne 0 } | Select-Object -First 1
if (-not $window) { throw "no window of $Exe" }
$r = New-Object Pixels+RECT
[Pixels]::GetWindowRect($window.MainWindowHandle, [ref] $r) | Out-Null
$picture = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
$graphics = [System.Drawing.Graphics]::FromImage($picture)
$dc = $graphics.GetHdc()
$done = [Pixels]::PrintWindow($window.MainWindowHandle, $dc, 2)   # PW_RENDERFULLCONTENT
$graphics.ReleaseHdc($dc)
if (-not $done) { throw 'the window could not be drawn' }
$at = $Points.Split(',') | ForEach-Object { [int] $_ }
for ($i = 0; $i -lt $at.Count; $i += 2) { $c = $picture.GetPixel($at[$i], $at[$i + 1]); "$($c.R) $($c.G) $($c.B)" }
