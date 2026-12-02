# Crops and upscales a region of a screenshot so small UI details can be read.
# Usage: powershell -File scripts/crop.ps1 in.png out.png x y w h [scale]
param(
  [string]$In, [string]$Out,
  [int]$X, [int]$Y, [int]$W, [int]$H,
  [double]$Scale = 2.0
)

Add-Type -AssemblyName System.Drawing
$src = [System.Drawing.Image]::FromFile((Resolve-Path $In))
$rect = New-Object System.Drawing.Rectangle $X, $Y, $W, $H
$dst = New-Object System.Drawing.Bitmap ([int]($W * $Scale)), ([int]($H * $Scale))
$gfx = [System.Drawing.Graphics]::FromImage($dst)
$gfx.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::NearestNeighbor
$gfx.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::Half
$gfx.DrawImage($src, (New-Object System.Drawing.Rectangle 0, 0, $dst.Width, $dst.Height), $rect, [System.Drawing.GraphicsUnit]::Pixel)
$dst.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$gfx.Dispose(); $dst.Dispose(); $src.Dispose()
Write-Output "$Out ($($dst.Width) x $($dst.Height))"
