# Clicks through the sidebar and screenshots every view, so the whole UI can be
# reviewed in one pass. Coordinates are relative to the window's client area.
# Usage: powershell -File scripts/tour.ps1 [outDir]
param([string]$OutDir = "$env:TEMP\sn-tour")

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Tour {
  // Without this the shell gets DPI-virtualised coordinates, so clicks land
  // somewhere else entirely on a scaled display.
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT r, int s);
  public static void Click(int x, int y) {
    SetCursorPos(x, y);
    System.Threading.Thread.Sleep(120);
    mouse_event(0x0002, 0, 0, 0, IntPtr.Zero);  // LEFTDOWN
    mouse_event(0x0004, 0, 0, 0, IntPtr.Zero);  // LEFTUP
  }
}
"@

[Tour]::SetProcessDPIAware() | Out-Null

$proc = Get-Process -Name "SNEAKERNET_" -ErrorAction Stop |
  Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
$handle = $proc.MainWindowHandle
[Tour]::ShowWindow($handle, 9) | Out-Null
[Tour]::SetForegroundWindow($handle) | Out-Null
Start-Sleep -Milliseconds 800

$rect = New-Object Tour+RECT
[Tour]::DwmGetWindowAttribute($handle, 9, [ref]$rect, 16) | Out-Null
$w = $rect.R - $rect.L
$h = $rect.B - $rect.T
Write-Output "window ${w}x${h} at $($rect.L),$($rect.T)"

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

# Fractions of the window, so this survives a resize.
$views = @(
  @{ name = "dashboard"; fy = 0.222 },
  @{ name = "folders";   fy = 0.263 },
  @{ name = "explorer";  fy = 0.304 },
  @{ name = "devices";   fy = 0.345 },
  @{ name = "conflicts"; fy = 0.385 },
  @{ name = "machine";   fy = 0.427 },
  @{ name = "clone";     fy = 0.468 },
  @{ name = "settings";  fy = 0.856 }
)

foreach ($v in $views) {
  [Tour]::Click($rect.L + [int]($w * 0.10), $rect.T + [int]($h * $v.fy))
  Start-Sleep -Milliseconds 1100
  $bmp = New-Object System.Drawing.Bitmap $w, $h
  $gfx = [System.Drawing.Graphics]::FromImage($bmp)
  $gfx.CopyFromScreen($rect.L, $rect.T, 0, 0, $bmp.Size)
  $path = Join-Path $OutDir "$($v.name).png"
  $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
  $gfx.Dispose(); $bmp.Dispose()
  Write-Output $path
}
