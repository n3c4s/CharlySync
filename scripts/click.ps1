# Clicks one point in the SNEAKERNET_ window (fractions of the client area)
# and screenshots the result.
# Usage: powershell -File scripts/click.ps1 -Fx 0.18 -Fy 0.92 -Out shot.png
param([double]$Fx, [double]$Fy, [string]$Out = "$env:TEMP\sn-click.png", [int]$WaitMs = 1200,
      [string]$Type = "")

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Clk {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT r, int s);
}
"@

[Clk]::SetProcessDPIAware() | Out-Null
$proc = Get-Process -Name "SNEAKERNET_" -ErrorAction Stop |
  Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
$handle = $proc.MainWindowHandle
[Clk]::ShowWindow($handle, 9) | Out-Null
[Clk]::SetForegroundWindow($handle) | Out-Null
Start-Sleep -Milliseconds 700

$rect = New-Object Clk+RECT
[Clk]::DwmGetWindowAttribute($handle, 9, [ref]$rect, 16) | Out-Null
$w = $rect.R - $rect.L
$h = $rect.B - $rect.T

[Clk]::SetCursorPos($rect.L + [int]($w * $Fx), $rect.T + [int]($h * $Fy))
Start-Sleep -Milliseconds 150
[Clk]::mouse_event(0x0002, 0, 0, 0, [IntPtr]::Zero)
[Clk]::mouse_event(0x0004, 0, 0, 0, [IntPtr]::Zero)
if ($Type) {
  Start-Sleep -Milliseconds 250
  [System.Windows.Forms.SendKeys]::SendWait($Type)
}
Start-Sleep -Milliseconds $WaitMs

$bmp = New-Object System.Drawing.Bitmap $w, $h
$gfx = [System.Drawing.Graphics]::FromImage($bmp)
$gfx.CopyFromScreen($rect.L, $rect.T, 0, 0, $bmp.Size)
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$gfx.Dispose(); $bmp.Dispose()
Write-Output "$Out (${w}x${h})"
