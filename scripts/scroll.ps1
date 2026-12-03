# Scrolls the SNEAKERNET_ window by N wheel notches and screenshots the result.
# Usage: powershell -File scripts/scroll.ps1 -Notches -6 -Out shot.png
param([int]$Notches = -3, [string]$Out = "$env:TEMP\sn-scroll.png", [int]$WaitMs = 900)

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Scr {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT r, int s);
}
"@

[Scr]::SetProcessDPIAware() | Out-Null
$proc = Get-Process -Name "SNEAKERNET_" -ErrorAction Stop |
  Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
$handle = $proc.MainWindowHandle
[Scr]::ShowWindow($handle, 9) | Out-Null
[Scr]::SetForegroundWindow($handle) | Out-Null
Start-Sleep -Milliseconds 600

$rect = New-Object Scr+RECT
[Scr]::DwmGetWindowAttribute($handle, 9, [ref]$rect, 16) | Out-Null
$w = $rect.R - $rect.L
$h = $rect.B - $rect.T

# Park the pointer over the content pane, not the sidebar, or the wheel
# scrolls the wrong list.
[Scr]::SetCursorPos($rect.L + [int]($w * 0.62), $rect.T + [int]($h * 0.55))
Start-Sleep -Milliseconds 150
for ($i = 0; $i -lt [Math]::Abs($Notches); $i++) {
  # WHEEL_DELTA is signed, but mouse_event takes it unsigned: wrap it.
  $delta = if ($Notches -lt 0) { [uint32]4294967176 } else { [uint32]120 }
  [Scr]::mouse_event(0x0800, 0, 0, $delta, [IntPtr]::Zero)
  Start-Sleep -Milliseconds 60
}
Start-Sleep -Milliseconds $WaitMs

$bmp = New-Object System.Drawing.Bitmap $w, $h
$gfx = [System.Drawing.Graphics]::FromImage($bmp)
$gfx.CopyFromScreen($rect.L, $rect.T, 0, 0, $bmp.Size)
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$gfx.Dispose(); $bmp.Dispose()
Write-Output "$Out (${w}x${h})"
