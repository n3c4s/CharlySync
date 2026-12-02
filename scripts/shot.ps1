# Grabs a PNG of the SNEAKERNET_ window so the UI can be eyeballed without
# a human at the keyboard. Usage: powershell -File scripts/shot.ps1 out.png
param([string]$Out = "$env:TEMP\sneakernet.png")

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Win {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT r, int s);
}
"@

$proc = Get-Process -Name "SNEAKERNET_" -ErrorAction Stop |
  Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
if (-not $proc) { throw "no SNEAKERNET_ window found" }

$handle = $proc.MainWindowHandle
[Win]::ShowWindow($handle, 9) | Out-Null   # SW_RESTORE
[Win]::SetForegroundWindow($handle) | Out-Null
Start-Sleep -Milliseconds 900

# DWMWA_EXTENDED_FRAME_BOUNDS (9) excludes the invisible resize border that
# GetWindowRect reports, which would otherwise pad the shot with desktop.
$rect = New-Object Win+RECT
[Win]::DwmGetWindowAttribute($handle, 9, [ref]$rect, 16) | Out-Null
$w = $rect.R - $rect.L
$h = $rect.B - $rect.T

$bmp = New-Object System.Drawing.Bitmap $w, $h
$gfx = [System.Drawing.Graphics]::FromImage($bmp)
$gfx.CopyFromScreen($rect.L, $rect.T, 0, 0, $bmp.Size)
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$gfx.Dispose(); $bmp.Dispose()
Write-Output "$Out ($w x $h)"
